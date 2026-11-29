//! Edits: what was agreed in the discussion, proposed by the edit model as changes to one fragment
//! of one file each. The model reads a mirror of the project without secrets; every edit it
//! returns is checked here, since nothing it says is trusted.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tempfile::TempDir;
use thiserror::Error;

use crate::analysis::Layer;
use crate::composer::{is_pdf, read_document};
use crate::discussion::{
    DiffBlock, DiffKind, Discussion, FileDiscussionStore, draftable_in, pdf_twin, read_discussion,
    remark_line,
};
use crate::document_file::{self, line_diff};
use crate::draft_path::{self, PathProblem};
use crate::manifest::FileManifestStore;
use crate::project_files::{PackageFiles, PackageStanding, project_files};
use crate::secrets::{REDACTED_LINE, redact};
use crate::sync::SyncError;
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
    #[error("Нужен Claude Code: установите и войдите")]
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

/// The checked edits of one run, the SHA-256 of each file they name as it was then, and what the
/// window shows above them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditProposal {
    pub edits: Vec<Edit>,
    pub file_hashes: BTreeMap<String, String>,
    pub warnings: Vec<String>,
}

/// An edit as checked: numbered from 1 in the model's order, with the layer of its file when the
/// file is one of the project's, and a small diff of the file around it.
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

/// Asks the edit model for edits of the documentation from the whole discussion and checks each
/// against the project on disk. The discussion is read first, so an empty or damaged one costs no
/// run; the mirror the model reads is gone once it has answered, however it answered. Writes
/// nothing, neither to the project nor to the discussion.
pub fn propose_edits(
    root: &Path,
    model: &dyn EditModel,
    manifests: &FileManifestStore,
    discussions: &FileDiscussionStore,
) -> Result<EditProposal, SyncError> {
    let discussion = read_discussion(root, discussions)?;
    if discussion.remarks.is_empty() {
        return Err(SyncError::Refused(EMPTY_DISCUSSION.to_string()));
    }
    let packages: Vec<PackageFiles> = project_files(root, manifests)?
        .into_iter()
        .filter(|package| {
            !matches!(
                package.state,
                PackageStanding::Skipped { .. } | PackageStanding::Failed { .. }
            )
        })
        .collect();
    let editable = draftable_in(root, &packages);
    let request = edit_request(&discussion, &editable);
    let suggested = {
        let mirror = mirror(root, &packages).map_err(SyncError::MirrorNotBuilt)?;
        model.propose(mirror.path(), &request)?
    };
    let layers = layers(&packages);
    let mut run = Run {
        root,
        editable: editable.into_iter().collect(),
        remarks: discussion.remarks.len(),
        files: BTreeMap::new(),
    };
    let mut proposal = EditProposal {
        edits: Vec::with_capacity(suggested.len()),
        file_hashes: BTreeMap::new(),
        warnings: Vec::new(),
    };
    for (number, suggestion) in (1..).zip(suggested) {
        let checked = run.check(&suggestion);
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
            state: checked.state,
        });
    }
    Ok(proposal)
}

const EMPTY_DISCUSSION: &str = "Предлагать правки не из чего: обсуждение пусто — спросите \
                                блокнот о проекте и договоритесь о правках";

/// A temporary folder with every file the built packages are made of, at the same paths, each
/// with its secret-looking lines cut out as the composer cuts them; PDFs stay out, and so does
/// anything under a hidden folder: the model runs in the mirror, and a tool's settings there
/// (`.claude/settings.json` with its hooks) would be read as the run's own. Removed when dropped.
fn mirror(root: &Path, packages: &[PackageFiles]) -> io::Result<TempDir> {
    let mirror = tempfile::Builder::new().prefix(MIRROR_PREFIX).tempdir()?;
    for file in packages.iter().flat_map(|package| &package.files) {
        if is_pdf(file) || is_hidden(file) {
            continue;
        }
        let Ok(text) = read_document(root, file) else {
            continue;
        };
        let target = mirror.path().join(file);
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(target, text)?;
    }
    Ok(mirror)
}

const MIRROR_PREFIX: &str = "livingdocs-mirror-";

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

/// The remarks numbered in order, every secret-looking line cut out, then the task and the files
/// edits may change.
fn edit_request(discussion: &Discussion, editable: &[String]) -> String {
    let remarks = (1..)
        .zip(&discussion.remarks)
        .map(|(number, remark)| format!("[{number}] {}", redact(&remark_line(remark))))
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

const EDIT_TASK: &str = "В текущей папке — файлы проекта. Найди в них места, которых касаются \
                         договорённости этого обсуждения, и предложи правки. Одна правка — один \
                         файл и один непрерывный фрагмент: прежний фрагмент скопируй из файла \
                         дословно и возьми таким, чтобы он встречался в файле ровно один раз; \
                         новый фрагмент может быть пустым, если фрагмент надо убрать. Не создавай \
                         новых файлов и не удаляй существующие. Сохраняй язык файла, а \
                         обоснование пиши на русском и укажи номер реплики, на которой правка \
                         основана. Строки «[строка вырезана: похожа на секрет]» не трогай. Если \
                         договорённостей о правках нет, верни пустой список.";

/// One suggestion checked: its path as checked (as typed when refused), the file it names with
/// the SHA-256 of its bytes when it could be read, the diff and the state.
struct Checked {
    path: String,
    file: Option<(String, String)>,
    diff: Vec<DiffBlock>,
    state: EditState,
}

/// What every suggestion of one run is checked against: the files the model was offered, the
/// number of remarks, and each file named so far as read once from disk — its text with CRLF
/// unified and the SHA-256 of its bytes, or why it cannot be edited — so that every edit of one
/// file is checked against one and the same text.
struct Run<'a> {
    root: &'a Path,
    editable: BTreeSet<String>,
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
            state: EditState::Refused { reason },
        };
        let path = match draft_path::check(self.root, typed) {
            Ok(path) => path,
            Err(problem) => return refused(typed, edit_path_reason(&problem)),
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
        if !self.editable.contains(&path) {
            return refused(&path, NOT_OFFERED.to_string());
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
        Checked {
            file: Some((path.clone(), current.hash)),
            path,
            diff,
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

/// The rules of a draft's path, worded for an edit: it never makes a file, so only where it may
/// not go is told, not where a new document would.
fn edit_path_reason(problem: &PathProblem) -> String {
    match problem {
        PathProblem::NotMarkdown | PathProblem::NotPackaged => EDITS_DOCS_ONLY.to_string(),
        other => other.reason(),
    }
}

const EDITS_DOCS_ONLY: &str = "правкам можно менять только .md документации заказчика и \
                               технической документации (docs/*.md, docs/adr, docs/specs, \
                               docs/issues, docs/client)";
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
    }
    if let Some(last) = blocks.last_mut().filter(|b| b.kind == DiffKind::Unchanged) {
        last.lines.truncate(CONTEXT_LINES);
    }
    blocks.retain(|block| !block.lines.is_empty());
    blocks
}

const CONTEXT_LINES: usize = 2;
