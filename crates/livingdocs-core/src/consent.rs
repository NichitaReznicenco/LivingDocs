//! Upload consent: whether the project lets its documents and code go to the notebook, and
//! separately to the edit model. Kept in the project itself, so it travels with a clone and its
//! changes show in git history.
//!
//! The project folder may be someone else's repository, so the file is trusted with nothing: it
//! must be a small regular file (never a link), and anything unclear is a refusal.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use serde::Deserialize;
use serde::de::{self, MapAccess, Visitor};
use serde_json::{Map, Value};

use crate::store_file::write_json_atomically;

pub const CONSENT_FILE: &str = ".livingdocs.json";
const UPLOAD_KEY: &str = "notebook_upload";
const EDIT_MODEL_KEY: &str = "edit_model_upload";
const MAX_BYTES: u64 = 64 * 1024;
const BYTE_ORDER_MARK: char = '\u{feff}';

#[derive(Debug, thiserror::Error)]
#[error("Файл {CONSENT_FILE} не читается: {0}")]
pub struct ConsentError(String);

/// Why the settings could not be read: `Malformed` is a regular file with the wrong text, which a
/// new consent may replace; `Blocked` is anything a write must not touch.
enum Unreadable {
    Malformed(String),
    Blocked(String),
}

impl From<Unreadable> for ConsentError {
    fn from(unreadable: Unreadable) -> Self {
        match unreadable {
            Unreadable::Malformed(reason) | Unreadable::Blocked(reason) => Self(reason),
        }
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
    match read_settings(root)?.get(key) {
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
    let mut settings = match read_settings(root) {
        Ok(settings) => settings,
        Err(Unreadable::Malformed(_)) => Map::new(),
        Err(Unreadable::Blocked(reason)) => return Err(io::Error::other(reason)),
    };
    settings.insert(key.to_string(), Value::Bool(allowed));
    write_json_atomically(&root.join(CONSENT_FILE), &settings)
}

fn read_settings(root: &Path) -> Result<Map<String, Value>, Unreadable> {
    let path = root.join(CONSENT_FILE);
    let blocked = |error: io::Error| Unreadable::Blocked(error.to_string());
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(error) => return Err(blocked(error)),
    };
    if !metadata.is_file() {
        return Err(Unreadable::Blocked(
            "это не обычный файл (ссылка или папка)".into(),
        ));
    }
    if metadata.len() > MAX_BYTES {
        return Err(Unreadable::Blocked(format!(
            "файл больше {} КиБ",
            MAX_BYTES / 1024
        )));
    }
    let text = fs::read_to_string(&path).map_err(blocked)?;
    let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&text);
    serde_json::from_str::<UniqueKeys>(text)
        .map(|settings| settings.0)
        .map_err(|error| Unreadable::Malformed(error.to_string()))
}

/// A JSON object whose keys do not repeat: with the last one winning, a file could read as a
/// refusal to a reviewer and work as a consent.
struct UniqueKeys(Map<String, Value>);

impl<'de> Deserialize<'de> for UniqueKeys {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor;

        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = UniqueKeys;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("объект JSON")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<UniqueKeys, A::Error> {
                let mut settings = Map::new();
                while let Some((key, value)) = entries.next_entry::<String, Value>()? {
                    if settings.contains_key(&key) {
                        return Err(de::Error::custom(format!("ключ «{key}» повторяется")));
                    }
                    settings.insert(key, value);
                }
                Ok(UniqueKeys(settings))
            }
        }

        deserializer.deserialize_map(ObjectVisitor)
    }
}
