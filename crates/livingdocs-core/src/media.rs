//! Media: generates the project's infographic from its notebook and keeps the latest image.

use std::fs;
use std::path::{Path, PathBuf};

use crate::manifest::FileManifestStore;
use crate::package::hex_sha256;
use crate::provider::{NotebookProvider, ProviderError};
use crate::sync::{SyncError, lost_notebook_is_not_synced, project_key, synced_notebook};

const INFOGRAPHIC_FILE: &str = "infographic.png";
const PARTIAL_EXTENSION: &str = "png.part";

/// Where generated media lives: one folder per project, keyed like the manifests.
pub struct MediaStore {
    dir: PathBuf,
}

impl MediaStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn infographic_path(&self, project_key: &Path) -> PathBuf {
        let folder = hex_sha256(project_key.as_os_str().as_encoded_bytes());
        self.dir.join(folder).join(INFOGRAPHIC_FILE)
    }
}

/// Generates into a side file and renames it over the kept image only on success, so a failed
/// or cut-off generation leaves the previous infographic as it was.
pub fn project_infographic(
    root: &Path,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    media: &MediaStore,
) -> Result<PathBuf, SyncError> {
    let key = project_key(root)?;
    let manifest = manifests.load(&key)?;
    let notebook = synced_notebook(&manifest)?;
    let generator = provider.media().ok_or(ProviderError::MediaUnsupported)?;

    let path = media.infographic_path(&key);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(SyncError::MediaStore)?;
    }
    let partial = path.with_extension(PARTIAL_EXTENSION);
    let kept = generator
        .infographic(notebook, &partial)
        .map_err(lost_notebook_is_not_synced)
        .and_then(|()| fs::rename(&partial, &path).map_err(SyncError::MediaStore));
    if kept.is_err() {
        let _ = fs::remove_file(&partial);
    }
    kept.map(|()| path)
}
