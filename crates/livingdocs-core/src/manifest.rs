//! Manifest: what the last sync left in the project's notebook, kept by the app per project.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::package::Package;
use crate::provider::{NotebookId, SourceId};
use crate::store_file::{project_key_name, write_json_atomically};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub notebook: Option<NotebookId>,
    /// The Google account sync last worked under; `None` in manifests written before it was
    /// recorded and for a provider without accounts.
    pub account: Option<String>,
    /// Package name → what is in the notebook for it.
    pub packages: BTreeMap<String, PackageEntry>,
    pub last_sync: Option<LastSync>,
    /// The discussion materials in the notebook; `None` until a summary first needs them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub materials: Option<MaterialsEntry>,
}

/// The source holding the discussion materials and the hash of the text it was given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaterialsEntry {
    pub source_id: SourceId,
    pub content_hash: String,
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

impl PackageEntry {
    /// Whether the source holds this very package. An entry without a build stamp does not count:
    /// the package is uploaded again, so its citations can name a commit.
    pub(crate) fn holds(&self, package: &Package) -> bool {
        self.content_hash == package.content_hash
            && self.commit.is_some()
            && self.built_at.is_some()
    }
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

    /// Replaced whole, so a crash never leaves half a manifest behind.
    pub fn save(&self, project_key: &Path, manifest: &Manifest) -> Result<(), ManifestError> {
        let path = self.path_for(project_key);
        write_json_atomically(&path, manifest).map_err(|error| io_error(path, &error))
    }

    /// Whether a sync with the project's notebook began and has not succeeded: it failed, left out
    /// a package that could not be built, or was cut short. The next one has to look at the
    /// notebook even with nothing changed.
    pub(crate) fn is_unfinished(&self, project_key: &Path) -> bool {
        self.unfinished_mark(project_key).exists()
    }

    /// The mark is a file of its own: a sync the notebook refuses leaves the manifest untouched.
    pub(crate) fn begin(&self, project_key: &Path) -> Result<(), ManifestError> {
        let mark = self.unfinished_mark(project_key);
        fs::write(&mark, "").map_err(|error| io_error(mark, &error))
    }

    pub(crate) fn finish(&self, project_key: &Path) -> Result<(), ManifestError> {
        let mark = self.unfinished_mark(project_key);
        match fs::remove_file(&mark) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(io_error(mark, &error)),
            _ => Ok(()),
        }
    }

    fn unfinished_mark(&self, project_key: &Path) -> PathBuf {
        self.path_for(project_key).with_extension("unfinished")
    }

    fn path_for(&self, project_key: &Path) -> PathBuf {
        self.dir
            .join(format!("{}.json", project_key_name(project_key)))
    }
}

fn io_error(path: PathBuf, error: &io::Error) -> ManifestError {
    ManifestError::Io {
        path,
        reason: error.to_string(),
    }
}
