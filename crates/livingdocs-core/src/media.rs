//! Media: generates the project's media from its notebook and keeps every file it made, each
//! named by the time it was asked for: `video-2026-12-09-174712.mp4`. A file renamed in the feed,
//! and the one file of each kind an earlier version kept (`video.mp4`), stay among them by their
//! extension, at the time the file was last written, which a rename keeps.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, FixedOffset, Local, NaiveDateTime, TimeZone};

use crate::manifest::FileManifestStore;
use crate::provider::{CreationStage, MediaKind, NotebookProvider, ProviderError, StartedArtifact};
use crate::store_file::project_key_name;
use crate::sync::{SyncError, lost_notebook, project_key, synced_notebook};

const PARTIAL_SUFFIX: &str = ".part";
const SECOND_NAME: &str = "%Y-%m-%d-%H%M%S";
const SECOND_NAME_LEN: usize = "2026-12-09-174712".len();
/// The second file of a second is "-2"; the first has no suffix.
const FIRST_SUFFIX: u32 = 2;

fn stem(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Infographic => "infographic",
        MediaKind::Podcast => "podcast",
        MediaKind::Video => "video",
    }
}

fn extension(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Infographic => "png",
        MediaKind::Podcast => "m4a",
        MediaKind::Video => "mp4",
    }
}

/// Where generated media lives: one folder per project, keyed like the manifests.
pub struct MediaStore {
    dir: PathBuf,
}

impl MediaStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The project's folder of media.
    pub fn dir(&self, project_key: &Path) -> PathBuf {
        self.dir.join(project_key_name(project_key))
    }

    /// Every media file the project keeps, newest first; files named otherwise, half-written
    /// ones and folders are not media. A folder that cannot be read has none.
    pub fn list(&self, project_key: &Path) -> Vec<KeptMedia> {
        let Ok(entries) = fs::read_dir(self.dir(project_key)) else {
            return Vec::new();
        };
        let mut found: Vec<(Order, KeptMedia)> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let (kind, named) = parsed(&name)?;
                let metadata = entry.metadata().ok().filter(fs::Metadata::is_file)?;
                let made_at = match named {
                    Some((time, _)) => local_time(time).or_else(|| metadata.modified().ok())?,
                    None => metadata.modified().ok()?,
                };
                let suffix = named.map_or(0, |(_, suffix)| suffix);
                Some((
                    (made_at, suffix),
                    KeptMedia {
                        kind,
                        path: entry.path(),
                        made_at,
                    },
                ))
            })
            .collect();
        found.sort_by(|(left, _), (right, _)| right.cmp(left));
        found.into_iter().map(|(_, media)| media).collect()
    }

    /// The project's newest media of this kind, if one was ever kept.
    pub fn kept(&self, project_key: &Path, kind: MediaKind) -> Option<KeptMedia> {
        self.list(project_key)
            .into_iter()
            .find(|media| media.kind == kind)
    }

    /// Deletes one of the project's media files; a path that names none of them is refused,
    /// since it comes from the window.
    pub fn delete(&self, project_key: &Path, path: &Path) -> Result<(), SyncError> {
        if !self
            .list(project_key)
            .iter()
            .any(|media| media.path == path)
        {
            return Err(SyncError::Refused(format!(
                "{} — не медиа этого проекта",
                path.display()
            )));
        }
        fs::remove_file(path).map_err(SyncError::MediaStore)
    }
}

type Order = (SystemTime, u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptMedia {
    pub kind: MediaKind,
    pub path: PathBuf,
    pub made_at: SystemTime,
}

/// "video-2026-12-09-174712-2.mp4" → (video, Some((that second, 2))); "video.mp4" or a name given
/// on renaming, "Обзор.mp4" → (video, None); `None` for a name without a media extension.
fn parsed(name: &str) -> Option<(MediaKind, Option<(NaiveDateTime, u32)>)> {
    named_by_second(name).or_else(|| {
        MediaKind::ALL.into_iter().find_map(|kind| {
            let stem = name.strip_suffix(extension(kind))?.strip_suffix('.')?;
            (!stem.is_empty()).then_some((kind, None))
        })
    })
}

fn named_by_second(name: &str) -> Option<(MediaKind, Option<(NaiveDateTime, u32)>)> {
    MediaKind::ALL.into_iter().find_map(|kind| {
        let rest = name
            .strip_suffix(extension(kind))?
            .strip_suffix('.')?
            .strip_prefix(stem(kind))?;
        if rest.is_empty() {
            return Some((kind, None));
        }
        let named = rest.strip_prefix('-')?;
        let time =
            NaiveDateTime::parse_from_str(named.get(..SECOND_NAME_LEN)?, SECOND_NAME).ok()?;
        let suffix = match &named[SECOND_NAME_LEN..] {
            "" => FIRST_SUFFIX - 1,
            more => {
                let digits = more.strip_prefix('-')?;
                if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
                    return None;
                }
                digits.parse().ok().filter(|&n| n >= FIRST_SUFFIX)?
            }
        };
        Some((kind, Some((time, suffix))))
    })
}

fn local_time(time: NaiveDateTime) -> Option<SystemTime> {
    Local
        .from_local_datetime(&time)
        .earliest()
        .map(SystemTime::from)
}

/// `<kind>-<second>.<ext>` in the machine's local time, as `list` reads it back, or `-2`, `-3`…
/// when a file of that second is already there.
fn free_name(folder: &Path, kind: MediaKind, at: DateTime<FixedOffset>) -> String {
    let base = format!(
        "{}-{}",
        stem(kind),
        at.with_timezone(&Local).format(SECOND_NAME)
    );
    let name = |base: &str| format!("{base}.{}", extension(kind));
    let taken = |name: &str| fs::symlink_metadata(folder.join(name)).is_ok();
    if !taken(&name(&base)) {
        return name(&base);
    }
    (FIRST_SUFFIX..)
        .map(|suffix| name(&format!("{base}-{suffix}")))
        .find(|candidate| !taken(candidate))
        .expect("some suffix is free")
}

/// What a stopped generation left in the notebook once it was cleaned up after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Leftover {
    /// The artifact it had begun is deleted.
    Discarded,
    /// The artifact was generated whole, only its download was stopped: it stays.
    KeptReady,
    /// Stopped before the notebook named an artifact: one may have begun all the same.
    Unknown,
    /// The artifact begun could not be deleted, for this reason.
    NotDiscarded(String),
}

/// Cleans up after a generation the person stopped: the artifact it had begun is deleted from the
/// project's notebook, unless it was ready, generated whole and paid for, or never named. Call it
/// with a provider of its own: the one the generation ran on is cancelled for good.
pub fn discard_leftover(
    root: &Path,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    started: Option<&StartedArtifact>,
) -> Leftover {
    let Some(started) = started else {
        return Leftover::Unknown;
    };
    if started.ready {
        return Leftover::KeptReady;
    }
    let discarded = project_key(root)
        .and_then(|key| Ok(manifests.load(&key)?))
        .and_then(|manifest| Ok(synced_notebook(&manifest)?.clone()))
        .and_then(|notebook| {
            let media = provider.media().ok_or(ProviderError::MediaUnsupported)?;
            Ok(media.discard(&notebook, &started.id)?)
        });
    match discarded {
        Ok(()) => Leftover::Discarded,
        Err(error) => Leftover::NotDiscarded(error.to_string()),
    }
}

/// Generates into a side file and renames it to a name of its own only on success, so a failed
/// or cut-off generation leaves no file and the earlier media as they were. `on_stage` hears of
/// each stage of the generation before it begins.
pub fn project_media(
    root: &Path,
    kind: MediaKind,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    media: &MediaStore,
    at: DateTime<FixedOffset>,
    on_stage: &mut dyn FnMut(CreationStage),
) -> Result<PathBuf, SyncError> {
    let key = project_key(root)?;
    let manifest = manifests.load(&key)?;
    let notebook = synced_notebook(&manifest)?;
    let generator = provider.media().ok_or(ProviderError::MediaUnsupported)?;

    let folder = media.dir(&key);
    fs::create_dir_all(&folder).map_err(SyncError::MediaStore)?;
    let name = free_name(&folder, kind, at);
    let path = folder.join(&name);
    let partial = folder.join(format!("{name}{PARTIAL_SUFFIX}"));
    let kept = generator
        .generate(kind, notebook, &partial, on_stage)
        .map_err(|error| match error {
            ProviderError::MediaTimedOut { .. } | ProviderError::RateLimited => {
                SyncError::NotGenerated(error)
            }
            other => lost_notebook(other, &manifest, provider),
        })
        .and_then(|()| fs::rename(&partial, &path).map_err(SyncError::MediaStore));
    if kept.is_err() {
        remove_partial(&partial);
    }
    kept.map(|()| path)
}

const PARTIAL_TRIES: u32 = 30;
const PARTIAL_PAUSE: Duration = Duration::from_millis(100);

/// Removes a half-written file. After a stop the CLI's Python may still be exiting and hold it
/// open for a moment, so the removal is tried again for a few seconds; a file never written is
/// simply not there.
fn remove_partial(partial: &Path) {
    for _ in 0..PARTIAL_TRIES {
        match fs::remove_file(partial) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(_) => thread::sleep(PARTIAL_PAUSE),
        }
    }
}
