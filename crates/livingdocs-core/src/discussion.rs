//! Discussion: the project's chat kept by the app, so it outlives the window. The notebook's own
//! conversation is shared with the analysis and the web version, so it cannot serve as memory.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::chat::{self, ChatAnswer, Citation};
use crate::manifest::FileManifestStore;
use crate::provider::NotebookProvider;
use crate::store_file::{project_key_name, write_json_atomically};
use crate::sync::{SyncError, project_key};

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

/// Replaces the record with an empty one, whatever it held, damaged or not: the earlier
/// discussion is not kept anywhere.
pub fn new_discussion(root: &Path, discussions: &FileDiscussionStore) -> Result<(), SyncError> {
    Ok(discussions.save(&project_key(root)?, &Discussion::default())?)
}
