//! Discussion: the project's chat kept by the app, so it outlives the window. The notebook's own
//! conversation is shared with the analysis and the web version, so it cannot serve as memory.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, FixedOffset, Timelike};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::analysis::{LIST_OR_QUOTE, MismatchReport, SavedReport};
use crate::chat::{self, AnswerSource, ChatAnswer, Citation, ReportMaterials};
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
use crate::mismatches::{Decided, Decision, Mismatch, Verdict};
use crate::package::parse_built_at;
use crate::project_files::{PackageFiles, project_files};
use crate::provider::{Answer, NotebookProvider, Reference, SourceId};
use crate::report_files;
use crate::secrets::{REDACTED_LINE, redact};
use crate::store_file::{project_key_name, write_json_atomically};
use crate::summary_files;
use crate::sync::{
    Freshness, SyncError, lost_notebook, notebook_freshness, project_key, synced_notebook,
};
use crate::wording;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Discussion {
    pub remarks: Vec<Remark>,
}

impl Discussion {
    /// The decisions that stand, in order: of those on one mismatch, the last.
    fn standing_decisions(&self) -> impl DoubleEndedIterator<Item = &Decision> {
        self.remarks
            .iter()
            .filter(|remark| !remark.replaced)
            .filter_map(|remark| remark.decision.as_ref())
    }

    /// The word standing on the mismatch in this discussion, if one was given.
    pub fn verdict_on(&self, mismatch: &Mismatch) -> Option<&Verdict> {
        self.standing_decisions()
            .rev()
            .find(|decision| decision.mismatch.is_same(mismatch))
            .map(|decision| &decision.verdict)
    }

    /// Marks the decisions a later one on the same mismatch stands in for, then the word on every
    /// mismatch under an answer.
    fn settle_decisions(&mut self) {
        for at in 0..self.remarks.len() {
            let (earlier, later) = self.remarks.split_at_mut(at + 1);
            let remark = &mut earlier[at];
            remark.replaced = remark.decision.as_ref().is_some_and(|decision| {
                later
                    .iter()
                    .filter_map(|remark| remark.decision.as_ref())
                    .any(|other| other.mismatch.is_same(&decision.mismatch))
            });
        }
        let verdicts: Vec<Vec<Option<Verdict>>> = self
            .remarks
            .iter()
            .map(|remark| {
                let on = |decided: &Decided| self.verdict_on(&decided.mismatch).cloned();
                remark.mismatches.iter().map(on).collect()
            })
            .collect();
        for (remark, verdicts) in self.remarks.iter_mut().zip(verdicts) {
            for (decided, verdict) in remark.mismatches.iter_mut().zip(verdicts) {
                decided.verdict = verdict;
            }
        }
    }
}

/// `citations` are empty for a question; `at` is RFC 3339; `rejected` are the edits an outcome of
/// edits tells the next run of the edit model not to propose again, and are empty otherwise;
/// `sources` are an answer's files, and `mismatches` those of the report then on their lines, as
/// they were found when it came, never found again; `attached` is what a question was asked with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remark {
    pub kind: RemarkKind,
    pub text: String,
    pub citations: Vec<Citation>,
    pub at: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rejected: Vec<RejectedEdit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<AnswerSource>,
    /// The file a kept summary was saved in, relative to the project; `None` when it could not be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Whether `file` is gone from the project: found anew on every read, never kept.
    #[serde(
        default,
        skip_deserializing,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub file_deleted: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mismatches: Vec<Decided>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attached: Vec<Attachment>,
    /// What a decision decided; `None` for every other remark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decision: Option<Decision>,
    /// Whether a later decision stands in for this one: found anew on every read, never kept.
    #[serde(
        default,
        skip_deserializing,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub replaced: bool,
}

impl Remark {
    /// A remark of nothing but its text.
    pub fn new(kind: RemarkKind, text: impl Into<String>, at: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
            citations: Vec::new(),
            at: at.into(),
            rejected: Vec::new(),
            sources: Vec::new(),
            file: None,
            file_deleted: false,
            mismatches: Vec::new(),
            attached: Vec::new(),
            decision: None,
            replaced: false,
        }
    }
}

/// What a question is asked with: a mismatch of a report, or a step of a summary, whose `title`
/// says what to do and is `None` for a summary without steps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Attachment {
    Mismatch { mismatch: Mismatch },
    Step { title: Option<String>, text: String },
}

impl Attachment {
    /// As a model is told it, secrets and all. A step's text of one line follows its title in a
    /// row; a list or a code block stands under it as it was written, or it would be neither.
    fn told(&self) -> String {
        match self {
            Self::Mismatch { mismatch } => mismatch.told(),
            Self::Step { title, text } => {
                let text = text.trim();
                let apart = text.contains('\n')
                    || LIST_OR_QUOTE.iter().any(|start| text.starts_with(start));
                let row = [
                    title.as_deref().unwrap_or_default(),
                    if apart { "" } else { text },
                ]
                .into_iter()
                .map(|part| part.trim().trim_end_matches('.'))
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(". ");
                let step = if row.is_empty() {
                    "Шаг сводки:".to_string()
                } else {
                    format!("Шаг сводки: {row}.")
                };
                if apart {
                    format!("{step}\n\n{text}")
                } else {
                    step
                }
            }
        }
    }
}

fn attached_told(attached: &[Attachment]) -> String {
    attached
        .iter()
        .map(Attachment::told)
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// A question with what is attached to it; a plain text is one with nothing.
#[derive(Debug, Clone)]
pub struct Asked<'q> {
    pub question: &'q str,
    pub attached: Vec<Attachment>,
}

impl<'q> From<&'q str> for Asked<'q> {
    fn from(question: &'q str) -> Self {
        Self {
            question,
            attached: Vec::new(),
        }
    }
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
    /// A summary of the project, kept by an earlier version; summaries now stay out of the chats.
    Summary,
    /// A document written from the discussion; its text is the document's path.
    Document,
    /// The outcome of writing accepted edits, worded as the window shows it.
    Edits,
    /// A task for the edit model typed on a chip of an empty chat, kept before the model is asked.
    Task,
    /// Who is right in a mismatch, as the person decided; its text is the decision in a sentence.
    Decision,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DiscussionError {
    #[error("обсуждение {} повреждено: {reason}", .path.display())]
    Corrupt { path: PathBuf, reason: String },
    #[error("обсуждение {} недоступно: {reason}", .path.display())]
    Io { path: PathBuf, reason: String },
    #[error("чата больше нет — возможно, его удалили")]
    ChatNotFound { id: String },
}

/// A chat as the window lists it: `title` is the name given, else the first question cut to
/// about 40 characters, else «Новый чат»; `last_at` is the time of its last remark, or of its
/// creation while it has none; both times RFC 3339.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChatEntry {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub last_at: String,
    pub archived: bool,
}

/// Which chats to list: those whose name or any remark holds `text`, whatever the case (all of
/// them for an empty one), among the archived or among the active.
#[derive(Debug, Clone, Copy)]
pub struct ChatQuery<'q> {
    pub text: &'q str,
    pub archived: bool,
}

/// The record of a project's chats: `next_id` never goes back, so a new chat never takes the id
/// of a deleted one, which a window may still hold.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Chats {
    next_id: u64,
    chats: Vec<StoredChat>,
}

/// `title` is `None` until the chat is given a name of its own.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredChat {
    id: String,
    title: Option<String>,
    created_at: String,
    archived: bool,
    remarks: Vec<Remark>,
}

impl Chats {
    fn add(&mut self, created_at: String, remarks: Vec<Remark>) -> &StoredChat {
        self.next_id += 1;
        self.chats.push(StoredChat {
            id: self.next_id.to_string(),
            title: None,
            created_at,
            archived: false,
            remarks,
        });
        self.chats.last().expect("a chat was just added")
    }

    fn find_mut(&mut self, id: &str) -> Result<&mut StoredChat, DiscussionError> {
        self.chats
            .iter_mut()
            .find(|chat| chat.id == id)
            .ok_or_else(|| chat_not_found(id))
    }
}

fn chat_not_found(id: &str) -> DiscussionError {
    DiscussionError::ChatNotFound { id: id.to_string() }
}

/// One JSON file of chats per project in `dir`, named by the SHA-256 of the project key. The one
/// discussion an earlier version kept, `<name>.json` beside it, is read as the first chat until the
/// chats are first written, and is left on disk.
#[derive(Debug, Clone)]
pub struct FileDiscussionStore {
    dir: PathBuf,
}

impl FileDiscussionStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The discussion of one chat, for the operations that read and keep remarks.
    pub fn chat(&self, id: &str) -> ChatStore<'_> {
        ChatStore {
            store: self,
            id: id.to_string(),
        }
    }

    /// A project never discussed has no chats; an unreadable record is an error naming its file,
    /// so a damaged one is never taken for an empty one and overwritten by the next question.
    fn load_chats(&self, project_key: &Path) -> Result<Chats, DiscussionError> {
        let path = self.chats_path(project_key);
        if let Some(chats) = read_json(&path)? {
            return Ok(chats);
        }
        let mut chats = Chats::default();
        let earlier: Option<Discussion> = read_json(&self.legacy_path(project_key))?;
        if let Some(earlier) = earlier.filter(|earlier| !earlier.remarks.is_empty()) {
            let created_at = earlier.remarks[0].at.clone();
            chats.add(created_at, earlier.remarks);
        }
        Ok(chats)
    }

    /// Replaced whole, so a crash never leaves half a record behind.
    fn save_chats(&self, project_key: &Path, chats: &Chats) -> Result<(), DiscussionError> {
        let path = self.chats_path(project_key);
        write_json_atomically(&path, chats).map_err(|error| io_error(path, &error))
    }

    /// Reads the record, lets `change` change it and writes it back when it succeeds, all under
    /// one lock of the app: the chats of a project share one file, and a change made meanwhile
    /// by another command would otherwise be written over.
    fn change<T>(
        &self,
        project_key: &Path,
        change: impl FnOnce(&mut Chats) -> Result<T, DiscussionError>,
    ) -> Result<T, DiscussionError> {
        let _held = CHANGES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut chats = self.load_chats(project_key)?;
        let changed = change(&mut chats)?;
        self.save_chats(project_key, &chats)?;
        Ok(changed)
    }

    /// Moves a damaged record of chats to a free name beside it and starts an empty one; a
    /// damaged discussion of an earlier version is left where it is, since a record of chats now
    /// stands in for it. Refused while the record reads well.
    fn start_over(&self, project_key: &Path) -> Result<PathBuf, SyncError> {
        let _held = CHANGES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let damaged = match self.load_chats(project_key) {
            Ok(_) => return Err(SyncError::Refused(SOUND_RECORD.to_string())),
            Err(DiscussionError::Corrupt { path, .. }) => path,
            Err(error) => return Err(error.into()),
        };
        let kept = if damaged == self.chats_path(project_key) {
            let kept = (1..)
                .map(|n| damaged.with_extension(format!("damaged-{n}.json")))
                .find(|candidate| !candidate.exists())
                .expect("some name beside the record is free");
            fs::rename(&damaged, &kept).map_err(|error| io_error(damaged.clone(), &error))?;
            kept
        } else {
            damaged
        };
        self.save_chats(project_key, &Chats::default())?;
        Ok(kept)
    }

    /// Every chat of the project, archived ones too, as (id, remarks).
    pub(crate) fn chat_remarks(
        &self,
        project_key: &Path,
    ) -> Result<Vec<(String, Vec<Remark>)>, DiscussionError> {
        Ok(self
            .load_chats(project_key)?
            .chats
            .into_iter()
            .map(|chat| (chat.id, chat.remarks))
            .collect())
    }

    /// Points every remark of the project's chats at `to` where it named `from`: a summary's
    /// file, a document's path, a summary's citations of a report. The record is written only
    /// when something changed, under the lock every change of the chats takes.
    pub(crate) fn rebind_file(
        &self,
        project_key: &Path,
        from: &str,
        to: &str,
    ) -> Result<(), DiscussionError> {
        let _held = CHANGES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut chats = self.load_chats(project_key)?;
        let mut changed = false;
        let mut rebind = |path: &mut String| {
            if path == from {
                *path = to.to_string();
                changed = true;
            }
        };
        for remark in chats.chats.iter_mut().flat_map(|chat| &mut chat.remarks) {
            if let Some(file) = remark.file.as_mut() {
                rebind(file);
            }
            if remark.kind == RemarkKind::Document {
                rebind(&mut remark.text);
            }
            for citation in &mut remark.citations {
                if let Some(report) = citation.report.as_mut() {
                    rebind(&mut report.path);
                }
            }
        }
        if changed {
            self.save_chats(project_key, &chats)?;
        }
        Ok(())
    }

    fn chats_path(&self, project_key: &Path) -> PathBuf {
        self.dir
            .join(format!("{}.chats.json", project_key_name(project_key)))
    }

    fn legacy_path(&self, project_key: &Path) -> PathBuf {
        self.dir
            .join(format!("{}.json", project_key_name(project_key)))
    }
}

/// `None` for a file that is not there.
fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Option<T>, DiscussionError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(path.to_path_buf(), &error)),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|error| DiscussionError::Corrupt {
            path: path.to_path_buf(),
            reason: error.to_string(),
        })
}

/// The discussion of one chat of a project's record: what a question, a draft and edits read
/// and keep. Keeping remarks in an archived chat brings it back among the active.
#[derive(Debug, Clone)]
pub struct ChatStore<'s> {
    store: &'s FileDiscussionStore,
    id: String,
}

impl ChatStore<'_> {
    pub(crate) fn load(&self, project_key: &Path) -> Result<Discussion, DiscussionError> {
        let mut chats = self.store.load_chats(project_key)?;
        let chat = chats.find_mut(&self.id)?;
        let mut discussion = Discussion {
            remarks: std::mem::take(&mut chat.remarks),
        };
        discussion.settle_decisions();
        Ok(discussion)
    }

    /// Adds `remarks` after those the chat holds now, whatever was kept since it was read.
    pub(crate) fn keep(
        &self,
        project_key: &Path,
        remarks: Vec<Remark>,
    ) -> Result<(), DiscussionError> {
        self.store.change(project_key, |chats| {
            let chat = chats.find_mut(&self.id)?;
            chat.remarks.extend(remarks);
            chat.archived = false;
            Ok(())
        })
    }
}

/// Held while a record of chats is read, changed and written back.
static CHANGES: Mutex<()> = Mutex::new(());

const SOUND_RECORD: &str = "Чаты проекта читаются — начинать заново нечего";

/// Sets a damaged record of chats aside and starts an empty one; returns where the damaged one
/// is kept: beside the record under a name of its own, or, for a damaged discussion of an earlier
/// version, where it lies. Refused while the record reads well.
pub fn start_chats_over(
    root: &Path,
    discussions: &FileDiscussionStore,
) -> Result<PathBuf, SyncError> {
    discussions.start_over(&project_key(root)?)
}

fn io_error(path: PathBuf, error: &io::Error) -> DiscussionError {
    DiscussionError::Io {
        path,
        reason: error.to_string(),
    }
}

/// The chat's remarks, each saved summary marked when its file is no longer in the project.
pub fn read_discussion(root: &Path, chat: &ChatStore<'_>) -> Result<Discussion, SyncError> {
    let mut discussion = chat.load(&project_key(root)?)?;
    for remark in &mut discussion.remarks {
        remark.file_deleted = remark
            .file
            .as_deref()
            .is_some_and(|file| !root.join(file).is_file());
    }
    Ok(discussion)
}

/// The project's chats `query` picks, newest last remark first.
pub fn list_chats(
    root: &Path,
    discussions: &FileDiscussionStore,
    query: &ChatQuery<'_>,
) -> Result<Vec<ChatEntry>, SyncError> {
    let chats = discussions.load_chats(&project_key(root)?)?;
    let text = query.text.trim().to_lowercase();
    let mut listed: Vec<(Option<DateTime<FixedOffset>>, ChatEntry)> = chats
        .chats
        .iter()
        .filter(|chat| chat.archived == query.archived)
        .map(|chat| (chat, chat_entry(chat)))
        .filter(|(chat, entry)| {
            text.is_empty()
                || entry.title.to_lowercase().contains(&text)
                || chat
                    .remarks
                    .iter()
                    .any(|remark| remark.text.to_lowercase().contains(&text))
        })
        .map(|(_, entry)| (DateTime::parse_from_rfc3339(&entry.last_at).ok(), entry))
        .collect();
    listed.sort_by(|(left, _), (right, _)| right.cmp(left));
    Ok(listed.into_iter().map(|(_, entry)| entry).collect())
}

/// An empty chat, active and named «Новый чат».
pub fn create_chat(
    root: &Path,
    discussions: &FileDiscussionStore,
    at: DateTime<FixedOffset>,
) -> Result<ChatEntry, SyncError> {
    let entry = discussions.change(&project_key(root)?, |chats| {
        Ok(chat_entry(chats.add(at.to_rfc3339(), Vec::new())))
    })?;
    Ok(entry)
}

/// Gives the chat a name of its own; a blank one gives back the name of its first question.
pub fn rename_chat(
    root: &Path,
    discussions: &FileDiscussionStore,
    id: &str,
    title: &str,
) -> Result<(), SyncError> {
    let title = title.trim();
    Ok(discussions.change(&project_key(root)?, |chats| {
        chats.find_mut(id)?.title = (!title.is_empty()).then(|| title.to_string());
        Ok(())
    })?)
}

/// Puts the chat into the archive or brings it back among the active.
pub fn archive_chat(
    root: &Path,
    discussions: &FileDiscussionStore,
    id: &str,
    archived: bool,
) -> Result<(), SyncError> {
    Ok(discussions.change(&project_key(root)?, |chats| {
        chats.find_mut(id)?.archived = archived;
        Ok(())
    })?)
}

/// Forgets the chat and its remarks; documents written from it stay in the project.
pub fn delete_chat(
    root: &Path,
    discussions: &FileDiscussionStore,
    id: &str,
) -> Result<(), SyncError> {
    Ok(discussions.change(&project_key(root)?, |chats| {
        chats.find_mut(id)?;
        chats.chats.retain(|chat| chat.id != id);
        Ok(())
    })?)
}

const NEW_CHAT_TITLE: &str = "Новый чат";

/// The length a chat's name taken from its first question is cut to.
const TITLE_CHARS: usize = 40;

fn chat_entry(chat: &StoredChat) -> ChatEntry {
    let title = chat.title.clone().unwrap_or_else(|| {
        chat.remarks
            .iter()
            .find(|remark| matches!(remark.kind, RemarkKind::Question | RemarkKind::Task))
            .map_or_else(|| NEW_CHAT_TITLE.to_string(), |first| title_of(&first.text))
    });
    ChatEntry {
        id: chat.id.clone(),
        title,
        created_at: chat.created_at.clone(),
        last_at: chat
            .remarks
            .last()
            .map_or_else(|| chat.created_at.clone(), |remark| remark.at.clone()),
        archived: chat.archived,
    }
}

/// The question on one line, cut at the last space within `TITLE_CHARS` characters, or at
/// `TITLE_CHARS` itself in a word that long, and marked as cut.
fn title_of(question: &str) -> String {
    let line = question.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= TITLE_CHARS {
        return line;
    }
    let head: String = line.chars().take(TITLE_CHARS).collect();
    let cut = match head.rfind(' ') {
        Some(space) => head[..space].trim_end(),
        None => head.as_str(),
    };
    format!("{cut}…")
}

/// What one question to the notebook may carry. Measured live (046): the server rejects a question
/// past a token-like threshold, first reached by English prose at ~4,500 characters; this keeps a
/// margin for code and identifiers.
const MAX_QUESTION_CHARS: usize = 3_500;

/// The record is read before the notebook is asked, so a damaged one costs no question, and read
/// again once it has answered: what another instance of the app kept in the meantime stays. The
/// question and its answer are kept only once the notebook has answered. The question goes with
/// what is attached to it, the decisions of its own chat and its last pairs (`with_context`): the
/// notebook's own conversation is shared by every chat, so it is left as it is: no new one, no
/// conversation id. A question that does not fit the limit with what is attached is refused before
/// anything else, since the notebook would reject it anyway. The answer's mismatches come with the
/// word that stands on them in the chat.
pub fn ask_in_discussion<'q>(
    root: &Path,
    asked: impl Into<Asked<'q>>,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    chat: &ChatStore<'_>,
    at: DateTime<FixedOffset>,
) -> Result<ChatAnswer, SyncError> {
    let Asked { question, attached } = asked.into();
    let told = redact(&attached_told(&attached));
    check_length(question, &told)?;
    let key = project_key(root)?;
    let before = chat.load(&key)?;
    let asked = with_context(&before, question, &told);
    let mut answer =
        chat::with_sources(root, chat::ask_project(root, &asked, provider, manifests)?);
    let at = at.to_rfc3339();
    let question = Remark {
        attached,
        ..Remark::new(RemarkKind::Question, question, at.clone())
    };
    let reply = Remark {
        citations: answer.citations.clone(),
        sources: answer.sources.clone(),
        mismatches: answer.mismatches.clone(),
        ..Remark::new(RemarkKind::Answer, answer.answer.clone(), at)
    };
    match chat.keep(&key, vec![question, reply]) {
        Ok(()) => {}
        Err(gone @ DiscussionError::ChatNotFound { .. }) => return Err(gone.into()),
        Err(error) => answer.not_kept = Some(error.to_string()),
    }
    for decided in &mut answer.mismatches {
        decided.verdict = before.verdict_on(&decided.mismatch).cloned();
    }
    Ok(answer)
}

fn check_length(question: &str, attached: &str) -> Result<(), SyncError> {
    let length = composed(question, attached, &[], &[]).chars().count();
    if length <= MAX_QUESTION_CHARS {
        return Ok(());
    }
    Err(SyncError::Refused(if attached.is_empty() {
        format!(
            "Вопрос слишком длинный для блокнота: {length} знаков из {MAX_QUESTION_CHARS} — \
             сократите его"
        )
    } else {
        format!(
            "Вопрос вместе с прикреплённым слишком длинный для блокнота: {length} знаков из \
             {MAX_QUESTION_CHARS} — сократите вопрос или уберите прикреплённое"
        )
    }))
}

/// Keeps what the person decided on each mismatch as the next remarks of the chat, one for each, all
/// of them or none. An earlier decision on the same mismatch stays in the chat and stands no more.
pub fn keep_decisions(
    root: &Path,
    decisions: Vec<Decision>,
    chat: &ChatStore<'_>,
    at: DateTime<FixedOffset>,
) -> Result<(), SyncError> {
    if let Some(problem) = decisions.iter().find_map(Decision::problem) {
        return Err(SyncError::Refused(problem.to_string()));
    }
    let remarks = decisions
        .into_iter()
        .map(|decision| Remark {
            text: decision.sentence(),
            decision: Some(decision),
            ..Remark::new(RemarkKind::Decision, "", at.to_rfc3339())
        })
        .collect();
    Ok(chat.keep(&project_key(root)?, remarks)?)
}

/// Keeps a task for the edit model, typed on a chip, as the next remark of the chat, so the edit
/// model reads it as it reads a discussion and its edits point at it by number. Kept before the
/// model is asked: a run that fails or is cancelled leaves the task to be proposed from again.
pub fn keep_task(
    root: &Path,
    task: &str,
    chat: &ChatStore<'_>,
    at: DateTime<FixedOffset>,
) -> Result<(), SyncError> {
    let task = task.trim();
    if task.is_empty() {
        return Err(SyncError::Refused(
            "Напишите, что изменить в проекте".to_string(),
        ));
    }
    let remark = Remark::new(RemarkKind::Task, task, at.to_rfc3339());
    chat.keep(&project_key(root)?, vec![remark])?;
    Ok(())
}

/// The pairs of question and answer a question carries at most.
const CONTEXT_PAIRS: usize = 3;

/// The length each remark of the context is cut to, so a long answer leaves room for others.
const CONTEXT_REMARK_CHARS: usize = 600;

const CONTEXT_LEAD: &str = "Контекст разговора — последние реплики этого чата, чтобы понять \
                            вопрос; отвечай только на новый вопрос.";

const DECISIONS_LEAD: &str = "Договорённости этого чата о том, кто прав, — следуй им, даже если \
                              источники говорят другое.";

const ATTACHED_LEAD: &str = "К новому вопросу прикреплено:";

/// The question as the notebook gets it, by seniority: itself with what is attached, both whole,
/// then the decisions that stand, then the last pairs of question and answer of its chat, neither
/// summaries, documents nor edits, answers without their footnotes. Each decision and remark is cut
/// and every secret-looking line cut out. What does not fit the limit of a question drops from the
/// end, the oldest first; a chat with none of it leaves the question as typed.
fn with_context(discussion: &Discussion, question: &str, attached: &str) -> String {
    let decisions: Vec<String> = discussion
        .standing_decisions()
        .map(|decision| cut(&redact(&decision.told())))
        .collect();
    let pairs: Vec<String> = discussion
        .remarks
        .windows(2)
        .filter(|pair| pair[0].kind == RemarkKind::Question && pair[1].kind == RemarkKind::Answer)
        .map(|pair| {
            format!(
                "Вопрос: {}\nОтвет: {}",
                cut(&redact(&question_told(&pair[0]))),
                cut(&redact(&citing::without_footnotes(&pair[1].text)))
            )
        })
        .collect();
    let fits = |asked: &String| asked.chars().count() <= MAX_QUESTION_CHARS;
    let kept = (0..decisions.len())
        .map(|dropped| &decisions[dropped..])
        .find(|kept| fits(&composed(question, attached, kept, &[])))
        .unwrap_or_default();
    let recent = &pairs[pairs.len().saturating_sub(CONTEXT_PAIRS)..];
    (0..recent.len())
        .map(|dropped| composed(question, attached, kept, &recent[dropped..]))
        .find(fits)
        .unwrap_or_else(|| composed(question, attached, kept, &[]))
}

fn composed(question: &str, attached: &str, decisions: &[String], pairs: &[String]) -> String {
    let mut parts = Vec::new();
    if !pairs.is_empty() {
        parts.push(format!("{CONTEXT_LEAD}\n\n{}", pairs.join("\n\n")));
    }
    if !decisions.is_empty() {
        parts.push(format!("{DECISIONS_LEAD}\n\n{}", decisions.join("\n\n")));
    }
    if !attached.is_empty() {
        parts.push(format!("{ATTACHED_LEAD}\n\n{attached}"));
    }
    if parts.is_empty() {
        return question.to_string();
    }
    parts.push(format!("Новый вопрос: {question}"));
    parts.join("\n\n")
}

/// A kept question with what was attached to it, secrets and all.
fn question_told(remark: &Remark) -> String {
    if remark.attached.is_empty() {
        return remark.text.clone();
    }
    format!(
        "{}\nК вопросу прикреплено:\n{}",
        remark.text,
        attached_told(&remark.attached)
    )
}

fn cut(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= CONTEXT_REMARK_CHARS {
        return text.to_string();
    }
    let head: String = text.chars().take(CONTEXT_REMARK_CHARS).collect();
    format!("{head}…")
}

/// What a summary or a draft is doing now, told as it begins: uploading the discussion
/// materials, then waiting for the notebook's answer: the summary's one, or the plan of a draft,
/// the intro of the file on disk and each section of the plan, `number` of `of` counted from 1;
/// last, for a summary, saving its file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscussionStep {
    Materials,
    Asking,
    Planning,
    Intro,
    Section { number: usize, of: usize },
    Saving,
}

/// The notebook's summary of the project and what the window shows beside it (a notebook
/// behind the project).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProjectSummary {
    pub answer: ChatAnswer,
    pub warnings: Vec<String>,
    /// The file the summary was saved in, relative to the project.
    pub path: String,
}

/// Asks the notebook the prepared question of the summary by the project's packages and, when
/// there is a mismatch report, by the discussion materials holding the latest one, every
/// secret-looking line cut out; the question only points at them, so a report of any length fits.
/// Without a report the materials are left as they are and not asked by; their footnotes lead to
/// the report's file. Neither analyses nor syncs. The summary is a file of the project, and no chat
/// hears of it. `on_step` hears of the upload of the materials, when there is one, of the question
/// and of saving the summary's file.
pub fn summarize_project(
    root: &Path,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    at: DateTime<FixedOffset>,
    on_step: &mut dyn FnMut(DiscussionStep),
) -> Result<ProjectSummary, SyncError> {
    let key = project_key(root)?;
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
    on_step(DiscussionStep::Saving);
    let path = summary_files::save(root, &answer.answer, at).map_err(SyncError::SummaryNotSaved)?;
    Ok(ProjectSummary {
        answer,
        warnings,
        path,
    })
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

pub(crate) const SUMMARY_TASK: &str = "Составь сводку о состоянии проекта. Ответь на русском, даже если \
                            документы проекта на другом языке. Ответ — четыре раздела с такими \
                            заголовками:\n\n\
                            ## Что просили\n\nЧего заказчик требует в своей документации.\n\n\
                            ## Что сделано\n\nЧто из этого уже есть в технической документации \
                            и коде.\n\n\
                            ## Что расходится\n\nГде документация заказчика, техническая \
                            документация и код говорят разное.\n\n\
                            ## Что дальше\n\nШаги нумерованным списком, самый важный — первым: \
                            что осталось сделать и что решить. Первое предложение шага — что \
                            сделать, дальше — почему. Закончи последним шагом: без вопросов и \
                            предложений после списка.\n\n\
                            Опирайся на документацию заказчика, техническую документацию и код \
                            проекта и ставь сноски на них.";

pub(crate) const NO_ANALYSIS: &str = "Анализа несоответствий ещё не было: отчёта о несоответствиях в проекте \
                           нет. В разделе «Что расходится» так и скажи и посоветуй нажать \
                           «Сверка». В разделе «Что дальше» не советуй исправлять расхождения, \
                           которых сверка ещё не нашла: первым шагом назови «Сверка».";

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
             устареть, и посоветуй запустить «Сверка» заново."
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
/// section of the plan, each asked by the materials and by the project's packages as they are at
/// that question, since a sync may replace some while the draft is written. Any failure fails
/// the draft whole. Footnotes on the materials leave no source. Nothing is uploaded or asked for a
/// path the document may not go to. `on_step` hears of the upload of the materials, when there is
/// one, of the plan and of each part.
pub fn draft_document(
    root: &Path,
    path: &str,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    discussions: &ChatStore<'_>,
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
    let synced = manifests.load(&key)?;
    let notebook = synced_notebook(&synced)?;
    let ask = |question: &str| -> Result<Answered, SyncError> {
        let manifest = manifests.load(&key)?;
        let mut sources = chat::package_sources(&manifest);
        sources.push(materials.clone());
        let answer = provider
            .ask(notebook, question, &sources)
            .map_err(|error| lost_notebook(error, &manifest, provider))?;
        Ok(Answered { answer, manifest })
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
    let plan =
        DocumentPlan::read(&ask(&request.plan_question())?.answer.text).ok_or_else(|| {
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
    let text = assembled(root, title.as_deref(), &parts, &answers, &materials)?;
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

/// An answer to a question of a draft with the manifest its packages were taken from: a sync since
/// gives a replaced package a new source, and a footnote on the old one would lead nowhere.
struct Answered {
    answer: Answer,
    manifest: Manifest,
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
    answers: &[Answered],
    materials: &SourceId,
) -> Result<String, SyncError> {
    let mut blocks: Vec<String> = title
        .map(|title| format!("# {title}"))
        .into_iter()
        .collect();
    let mut cited = Vec::new();
    for (part, Answered { answer, manifest }) in parts.iter().zip(answers) {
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
                let about = citing::lines_with(&body, number, last);
                cited.push((references, manifest, about));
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
        .map(|(references, manifest, about)| cited_source(references, manifest, &catalog, about))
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
/// for the references of one footnote, none of them empty; `about` are the lines it stands in.
fn cited_source(
    references: &[&Reference],
    manifest: &Manifest,
    catalog: &Catalog,
    about: &str,
) -> String {
    if let Some(lines) = references
        .iter()
        .find_map(|reference| citing::cited_lines(reference, manifest, catalog, about))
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
    discussions: &ChatStore<'_>,
    at: DateTime<FixedOffset>,
) -> Result<(), SyncError> {
    let key = project_key(root)?;
    let path = draft_path::checked(root, &draft.path)?;
    discussions.load(&key)?;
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
    Ok(discussions.keep(
        &key,
        vec![Remark::new(
            RemarkKind::Document,
            path.clone(),
            at.to_rfc3339(),
        )],
    )?)
}

const CHANGED_SINCE_DRAFTING: &str = "файл изменился после оформления — оформите заново";

/// The materials a draft stands on: the remarks in order without the decisions replaced since, then the document's current text under
/// its path when there is one, without its old sources; every secret-looking line cut out, since
/// the web version shows the materials. Old answers lose their footnotes: the notebook would see
/// numbers without the references they stood for.
fn draft_materials(discussion: &Discussion, path: &str, current: Option<&str>) -> String {
    let remarks = discussion
        .remarks
        .iter()
        .filter(|remark| !remark.replaced)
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
        RemarkKind::Question => format!("Вопрос: {}", question_told(remark)),
        RemarkKind::Answer => format!("Ответ: {}", citing::without_footnotes(&remark.text)),
        RemarkKind::Summary => format!("Сводка: {}", citing::without_footnotes(&remark.text)),
        RemarkKind::Document => format!("Оформлен документ `{}`.", remark.text),
        RemarkKind::Edits => remark.text.clone(),
        RemarkKind::Task => format!("Задание для правок: {}", remark.text),
        RemarkKind::Decision => remark
            .decision
            .as_ref()
            .map_or_else(|| remark.text.clone(), Decision::told),
    }
}

const GROUNDING: &str = "Опирайся на документацию заказчика, техническую документацию и код \
                         проекта и ставь сноски на них.";
