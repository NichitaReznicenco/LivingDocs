//! Upload consent: whether the project lets its documents and code go to the notebook, and
//! separately to the edit model. Kept in the project's settings; anything unclear there is a
//! refusal.

use std::io;
use std::path::Path;

use serde_json::Value;

use crate::project_settings::{self, OnMalformed, SETTINGS_FILE, Unreadable};

pub const CONSENT_FILE: &str = SETTINGS_FILE;
const UPLOAD_KEY: &str = "notebook_upload";
const EDIT_MODEL_KEY: &str = "edit_model_upload";

#[derive(Debug, thiserror::Error)]
#[error("Файл {CONSENT_FILE} не читается: {0}")]
pub struct ConsentError(String);

impl From<Unreadable> for ConsentError {
    fn from(unreadable: Unreadable) -> Self {
        Self(unreadable.into_reason())
    }
}

/// Whether the project's files may go to the notebook.
pub fn read(root: &Path) -> Result<bool, ConsentError> {
    read_mark(root, UPLOAD_KEY)
}

pub fn write(root: &Path, allowed: bool) -> io::Result<()> {
    write_mark(root, UPLOAD_KEY, allowed)
}

/// Whether the project's files may go to the edit model: another company than the notebook's,
/// so a mark of its own that the notebook's neither gives nor takes.
pub fn read_edit_model(root: &Path) -> Result<bool, ConsentError> {
    read_mark(root, EDIT_MODEL_KEY)
}

pub fn write_edit_model(root: &Path, allowed: bool) -> io::Result<()> {
    write_mark(root, EDIT_MODEL_KEY, allowed)
}

/// The person's answer about the notebook: `None` until they said yes or no, so the window
/// knows whether to ask. The stored file is the same one `read` gives a plain "no" for.
pub fn read_answer(root: &Path) -> Result<Option<bool>, ConsentError> {
    read_answer_mark(root, UPLOAD_KEY)
}

pub fn read_edit_model_answer(root: &Path) -> Result<Option<bool>, ConsentError> {
    read_answer_mark(root, EDIT_MODEL_KEY)
}

fn read_answer_mark(root: &Path, key: &str) -> Result<Option<bool>, ConsentError> {
    match project_settings::read(root)?.get(key) {
        None => Ok(None),
        Some(Value::Bool(allowed)) => Ok(Some(*allowed)),
        Some(other) => Err(ConsentError(format!(
            "«{key}» должно быть true или false, а не {other}"
        ))),
    }
}

/// No file or no mark is a plain "no"; a file that cannot be understood is an error, so the
/// window can name it instead of silently refusing.
fn read_mark(root: &Path, key: &str) -> Result<bool, ConsentError> {
    read_answer_mark(root, key).map(|answer| answer.unwrap_or(false))
}

/// Changes the mark alone: whatever else the file holds stays. A withdrawal is written too, never
/// a deleted file, so git history shows it. A file with the wrong text is replaced whole.
fn write_mark(root: &Path, key: &str, allowed: bool) -> io::Result<()> {
    project_settings::change(root, OnMalformed::Replace, |settings| {
        settings.insert(key.to_string(), Value::Bool(allowed));
        Ok(())
    })
}
