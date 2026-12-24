//! A text file of the project edited by hand in the window: read as it lies on disk, compared with
//! the text being edited, and written back only while the file is still the one that was read. A
//! person may edit any text file the window opens, unlike a draft of the discussion, kept to the
//! documentation, and the edits of a model; the client's originals are not edited yet.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::code_files::is_code;
use crate::composer::{is_pdf, is_root_document};
use crate::document::Catalog;
use crate::document_file::{
    self, BYTE_ORDER_MARK, DiffBlock, DocumentFile, line_diff, with_lf, with_line_ends_of,
};
use crate::draft_path::{self, PathProblem};
use crate::package::hex_sha256;
use crate::sync::{SyncError, project_key};

const NOT_FOUND: &str = "файл не найден";
const PDF: &str = "это PDF — его правят в программе, в которой он сделан";
const ORIGINAL: &str = "оригиналы заказчика пока не правятся — без сохранённых версий пропал бы \
                        исходный текст";
const NOT_OF_THE_PROJECT: &str = "правятся только документы и код из «Файлов проекта»";

/// The file's text as it lies on disk, with LF line ends and without a byte order mark, and the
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

/// Reads the file at `path` for editing, whole and as it lies: no secret is cut out, since the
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

/// The lines `text` drops from the file on disk and brings to it; line ends do not count.
pub fn document_changes(root: &Path, path: &str, text: &str) -> Result<Vec<DiffBlock>, SyncError> {
    let (_, file) = on_disk(root, path)?;
    let file = file.ok_or_else(|| draft_path::refusal(path, NOT_FOUND))?;
    Ok(line_diff(&file.text, text))
}

/// Writes `text` to the file while its bytes still hash to `base`, keeping the file's line ends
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

/// The path checked by the rules of an edit by hand, and the file there, if any. It is read last,
/// for listing the project takes a while: what is about to be written over has to be the latest.
fn on_disk(root: &Path, path: &str) -> Result<(String, Option<DocumentFile>), SyncError> {
    let checked = editable(root, path)?;
    let file = document_file::read(&root.join(&checked), path)?;
    Ok((checked, file))
}

/// `path` once a person may edit it by hand. The documentation is known by its folders, whatever its
/// layers are; any other file has to be one the window opens, and one that is gone, of a name it
/// could have opened.
fn editable(root: &Path, path: &str) -> Result<String, SyncError> {
    project_key(root)?;
    let checked = draft_path::check_edit(root, path).map_err(|problem| match problem {
        PathProblem::Originals => draft_path::refusal(path, ORIGINAL),
        problem => draft_path::refusal(path, &problem.reason()),
    })?;
    if is_pdf(&checked) {
        return Err(draft_path::refusal(path, PDF));
    }
    if draft_path::check(root, &checked).is_ok() {
        return Ok(checked);
    }
    if fs::symlink_metadata(root.join(&checked)).is_err() {
        let name = checked.rsplit('/').next().unwrap_or(&checked);
        if is_code(name) || is_root_document(&checked) {
            return Ok(checked);
        }
        return Err(draft_path::refusal(path, NOT_FOUND));
    }
    if Catalog::listed(root, &[])?.holds(&checked) {
        return Ok(checked);
    }
    Err(draft_path::refusal(path, NOT_OF_THE_PROJECT))
}
