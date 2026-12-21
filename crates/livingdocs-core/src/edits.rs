//! Edits: what was agreed in the discussion, proposed by the edit model as changes to one fragment
//! of one file each. The model reads a mirror of the project without secrets; every edit it
//! returns is checked here, since nothing it says is trusted.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::ops::Range;
use std::path::Path;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::analysis::Layer;
use crate::claude_code::ClaudeCodeError;
use crate::composer::{is_pdf, read_document};
use crate::discussion::{
    ChatStore, DiffBlock, DiffKind, Discussion, RejectedEdit, Remark, RemarkKind, pdf_twin,
    read_discussion, remark_line,
};
use crate::document_file::{self, BYTE_ORDER_MARK, line_diff};
use crate::draft_path;
use crate::manifest::FileManifestStore;
use crate::mirror::Mirror;
use crate::project_files::{PackageFiles, PackageStanding, project_files};
use crate::secrets::{REDACTED_LINE, redact};
use crate::sync::{SyncError, project_key};
use crate::wording;

/// The seam to the model that proposes edits: it reads the files of `mirror` and answers
/// `request` with the edits as it worded them.
pub trait EditModel {
    fn propose(&self, mirror: &Path, request: &str) -> Result<Vec<SuggestedEdit>, EditModelError>;
}

/// One edit as the model returned it: `remark` is the number of the remark it rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestedEdit {
    pub path: String,
    pub old_text: String,
    pub new_text: String,
    pub rationale: String,
    pub remark: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum EditModelError {
    /// Only `claude.exe` is looked for: an npm install leaves a `claude.cmd`, and the edit schema
    /// passed as an argument would go through cmd.exe's parsing.
    #[error(
        "Нужен Claude Code: установите и войдите. Ставили через npm — выполните «claude install»"
    )]
    NotInstalled,
    #[error("Войдите в Claude Code")]
    NotSignedIn,
    #[error("Модель правок не ответила вовремя — повторите")]
    TimedOut,
    #[error("Прогон модели правок отменён")]
    Cancelled,
    #[error("Модель правок вернула неразборчивый ответ — повторите: {0}")]
    Unreadable(String),
    #[error("Модель правок не сработала: {0}")]
    Failed(String),
}

impl From<ClaudeCodeError> for EditModelError {
    fn from(error: ClaudeCodeError) -> Self {
        match error {
            ClaudeCodeError::NotInstalled => Self::NotInstalled,
            ClaudeCodeError::NotSignedIn => Self::NotSignedIn,
            ClaudeCodeError::TimedOut => Self::TimedOut,
            ClaudeCodeError::Cancelled => Self::Cancelled,
            ClaudeCodeError::Unreadable(reason) => Self::Unreadable(reason),
            ClaudeCodeError::Failed(reason) => Self::Failed(reason),
        }
    }
}

/// The checked edits of one run, the SHA-256 of each file they name as it was then, and what the
/// window shows above them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditProposal {
    pub edits: Vec<Edit>,
    pub file_hashes: BTreeMap<String, String>,
    pub warnings: Vec<String>,
}

/// An edit as checked: numbered from 1 in the model's order, with the layer of its file when the
/// file is one of the project's, a small diff of the file around it, and the numbers of the fit
/// edits of the same file whose fragments share characters with its own, which cannot be accepted
/// with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub number: u32,
    pub path: String,
    pub layer: Option<Layer>,
    pub old_text: String,
    pub new_text: String,
    pub rationale: String,
    pub remark: u32,
    pub diff: Vec<DiffBlock>,
    #[serde(default)]
    pub overlaps: Vec<u32>,
    #[serde(flatten)]
    pub state: EditState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum EditState {
    Fit,
    /// Its old fragment is not found exactly once in the file on disk.
    Stale {
        reason: String,
    },
    /// Its path is not one edits may change, or there is no such file.
    Refused {
        reason: String,
    },
}

/// What the person chose: the numbers of the edits accepted and rejected; the rest stay undecided.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditDecisions {
    pub accepted: Vec<u32>,
    pub rejected: Vec<u32>,
}

/// What became of every edit of a proposal, how many fell each way, the line the discussion keeps,
/// and what the window warns of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditsWritten {
    pub edits: Vec<EditOutcome>,
    pub counts: EditCounts,
    pub summary: String,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditOutcome {
    pub number: u32,
    #[serde(flatten)]
    pub fate: EditFate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum EditFate {
    Written,
    Rejected,
    Undecided,
    /// Stale or refused when proposed, or accepted and found stale when written.
    Dropped {
        reason: String,
    },
}

/// Every edit proposed falls in exactly one of written, rejected, dropped, or none when undecided.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditCounts {
    pub proposed: usize,
    pub written: usize,
    pub rejected: usize,
    pub dropped: usize,
}

/// Writes the accepted edits of `proposal` into the project and keeps their outcome in the
/// discussion. The proposal comes back from the window, so every accepted edit is checked again;
/// each file is read anew and an edit whose fragment is no longer there exactly once drops out
/// as stale, while the others of that file are written together, each file through a temp file
/// beside it; a file that cannot be written drops its edits and the others are still written.
/// The discussion is read first, so a damaged one stops the write before any file, and read again
/// before the outcome is kept, so what was kept meanwhile stays; accepted edits overlapping in one
/// file refuse it whole. Neither calls git nor syncs.
pub fn write_accepted(
    root: &Path,
    proposal: &EditProposal,
    decisions: &EditDecisions,
    manifests: &FileManifestStore,
    discussions: &ChatStore<'_>,
    at: DateTime<FixedOffset>,
) -> Result<EditsWritten, SyncError> {
    let key = project_key(root)?;
    discussions.load(&key)?;
    check_decisions(proposal, decisions)?;
    let packages = offered(root, manifests)?;
    let reach = Reach::of(root, &packages);
    let mut fates: BTreeMap<u32, EditFate> = BTreeMap::new();
    let mut by_file: BTreeMap<String, Vec<&Edit>> = BTreeMap::new();
    for edit in &proposal.edits {
        let fate = match (&edit.state, decisions.accepted.contains(&edit.number)) {
            (EditState::Stale { reason } | EditState::Refused { reason }, _) => EditFate::Dropped {
                reason: reason.clone(),
            },
            (EditState::Fit, true) => match recheck(root, &reach, edit) {
                Ok(path) => {
                    by_file.entry(path).or_default().push(edit);
                    continue;
                }
                Err(reason) => EditFate::Dropped { reason },
            },
            (EditState::Fit, false) if decisions.rejected.contains(&edit.number) => {
                EditFate::Rejected
            }
            (EditState::Fit, false) => EditFate::Undecided,
        };
        fates.insert(edit.number, fate);
    }
    let mut warnings = Vec::new();
    let mut rewrites = Vec::new();
    for (path, edits) in &by_file {
        let current = match document_file::read(&root.join(path), path) {
            Ok(Some(current)) => current,
            Ok(None) => {
                drop_all(&mut fates, edits, NO_FILE);
                continue;
            }
            Err(error) => {
                drop_all(&mut fates, edits, &reason_without_path(&error, path));
                continue;
            }
        };
        let file = FileText::new(&current.text);
        let mut found = Vec::new();
        for edit in edits {
            match file.find(&unified(&edit.old_text)) {
                Ok(range) => found.push((edit.number, range, edit.new_text.as_str())),
                Err(reason) => {
                    fates.insert(edit.number, EditFate::Dropped { reason });
                }
            }
        }
        if found.is_empty() {
            continue;
        }
        if proposal.file_hashes.get(path) != Some(&current.hash) {
            warnings.push(format!(
                "`{path}` изменился после прогона: записаны правки, чьи прежние фрагменты \
                 остались на месте"
            ));
        }
        found.sort_by_key(|(_, range, _)| range.start);
        if let Some(pair) = found
            .windows(2)
            .find(|pair| pair[0].1.end > pair[1].1.start)
        {
            return Err(SyncError::Refused(format!(
                "Принятые правки {} и {} файла `{path}` пересекаются — примите одну из них",
                pair[0].0.min(pair[1].0),
                pair[0].0.max(pair[1].0)
            )));
        }
        let text = file.with_replaced(&found);
        let mut bytes = String::new();
        if current.byte_order_mark {
            bytes.push(BYTE_ORDER_MARK);
        }
        bytes.push_str(&text);
        rewrites.push((path.clone(), bytes, found));
    }
    let mut written_files = Vec::new();
    for (path, bytes, found) in rewrites {
        let fate = match document_file::write(&root.join(&path), bytes.as_bytes(), false) {
            Ok(()) => {
                written_files.push(path);
                EditFate::Written
            }
            Err(error) => EditFate::Dropped {
                reason: format!("файл не записан: {error}"),
            },
        };
        for (number, _, _) in found {
            fates.insert(number, fate.clone());
        }
    }
    let rejected = proposal
        .edits
        .iter()
        .filter(|edit| fates.get(&edit.number) == Some(&EditFate::Rejected))
        .map(|edit| RejectedEdit {
            path: edit.path.clone(),
            rationale: edit.rationale.clone(),
            old_text: edit.old_text.clone(),
            new_text: edit.new_text.clone(),
        })
        .collect();
    let edits: Vec<EditOutcome> = fates
        .into_iter()
        .map(|(number, fate)| EditOutcome { number, fate })
        .collect();
    let counts = counts(&edits);
    let layers = layers(&packages);
    let code_changed = written_files
        .iter()
        .any(|file| layers.get(file) == Some(&Layer::Code));
    let summary = summary(&counts, &written_files, code_changed);
    discussions.keep(
        &key,
        vec![Remark {
            kind: RemarkKind::Edits,
            text: summary.clone(),
            citations: Vec::new(),
            at: at.to_rfc3339(),
            rejected,
            sources: Vec::new(),
            file: None,
            file_deleted: false,
        }],
    )?;
    Ok(EditsWritten {
        edits,
        counts,
        summary,
        warnings,
    })
}

/// No number is twice in the proposal, every number chosen is an edit of it, none is both
/// accepted and rejected, and at least one is accepted.
fn check_decisions(proposal: &EditProposal, decisions: &EditDecisions) -> Result<(), SyncError> {
    let mut known = BTreeSet::new();
    if let Some(twice) = proposal
        .edits
        .iter()
        .map(|edit| edit.number)
        .find(|&number| !known.insert(number))
    {
        return Err(SyncError::Refused(format!(
            "В предложении правка {twice} повторяется — предложите правки заново"
        )));
    }
    let chosen = decisions.accepted.iter().chain(&decisions.rejected);
    if let Some(unknown) = chosen.clone().find(|number| !known.contains(number)) {
        return Err(SyncError::Refused(format!(
            "В предложении нет правки {unknown} — предложите правки заново"
        )));
    }
    if let Some(both) = decisions
        .accepted
        .iter()
        .find(|number| decisions.rejected.contains(number))
    {
        return Err(SyncError::Refused(format!(
            "Правка {both} и принята, и отклонена — выберите одно"
        )));
    }
    if decisions.accepted.is_empty() {
        return Err(SyncError::Refused(NOTHING_ACCEPTED.to_string()));
    }
    Ok(())
}

const NOTHING_ACCEPTED: &str = "Записывать нечего: не принята ни одна правка";

/// The checks of a proposed edit that do not need its file, made again against the project as it
/// is now: the path as checked, or why the edit drops out.
fn recheck(root: &Path, reach: &Reach, edit: &Edit) -> Result<String, String> {
    let path = draft_path::check_edit(root, &edit.path).map_err(|problem| problem.reason())?;
    reach.may_change(&path)?;
    let old = unified(&edit.old_text);
    let new = unified(&edit.new_text);
    if old.is_empty() {
        return Err(EMPTY_OLD_TEXT.to_string());
    }
    if old == new {
        return Err(CHANGES_NOTHING.to_string());
    }
    if new.contains(REDACTED_LINE) {
        return Err(WRITES_CUT_OUT_MARK.to_string());
    }
    if old.contains(REDACTED_LINE) {
        return Err(TOUCHES_SECRET.to_string());
    }
    Ok(path)
}

fn drop_all(fates: &mut BTreeMap<u32, EditFate>, edits: &[&Edit], reason: &str) {
    for edit in edits {
        fates.insert(
            edit.number,
            EditFate::Dropped {
                reason: reason.to_string(),
            },
        );
    }
}

fn counts(edits: &[EditOutcome]) -> EditCounts {
    let count = |wanted: fn(&EditFate) -> bool| edits.iter().filter(|e| wanted(&e.fate)).count();
    EditCounts {
        proposed: edits.len(),
        written: count(|fate| *fate == EditFate::Written),
        rejected: count(|fate| *fate == EditFate::Rejected),
        dropped: count(|fate| matches!(fate, EditFate::Dropped { .. })),
    }
}

/// «Итог правок: предложено 4, записано 1, отклонено 1, отпало 1. Изменены файлы: `a.md`.», and
/// a reminder to run the tests when code was written: the app never runs them.
fn summary(counts: &EditCounts, files: &[String], code_changed: bool) -> String {
    let mut line = format!(
        "Итог правок: предложено {}, записано {}, отклонено {}, отпало {}.",
        counts.proposed, counts.written, counts.rejected, counts.dropped
    );
    if !files.is_empty() {
        let files: Vec<String> = files.iter().map(|file| format!("`{file}`")).collect();
        line.push_str(&format!(" Изменены файлы: {}.", files.join(", ")));
    }
    if code_changed {
        line.push_str(RUN_THE_TESTS);
    }
    line
}

const RUN_THE_TESTS: &str = " Изменён код — прогоните тесты.";

/// A file's text as it lies, CRLF and all, searched as if every line ended in LF, and rewritten
/// in place: only the fragments replaced change, so the endings of every other line stay, the new
/// lines take the file's own ending, and a final line break is kept as there was or was not one.
struct FileText<'a> {
    original: &'a str,
    unified: String,
    /// Where in `unified` lies each LF that was a CRLF in `original`, in order.
    crlf_at: Vec<usize>,
}

impl<'a> FileText<'a> {
    fn new(original: &'a str) -> Self {
        let mut unified = String::with_capacity(original.len());
        let mut crlf_at = Vec::new();
        let mut rest = original;
        while let Some(at) = rest.find("\r\n") {
            unified.push_str(&rest[..at]);
            crlf_at.push(unified.len());
            unified.push('\n');
            rest = &rest[at + 2..];
        }
        unified.push_str(rest);
        Self {
            original,
            unified,
            crlf_at,
        }
    }

    /// The place of `old` in the unified text, when it is there exactly once.
    fn find(&self, old: &str) -> Result<Range<usize>, String> {
        match occurrences(&self.unified, old) {
            1 => {
                let start = self.unified.find(old).unwrap_or_default();
                Ok(start..start + old.len())
            }
            0 => Err(NOT_FOUND.to_string()),
            count => Err(format!(
                "прежний фрагмент встречается в файле {} — непонятно, какой менять",
                wording::times(count)
            )),
        }
    }

    /// A boundary of the unified text as a boundary of the original: past every CR dropped before
    /// it, so a fragment ending just before a line break leaves the CR of that break in place.
    fn original_at(&self, at: usize) -> usize {
        at + self.crlf_at.partition_point(|&lf| lf < at)
    }

    /// CRLF when the file has more of them than bare LFs.
    fn ending(&self) -> &'static str {
        let bare_lf = self.unified.matches('\n').count() - self.crlf_at.len();
        if self.crlf_at.len() > bare_lf {
            "\r\n"
        } else {
            "\n"
        }
    }

    /// The original with each `(_, range, new)` put in place, the ranges in order and apart.
    fn with_replaced(&self, found: &[(u32, Range<usize>, &str)]) -> String {
        let ending = self.ending();
        let mut text = String::with_capacity(self.original.len());
        let mut from = 0;
        for (_, range, new) in found {
            let start = self.original_at(range.start);
            text.push_str(&self.original[from..start]);
            text.push_str(&unified(new).replace('\n', ending));
            from = self.original_at(range.end);
        }
        text.push_str(&self.original[from..]);
        let ended = self.original.ends_with('\n');
        match (ended, text.ends_with('\n')) {
            (true, false) => text.push_str(ending),
            (false, true) => {
                text.pop();
                if text.ends_with('\r') {
                    text.pop();
                }
            }
            _ => {}
        }
        text
    }
}

/// Asks the edit model for edits of the documentation and code from the whole discussion and
/// checks each against the project on disk. The discussion is read first, so an empty or damaged
/// one costs no run; the mirror the model reads is gone once it has answered, however it answered.
/// Writes nothing, neither to the project nor to the discussion.
pub fn propose_edits(
    root: &Path,
    model: &dyn EditModel,
    manifests: &FileManifestStore,
    discussions: &ChatStore<'_>,
) -> Result<EditProposal, SyncError> {
    let discussion = read_discussion(root, discussions)?;
    if discussion.remarks.is_empty() {
        return Err(SyncError::Refused(EMPTY_DISCUSSION.to_string()));
    }
    let packages = offered(root, manifests)?;
    let reach = Reach::of(root, &packages);
    let request = edit_request(&discussion, &reach.editable);
    let suggested = {
        let mirror = mirror(root, &packages).map_err(SyncError::MirrorNotBuilt)?;
        model.propose(mirror.path(), &request)?
    };
    let layers = layers(&packages);
    let mut run = Run {
        root,
        reach,
        remarks: discussion.remarks.len(),
        files: BTreeMap::new(),
    };
    let mut proposal = EditProposal {
        edits: Vec::with_capacity(suggested.len()),
        file_hashes: BTreeMap::new(),
        warnings: Vec::new(),
    };
    let mut places = Vec::new();
    for (number, suggestion) in (1..).zip(suggested) {
        let checked = run.check(&suggestion);
        if let Some(place) = &checked.place {
            places.push((number, checked.path.clone(), place.clone()));
        }
        if let Some((path, hash)) = &checked.file {
            proposal.file_hashes.insert(path.clone(), hash.clone());
            let warning = pdf_twin(root, path)
                .map(|twin| format!("У `{path}` есть PDF-двойник `{twin}` — он не обновится"));
            if let Some(warning) = warning.filter(|w| !proposal.warnings.contains(w)) {
                proposal.warnings.push(warning);
            }
        }
        proposal.edits.push(Edit {
            number,
            layer: layers.get(&checked.path).copied(),
            path: checked.path,
            old_text: suggestion.old_text,
            new_text: suggestion.new_text,
            rationale: suggestion.rationale,
            remark: suggestion.remark,
            diff: checked.diff,
            overlaps: Vec::new(),
            state: checked.state,
        });
    }
    for edit in &mut proposal.edits {
        edit.overlaps = overlapping(&places, edit.number);
    }
    Ok(proposal)
}

/// The numbers of the other fit edits of the same file whose places share characters with the
/// place of edit `number`, in order; none for an edit not fit.
fn overlapping(places: &[(u32, String, Range<usize>)], number: u32) -> Vec<u32> {
    let Some((_, path, place)) = places.iter().find(|(n, _, _)| *n == number) else {
        return Vec::new();
    };
    places
        .iter()
        .filter(|(other, other_path, other_place)| {
            *other != number
                && other_path == path
                && other_place.start < place.end
                && place.start < other_place.end
        })
        .map(|(other, _, _)| *other)
        .collect()
}

const EMPTY_DISCUSSION: &str = "Предлагать правки не из чего: обсуждение пусто — спросите \
                                блокнот о проекте и договоритесь о правках";

/// The packages the notebook gets as the project lies now, none skipped or failed: what the model
/// is offered and what edits may change.
fn offered(root: &Path, manifests: &FileManifestStore) -> Result<Vec<PackageFiles>, SyncError> {
    Ok(project_files(root, manifests)?
        .into_iter()
        .filter(|package| {
            !matches!(
                package.state,
                PackageStanding::Skipped { .. } | PackageStanding::Failed { .. }
            )
        })
        .collect())
}

/// A temporary folder with every file the built packages are made of, at the same paths, each
/// with its secret-looking lines cut out as the composer cuts them; PDFs stay out, and so does
/// anything under a hidden folder: the model runs in the mirror, and a tool's settings there
/// (`.claude/settings.json` with its hooks) would be read as the run's own. Removed when dropped.
fn mirror(root: &Path, packages: &[PackageFiles]) -> io::Result<Mirror> {
    let mirror = Mirror::empty()?;
    for file in mirrored(packages) {
        let Ok(text) = read_document(root, file) else {
            continue;
        };
        mirror.put(file, &text)?;
    }
    Ok(mirror)
}

/// The files of the packages the mirror holds: neither PDFs nor anything under a hidden folder.
fn mirrored(packages: &[PackageFiles]) -> impl Iterator<Item = &String> {
    packages
        .iter()
        .flat_map(|package| &package.files)
        .filter(|file| !is_pdf(file) && !is_hidden(file))
}

/// The files the model sees in the mirror, and those edits may change: every file but a PDF of
/// the packages of a layer — the client's documentation, the technical one and code, never the
/// journal — each by a path an edit may take.
struct Reach {
    seen: BTreeSet<String>,
    editable: BTreeSet<String>,
}

impl Reach {
    fn of(root: &Path, packages: &[PackageFiles]) -> Self {
        Self {
            seen: mirrored(packages).cloned().collect(),
            editable: packages
                .iter()
                .filter(|package| Layer::of(&package.name).is_some())
                .flat_map(|package| &package.files)
                .filter(|file| !is_pdf(file))
                .filter_map(|file| draft_path::check_edit(root, file).ok())
                .collect(),
        }
    }

    /// Whether edits may change `path`, or why not, told apart by whether the model saw it.
    fn may_change(&self, path: &str) -> Result<(), String> {
        if self.editable.contains(path) {
            Ok(())
        } else if self.seen.contains(path) {
            Err(NOT_EDITABLE.to_string())
        } else {
            Err(NOT_OFFERED.to_string())
        }
    }
}

/// `file` is a path with `/` relative to the project, as packages list it.
fn is_hidden(file: &str) -> bool {
    file.split('/').any(|part| part.starts_with('.'))
}

/// The layer of each file by the package it goes to.
fn layers(packages: &[PackageFiles]) -> BTreeMap<String, Layer> {
    packages
        .iter()
        .filter_map(|package| Some((Layer::of(&package.name)?, &package.files)))
        .flat_map(|(layer, files)| files.iter().map(move |file| (file.clone(), layer)))
        .collect()
}

/// The remarks numbered in order, an outcome of edits with the edits rejected then, every
/// secret-looking line cut out, then the task and the files edits may change.
fn edit_request(discussion: &Discussion, editable: &BTreeSet<String>) -> String {
    let remarks = (1..)
        .zip(&discussion.remarks)
        .map(|(number, remark)| format!("[{number}] {}", redact(&request_line(remark))))
        .collect::<Vec<_>>()
        .join("\n\n");
    let files = editable
        .iter()
        .map(|path| format!("- {path}"))
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "Ниже — обсуждение проекта, реплики по порядку с номерами.\n\n{remarks}\n\n{EDIT_TASK}\n\n\
         Правкам можно менять только эти файлы:\n{files}\n"
    )
}

/// A remark as the edit model is told it: as the notebook is, and an outcome of edits followed by
/// every edit rejected then, which the notebook is not told, its question having room for little.
fn request_line(remark: &Remark) -> String {
    let line = remark_line(remark);
    if remark.rejected.is_empty() {
        return line;
    }
    let rejected = remark
        .rejected
        .iter()
        .map(|edit| {
            format!(
                "- `{}`: {}\n  Было:{}\n  Стало:{}",
                edit.path,
                edit.rationale,
                indented(&edit.old_text),
                indented(&edit.new_text)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!("{line}\nОтклонённые правки:\n{rejected}")
}

/// A fragment on lines of its own, each indented under its label, so none of them reads as the
/// next item of the list; an empty one said in words.
fn indented(fragment: &str) -> String {
    let fragment = unified(fragment);
    if fragment.is_empty() {
        return " пусто — фрагмент убран".to_string();
    }
    fragment
        .lines()
        .map(|line| format!("\n    {line}"))
        .collect()
}

const EDIT_TASK: &str = "В текущей папке — файлы проекта. Найди в них места, которых касаются \
                         договорённости этого обсуждения и реплики «Задание для правок» — это \
                         прямые указания, что изменить, — и предложи правки. Одна правка — один \
                         файл и один непрерывный фрагмент: прежний фрагмент скопируй из файла \
                         дословно и возьми таким, чтобы он встречался в файле ровно один раз; \
                         новый фрагмент может быть пустым, если фрагмент надо убрать. Не создавай \
                         новых файлов и не удаляй существующие. Сохраняй язык файла, а \
                         обоснование пиши на русском и укажи номер реплики, на которой правка \
                         основана. Строки «[строка вырезана: похожа на секрет]» не трогай. \
                         Правки, отклонённые в прежних итогах правок, не предлагай снова, если \
                         после них в обсуждении о них не договорились заново. Если ни \
                         договорённостей, ни заданий для правок нет, верни пустой список.";

/// One suggestion checked: its path as checked (as typed when refused), the file it names with
/// the SHA-256 of its bytes when it could be read, the diff, where its fragment lies in the
/// file's unified text when it is fit, and the state.
struct Checked {
    path: String,
    file: Option<(String, String)>,
    diff: Vec<DiffBlock>,
    place: Option<Range<usize>>,
    state: EditState,
}

/// What every suggestion of one run is checked against: the files the model saw in the mirror and
/// those of them edits may change, the number of remarks, and each file named so far as read once
/// from disk — its text with CRLF unified and the SHA-256 of its bytes, or why it cannot be
/// edited — so that every edit of one file is checked against one and the same text.
struct Run<'a> {
    root: &'a Path,
    reach: Reach,
    remarks: usize,
    files: BTreeMap<String, Result<FileOnDisk, String>>,
}

#[derive(Clone)]
struct FileOnDisk {
    text: String,
    hash: String,
}

impl Run<'_> {
    fn check(&mut self, suggestion: &SuggestedEdit) -> Checked {
        let typed = &suggestion.path;
        let old = unified(&suggestion.old_text);
        let new = unified(&suggestion.new_text);
        let refused = |path: &str, reason: String| Checked {
            path: path.to_string(),
            file: None,
            diff: line_diff(&old, &new),
            place: None,
            state: EditState::Refused { reason },
        };
        let path = match draft_path::check_edit(self.root, typed) {
            Ok(path) => path,
            Err(problem) => return refused(typed, problem.reason()),
        };
        if old.is_empty() {
            return refused(&path, EMPTY_OLD_TEXT.to_string());
        }
        if old == new {
            return refused(&path, CHANGES_NOTHING.to_string());
        }
        if new.contains(REDACTED_LINE) {
            return refused(&path, WRITES_CUT_OUT_MARK.to_string());
        }
        if !(1..=self.remarks).contains(&(suggestion.remark as usize)) {
            return refused(
                &path,
                format!(
                    "ссылается на реплику {}, а в обсуждении {}",
                    suggestion.remark,
                    wording::remarks(self.remarks)
                ),
            );
        }
        let current = match self.file(&path, typed) {
            Ok(current) => current,
            Err(reason) => return refused(&path, reason),
        };
        if let Err(reason) = self.reach.may_change(&path) {
            return refused(&path, reason);
        }
        let text = &current.text;
        let stale = |reason: String| EditState::Stale { reason };
        let (diff, state) = match occurrences(text, &old) {
            _ if old.contains(REDACTED_LINE) => {
                (line_diff(&old, &new), stale(TOUCHES_SECRET.into()))
            }
            0 => (line_diff(&old, &new), stale(NOT_FOUND.into())),
            1 => (small_diff(text, &old, &new), EditState::Fit),
            count => (
                line_diff(&old, &new),
                stale(format!(
                    "прежний фрагмент встречается в файле {} — непонятно, какой менять",
                    wording::times(count)
                )),
            ),
        };
        let place = (state == EditState::Fit).then(|| {
            let start = text.find(old.as_str()).unwrap_or_default();
            start..start + old.len()
        });
        Checked {
            file: Some((path.clone(), current.hash)),
            path,
            diff,
            place,
            state,
        }
    }

    /// The file at the checked `path`, read on first asking only.
    fn file(&mut self, path: &str, typed: &str) -> Result<FileOnDisk, String> {
        let root = self.root;
        self.files
            .entry(path.to_string())
            .or_insert_with(|| match document_file::read(&root.join(path), typed) {
                Ok(Some(current)) => Ok(FileOnDisk {
                    text: unified(&current.text),
                    hash: current.hash,
                }),
                Ok(None) => Err(NO_FILE.to_string()),
                Err(error) => Err(reason_without_path(&error, typed)),
            })
            .clone()
    }
}

/// For a file the model saw that is of no layer: an entry of the journal.
const NOT_EDITABLE: &str = "журнал разработки правкам не меняется — только документация \
                            заказчика, техническая документация и код";
const EMPTY_OLD_TEXT: &str =
    "пустой прежний фрагмент: правка должна менять то, что уже есть в файле";
const NO_FILE: &str = "файла нет в проекте — правки не создают файлов";
const NOT_FOUND: &str = "прежнего фрагмента нет в файле — файл изменился или модель ошиблась";
const TOUCHES_SECRET: &str = "задевает строку, похожую на секрет: модель её не видела";
const CHANGES_NOTHING: &str = "правка ничего не меняет: новый фрагмент тот же, что прежний";
const WRITES_CUT_OUT_MARK: &str = "новый фрагмент несёт пометку вырезанной строки — запись \
                                   положила бы её в файл вместо исходной строки";
const NOT_OFFERED: &str = "этот файл не попал в блокнот, и модель его не видела";

/// The reason of a refusal worded for the window, which names the file beside it already.
fn reason_without_path(error: &SyncError, typed: &str) -> String {
    let message = error.to_string();
    match message.strip_prefix(&format!("{typed}: ")) {
        Some(reason) => reason.to_string(),
        None => message,
    }
}

/// CRLF and LF read alike, as a file checked out on Windows and a model answering with LF.
fn unified(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Every place `part` starts in `text`, overlapping ones too: «аа» is twice in «ааа».
fn occurrences(text: &str, part: &str) -> usize {
    let mut count = 0;
    let mut from = 0;
    while let Some(at) = text[from..].find(part) {
        count += 1;
        let start = from + at;
        from = start + text[start..].chars().next().map_or(1, char::len_utf8);
    }
    count
}

/// The file before and after the edit, with no more than a few unchanged lines on each side.
fn small_diff(text: &str, old: &str, new: &str) -> Vec<DiffBlock> {
    let mut blocks = line_diff(text, &text.replacen(old, new, 1));
    if blocks.iter().all(|block| block.kind == DiffKind::Unchanged) {
        return Vec::new();
    }
    if let Some(first) = blocks.first_mut().filter(|b| b.kind == DiffKind::Unchanged) {
        let cut = first.lines.len().saturating_sub(CONTEXT_LINES);
        first.lines.drain(..cut);
        first.old_start += cut;
        first.new_start += cut;
    }
    if let Some(last) = blocks.last_mut().filter(|b| b.kind == DiffKind::Unchanged) {
        last.lines.truncate(CONTEXT_LINES);
    }
    blocks.retain(|block| !block.lines.is_empty());
    blocks
}

const CONTEXT_LINES: usize = 2;
