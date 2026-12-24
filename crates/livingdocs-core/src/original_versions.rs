//! The versions of a client's original a person edits by hand, kept in the project beside it, in
//! `.versions/<name of the file>/`: the original as it came, and a file for each edit since, named
//! by its moment. A file of its own for each version gives git nothing to merge when two people
//! edit, and a hidden folder goes into no package. Nothing is ever taken out of there but the
//! version of an edit that was not saved after all.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, NaiveDateTime, SecondsFormat, SubsecRound, TimeDelta, Utc};
use serde::Serialize;

use crate::composer::{is_pdf, stays_inside};
use crate::document_file::{self, BYTE_ORDER_MARK, DiffBlock, DiffKind, line_diff, with_lf};
use crate::draft_path;
use crate::secrets::{REDACTED_LINE, lines_cut_out};
use crate::sync::{SyncError, project_key};

const FOLDER: &str = ".versions";
const AS_CAME: &str = "as-came";
/// The original on disk, which has no file of its own among the versions.
const NOW: &str = "now";
/// The moment of an edit in UTC, as Windows takes it in a name.
const SAVED_AT: &str = "%Y-%m-%dT%H-%M-%S-%3fZ";

const NO_SUCH_VERSION: &str = "такой версии нет";
const LINKED: &str = "папка версий — ссылка";

/// What a version is: the original on disk now, the edit so numbered from the first one on, or the
/// original before any edit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VersionKind {
    Now,
    Edit { number: usize },
    AsCame,
}

/// A version as the list of them shows it. `name` is what it is asked for by. `saved_at` is the
/// moment of its edit (RFC 3339, local), none for the original as it came and for one changed
/// outside the app. `added` and `removed` are the lines it differs by from the original as it came.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OriginalVersion {
    pub name: String,
    #[serde(flatten)]
    pub kind: VersionKind,
    pub saved_at: Option<String>,
    pub added: usize,
    pub removed: usize,
}

/// The versions of the original at `path`, the one on disk first and the one that came last; none
/// for an original never edited and for a file that is no original.
pub fn original_versions(root: &Path, path: &str) -> Result<Vec<OriginalVersion>, SyncError> {
    let Some(history) = History::open(root, path)? else {
        return Ok(Vec::new());
    };
    let told = |kind, name: &str, at: Option<DateTime<Utc>>, text: &str| {
        let blocks = line_diff(&history.came, text);
        let lines = |kind| {
            let blocks = blocks.iter().filter(|block| block.kind == kind);
            blocks.map(|block| block.lines.len()).sum()
        };
        OriginalVersion {
            name: name.to_string(),
            kind,
            saved_at: at.map(|at| {
                let local = at.with_timezone(&Local);
                local.to_rfc3339_opts(SecondsFormat::Secs, false)
            }),
            added: lines(DiffKind::Added),
            removed: lines(DiffKind::Removed),
        }
    };
    let last = history.kept.last().expect("an original has a version");
    let saved_as_last = same_words(&last.text, &history.now);
    let at = last.at.filter(|_| saved_as_last);
    let mut versions = vec![told(VersionKind::Now, NOW, at, &history.now)];
    let mut number = 0;
    let mut earlier = Vec::new();
    for version in &history.kept {
        let kind = match version.at {
            None => VersionKind::AsCame,
            Some(_) => {
                number += 1;
                VersionKind::Edit { number }
            }
        };
        earlier.push(told(kind, &version.name, version.at, &version.text));
    }
    if saved_as_last && last.at.is_some() {
        earlier.pop();
    }
    if earlier.len() == 1 && saved_as_last && last.at.is_none() {
        return Ok(Vec::new());
    }
    versions.extend(earlier.into_iter().rev());
    Ok(versions)
}

/// The lines the version so named drops from the original as it came and brings to it, each line
/// like a secret cut out of either.
pub fn version_changes(root: &Path, path: &str, name: &str) -> Result<Vec<DiffBlock>, SyncError> {
    let history = History::open(root, path)?;
    let history = history.ok_or_else(|| draft_path::refusal(path, NO_SUCH_VERSION))?;
    let text = if name == NOW {
        &history.now
    } else {
        &history.version(path, name)?.text
    };
    let (old_secrets, new_secrets) = (lines_cut_out(&history.came), lines_cut_out(text));
    let secret = |lines: &[bool], start: usize, at: usize| {
        let line = lines.get(start - 1 + at);
        line.copied().unwrap_or(false)
    };
    let mut blocks = line_diff(&history.came, text);
    for block in &mut blocks {
        for (at, line) in block.lines.iter_mut().enumerate() {
            /* The same line may be a secret in one text alone: a key is known by how it begins. */
            let of_old = block.kind != DiffKind::Added && secret(&old_secrets, block.old_start, at);
            let of_new =
                block.kind != DiffKind::Removed && secret(&new_secrets, block.new_start, at);
            if of_old || of_new {
                *line = REDACTED_LINE.to_string();
            }
        }
    }
    Ok(blocks)
}

/// The version so named, whole, for the original to be written as; only a name of the list is taken.
pub(crate) fn version_text(root: &Path, path: &str, name: &str) -> Result<String, SyncError> {
    let history = History::open(root, path)?;
    let history = history.ok_or_else(|| draft_path::refusal(path, NO_SUCH_VERSION))?;
    let file = history.version(path, name)?.file.clone();
    fs::read_to_string(file)
        .map_err(|error| draft_path::refusal(path, &format!("версия не читается: {error}")))
}

/// Keeps the original at the checked `path`, about to be written from `current` to `next`: as it came
/// before its first edit, as someone changed it outside the app since the last one, and as it is
/// edited now. Gives the file of the last, for the version to be let go if the original is not
/// written; `None` when no word of it changes.
pub(crate) fn keep(
    root: &Path,
    path: &str,
    current: &str,
    next: &str,
) -> Result<Option<PathBuf>, SyncError> {
    let not_kept = |reason: String| SyncError::DocumentNotWritten {
        path: path.to_string(),
        reason: format!("версия не сохранена ({reason}), письмо не изменено"),
    };
    if same_words(current, next) {
        return Ok(None);
    }
    let folder = Folder::of(root, path);
    let kept = folder
        .versions()
        .map_err(|error| not_kept(error.to_string()))?;
    let write = |name: &str, text: &str| {
        let file = folder.file(name);
        document_file::write(&file, text.as_bytes(), true)
            .map_err(|error| not_kept(error.to_string()))?;
        Ok(file)
    };
    let mut last = kept.last().and_then(|version| version.at);
    match kept.last() {
        None => {
            write(AS_CAME, current)?;
        }
        Some(version) if !same_words(&version.text, current) => {
            let at = later_than(last);
            write(&name_of(at), current)?;
            last = Some(at);
        }
        Some(_) => {}
    }
    write(&name_of(later_than(last)), next).map(Some)
}

/// An original with everything kept of it.
struct History {
    /// The original as it came, which the others are compared with.
    came: String,
    now: String,
    /// From the first to the last: the original as it came is the first one.
    kept: Vec<Version>,
}

/// `at` is none for the original as it came; `text` is without a byte order mark.
struct Version {
    name: String,
    file: PathBuf,
    at: Option<DateTime<Utc>>,
    text: String,
}

impl History {
    /// `None` for a file that is no original, or an original nothing is kept of. Edits without the
    /// original as it came are refused: the first of them would pass for what the client wrote.
    fn open(root: &Path, path: &str) -> Result<Option<Self>, SyncError> {
        project_key(root)?;
        let (checked, original) = draft_path::check_by_hand(root, path)
            .map_err(|problem| draft_path::refusal(path, &problem.reason()))?;
        if !original || is_pdf(&checked) {
            return Ok(None);
        }
        let folder = Folder::of(root, &checked);
        let kept = folder
            .versions()
            .map_err(|error| draft_path::refusal(path, &error.to_string()))?;
        let Some(first) = kept.first() else {
            return Ok(None);
        };
        if first.at.is_some() {
            let reason = format!(
                "в папке версий нет письма, как оно пришло ({AS_CAME}.{}) — верните этот файл, \
                 например из git",
                folder.extension
            );
            return Err(draft_path::refusal(path, &reason));
        }
        let came = first.text.clone();
        let now = document_file::read(&root.join(&checked), path)?;
        Ok(Some(Self {
            came,
            now: now.map(|file| file.text).unwrap_or_default(),
            kept,
        }))
    }

    fn version(&self, path: &str, name: &str) -> Result<&Version, SyncError> {
        let found = self.kept.iter().find(|version| version.name == name);
        found.ok_or_else(|| draft_path::refusal(path, NO_SUCH_VERSION))
    }
}

/// Where the versions of one original lie, and the extension they share with it.
struct Folder<'a> {
    root: &'a Path,
    relative: String,
    extension: String,
}

impl<'a> Folder<'a> {
    fn of(root: &'a Path, path: &str) -> Self {
        let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
        Self {
            root,
            relative: format!("{dir}/{FOLDER}/{name}"),
            extension: name.rsplit_once('.').map_or("", |(_, end)| end).to_string(),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.root
            .join(&self.relative)
            .join(format!("{name}.{}", self.extension))
    }

    /// Every version of the folder, from the original as it came to the last edit; a file named
    /// otherwise is none. A folder that leads elsewhere is not looked into.
    fn versions(&self) -> io::Result<Vec<Version>> {
        if !stays_inside(self.root, &self.relative) {
            return Err(io::Error::other(LINKED));
        }
        let entries = match fs::read_dir(self.root.join(&self.relative)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut versions = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let named = name.strip_suffix(&format!(".{}", self.extension));
            let Some(name) = named.filter(|_| entry.file_type().is_ok_and(|kind| kind.is_file()))
            else {
                continue;
            };
            let at = moment_of(name);
            if at.is_none() && name != AS_CAME {
                continue;
            }
            let text = String::from_utf8_lossy(&fs::read(entry.path())?).into_owned();
            versions.push(Version {
                name: name.to_string(),
                file: entry.path(),
                at,
                text: text.trim_start_matches(BYTE_ORDER_MARK).to_string(),
            });
        }
        versions.sort_by_key(|version| version.at);
        Ok(versions)
    }
}

fn name_of(at: DateTime<Utc>) -> String {
    at.format(SAVED_AT).to_string()
}

/// The moment a version is named by, spelled exactly as the app spells it.
fn moment_of(name: &str) -> Option<DateTime<Utc>> {
    let at = NaiveDateTime::parse_from_str(name, SAVED_AT)
        .ok()?
        .and_utc();
    (name_of(at) == name).then_some(at)
}

/// Now, or right after the last version when the clock was set back since: the versions stay in the
/// order they were made.
fn later_than(last: Option<DateTime<Utc>>) -> DateTime<Utc> {
    let now = Utc::now().trunc_subsecs(3);
    last.map_or(now, |last| now.max(last + TimeDelta::milliseconds(1)))
}

/// Whether the texts say the same: git changes the line ends of a file it checks out, and a byte
/// order mark is no word either.
fn same_words(one: &str, other: &str) -> bool {
    let words = |text: &str| with_lf(text.trim_start_matches(BYTE_ORDER_MARK));
    words(one) == words(other)
}
