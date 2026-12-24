//! Where a document drafted from the discussion may go: a Markdown file, new or already there, the
//! composer puts into the client's documentation or the technical documentation, so that the
//! notebook and the project's files see it once written. Checked when drafting and again when
//! writing.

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
/// The app itself never writes into the client's originals; the client may (OUT-02).
const ORIGINALS_DIR: &str = "docs/client/originals";

/// Why a path is no place for a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PathProblem {
    NotRelative,
    BadName(String),
    NotMarkdown,
    Originals,
    NotPackaged,
    Linked,
}

impl PathProblem {
    /// Worded for a document drafted from the discussion.
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::NotRelative => {
                "нужен путь от корня проекта, без «..», например docs/decision.md".to_string()
            }
            Self::BadName(part) => format!(
                "имя «{part}» не годится: точка в начале или в конце, пробел в конце, знаки \
                 <>:\"|?* или имя устройства Windows"
            ),
            Self::NotMarkdown => "документ оформляется только в файл .md (строчными)".to_string(),
            Self::Originals => {
                "оригиналы заказчика в docs/client/originals не меняются".to_string()
            }
            Self::NotPackaged => "этот файл не попадёт в блокнот — выберите docs/*.md, docs/adr, \
                                  docs/specs, docs/issues или docs/client"
                .to_string(),
            Self::Linked => "ссылка или путь через папку-ссылку".to_string(),
        }
    }
}

/// `path` as typed, with `/` between its parts, once it names a Markdown file of the
/// documentation the notebook gets; the file and every folder on the way are looked at as they
/// are, never through a link.
pub(crate) fn checked(root: &Path, path: &str) -> Result<String, SyncError> {
    check(root, path).map_err(|problem| refusal(path, &problem.reason()))
}

pub(crate) fn check(root: &Path, path: &str) -> Result<String, PathProblem> {
    let relative = plain_relative(path)?;
    if !relative.ends_with(MARKDOWN_EXTENSION) {
        return Err(PathProblem::NotMarkdown);
    }
    if in_originals(&relative) {
        return Err(PathProblem::Originals);
    }
    let dir = dir_of(&relative);
    let packaged = TECH_DOCS_DIRS.contains(&dir)
        || dir == CLIENT_DIR
        || dir.starts_with(&format!("{CLIENT_DIR}/"));
    if !packaged {
        return Err(PathProblem::NotPackaged);
    }
    if !stays_inside(root, &relative) {
        return Err(PathProblem::Linked);
    }
    if lies_in_originals(root, &relative) {
        return Err(PathProblem::Originals);
    }
    Ok(relative)
}

/// `path` as typed, with `/` between its parts, once it names a file an edit may reach: of any
/// kind and folder, but by a plain name, outside the client's originals and never through a link.
/// Which files edits may change is told by the packages, not here.
pub(crate) fn check_edit(root: &Path, path: &str) -> Result<String, PathProblem> {
    let relative = plain_relative(path)?;
    if in_originals(&relative) {
        return Err(PathProblem::Originals);
    }
    if !stays_inside(root, &relative) {
        return Err(PathProblem::Linked);
    }
    if lies_in_originals(root, &relative) {
        return Err(PathProblem::Originals);
    }
    Ok(relative)
}

/// `path` as typed, with `/` between its parts, once it names a file a person may edit by hand, and
/// whether it is one of the client's originals: a person may edit those too, for their versions are
/// kept. The app's own drafts and the edits of a model go by `check` and `check_edit`.
pub(crate) fn check_by_hand(root: &Path, path: &str) -> Result<(String, bool), PathProblem> {
    let relative = plain_relative(path)?;
    if !stays_inside(root, &relative) {
        return Err(PathProblem::Linked);
    }
    let original = in_originals(&relative) || lies_in_originals(root, &relative);
    Ok((relative, original))
}

pub(crate) fn plain_relative(path: &str) -> Result<String, PathProblem> {
    let parts = relative_parts(path).ok_or(PathProblem::NotRelative)?;
    if let Some(part) = parts.iter().find(|part| !plain_name(part)) {
        return Err(PathProblem::BadName(part.to_string()));
    }
    Ok(parts.join("/"))
}

/// The folder of a relative path with `/`, empty for a file in the root.
fn dir_of(relative: &str) -> &str {
    relative.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Whether the file lies under the client's originals, compared case-insensitively: the file
/// system may ignore case.
fn in_originals(relative: &str) -> bool {
    let dir = dir_of(relative).to_lowercase();
    dir == ORIGINALS_DIR || dir.starts_with(&format!("{ORIGINALS_DIR}/"))
}

/// As `in_originals`, told by the disk: Windows finds a folder by its short name (`ORIGIN~1`) as
/// well. A file that is not there yet is told by the nearest of its folders that is.
fn lies_in_originals(root: &Path, relative: &str) -> bool {
    let Ok(originals) = fs::canonicalize(root.join(ORIGINALS_DIR)) else {
        return false;
    };
    let mut folders = Path::new(relative).ancestors().skip(1);
    folders
        .find_map(|folder| fs::canonicalize(root.join(folder)).ok())
        .is_some_and(|folder| folder.starts_with(originals))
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
