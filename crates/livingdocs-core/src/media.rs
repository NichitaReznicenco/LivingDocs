//! Media: generates the project's media from its notebook and keeps the latest of each kind.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::manifest::FileManifestStore;
use crate::provider::{MediaKind, NotebookProvider, ProviderError};
use crate::store_file::project_key_name;
use crate::sync::{SyncError, lost_notebook, project_key, synced_notebook};

const PARTIAL_SUFFIX: &str = ".part";

fn kept_file_name(kind: MediaKind) -> &'static str {
    match kind {
        MediaKind::Infographic => "infographic.png",
        MediaKind::Podcast => "podcast.m4a",
        MediaKind::Video => "video.mp4",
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

    pub fn path(&self, project_key: &Path, kind: MediaKind) -> PathBuf {
        self.dir
            .join(project_key_name(project_key))
            .join(kept_file_name(kind))
    }

    /// The project's latest media of this kind, if one was ever kept; `made_at` is when it landed.
    pub fn kept(&self, project_key: &Path, kind: MediaKind) -> Option<KeptMedia> {
        let path = self.path(project_key, kind);
        let metadata = fs::metadata(&path).ok().filter(fs::Metadata::is_file)?;
        let made_at = metadata.modified().ok()?;
        Some(KeptMedia { path, made_at })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptMedia {
    pub path: PathBuf,
    pub made_at: SystemTime,
}

/// Generates into a side file and renames it over the kept one only on success, so a failed
/// or cut-off generation leaves the previous media as it was.
pub fn project_media(
    root: &Path,
    kind: MediaKind,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    media: &MediaStore,
) -> Result<PathBuf, SyncError> {
    let key = project_key(root)?;
    let manifest = manifests.load(&key)?;
    let notebook = synced_notebook(&manifest)?;
    let generator = provider.media().ok_or(ProviderError::MediaUnsupported)?;

    let path = media.path(&key, kind);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(SyncError::MediaStore)?;
    }
    let partial = path.with_file_name(format!("{}{PARTIAL_SUFFIX}", kept_file_name(kind)));
    let kept = generator
        .generate(kind, notebook, &partial)
        .map_err(|error| match error {
            ProviderError::MediaTimedOut { .. } | ProviderError::RateLimited => {
                SyncError::NotGenerated(error)
            }
            other => lost_notebook(other, &manifest, provider),
        })
        .and_then(|()| fs::rename(&partial, &path).map_err(SyncError::MediaStore));
    if kept.is_err() {
        let _ = fs::remove_file(&partial);
    }
    kept.map(|()| path)
}
