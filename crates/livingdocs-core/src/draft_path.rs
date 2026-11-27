//! Where a document drafted from the discussion may go: a new Markdown file the composer puts into
//! the client's documentation or the technical documentation, so that the notebook and the
//! project's files see it once written. Checked when drafting and again when writing.

use std::fs;
use std::path::{Component, Path};

use crate::composer::stays_inside;
use crate::sync::SyncError;

/// As the composer takes Markdown: lowercase only.
const MARKDOWN_EXTENSION: &str = ".md";

/// Folders whose own Markdown files the composer packages as technical documentation.
const TECH_DOCS_DIRS: [&str; 4] = ["docs", "docs/adr", "docs/specs", "docs/issues"];
/// Packaged with every subfolder as the client's documentation.
const CLIENT_DIR: &str = "docs/client";
/// The client's originals stay as they came (OUT-02).
const ORIGINALS_DIR: &str = "docs/client/originals";

/// `path` as typed, with `/` between its parts, once it names a Markdown file of the
/// documentation the notebook gets; the file and every folder on the way are looked at as they
/// are, never through a link.
pub(crate) fn checked(root: &Path, path: &str) -> Result<String, SyncError> {
    let refused = |reason: &str| Err(refusal(path, reason));
    let parts = match relative_parts(path) {
        Some(parts) => parts,
        None => {
            return refused("нужен путь от корня проекта, без «..», например docs/decision.md");
        }
    };
    if let Some(part) = parts.iter().find(|part| !plain_name(part)) {
        return Err(refusal(
            path,
            &format!(
                "имя «{part}» не годится: точка в начале или в конце, пробел в конце, знаки \
                 <>:\"|?* или имя устройства Windows"
            ),
        ));
    }
    let relative = parts.join("/");
    if !relative.ends_with(MARKDOWN_EXTENSION) {
        return refused("документ оформляется только в файл .md (строчными)");
    }
    let dir = parts[..parts.len() - 1].join("/");
    let dir_any_case = dir.to_lowercase();
    if dir_any_case == ORIGINALS_DIR || dir_any_case.starts_with(&format!("{ORIGINALS_DIR}/")) {
        return refused("оригиналы заказчика в docs/client/originals не меняются");
    }
    let packaged = TECH_DOCS_DIRS.contains(&dir.as_str())
        || dir == CLIENT_DIR
        || dir.starts_with(&format!("{CLIENT_DIR}/"));
    if !packaged {
        return refused(
            "этот файл не попадёт в блокнот — выберите docs/*.md, docs/adr, docs/specs, \
             docs/issues или docs/client",
        );
    }
    if !stays_inside(root, &relative) {
        return refused("ссылка или путь через папку-ссылку");
    }
    Ok(relative)
}

/// `relative`, checked, once nothing lies there yet, not even a link.
pub(crate) fn checked_new(root: &Path, path: &str) -> Result<String, SyncError> {
    let relative = checked(root, path)?;
    if fs::symlink_metadata(root.join(&relative)).is_ok() {
        return Err(refusal(
            path,
            "файл уже есть — оформляется только новый документ",
        ));
    }
    Ok(relative)
}

pub(crate) fn refusal(path: &str, reason: &str) -> SyncError {
    SyncError::Refused(format!("{path}: {reason}"))
}

/// The parts of a relative path, either slash taken; `None` for an absolute or drive path, or
/// one with `..`, `.` or an empty part.
fn relative_parts(path: &str) -> Option<Vec<&str>> {
    let unified = path.replace('\\', "/");
    if Path::new(&unified)
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    parts
        .iter()
        .all(|part| !part.is_empty() && *part != "." && *part != "..")
        .then_some(parts)
}

/// Characters Windows refuses in a name, or reads as a stream (`:`) or a pattern.
const RESERVED_CHARS: &[char] = &['<', '>', ':', '"', '|', '?', '*'];
/// Names Windows takes for devices, whatever the extension.
const DEVICE_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A name that means the same to Windows as typed and that the composer does not skip: no dot at
/// the start (hidden to the composer), none or a space at the end (Windows drops them, so
/// `originals.` is `originals`), no reserved character, no device name.
fn plain_name(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or(part).to_ascii_uppercase();
    !part.starts_with('.')
        && !part.ends_with(['.', ' '])
        && !part.contains(|ch: char| RESERVED_CHARS.contains(&ch) || ch.is_control())
        && !DEVICE_NAMES.contains(&stem.trim_end())
}
