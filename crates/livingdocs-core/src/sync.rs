//! Sync: compose the project's packages and hand them to the notebook provider.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset};
use serde::Serialize;
use thiserror::Error;

use crate::composer::{BuildContext, PackageOutcome, compose};
use crate::git;
use crate::provider::{NotebookId, NotebookProvider, ProviderError, SourceId};

/// Project root → notebook, kept in memory until the manifest exists (ticket 005).
#[derive(Debug, Default)]
pub struct NotebookRegistry {
    by_root: HashMap<PathBuf, NotebookId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PackageStatus {
    Synced { source_id: SourceId },
    Skipped { reason: String },
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageSummary {
    pub name: String,
    #[serde(flatten)]
    pub status: PackageStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncSummary {
    pub project: String,
    pub packages: Vec<PackageSummary>,
}

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("Папка проекта не найдена: {}", .0.display())]
    RootNotFound(PathBuf),
    #[error("Блокнот недоступен: {0}")]
    Provider(#[from] ProviderError),
}

pub fn sync_project(
    root: &Path,
    provider: &dyn NotebookProvider,
    registry: &mut NotebookRegistry,
    built_at: DateTime<FixedOffset>,
) -> Result<SyncSummary, SyncError> {
    let registry_key = project_registry_key(root)?;
    let project = project_name(&registry_key, root);
    let commit_label = |files: &[String]| git::commit_label(root, files);
    let outcomes = compose(&BuildContext {
        root,
        project: &project,
        built_at,
        commit_label: &commit_label,
    });

    let mut packages = Vec::with_capacity(outcomes.len());
    for outcome in outcomes {
        packages.push(match outcome {
            PackageOutcome::Ready(package) => {
                let notebook = registry.notebook_for(&registry_key, &project, provider)?;
                let source_id = provider.add_source(&notebook, &package.name, &package.text)?;
                PackageSummary {
                    name: package.name,
                    status: PackageStatus::Synced { source_id },
                }
            }
            PackageOutcome::Skipped { name, reason } => PackageSummary {
                name,
                status: PackageStatus::Skipped { reason },
            },
            PackageOutcome::Failed { name, reason } => PackageSummary {
                name,
                status: PackageStatus::Failed { reason },
            },
        });
    }
    Ok(SyncSummary { project, packages })
}

impl NotebookRegistry {
    /// Creates the project's notebook lazily, on the first package that needs it.
    fn notebook_for(
        &mut self,
        root: &Path,
        project: &str,
        provider: &dyn NotebookProvider,
    ) -> Result<NotebookId, ProviderError> {
        if let Some(id) = self.by_root.get(root) {
            return Ok(id.clone());
        }
        let id = provider.create_notebook(project)?;
        self.by_root.insert(root.to_path_buf(), id.clone());
        Ok(id)
    }
}

/// Canonical root: a stable registry key and the true-case folder name.
/// Never handed to git or the composer — on Windows it is a `\\?\` path git cannot use.
fn project_registry_key(root: &Path) -> Result<PathBuf, SyncError> {
    fs::canonicalize(root)
        .ok()
        .filter(|path| path.is_dir())
        .ok_or_else(|| SyncError::RootNotFound(root.to_path_buf()))
}

fn project_name(registry_key: &Path, typed_root: &Path) -> String {
    registry_key
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| typed_root.display().to_string())
}
