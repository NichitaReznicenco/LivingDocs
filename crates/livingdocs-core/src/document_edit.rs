//! A project document edited in the window: read as it lies on disk, compared with the text being
//! edited, and written back only while the file is still the one that was read. Where such a file
//! may lie is told by `draft_path`, as for a document drafted from the discussion.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::document_file::{
    self, BYTE_ORDER_MARK, DiffBlock, DocumentFile, line_diff, with_lf, with_line_ends_of,
};
use crate::draft_path;
use crate::package::hex_sha256;
use crate::sync::{SyncError, project_key};

const NOT_FOUND: &str = "файл не найден";

/// The document's text as it lies on disk, with LF line ends and without a byte order mark, and the
/// SHA-256 of the file's bytes: the base a save is checked against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentSource {
    pub path: String,
    pub text: String,
    pub sha256: String,
}

/// How a save ended. `Changed`: the file on disk is no longer the one read, so nothing was written;
/// `sha256` is the file's hash now, for a save made anyway. `Missing`: no file lies there now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SaveOutcome {
    Saved { sha256: String },
    Changed { sha256: String },
    Missing,
}

/// Reads the document at `path` for editing, whole and as it lies: no secret is cut out, since the
/// text is to be written back.
pub fn read_source(root: &Path, path: &str) -> Result<DocumentSource, SyncError> {
    let (checked, file) = on_disk(root, path)?;
    let file = file.ok_or_else(|| draft_path::refusal(path, NOT_FOUND))?;
    Ok(DocumentSource {
        path: checked,
        text: with_lf(&file.text),
        sha256: file.hash,
    })
}

/// The lines `text` drops from the document on disk and brings to it; line ends do not count.
pub fn document_changes(root: &Path, path: &str, text: &str) -> Result<Vec<DiffBlock>, SyncError> {
    let (_, file) = on_disk(root, path)?;
    let file = file.ok_or_else(|| draft_path::refusal(path, NOT_FOUND))?;
    Ok(line_diff(&file.text, text))
}

/// Writes `text` to the document while its bytes still hash to `base`, keeping the file's line ends
/// and byte order mark. A file gone or changed since is left as it is and told by the outcome.
pub fn save_document(
    root: &Path,
    path: &str,
    text: &str,
    base: &str,
) -> Result<SaveOutcome, SyncError> {
    let (checked, file) = on_disk(root, path)?;
    let Some(current) = file else {
        return Ok(SaveOutcome::Missing);
    };
    if current.hash != base {
        return Ok(SaveOutcome::Changed {
            sha256: current.hash,
        });
    }
    let mut content = String::new();
    if current.byte_order_mark {
        content.push(BYTE_ORDER_MARK);
    }
    content.push_str(&with_line_ends_of(&current.text, text));
    document_file::write(&root.join(&checked), content.as_bytes(), false).map_err(|error| {
        SyncError::DocumentNotWritten {
            path: checked.clone(),
            reason: error.to_string(),
        }
    })?;
    Ok(SaveOutcome::Saved {
        sha256: hex_sha256(content.as_bytes()),
    })
}

/// The path checked by the rules of a drafted document, and the file there, if any.
fn on_disk(root: &Path, path: &str) -> Result<(String, Option<DocumentFile>), SyncError> {
    project_key(root)?;
    let checked = draft_path::checked(root, path)?;
    let file = document_file::read(&root.join(&checked), path)?;
    Ok((checked, file))
}
