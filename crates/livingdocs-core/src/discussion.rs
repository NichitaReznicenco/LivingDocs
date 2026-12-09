//! Discussion: the project's chat kept by the app, so it outlives the window. The notebook's own
//! conversation is shared with the analysis and the web version, so it cannot serve as memory.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset, Timelike};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::analysis::{MismatchReport, SavedReport};
use crate::chat::{self, ChatAnswer, Citation, ReportMaterials};
use crate::citing;
use crate::composer::is_pdf;
use crate::document::Catalog;
use crate::document_file;
pub use crate::document_file::{DiffBlock, DiffKind};
use crate::draft_path;
use crate::draft_plan::{self, DocumentPlan};
use crate::git;
use crate::manifest::{FileManifestStore, Manifest};
use crate::materials::{self, MATERIALS_TITLE};
use crate::package::parse_built_at;
use crate::project_files::{PackageFiles, project_files};
use crate::provider::{Answer, NotebookProvider, Reference, SourceId};
use crate::report_files;
use crate::secrets::{REDACTED_LINE, redact};
use crate::store_file::{project_key_name, write_json_atomically};
use crate::sync::{
    Freshness, SyncError, lost_notebook, notebook_freshness, project_key, synced_notebook,
};
use crate::wording;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discussion {
    pub remarks: Vec<Remark>,
}

/// `citations` are empty for a question; `at` is RFC 3339; `rejected` are the edits an outcome of
/// edits tells the next run of the edit model not to propose again, and are empty otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remark {
    pub kind: RemarkKind,
    pub text: String,
    pub citations: Vec<Citation>,
    pub at: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rejected: Vec<RejectedEdit>,
}

/// An edit the person rejected, as the model proposed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectedEdit {
    pub path: String,
    pub rationale: String,
    pub old_text: String,
    pub new_text: String,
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
    /// The outcome of writing accepted edits, worded as the window shows it.
    Edits,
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
    pub(crate) fn load(&self, project_key: &Path) -> Result<Discussion, DiscussionError> {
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
    pub(crate) fn save(
        &self,
        project_key: &Path,
        discussion: &Discussion,
    ) -> Result<(), DiscussionError> {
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

/// What one question to the notebook may carry. Measured live (046): the server rejects a question
/// past a token-like threshold, first reached by English prose at ~4,500 characters; this keeps a
/// margin for code and identifiers.
const MAX_QUESTION_CHARS: usize = 3_500;

/// The record is read before the notebook is asked, so a damaged one costs no question, and read
/// again once it has answered: what another instance of the app kept or cleared in the meantime
/// stays. The question and its answer are kept only once the notebook has answered. The
/// notebook's own conversation is left as it is: no new one, no conversation id. A question over
/// the limit is refused before anything else, since the notebook would reject it anyway.
pub fn ask_in_discussion(
    root: &Path,
    question: &str,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    discussions: &FileDiscussionStore,
    at: DateTime<FixedOffset>,
) -> Result<ChatAnswer, SyncError> {
    let length = question.chars().count();
    if length > MAX_QUESTION_CHARS {
        return Err(SyncError::Refused(format!(
            "Вопрос слишком длинный для блокнота: {length} знаков из {MAX_QUESTION_CHARS} — \
             сократите его"
        )));
    }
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
        rejected: Vec::new(),
    });
    discussion.remarks.push(Remark {
        kind: RemarkKind::Answer,
        text: answer.answer.clone(),
        citations: answer.citations.clone(),
        at,
        rejected: Vec::new(),
    });
    discussions.save(&key, &discussion)?;
    Ok(answer)
}

/// What a summary or a draft is doing now, told as it begins: uploading the discussion
/// materials, then waiting for the notebook's answer: the summary's one, or the plan of a draft,
/// the intro of the file on disk and each section of the plan, `number` of `of` counted from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscussionStep {
    Materials,
    Asking,
    Planning,
    Intro,
    Section { number: usize, of: usize },
}

/// The notebook's summary of the project and what the window shows beside it (a notebook
/// behind the project).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectSummary {
    pub answer: ChatAnswer,
    pub warnings: Vec<String>,
}

/// Asks the notebook the prepared question of the summary by the project's packages and, when
/// there is a mismatch report, by the discussion materials holding the latest one, every
/// secret-looking line cut out; the question only points at them, so a report of any length fits.
/// Without a report the materials are left as they are and not asked by; their footnotes lead to
/// the report's file. Neither analyses nor syncs. The discussion is read before asking and again
/// after, as for a question. `on_step` hears of the upload of the materials, when there is one,
/// and of the question.
pub fn summarize_project(
    root: &Path,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    discussions: &FileDiscussionStore,
    at: DateTime<FixedOffset>,
    on_step: &mut dyn FnMut(DiscussionStep),
) -> Result<ProjectSummary, SyncError> {
    let key = project_key(root)?;
    discussions.load(&key)?;
    let manifest = manifests.load(&key)?;
    let latest = report_files::latest_report(root)?;
    let warnings = behind_warnings(root, manifests, &manifest)?;
    let report = match &latest {
        None => None,
        Some(saved) => Some(ReportMaterials {
            source: materials::ensure(
                &key,
                &report_materials(saved),
                provider,
                manifests,
                &mut || on_step(DiscussionStep::Materials),
            )?,
            path: saved.path.clone(),
        }),
    };
    let question = summary_question(latest.as_ref(), &manifest);
    on_step(DiscussionStep::Asking);
    let answer = chat::ask_project_with(root, &question, report, provider, manifests)?;
    let mut discussion = discussions.load(&key)?;
    discussion.remarks.push(Remark {
        kind: RemarkKind::Summary,
        text: answer.answer.clone(),
        citations: answer.citations.clone(),
        at: at.to_rfc3339(),
        rejected: Vec::new(),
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
            "Блокнот отстаёт от проекта на {}: сводка не знает о последних изменениях — дождитесь «Знания актуальны» в шапке чата и повторите",
            wording::commits(lag)
        ),
        None => OTHER_COMMIT.to_string(),
    }])
}

const OTHER_COMMIT: &str = "Блокнот собран не по текущему коммиту: сводка может не знать о \
                            последних изменениях — дождитесь «Знания актуальны» в шапке чата и повторите";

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

/// The materials a summary stands on, in the form tried on the live notebook: the report as
/// people read it, every secret-looking line cut out, since the web version shows the materials.
fn report_materials(saved: &SavedReport) -> String {
    format!(
        "# {MATERIALS_TITLE}\n\n## Последний отчёт о несоответствиях\n\n{}",
        redact(&report_files::saved_markdown(&saved.report))
    )
}

/// The task, then what the section on mismatches stands on: the report in the discussion
/// materials, with a caveat when it is older than what the notebook holds now, or the word that
/// there is none.
fn summary_question(latest: Option<&SavedReport>, manifest: &Manifest) -> String {
    let Some(saved) = latest else {
        return format!("{SUMMARY_TASK}\n\n{NO_ANALYSIS}");
    };
    let lead = match started_before_last_build(&saved.report, manifest) {
        Some(started) => format!(
            "Последний отчёт о несоответствиях составлен {started}, раньше последней \
             синхронизации: проект с тех пор менялся. Он лежит в источнике «{MATERIALS_TITLE}». \
             В разделе «Что расходится» опирайся на этот отчёт, но предупреди, что он мог \
             устареть, и посоветуй запустить «Найти несоответствия» заново."
        ),
        None => format!(
            "Последний отчёт о несоответствиях лежит в источнике «{MATERIALS_TITLE}». В разделе \
             «Что расходится» опирайся на этот отчёт."
        ),
    };
    format!("{SUMMARY_TASK}\n\n{lead}")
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

/// Asks the notebook to write the document at `path` from the whole discussion: a new one, or the
/// file already there rewritten from its text on disk, which may be newer than the notebook's
/// copy. The remarks in order and that text go into the discussion materials, every
/// secret-looking line cut out, and the questions only point at them, so a discussion or a
/// document of any length fits. Written section by section (ADR 0009), since a whole document
/// does not fit one answer: the plan first, then the intro the file on disk has, then each
/// section of the plan, each asked by the project's packages and the materials. Any failure fails
/// the draft whole. Footnotes on the materials leave no source. Nothing is uploaded or asked for a
/// path the document may not go to. `on_step` hears of the upload of the materials, when there is
/// one, of the plan and of each part.
pub fn draft_document(
    root: &Path,
    path: &str,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    discussions: &FileDiscussionStore,
    on_step: &mut dyn FnMut(DiscussionStep),
) -> Result<DocumentDraft, SyncError> {
    let key = project_key(root)?;
    let typed = path;
    let path = draft_path::checked(root, typed)?;
    let current = document_file::read(&root.join(&path), typed)?;
    let current_text = current.as_ref().map(|current| current.text.as_str());
    let content = draft_materials(&discussions.load(&key)?, &path, current_text);
    let materials = materials::ensure(&key, &content, provider, manifests, &mut || {
        on_step(DiscussionStep::Materials)
    })?;
    let manifest = manifests.load(&key)?;
    let notebook = synced_notebook(&manifest)?;
    let mut sources = chat::package_sources(&manifest);
    sources.push(materials.clone());
    let ask = |question: &str| {
        provider
            .ask(notebook, question, &sources)
            .map_err(|error| lost_notebook(error, &manifest, provider))
    };
    let on_disk = current_text.map(without_sources);
    let request = DraftRequest {
        path: &path,
        rewrite: current_text.is_some(),
        sections_on_disk: on_disk
            .as_deref()
            .map(draft_plan::sections_of)
            .unwrap_or_default(),
    };
    on_step(DiscussionStep::Planning);
    let plan = DocumentPlan::read(&ask(&request.plan_question())?.text).ok_or_else(|| {
        SyncError::DraftNotComposed(format!(
            "Блокнот не составил план документа `{path}`: в ответе нет заголовков разделов \
             `## …` — оформите заново"
        ))
    })?;
    let sections = plan.sections.len();
    if sections > MAX_SECTIONS {
        return Err(SyncError::DraftNotComposed(format!(
            "Разделов в плане документа `{path}`: {sections}, а можно не больше {MAX_SECTIONS} — \
             на каждый ушёл бы вопрос блокноту; оформите заново"
        )));
    }
    let parts = document_parts(&plan, on_disk.as_deref());
    let questions = request.part_questions(&plan, &parts)?;
    let mut answers = Vec::with_capacity(questions.len());
    let mut number = 0;
    for (part, question) in parts.iter().zip(&questions) {
        on_step(match part {
            Part::Intro => DiscussionStep::Intro,
            Part::Section(_) => {
                number += 1;
                DiscussionStep::Section {
                    number,
                    of: sections,
                }
            }
        });
        answers.push(ask(question)?);
    }
    let title = plan
        .title
        .clone()
        .or_else(|| on_disk.as_deref().and_then(draft_plan::title_of));
    let text = assembled(
        root,
        title.as_deref(),
        &parts,
        &answers,
        &materials,
        &manifest,
    )?;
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
        diff: document_file::line_diff(current_text.unwrap_or(""), &text),
        text,
        base_hash: current.map(|current| current.hash),
        warnings,
    })
}

/// The PDF of the same name in the same folder, which the draft leaves as it is, named as it lies:
/// the extension in any case, as the composer takes a twin. Looked at as it lies, never through a
/// link.
pub(crate) fn pdf_twin(root: &Path, path: &str) -> Option<String> {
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
    Ok(draftable_in(root, &project_files(root, manifests)?))
}

pub(crate) fn draftable_in(root: &Path, packages: &[PackageFiles]) -> Vec<String> {
    let listed: BTreeSet<String> = packages
        .iter()
        .flat_map(|package| &package.files)
        .filter_map(|file| draft_path::checked(root, file).ok())
        .collect();
    listed.into_iter().collect()
}

const SECRETS_LEFT_OUT: &str = "Строки документа, похожие на секрет, не ушли в блокнот: он их не \
                                видел и мог выкинуть — проверьте дифф";

const OWN_BRACKETED_NUMBERS: &str = "В документе есть числа в квадратных скобках, как у сносок: \
                                     если блокнот сослался на источник с тем же номером, число \
                                     пропало — проверьте дифф";

const STALE_NOTEBOOK: &str = "Блокнот отстаёт от проекта: после последней синхронизации есть \
                              новые коммиты, черновик может их не знать — дождитесь «Знания актуальны» в шапке чата и оформите заново";

/// A part of the document asked for on its own: the intro of the file on disk, before its first
/// section, or a section of the plan.
enum Part<'p> {
    Intro,
    Section(&'p str),
}

/// The intro first when the file on disk has one, then the sections of the plan in order.
fn document_parts<'p>(plan: &'p DocumentPlan, on_disk: Option<&str>) -> Vec<Part<'p>> {
    let intro = on_disk
        .is_some_and(draft_plan::has_intro)
        .then_some(Part::Intro);
    intro
        .into_iter()
        .chain(plan.sections.iter().map(|section| Part::Section(section)))
        .collect()
}

/// The parts' answers in order under the document's title: each section under its heading, the
/// footnotes cut out, and one section of sources after them all: a line per footnote on the
/// project, numbered anew from 1 in order of appearance, a line cited again kept once. A footnote
/// on the `materials` alone leaves the text and gets no line: they are the discussion, not the
/// project.
fn assembled(
    root: &Path,
    title: Option<&str>,
    parts: &[Part<'_>],
    answers: &[Answer],
    materials: &SourceId,
    manifest: &Manifest,
) -> Result<String, SyncError> {
    let mut blocks: Vec<String> = title
        .map(|title| format!("# {title}"))
        .into_iter()
        .collect();
    let mut cited = Vec::new();
    for (part, answer) in parts.iter().zip(answers) {
        let last = answer
            .references
            .iter()
            .map(|r| r.number)
            .max()
            .unwrap_or(0);
        let body = draft_plan::section_body(&without_sources(&answer.text));
        let project_references: Vec<&Reference> = answer
            .references
            .iter()
            .filter(|reference| reference.source_id != *materials)
            .collect();
        for number in citing::prose_footnotes(&body, last) {
            let references: Vec<&Reference> = project_references
                .iter()
                .copied()
                .filter(|r| r.number == number)
                .collect();
            if !references.is_empty() {
                cited.push(references);
            }
        }
        let body = citing::without_footnotes_to(&body, last);
        let body = body.trim();
        match part {
            Part::Intro if body.is_empty() => {}
            Part::Intro => blocks.push(body.to_string()),
            Part::Section(heading) if body.is_empty() => blocks.push(format!("## {heading}")),
            Part::Section(heading) => blocks.push(format!("## {heading}\n\n{body}")),
        }
    }
    let text = format!("{}\n", blocks.join("\n\n"));
    if cited.is_empty() {
        return Ok(text);
    }
    let catalog = Catalog::load(root)?;
    let mut sources: Vec<String> = Vec::new();
    for source in cited
        .iter()
        .map(|references| cited_source(references, manifest, &catalog))
    {
        if !sources.contains(&source) {
            sources.push(source);
        }
    }
    let lines: Vec<String> = sources
        .iter()
        .enumerate()
        .map(|(index, source)| format!("- [{}] {source}", index + 1))
        .collect();
    Ok(format!(
        "{}\n\n## Источники\n\n{}\n",
        text.trim_end(),
        lines.join("\n")
    ))
}

/// `` `CONTEXT.md:4-4` — техническая документация ``, or `Глоссарий домена — без точных строк`,
/// for the references of one footnote, none of them empty.
fn cited_source(references: &[&Reference], manifest: &Manifest, catalog: &Catalog) -> String {
    if let Some(lines) = references
        .iter()
        .find_map(|reference| citing::cited_lines(reference, manifest, catalog))
    {
        return format!("`{}` — {}", lines.label(), lines.layer.name());
    }
    let package = citing::cited_package(references[0], manifest).unwrap_or(OUTSIDE_PROJECT);
    format!("{package} — без точных строк")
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
    let on_disk = document_file::read(&target, &draft.path)?.map(|current| current.hash);
    if on_disk != draft.base_hash {
        return Err(changed());
    }
    match document_file::write(&target, draft.text.as_bytes(), draft.base_hash.is_none()) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Err(changed()),
        Err(error) => return Err(not_written(error)),
    }
    discussion.remarks.push(Remark {
        kind: RemarkKind::Document,
        text: path.clone(),
        citations: Vec::new(),
        at: at.to_rfc3339(),
        rejected: Vec::new(),
    });
    Ok(discussions.save(&key, &discussion)?)
}

const CHANGED_SINCE_DRAFTING: &str = "файл изменился после оформления — оформите заново";

/// The materials a draft stands on: the remarks in order, then the document's current text under
/// its path when there is one, without its old sources; every secret-looking line cut out, since
/// the web version shows the materials. Old answers lose their footnotes: the notebook would see
/// numbers without the references they stood for.
fn draft_materials(discussion: &Discussion, path: &str, current: Option<&str>) -> String {
    let remarks = discussion
        .remarks
        .iter()
        .map(remark_line)
        .collect::<Vec<_>>();
    let remarks = if remarks.is_empty() {
        "Обсуждения ещё не было.".to_string()
    } else {
        redact(&remarks.join("\n\n"))
    };
    let mut materials = format!("# {MATERIALS_TITLE}\n\n## Обсуждение\n\n{remarks}\n");
    if let Some(text) = current {
        materials.push_str(&format!(
            "\n## Текущий текст документа `{path}`\n\n{}",
            redact(&without_sources(text))
        ));
    }
    materials
}

/// The questions of a draft, each pointing at the discussion materials for the remarks and, when
/// the document is rewritten, for its current text. Worded as writing a section, never as a
/// document of some length: asked for that, the notebook puts the document in its Studio and
/// answers with a note (060).
struct DraftRequest<'p> {
    path: &'p str,
    rewrite: bool,
    /// The `## ` sections of the file on disk: one of them is rewritten, any other written anew.
    sections_on_disk: Vec<String>,
}

/// The length a part is asked to keep within, so its answer stays far below the CLI's limit on a
/// streamed answer (ADR 0009).
const PART_CHARS: usize = 5_000;

/// The sections a plan may have: each costs a question of the account's quota and about a
/// minute, and a failure late in the draft loses all of them.
const MAX_SECTIONS: usize = 20;

impl DraftRequest<'_> {
    fn plan_question(&self) -> String {
        let path = self.path;
        let task = if self.rewrite {
            format!(
                "Составь план документа `{path}`, переписанного с учётом договорённостей этого \
                 обсуждения. {} Там же — текущий текст документа с диска, он новее копии в \
                 блокноте: опирайся на его разделы.",
                discussion_in_materials()
            )
        } else {
            format!(
                "Составь план нового документа `{path}` с учётом договорённостей этого \
                 обсуждения. {}",
                discussion_in_materials()
            )
        };
        format!(
            "{task} {} Без текста разделов, вступления и заключения; раздела «Источники» в плане \
             нет. {}",
            draft_plan::PLAN_REPLY,
            self.language()
        )
    }

    /// The question of every part in order; none when one of them is too long to ask, which only
    /// a plan of very many headings makes.
    fn part_questions(
        &self,
        plan: &DocumentPlan,
        parts: &[Part<'_>],
    ) -> Result<Vec<String>, SyncError> {
        let questions: Vec<String> = parts
            .iter()
            .map(|part| self.part_question(plan, part))
            .collect();
        if let Some(length) = questions
            .iter()
            .map(|question| question.chars().count())
            .find(|&length| length > MAX_QUESTION_CHARS)
        {
            return Err(SyncError::DraftNotComposed(format!(
                "План документа `{}` слишком длинный для вопроса блокноту: вопрос раздела — \
                 {length} знаков из {MAX_QUESTION_CHARS} — оформите заново",
                self.path
            )));
        }
        Ok(questions)
    }

    fn part_question(&self, plan: &DocumentPlan, part: &Part<'_>) -> String {
        let path = self.path;
        let (task, reply) = match (part, self.rewrite) {
            (Part::Intro, _) => (
                format!(
                    "Перепиши вступление документа `{path}` — текст между заголовком документа и \
                     первым разделом — с учётом договорённостей этого обсуждения."
                ),
                "только текстом вступления в Markdown, без заголовков",
            ),
            (Part::Section(heading), true)
                if self
                    .sections_on_disk
                    .iter()
                    .any(|section| section == heading) =>
            {
                (
                    format!(
                        "Перепиши раздел «{heading}» документа `{path}` с учётом договорённостей \
                         этого обсуждения."
                    ),
                    SECTION_REPLY,
                )
            }
            (Part::Section(heading), true) => (
                format!(
                    "Напиши новый раздел «{heading}» документа `{path}` с учётом договорённостей \
                     этого обсуждения."
                ),
                SECTION_REPLY,
            ),
            (Part::Section(heading), false) => (
                format!(
                    "Напиши раздел «{heading}» нового документа `{path}` с учётом договорённостей \
                     этого обсуждения."
                ),
                SECTION_REPLY,
            ),
        };
        let on_disk = if self.rewrite {
            " Там же — текущий текст документа с диска, он новее копии в блокноте."
        } else {
            ""
        };
        format!(
            "{task} {}{on_disk} План документа:\n\n{}\n\nОтветь {reply}, не длиннее \
             {PART_CHARS} знаков. {} {GROUNDING} Раздел «Источники» не пиши: приложение соберёт \
             его по сноскам.",
            discussion_in_materials(),
            plan.outline(),
            self.language()
        )
    }

    fn language(&self) -> &'static str {
        if self.rewrite {
            "Сохрани язык документа."
        } else {
            "Пиши на русском."
        }
    }
}

const SECTION_REPLY: &str = "только текстом этого раздела в Markdown, без его заголовка, \
                             вступления и заключения; подразделы — заголовками `###`";

fn discussion_in_materials() -> String {
    format!("Обсуждение проекта, реплики по порядку, лежит в источнике «{MATERIALS_TITLE}».")
}

/// A remark as a model is told it, secrets and all: an answer without its footnotes, whose
/// references the model never sees.
pub(crate) fn remark_line(remark: &Remark) -> String {
    match remark.kind {
        RemarkKind::Question => format!("Вопрос: {}", remark.text),
        RemarkKind::Answer => format!("Ответ: {}", citing::without_footnotes(&remark.text)),
        RemarkKind::Summary => format!("Сводка: {}", citing::without_footnotes(&remark.text)),
        RemarkKind::Document => format!("Оформлен документ `{}`.", remark.text),
        RemarkKind::Edits => remark.text.clone(),
    }
}

const GROUNDING: &str = "Опирайся на документацию заказчика, техническую документацию и код \
                         проекта и ставь сноски на них.";
