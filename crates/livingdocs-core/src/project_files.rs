//! Project files: the project as the window lists it, read without git, provider or network.

use std::path::Path;

use chrono::DateTime;
use serde::Serialize;

use crate::composer::{
    BuildContext, DEFAULT_MAX_PACKAGE_BYTES, DEFAULT_MAX_PDF_READING, PackageOutcome, compose,
};
use crate::manifest::{FileManifestStore, Manifest};
use crate::package::PackageKind;
use crate::sync::{SyncError, project_key, project_name};

/// One package as the window lists it: the files it is built from, and where it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageFiles {
    pub name: String,
    pub kind: PackageKind,
    pub files: Vec<String>,
    /// Files of a built package that did not go into it; absent when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<String>,
    #[serde(flatten)]
    pub state: PackageStanding,
}

impl PackageFiles {
    pub fn new(name: String, files: Vec<String>, state: PackageStanding) -> Self {
        Self {
            kind: PackageKind::of(&name),
            name,
            files,
            left_out: Vec::new(),
            state,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PackageStanding {
    InNotebook,
    /// In the notebook, but its files changed since: the next sync replaces it.
    Changed,
    NotInNotebook,
    Skipped {
        reason: String,
    },
    Failed {
        reason: String,
    },
}

/// What a sync would send, read without git, provider or network: the catalog's packages with
/// their files, each compared with the manifest by content hash.
pub fn project_files(
    root: &Path,
    store: &FileManifestStore,
) -> Result<Vec<PackageFiles>, SyncError> {
    let key = project_key(root)?;
    let project = project_name(&key, root);
    let manifest = store.load(&key)?;
    let no_commit = |_: &[String]| String::new();
    let outcomes = compose(&BuildContext {
        repo: root,
        project: &project,
        built_at: DateTime::UNIX_EPOCH.fixed_offset(),
        max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
        max_pdf_reading: DEFAULT_MAX_PDF_READING,
        commit_label: &no_commit,
    });
    Ok(outcomes
        .into_iter()
        .map(|outcome| {
            let (name, files, left_out, state) = match outcome {
                PackageOutcome::Ready(package) => {
                    let state = notebook_state(&manifest, &package.name, &package.content_hash);
                    (
                        package.name,
                        package.document_files,
                        package.left_out,
                        state,
                    )
                }
                PackageOutcome::Skipped {
                    name,
                    reason,
                    files,
                } => (name, files, Vec::new(), PackageStanding::Skipped { reason }),
                PackageOutcome::Failed {
                    name,
                    reason,
                    files,
                } => (name, files, Vec::new(), PackageStanding::Failed { reason }),
            };
            PackageFiles {
                left_out,
                ..PackageFiles::new(name, files, state)
            }
        })
        .collect())
}

fn notebook_state(manifest: &Manifest, name: &str, content_hash: &str) -> PackageStanding {
    match manifest.packages.get(name) {
        _ if manifest.notebook.is_none() => PackageStanding::NotInNotebook,
        None => PackageStanding::NotInNotebook,
        Some(entry) if entry.content_hash == content_hash => PackageStanding::InNotebook,
        Some(_) => PackageStanding::Changed,
    }
}
