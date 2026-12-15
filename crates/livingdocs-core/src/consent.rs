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

/// `Damaged`: a consent was refused over a file of the wrong text, which holds the layers too, so
/// replacing it is the person's call (`write_over_damaged`).
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("Файл {CONSENT_FILE} повреждён: {0}")]
    Damaged(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// A consent over a damaged file is refused with `Damaged` and the file left as it is; a refusal
/// sets it aside and is written at once, since it sends nothing.
pub fn write(root: &Path, allowed: bool) -> Result<(), WriteError> {
    write_mark(root, UPLOAD_KEY, allowed, on_damaged(allowed))
}

/// Once the person agreed: a damaged file is kept beside as `.livingdocs.damaged.json`, or under
/// the first free `.livingdocs.damaged-N.json` when an earlier copy is there, and replaced.
pub fn write_over_damaged(root: &Path, allowed: bool) -> Result<(), WriteError> {
    write_mark(root, UPLOAD_KEY, allowed, OnMalformed::Replace)
}

pub fn write_edit_model_over_damaged(root: &Path, allowed: bool) -> Result<(), WriteError> {
    write_mark(root, EDIT_MODEL_KEY, allowed, OnMalformed::Replace)
}

fn on_damaged(allowed: bool) -> OnMalformed {
    if allowed {
        OnMalformed::Refuse
    } else {
        OnMalformed::Replace
    }
}

/// Whether the project's files may go to the edit model: another company than the notebook's,
/// so a mark of its own that the notebook's neither gives nor takes.
pub fn read_edit_model(root: &Path) -> Result<bool, ConsentError> {
    read_mark(root, EDIT_MODEL_KEY)
}

pub fn write_edit_model(root: &Path, allowed: bool) -> Result<(), WriteError> {
    write_mark(root, EDIT_MODEL_KEY, allowed, on_damaged(allowed))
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
/// a deleted file, so git history shows it. A file with the wrong text is replaced whole or refused.
fn write_mark(
    root: &Path,
    key: &str,
    allowed: bool,
    on_malformed: OnMalformed,
) -> Result<(), WriteError> {
    project_settings::change(root, on_malformed, |settings| {
        settings.insert(key.to_string(), Value::Bool(allowed));
        Ok(())
    })
    .map_err(|error| match project_settings::malformed_reason(&error) {
        Some(reason) => WriteError::Damaged(reason),
        None => WriteError::Io(error),
    })
}
