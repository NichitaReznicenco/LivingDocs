//! The settings a project keeps in itself (`.livingdocs.json`), so they travel with a clone and
//! their changes show in git history: the upload consents and the layers of the files.
//!
//! The project folder may be someone else's repository, so the file is trusted with nothing: it
//! must be a small regular file (never a link) whose keys do not repeat.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use serde::Deserialize;
use serde::de::{self, MapAccess, Visitor};
use serde_json::{Map, Value};

use crate::store_file::write_json_atomically;

pub(crate) const SETTINGS_FILE: &str = ".livingdocs.json";
/// The marks of a project of tens of thousands of files fit in it.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// Where a file of the wrong text goes before it is replaced: a merge left half done is the
/// likely cause, and the person's marks are in it. An earlier copy is never replaced: the next
/// one takes `.livingdocs.damaged-2.json`, then `-3` and on.
const DAMAGED_STEM: &str = ".livingdocs.damaged";
const BYTE_ORDER_MARK: char = '\u{feff}';

/// Held from the reading to the writing of every change, so two changes made at once both stay.
static CHANGING: Mutex<()> = Mutex::new(());

/// Why the settings could not be read: `Malformed` is a regular file with the wrong text;
/// `Blocked` is anything a write must not touch.
pub(crate) enum Unreadable {
    Malformed(String),
    Blocked(String),
}

impl Unreadable {
    pub(crate) fn into_reason(self) -> String {
        match self {
            Self::Malformed(reason) | Self::Blocked(reason) => reason,
        }
    }
}

/// A change refused over a file of the wrong text, told apart from a file that cannot be touched.
#[derive(Debug)]
struct Malformed(String);

impl fmt::Display for Malformed {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Malformed {}

/// Why a change was refused over a file of the wrong text, or `None` for any other failure.
pub(crate) fn malformed_reason(error: &io::Error) -> Option<String> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<Malformed>())
        .map(|malformed| malformed.0.clone())
}

/// What a change does with a file of the wrong text.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum OnMalformed {
    Replace,
    Refuse,
}

/// The settings as they are; no file is no settings.
pub(crate) fn read(root: &Path) -> Result<Map<String, Value>, Unreadable> {
    let path = root.join(SETTINGS_FILE);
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
        return Err(Unreadable::Blocked(too_large()));
    }
    let text = fs::read_to_string(&path).map_err(blocked)?;
    let text = text.strip_prefix(BYTE_ORDER_MARK).unwrap_or(&text);
    serde_json::from_str::<UniqueKeys>(text)
        .map(|settings| settings.0)
        .map_err(|error| Unreadable::Malformed(error.to_string()))
}

/// Writes the damaged text under the first name not taken. `create_new` refuses whatever stands
/// there, a planted link included, so a taken name is skipped rather than written through.
fn keep_damaged(root: &Path, damaged: &[u8]) -> io::Result<()> {
    for n in 1.. {
        let name = match n {
            1 => format!("{DAMAGED_STEM}.json"),
            n => format!("{DAMAGED_STEM}-{n}.json"),
        };
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(root.join(name))
        {
            Ok(mut file) => return file.write_all(damaged),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    unreachable!("some name beside the settings is free")
}

fn too_large() -> String {
    format!("файл больше {} МиБ", MAX_BYTES / 1024 / 1024)
}

/// Reads the settings, lets `alter` change its own key and writes them back; whatever else the
/// file holds stays. A refused change writes nothing, and neither does one whose result would be
/// too large to be read back.
pub(crate) fn change(
    root: &Path,
    on_malformed: OnMalformed,
    alter: impl FnOnce(&mut Map<String, Value>) -> io::Result<()>,
) -> io::Result<()> {
    let _changing = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut settings = match read(root) {
        Ok(settings) => settings,
        Err(Unreadable::Malformed(_)) if on_malformed == OnMalformed::Replace => {
            let damaged = fs::read(root.join(SETTINGS_FILE))?;
            keep_damaged(root, &damaged)?;
            Map::new()
        }
        Err(Unreadable::Malformed(reason)) => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                Malformed(reason),
            ));
        }
        Err(Unreadable::Blocked(reason)) => return Err(io::Error::other(reason)),
    };
    alter(&mut settings)?;
    let size = serde_json::to_string_pretty(&settings)
        .map_err(io::Error::other)?
        .len() as u64;
    if size > MAX_BYTES {
        return Err(io::Error::other(too_large()));
    }
    write_json_atomically(&root.join(SETTINGS_FILE), &settings)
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
