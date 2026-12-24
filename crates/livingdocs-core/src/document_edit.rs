//! A text file of the project edited by hand in the window: read as it lies on disk, compared with
//! the text being edited, and written back only while the file is still the one that was read. A
//! person may edit any text file the window opens, unlike a draft of the discussion, kept to the
//! documentation, and the edits of a model. The client's originals may be edited by a person alone,
//! and each edit of one is kept beside it as a version (see `original_versions`).

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::code_files::is_code;
use crate::composer::{is_markdown_file, is_pdf, is_root_document};
use crate::document::Catalog;
use crate::document_file::{
    self, BYTE_ORDER_MARK, DiffBlock, DocumentFile, line_diff, with_lf, with_line_ends_of,
};
use crate::draft_path;
use crate::original_versions;
use crate::package::hex_sha256;
use crate::sync::{SyncError, project_key};

const NOT_FOUND: &str = "файл не найден";
const PDF: &str = "это PDF — его правят в программе, в которой он сделан";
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
    write_over(root, path, base, |current| {
        let mut content = String::new();
        if current.byte_order_mark {
            content.push(BYTE_ORDER_MARK);
        }
        content.push_str(&with_line_ends_of(&current.text, text));
        content
    })
}

/// Writes the original at `path` as its `version` had it, byte for byte, while it still hashes to
/// `base`: one more version, the others stay.
pub fn restore_version(
    root: &Path,
    path: &str,
    version: &str,
    base: &str,
) -> Result<SaveOutcome, SyncError> {
    let text = original_versions::version_text(root, path, version)?;
    write_over(root, path, base, |_| text.clone())
}

/// Writes what `next` makes of the file on disk over it, once it is the one that hashes to `base`.
/// An original has its versions kept first: with no version there is no edit of it.
fn write_over(
    root: &Path,
    path: &str,
    base: &str,
    next: impl Fn(&DocumentFile) -> String,
) -> Result<SaveOutcome, SyncError> {
    let place = editable(root, path)?;
    let target = root.join(&place.path);
    let Some(current) = document_file::read(&target, path)? else {
        return Ok(SaveOutcome::Missing);
    };
    if current.hash != base {
        return Ok(SaveOutcome::Changed {
            sha256: current.hash,
        });
    }
    let content = next(&current);
    let kept = if place.original {
        original_versions::keep(root, &place.path, &current.whole(), &content)?
    } else {
        None
    };
    let let_go = || {
        if let Some(version) = &kept {
            let _ = fs::remove_file(version);
        }
    };
    if kept.is_some() {
        /* Keeping the versions took a while, and what is written over has to be the latest. */
        let now = document_file::read(&target, path)
            .inspect_err(|_| let_go())?
            .map(|file| file.hash);
        if now.as_ref() != Some(&current.hash) {
            let_go();
            return Ok(
                now.map_or(SaveOutcome::Missing, |sha256| SaveOutcome::Changed {
                    sha256,
                }),
            );
        }
    }
    document_file::write(&target, content.as_bytes(), false).map_err(|error| {
        let_go();
        SyncError::DocumentNotWritten {
            path: place.path.clone(),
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
    let checked = editable(root, path)?.path;
    let file = document_file::read(&root.join(&checked), path)?;
    Ok((checked, file))
}

/// A file a person may edit by hand, and whether it is one of the client's originals.
struct Place {
    path: String,
    original: bool,
}

/// `path` once a person may edit it by hand. The documentation is known by its folders, whatever its
/// layers are; any other file has to be one the window opens, and one that is gone, of a name it
/// could have opened.
fn editable(root: &Path, path: &str) -> Result<Place, SyncError> {
    project_key(root)?;
    let (path, original) = draft_path::check_by_hand(root, path)
        .map_err(|problem| draft_path::refusal(path, &problem.reason()))?;
    let refused = |reason| Err(draft_path::refusal(&path, reason));
    if is_pdf(&path) {
        return refused(PDF);
    }
    if draft_path::check(root, &path).is_err() {
        let name = path.rsplit('/').next().unwrap_or(&path);
        if fs::symlink_metadata(root.join(&path)).is_err() {
            let was_editable =
                is_code(name) || is_root_document(&path) || (original && is_markdown_file(name));
            if !was_editable {
                return refused(NOT_FOUND);
            }
        } else if !Catalog::listed(root, &[])?.holds(&path) {
            return refused(NOT_OF_THE_PROJECT);
        }
    }
    Ok(Place { path, original })
}
