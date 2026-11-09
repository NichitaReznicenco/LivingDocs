//! Manifest: what the last sync left in the project's notebook, kept by the app per project.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::package::hex_sha256;
use crate::provider::{NotebookId, SourceId};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub notebook: Option<NotebookId>,
    /// Package name → what is in the notebook for it.
    pub packages: BTreeMap<String, PackageEntry>,
    pub last_sync: Option<LastSync>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageEntry {
    pub content_hash: String,
    pub source_id: SourceId,
    /// Commit and build date from the header of the source as uploaded; `None` in manifests
    /// written before they were recorded.
    pub commit: Option<String>,
    pub built_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastSync {
    /// Full HEAD sha the sync finished on; `None` outside git or before the first commit.
    pub commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ManifestError {
    #[error("манифест {} повреждён: {reason}", .path.display())]
    Corrupt { path: PathBuf, reason: String },
    #[error("манифест {} недоступен: {reason}", .path.display())]
    Io { path: PathBuf, reason: String },
}

/// One JSON file per project in `dir`, named by the SHA-256 of the project key.
#[derive(Debug, Clone)]
pub struct FileManifestStore {
    dir: PathBuf,
}

impl FileManifestStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// A project never synced has an empty manifest; an unreadable one is an error, not a reset,
    /// so a damaged file cannot silently cause every package to be uploaded again.
    pub fn load(&self, project_key: &Path) -> Result<Manifest, ManifestError> {
        let path = self.path_for(project_key);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(Manifest::default());
            }
            Err(error) => return Err(io_error(path, &error)),
        };
        serde_json::from_str(&text).map_err(|error| ManifestError::Corrupt {
            path,
            reason: error.to_string(),
        })
    }

    /// Writes a sibling temp file and renames it over the old one, so a crash never leaves
    /// half a manifest behind.
    pub fn save(&self, project_key: &Path, manifest: &Manifest) -> Result<(), ManifestError> {
        let path = self.path_for(project_key);
        let json = serde_json::to_string_pretty(manifest).map_err(|error| ManifestError::Io {
            path: path.clone(),
            reason: error.to_string(),
        })?;
        let temp = path.with_extension("json.tmp");
        fs::create_dir_all(&self.dir)
            .and_then(|()| fs::write(&temp, json))
            .and_then(|()| fs::rename(&temp, &path))
            .map_err(|error| io_error(path, &error))
    }

    fn path_for(&self, project_key: &Path) -> PathBuf {
        let name = hex_sha256(project_key.as_os_str().as_encoded_bytes());
        self.dir.join(format!("{name}.json"))
    }
}

fn io_error(path: PathBuf, error: &io::Error) -> ManifestError {
    ManifestError::Io {
        path,
        reason: error.to_string(),
    }
}
