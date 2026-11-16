//! Files the app keeps per project: a stable name per project and JSON replaced whole.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde::Serialize;

use crate::package::hex_sha256;

/// The SHA-256 of the canonical root: one name per project, safe on any file system.
pub fn project_key_name(project_key: &Path) -> String {
    hex_sha256(project_key.as_os_str().as_encoded_bytes())
}

/// Writes a sibling temp file and renames it over the old one, so a crash or a concurrent
/// reader never sees half a file. A failed rename leaves no temp file behind.
pub fn write_json_atomically(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let json = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    write_new(&temp, json.as_bytes())?;
    fs::rename(&temp, path).inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}

/// Never writes through whatever lies where the temp file goes: the folder may be a project
/// someone else prepared, with a link planted there. A leftover is removed (a link itself, not
/// what it points to) and the file is created anew, which fails rather than follow a link.
pub(crate) fn write_new(temp: &Path, bytes: &[u8]) -> io::Result<()> {
    match fs::remove_file(temp) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temp)?
        .write_all(bytes)
}
