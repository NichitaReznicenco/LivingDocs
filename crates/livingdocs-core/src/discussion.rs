//! Discussion: the project's chat kept by the app, so it outlives the window. The notebook's own
//! conversation is shared with the analysis and the web version, so it cannot serve as memory.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset, Timelike};
use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};
use thiserror::Error;

use crate::analysis::{MismatchReport, SavedReport};
use crate::chat::{self, ChatAnswer, Citation};
use crate::citing;
use crate::composer::is_pdf;
use crate::document::Catalog;
use crate::draft_path;
use crate::git;
use crate::manifest::{FileManifestStore, Manifest};
use crate::package::{hex_sha256, parse_built_at};
use crate::project_files::project_files;
use crate::provider::{Answer, NotebookProvider, Reference};
use crate::report_files;
use crate::secrets::{REDACTED_LINE, redact};
use crate::store_file::{project_key_name, write_json_atomically, write_new};
use crate::sync::{
    Freshness, SyncError, lost_notebook, notebook_freshness, project_key, synced_notebook,
};
use crate::wording;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discussion {
    pub remarks: Vec<Remark>,
}

/// `citations` are empty for a question; `at` is RFC 3339.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remark {
    pub kind: RemarkKind,
    pub text: String,
    pub citations: Vec<Citation>,
    pub at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemarkKind {
    Question,
    Answer,
    /// The notebook's summary of the project; the prepared question it answers is not kept.
    Summary,
    /// A document written from the discussion; its text is the document's path.
    Document,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DiscussionError {
    #[error("обсуждение {} повреждено: {reason}", .path.display())]
    Corrupt { path: PathBuf, reason: String },
    #[error("обсуждение {} недоступно: {reason}", .path.display())]
    Io { path: PathBuf, reason: String },
}

/// One JSON file per project in `dir`, named by the SHA-256 of the project key.
#[derive(Debug, Clone)]
pub struct FileDiscussionStore {
    dir: PathBuf,
}

impl FileDiscussionStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// A project never discussed has an empty discussion; an unreadable one is an error naming
    /// its file, so a damaged record is never taken for an empty one and overwritten by the next
    /// question.
    fn load(&self, project_key: &Path) -> Result<Discussion, DiscussionError> {
        let path = self.path_for(project_key);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Discussion::default());
            }
            Err(error) => return Err(io_error(path, &error)),
        };
        serde_json::from_str(&text).map_err(|error| DiscussionError::Corrupt {
            path,
            reason: error.to_string(),
        })
    }

    /// Replaced whole, so a crash never leaves half a discussion behind.
    fn save(&self, project_key: &Path, discussion: &Discussion) -> Result<(), DiscussionError> {
        let path = self.path_for(project_key);
        write_json_atomically(&path, discussion).map_err(|error| io_error(path, &error))
    }

    fn path_for(&self, project_key: &Path) -> PathBuf {
        self.dir
            .join(format!("{}.json", project_key_name(project_key)))
    }
}

fn io_error(path: PathBuf, error: &io::Error) -> DiscussionError {
    DiscussionError::Io {
        path,
        reason: error.to_string(),
    }
}

pub fn read_discussion(
    root: &Path,
    discussions: &FileDiscussionStore,
) -> Result<Discussion, SyncError> {
    Ok(discussions.load(&project_key(root)?)?)
}

/// The record is read before the notebook is asked, so a damaged one costs no question, and read
/// again once it has answered: what another instance of the app kept or cleared in the meantime
/// stays. The question and its answer are kept only once the notebook has answered. The
/// notebook's own conversation is left as it is: no new one, no conversation id.
pub fn ask_in_discussion(
    root: &Path,
    question: &str,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    discussions: &FileDiscussionStore,
    at: DateTime<FixedOffset>,
) -> Result<ChatAnswer, SyncError> {
    let key = project_key(root)?;
    discussions.load(&key)?;
    let answer = chat::ask_project(root, question, provider, manifests)?;
    let mut discussion = discussions.load(&key)?;
    let at = at.to_rfc3339();
    discussion.remarks.push(Remark {
        kind: RemarkKind::Question,
        text: question.to_string(),
        citations: Vec::new(),
        at: at.clone(),
    });
    discussion.remarks.push(Remark {
        kind: RemarkKind::Answer,
        text: answer.answer.clone(),
        citations: answer.citations.clone(),
        at,
    });
    discussions.save(&key, &discussion)?;
    Ok(answer)
}

/// The notebook's summary of the project and what the window shows beside it (a notebook
/// behind the project).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectSummary {
    pub answer: ChatAnswer,
    pub warnings: Vec<String>,
}

/// Asks the notebook the prepared question of the summary with the latest mismatch report in it,
/// every secret-looking line cut out, since reports never reach the notebook. Neither analyses nor
/// syncs. The discussion is read before asking and again after, as for a question.
pub fn summarize_project(
    root: &Path,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    discussions: &FileDiscussionStore,
    at: DateTime<FixedOffset>,
) -> Result<ProjectSummary, SyncError> {
    let key = project_key(root)?;
    discussions.load(&key)?;
    let manifest = manifests.load(&key)?;
    let latest = report_files::latest_report(root)?;
    let question = summary_question(latest.as_ref(), &manifest);
    let length = question.chars().count();
    if let Some(saved) = latest.filter(|_| length > MAX_QUESTION_CHARS) {
        return Err(SyncError::Refused(format!(
            "Последний отчёт о несоответствиях не помещается в один вопрос блокноту: {length} \
             знаков из {MAX_QUESTION_CHARS} — откройте {} или спросите в чате о нужной части \
             отчёта",
            saved.path
        )));
    }
    let warnings = behind_warnings(root, manifests, &manifest)?;
    let answer = chat::ask_project(root, &question, provider, manifests)?;
    let mut discussion = discussions.load(&key)?;
    discussion.remarks.push(Remark {
        kind: RemarkKind::Summary,
        text: answer.answer.clone(),
        citations: answer.citations.clone(),
        at: at.to_rfc3339(),
    });
    discussions.save(&key, &discussion)?;
    Ok(ProjectSummary { answer, warnings })
}

/// Told before the notebook is asked, so a manifest that cannot be read costs no question. The
/// commits are counted only when HEAD has some the synced commit lacks: after checking out an
/// older commit the notebook is not behind, only built from another one.
fn behind_warnings(
    root: &Path,
    manifests: &FileManifestStore,
    manifest: &Manifest,
) -> Result<Vec<String>, SyncError> {
    if notebook_freshness(root, manifests)? != Freshness::Stale {
        return Ok(Vec::new());
    }
    let lag = manifest
        .last_sync
        .as_ref()
        .and_then(|last| last.commit.as_deref())
        .and_then(|commit| git::commits_since(root, commit))
        .filter(|&lag| lag > 0);
    Ok(vec![match lag {
        Some(lag) => format!(
            "Блокнот отстаёт от проекта на {}: сводка не знает о последних изменениях — нажмите \
             «Синхронизировать»",
            wording::commits(lag)
        ),
        None => OTHER_COMMIT.to_string(),
    }])
}

const OTHER_COMMIT: &str = "Блокнот собран не по текущему коммиту: сводка может не знать о \
                            последних изменениях — нажмите «Синхронизировать»";

const SUMMARY_TASK: &str = "Составь сводку о состоянии проекта. Ответь на русском, даже если \
                            документы проекта на другом языке. Ответ — четыре раздела с такими \
                            заголовками:\n\n\
                            ## Что просили\n\nЧего заказчик требует в своей документации.\n\n\
                            ## Что сделано\n\nЧто из этого уже есть в технической документации \
                            и коде.\n\n\
                            ## Что расходится\n\nГде документация заказчика, техническая \
                            документация и код говорят разное.\n\n\
                            ## Что дальше\n\nЧто осталось сделать и что решить в первую \
                            очередь.\n\n\
                            Опирайся на документацию заказчика, техническую документацию и код \
                            проекта и ставь сноски на них.";

const NO_ANALYSIS: &str = "Анализа несоответствий ещё не было: отчёта о несоответствиях в проекте \
                           нет. В разделе «Что расходится» так и скажи и посоветуй нажать \
                           «Найти несоответствия».";

/// The task, then what the section on mismatches stands on: the report as people read it, with a
/// caveat when it is older than what the notebook holds now, or the word that there is none.
fn summary_question(latest: Option<&SavedReport>, manifest: &Manifest) -> String {
    let Some(saved) = latest else {
        return format!("{SUMMARY_TASK}\n\n{NO_ANALYSIS}");
    };
    let report = redact(&report_files::saved_markdown(&saved.report));
    let lead = match started_before_last_build(&saved.report, manifest) {
        Some(started) => format!(
            "Последний отчёт о несоответствиях составлен {started}, раньше последней \
             синхронизации: проект с тех пор менялся. В разделе «Что расходится» опирайся на \
             этот отчёт, но предупреди, что он мог устареть, и посоветуй запустить «Найти \
             несоответствия» заново."
        ),
        None => "В разделе «Что расходится» опирайся на последний отчёт о несоответствиях ниже."
            .to_string(),
    };
    format!("{SUMMARY_TASK}\n\n{lead}\n\n{report}")
}

/// "2026-11-07 10:00 +02:00", as the report's own start is worded, when some package in the
/// notebook was built after the minute the report started. The analysis's own sync builds its
/// packages at that very minute, and a sync that changes no package builds none, so neither makes
/// the report old. A later sync within that same minute, or one that only removes a package, is
/// not told apart.
fn started_before_last_build(report: &MismatchReport, manifest: &Manifest) -> Option<String> {
    let started = DateTime::parse_from_rfc3339(&report.started_at).ok()?;
    let started_minute = started.with_second(0)?.with_nanosecond(0)?;
    let newest_build = manifest
        .packages
        .values()
        .filter_map(|entry| entry.built_at.as_deref().and_then(parse_built_at))
        .max()?;
    (newest_build > started_minute).then(|| started.format("%Y-%m-%d %H:%M %:z").to_string())
}

/// Replaces the record with an empty one, whatever it held, damaged or not: the earlier
/// discussion is not kept anywhere.
pub fn new_discussion(root: &Path, discussions: &FileDiscussionStore) -> Result<(), SyncError> {
    Ok(discussions.save(&project_key(root)?, &Discussion::default())?)
}

/// A document the notebook wrote from the discussion, to be shown before it is written:
/// `base_hash` is the SHA-256 of the file as it was when drafted, `None` while there was none;
/// `diff` takes the file as it was to `text`, all added for a new one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentDraft {
    pub path: String,
    pub text: String,
    pub base_hash: Option<String>,
    pub diff: Vec<DiffBlock>,
    pub warnings: Vec<String>,
}

/// Consecutive lines, without their endings, that the draft keeps, drops or brings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffBlock {
    pub kind: DiffKind,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Unchanged,
    Removed,
    Added,
}

/// What one question to the notebook may carry. Measured live (046): the server rejects a question
/// past a token-like threshold, first reached by English prose at ~4,500 characters; this keeps a
/// margin for code and identifiers.
const MAX_QUESTION_CHARS: usize = 3_500;

/// Asks the notebook to write the document at `path` from the whole discussion, its remarks in
/// order with every secret-looking line cut out: a new one, or the file already there rewritten
/// whole from its text on disk, which may be newer than the notebook's copy. Nothing is asked for
/// a path the document may not go to or for a request over the limit.
pub fn draft_document(
    root: &Path,
    path: &str,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    discussions: &FileDiscussionStore,
) -> Result<DocumentDraft, SyncError> {
    let key = project_key(root)?;
    let typed = path;
    let path = draft_path::checked(root, typed)?;
    let current = current_document(&root.join(&path), typed)?;
    let current_text = current.as_ref().map(|current| current.text.as_str());
    let request = draft_request(&discussions.load(&key)?, &path, current_text);
    let length = request.chars().count();
    if length > MAX_QUESTION_CHARS {
        let (what, remedy) = match current {
            Some(_) => (
                "Обсуждение вместе с текстом документа",
                "оформите итог в новый файл или сократите документ",
            ),
            None => ("Обсуждение", "оформите документ короче"),
        };
        return Err(SyncError::Refused(format!(
            "{what} не помещается в один вопрос блокноту: {length} знаков из \
             {MAX_QUESTION_CHARS} — начните «Новое обсуждение» или {remedy}"
        )));
    }
    let manifest = manifests.load(&key)?;
    let notebook = synced_notebook(&manifest)?;
    let answer = provider
        .ask(notebook, &request, &[])
        .map_err(|error| lost_notebook(error, &manifest, provider))?;
    let answer = Answer {
        text: without_sources(&answer.text),
        references: answer.references,
    };
    let text = with_sources(root, &answer, &manifest)?;
    let mut warnings = Vec::new();
    if let Some(twin) = pdf_twin(root, &path) {
        warnings.push(format!(
            "У файла есть PDF-двойник `{twin}` — он не обновится"
        ));
    }
    if current_text.is_some_and(|text| redact(text) != text) {
        warnings.push(SECRETS_LEFT_OUT.to_string());
    }
    if current_text
        .is_some_and(|text| !citing::prose_footnotes(&without_sources(text), u32::MAX).is_empty())
    {
        warnings.push(OWN_BRACKETED_NUMBERS.to_string());
    }
    if text.contains(REDACTED_LINE) {
        warnings.push(format!(
            "В черновике осталась пометка «{REDACTED_LINE}»: «Записать» положит её в файл \
             вместо исходной строки"
        ));
    }
    if notebook_freshness(root, manifests)? == Freshness::Stale {
        warnings.push(STALE_NOTEBOOK.to_string());
    }
    Ok(DocumentDraft {
        path,
        diff: line_diff(current_text.unwrap_or(""), &text),
        text,
        base_hash: current.map(|current| current.hash),
        warnings,
    })
}

/// Lines are compared without their endings, so a file checked out with CRLF and a notebook
/// answering with LF differ only where the words do.
fn line_diff(before: &str, after: &str) -> Vec<DiffBlock> {
    let before: Vec<&str> = before.lines().collect();
    let after: Vec<&str> = after.lines().collect();
    let mut blocks: Vec<DiffBlock> = Vec::new();
    for change in TextDiff::from_slices(&before, &after).iter_all_changes() {
        let kind = match change.tag() {
            ChangeTag::Equal => DiffKind::Unchanged,
            ChangeTag::Delete => DiffKind::Removed,
            ChangeTag::Insert => DiffKind::Added,
        };
        let line = change.value().to_string();
        match blocks.last_mut() {
            Some(last) if last.kind == kind => last.lines.push(line),
            _ => blocks.push(DiffBlock {
                kind,
                lines: vec![line],
            }),
        }
    }
    blocks
}

/// The PDF of the same name in the same folder, which the draft leaves as it is, named as it lies:
/// the extension in any case, as the composer takes a twin. Looked at as it lies, never through a
/// link.
fn pdf_twin(root: &Path, path: &str) -> Option<String> {
    let (dir, stem) = path.strip_suffix(".md")?.rsplit_once('/')?;
    fs::read_dir(root.join(dir))
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .find(|name| is_pdf(name) && name[..name.len() - PDF_EXTENSION_LEN] == *stem)
        .map(|name| format!("{dir}/{name}"))
}

const PDF_EXTENSION_LEN: usize = ".pdf".len();

/// The text without its trailing section of sources, the last heading of it: the app makes that
/// section anew from the answer's footnotes, and the old one points at lines that move.
fn without_sources(text: &str) -> String {
    let mut offset = 0;
    let mut sources_at = None;
    for line in text.split_inclusive('\n') {
        let content = line.trim_end();
        if content == SOURCES_HEADING {
            sources_at = Some(offset);
        } else if content.starts_with('#') {
            sources_at = None;
        }
        offset += line.len();
    }
    match sources_at {
        Some(at) => format!("{}\n", text[..at].trim_end()),
        None => text.to_string(),
    }
}

const SOURCES_HEADING: &str = "## Источники";

/// The Markdown files of the project a draft may rewrite: those the composer puts into the
/// client's documentation or the technical documentation, as «Файлы проекта» list them, that the
/// rules of a draft's path allow; in order of their paths.
pub fn draftable_documents(
    root: &Path,
    manifests: &FileManifestStore,
) -> Result<Vec<String>, SyncError> {
    let listed: BTreeSet<String> = project_files(root, manifests)?
        .into_iter()
        .flat_map(|package| package.files)
        .filter_map(|file| draft_path::checked(root, &file).ok())
        .collect();
    Ok(listed.into_iter().collect())
}

/// The document as it lies on disk, with the SHA-256 of its bytes.
struct CurrentDocument {
    text: String,
    hash: String,
}

/// `None` when nothing lies at `target`. The path is checked already, so it is no link and no
/// folder on the way is one; a folder or a file not in UTF-8 is refused.
fn current_document(target: &Path, typed: &str) -> Result<Option<CurrentDocument>, SyncError> {
    let unreadable =
        |error: io::Error| draft_path::refusal(typed, &format!("файл не читается: {error}"));
    match fs::symlink_metadata(target) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(error)),
        Ok(metadata) if !metadata.is_file() => {
            return Err(draft_path::refusal(typed, "это не файл"));
        }
        Ok(_) => {}
    }
    same_name_on_disk(target, typed)?;
    let bytes = fs::read(target).map_err(unreadable)?;
    let hash = hex_sha256(&bytes);
    let text = String::from_utf8(bytes)
        .map_err(|_| draft_path::refusal(typed, "файл не в кодировке UTF-8"))?;
    let text = match text.strip_prefix(BYTE_ORDER_MARK) {
        Some(rest) => rest.to_string(),
        None => text,
    };
    Ok(Some(CurrentDocument { text, hash }))
}

const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// A file system that ignores case finds `store.md` for `Store.md`, and writing the draft would
/// rename the file: the name must be typed as it lies.
fn same_name_on_disk(target: &Path, typed: &str) -> Result<(), SyncError> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Ok(());
    };
    let wanted = name.to_string_lossy().to_lowercase();
    let on_disk = fs::read_dir(dir)
        .map_err(|error| draft_path::refusal(typed, &format!("папка не читается: {error}")))?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .find(|entry| entry.to_string_lossy().to_lowercase() == wanted);
    match on_disk {
        Some(real) if real != name => Err(draft_path::refusal(
            typed,
            &format!(
                "на диске файл называется `{}` — введите имя так же",
                real.to_string_lossy()
            ),
        )),
        _ => Ok(()),
    }
}

const SECRETS_LEFT_OUT: &str = "Строки документа, похожие на секрет, не ушли в блокнот: он их не \
                                видел и мог выкинуть — проверьте дифф";

const OWN_BRACKETED_NUMBERS: &str = "В документе есть числа в квадратных скобках, как у сносок: \
                                     если блокнот сослался на источник с тем же номером, число \
                                     пропало — проверьте дифф";

const STALE_NOTEBOOK: &str = "Блокнот отстаёт от проекта: после последней синхронизации есть \
                              новые коммиты, черновик может их не знать — нажмите \
                              «Синхронизировать» и оформите заново";

/// The answer without its footnotes and, when it had any, with a section of sources after it:
/// a line per footnote, in order of appearance, with the exact lines of its quote, or with its
/// package alone when the quote is found nowhere.
fn with_sources(root: &Path, answer: &Answer, manifest: &Manifest) -> Result<String, SyncError> {
    let last = answer
        .references
        .iter()
        .map(|r| r.number)
        .max()
        .unwrap_or(0);
    let numbers = citing::prose_footnotes(&answer.text, last);
    let text = citing::without_footnotes_to(&answer.text, last);
    if numbers.is_empty() {
        return Ok(text);
    }
    let catalog = Catalog::load(root)?;
    let sources: Vec<String> = numbers
        .into_iter()
        .filter_map(|number| source_line(number, &answer.references, manifest, &catalog))
        .collect();
    if sources.is_empty() {
        return Ok(text);
    }
    Ok(format!(
        "{}\n\n## Источники\n\n{}\n",
        text.trim_end(),
        sources.join("\n")
    ))
}

/// `- [1] `CONTEXT.md:4-4` — техническая документация`, or `- [4] Глоссарий домена — без точных
/// строк`; none for a number no reference has.
fn source_line(
    number: u32,
    references: &[Reference],
    manifest: &Manifest,
    catalog: &Catalog,
) -> Option<String> {
    let cited: Vec<&Reference> = references.iter().filter(|r| r.number == number).collect();
    if let Some(lines) = cited
        .iter()
        .find_map(|reference| citing::cited_lines(reference, manifest, catalog))
    {
        return Some(format!(
            "- [{number}] `{}` — {}",
            lines.label(),
            lines.layer.name()
        ));
    }
    let package = citing::cited_package(cited.first()?, manifest).unwrap_or(OUTSIDE_PROJECT);
    Some(format!("- [{number}] {package} — без точных строк"))
}

const OUTSIDE_PROJECT: &str = "источник вне проекта";

/// Checks the path again and that the file is still as it was when drafted, then writes the
/// draft whole, through a temp file beside it, and marks the discussion with the document's
/// path. The discussion is read first, so a damaged one stops the write before the file is made.
/// Neither commits nor syncs: the file shows as changed until the next sync.
pub fn write_draft(
    root: &Path,
    draft: &DocumentDraft,
    discussions: &FileDiscussionStore,
    at: DateTime<FixedOffset>,
) -> Result<(), SyncError> {
    let key = project_key(root)?;
    let path = draft_path::checked(root, &draft.path)?;
    let mut discussion = discussions.load(&key)?;
    let target = root.join(&path);
    let not_written = |error: io::Error| SyncError::DocumentNotWritten {
        path: path.clone(),
        reason: error.to_string(),
    };
    let changed = || draft_path::refusal(&draft.path, CHANGED_SINCE_DRAFTING);
    let on_disk = current_document(&target, &draft.path)?.map(|current| current.hash);
    if on_disk != draft.base_hash {
        return Err(changed());
    }
    match write_document(&target, draft.text.as_bytes(), draft.base_hash.is_none()) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Err(changed()),
        Err(error) => return Err(not_written(error)),
    }
    discussion.remarks.push(Remark {
        kind: RemarkKind::Document,
        text: path.clone(),
        citations: Vec::new(),
        at: at.to_rfc3339(),
    });
    Ok(discussions.save(&key, &discussion)?)
}

const CHANGED_SINCE_DRAFTING: &str = "файл изменился после оформления — оформите заново";

/// Writes the document through `.<name>.livingdocs.tmp` beside it: a dot name the composer
/// skips, and one no file of the project is expected to have. A new document is linked into
/// place, which fails with `AlreadyExists` rather than replace a file that appeared since the
/// check; a file system without hard links falls back to a rename.
fn write_document(target: &Path, bytes: &[u8], new: bool) -> io::Result<()> {
    let dir = target.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let temp = dir.join(format!(".{name}.livingdocs.tmp"));
    write_new(&temp, bytes)?;
    let placed = if new {
        match fs::hard_link(&temp, target) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => fs::rename(&temp, target),
            linked => linked.and_then(|()| fs::remove_file(&temp)),
        }
    } else {
        fs::rename(&temp, target)
    };
    placed.inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

/// The remarks in order, then the task, and the document's current text after it when there is
/// one. Old answers lose their footnotes: the notebook would see numbers without the references
/// they stood for.
fn draft_request(discussion: &Discussion, path: &str, current: Option<&str>) -> String {
    let remarks = discussion
        .remarks
        .iter()
        .map(|remark| match remark.kind {
            RemarkKind::Question => format!("Вопрос: {}", remark.text),
            RemarkKind::Answer => format!("Ответ: {}", citing::without_footnotes(&remark.text)),
            RemarkKind::Summary => format!("Сводка: {}", citing::without_footnotes(&remark.text)),
            RemarkKind::Document => format!("Оформлен документ `{}`.", remark.text),
        })
        .collect::<Vec<_>>();
    let remarks = if remarks.is_empty() {
        "Обсуждения ещё не было.".to_string()
    } else {
        redact(&remarks.join("\n\n"))
    };
    let task = match current {
        None => format!(
            "Напиши новый документ `{path}` с учётом договорённостей этого обсуждения. Ответь \
             только текстом документа в Markdown, без вступления и заключения. Пиши на русском. \
             {GROUNDING}"
        ),
        Some(text) => format!(
            "Перепиши документ `{path}` целиком с учётом договорённостей этого обсуждения. \
             Ответь только новым текстом документа в Markdown, без вступления и заключения. \
             Сохрани язык документа. {GROUNDING} Раздел «Источники» не пиши, а старый убери: \
             приложение соберёт его заново по сноскам. Ниже — текущий текст документа с диска, \
             он новее копии в блокноте.\n\n{}",
            redact(&without_sources(text))
        ),
    };
    format!("Ниже — обсуждение проекта, реплики по порядку.\n\n{remarks}\n\n{task}")
}

const GROUNDING: &str = "Опирайся на документацию заказчика, техническую документацию и код \
                         проекта и ставь сноски на них.";
