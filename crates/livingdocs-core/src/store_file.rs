//! Files the app keeps per project: a stable name per project and JSON replaced whole.

use std::fs;
use std::io;
use std::path::Path;

use serde::Serialize;

use crate::package::hex_sha256;

/// The SHA-256 of the canonical root: one name per project, safe on any file system.
pub fn project_key_name(project_key: &Path) -> String {
    hex_sha256(project_key.as_os_str().as_encoded_bytes())
}

/// Writes a sibling temp file and renames it over the old one, so a crash or a concurrent
/// reader never sees half a file.
pub fn write_json_atomically(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let json = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, json)?;
    fs::rename(&temp, path)
}
