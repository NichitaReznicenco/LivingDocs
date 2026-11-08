//! Sync: compose the project's packages and bring its notebook in line with them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset};
use serde::Serialize;
use thiserror::Error;

use crate::composer::{BuildContext, PackageOutcome, compose};
use crate::git;
use crate::manifest::{FileManifestStore, LastSync, Manifest, ManifestError, PackageEntry};
use crate::package::Package;
use crate::provider::{NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PackageStatus {
    Added { source_id: SourceId },
    Replaced { source_id: SourceId },
    Unchanged { source_id: SourceId },
    Removed { reason: String },
    Skipped { reason: String },
    Failed { reason: String },
}

/// Which project a sync is for: `key` is the canonical root the manifest is filed under.
#[derive(Debug, Clone)]
pub struct SyncTarget<'a> {
    pub key: &'a Path,
    pub project: &'a str,
    pub head_commit: Option<String>,
}

pub const VANISHED_REASON: &str = "пакета больше нет";

/// Brings the notebook in line with `outcomes`, touching only what changed.
///
/// The manifest is saved after every provider write, and the live source list is compared with
/// it first, so a sync cut short at any write is finished by the next one.
pub fn sync_packages(
    target: &SyncTarget,
    outcomes: Vec<PackageOutcome>,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
) -> Result<SyncSummary, SyncError> {
    let mut reconciler = Reconciler::open(target, provider, store)?;
    let current: BTreeSet<String> = outcomes.iter().map(|o| o.name().to_string()).collect();

    let mut packages = Vec::with_capacity(outcomes.len());
    for outcome in outcomes {
        packages.push(reconciler.apply(outcome)?);
    }
    let vanished: Vec<String> = reconciler
        .manifest
        .packages
        .keys()
        .filter(|name| !current.contains(*name))
        .cloned()
        .collect();
    for name in vanished {
        let status = reconciler.remove(&name, VANISHED_REASON)?;
        packages.push(PackageSummary { name, status });
    }

    let notebook_matches_head = !packages
        .iter()
        .any(|p| matches!(p.status, PackageStatus::Failed { .. }));
    reconciler.finish(notebook_matches_head.then(|| LastSync {
        commit: target.head_commit.clone(),
    }))?;
    Ok(SyncSummary {
        project: target.project.to_string(),
        packages,
    })
}

struct Reconciler<'a> {
    key: &'a Path,
    project: &'a str,
    provider: &'a dyn NotebookProvider,
    store: &'a FileManifestStore,
    manifest: Manifest,
    live: Vec<SourceInfo>,
}

impl<'a> Reconciler<'a> {
    /// A notebook the manifest points to but the provider no longer has is forgotten, so the
    /// sync starts over in a fresh one.
    fn open(
        target: &'a SyncTarget,
        provider: &'a dyn NotebookProvider,
        store: &'a FileManifestStore,
    ) -> Result<Self, SyncError> {
        let mut manifest = store.load(target.key)?;
        let live = match &manifest.notebook {
            None => Vec::new(),
            Some(notebook) => match provider.list_sources(notebook) {
                Ok(live) => live,
                Err(ProviderError::NotebookNotFound(_)) => {
                    manifest = Manifest::default();
                    store.save(target.key, &manifest)?;
                    Vec::new()
                }
                Err(error) => return Err(error.into()),
            },
        };
        Ok(Self {
            key: target.key,
            project: target.project,
            provider,
            store,
            manifest,
            live,
        })
    }

    fn apply(&mut self, outcome: PackageOutcome) -> Result<PackageSummary, SyncError> {
        let (name, status) = match outcome {
            PackageOutcome::Ready(package) => {
                let status = self.upload(&package)?;
                (package.name, status)
            }
            PackageOutcome::Skipped { name, reason } => {
                let status = if self.manifest.packages.contains_key(&name) {
                    self.remove(&name, &reason)?
                } else {
                    self.delete_orphans(&name)?;
                    PackageStatus::Skipped { reason }
                };
                (name, status)
            }
            PackageOutcome::Failed { name, reason } => {
                self.delete_orphans(&name)?;
                (name, PackageStatus::Failed { reason })
            }
        };
        Ok(PackageSummary { name, status })
    }

    /// Adds the new source before deleting the old one, so the notebook never lacks the package.
    fn upload(&mut self, package: &Package) -> Result<PackageStatus, SyncError> {
        let previous = self.live_entry(&package.name);
        let status = match previous {
            Some(entry) if entry.content_hash == package.content_hash => PackageStatus::Unchanged {
                source_id: entry.source_id,
            },
            previous => {
                let notebook = self.notebook()?;
                let source_id = self
                    .provider
                    .add_source(&notebook, &package.name, &package.text)?;
                self.live.push(SourceInfo {
                    id: source_id.clone(),
                    title: package.name.clone(),
                });
                self.manifest.packages.insert(
                    package.name.clone(),
                    PackageEntry {
                        content_hash: package.content_hash.clone(),
                        source_id: source_id.clone(),
                    },
                );
                self.save()?;
                match previous {
                    Some(old) => {
                        self.delete(&old.source_id)?;
                        PackageStatus::Replaced { source_id }
                    }
                    None => PackageStatus::Added { source_id },
                }
            }
        };
        self.delete_orphans(&package.name)?;
        Ok(status)
    }

    /// Deletes the source before forgetting it, so a cut-short removal is retried next time.
    fn remove(&mut self, name: &str, reason: &str) -> Result<PackageStatus, SyncError> {
        if let Some(entry) = self.live_entry(name) {
            self.delete(&entry.source_id)?;
        }
        self.manifest.packages.remove(name);
        self.save()?;
        self.delete_orphans(name)?;
        Ok(PackageStatus::Removed {
            reason: reason.to_string(),
        })
    }

    /// `None` keeps the previous last sync: a failed package means the notebook does not match
    /// HEAD yet, so it must keep looking stale.
    fn finish(mut self, last_sync: Option<LastSync>) -> Result<(), SyncError> {
        if last_sync.is_some() {
            self.manifest.last_sync = last_sync;
        }
        self.save()
    }

    /// The manifest entry for `name`, but only while its source is still in the notebook.
    fn live_entry(&self, name: &str) -> Option<PackageEntry> {
        self.manifest
            .packages
            .get(name)
            .filter(|entry| self.live.iter().any(|s| s.id == entry.source_id))
            .cloned()
    }

    /// Sources titled like one of our packages that the manifest does not point to were left
    /// by an interrupted sync; sources with other titles belong to the user and stay.
    fn delete_orphans(&mut self, name: &str) -> Result<(), SyncError> {
        let kept = self.manifest.packages.get(name).map(|e| e.source_id.clone());
        let orphans: Vec<SourceId> = self
            .live
            .iter()
            .filter(|s| s.title == name && Some(&s.id) != kept.as_ref())
            .map(|s| s.id.clone())
            .collect();
        for orphan in orphans {
            self.delete(&orphan)?;
        }
        Ok(())
    }

    fn delete(&mut self, source: &SourceId) -> Result<(), SyncError> {
        let Some(notebook) = self.manifest.notebook.clone() else {
            return Ok(());
        };
        match self.provider.delete_source(&notebook, source) {
            Ok(()) | Err(ProviderError::SourceNotFound { .. }) => {}
            Err(error) => return Err(error.into()),
        }
        self.live.retain(|s| &s.id != source);
        Ok(())
    }

    /// Creates the project's notebook lazily, on the first package that needs it.
    fn notebook(&mut self) -> Result<NotebookId, SyncError> {
        if let Some(notebook) = &self.manifest.notebook {
            return Ok(notebook.clone());
        }
        let notebook = self.provider.create_notebook(self.project)?;
        self.manifest.notebook = Some(notebook.clone());
        self.save()?;
        Ok(notebook)
    }

    fn save(&self) -> Result<(), SyncError> {
        Ok(self.store.save(self.key, &self.manifest)?)
    }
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
    #[error("Ошибка манифеста: {0}")]
    Manifest(#[from] ManifestError),
}

pub fn sync_project(
    root: &Path,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
    built_at: DateTime<FixedOffset>,
) -> Result<SyncSummary, SyncError> {
    let key = project_key(root)?;
    let project = project_name(&key, root);
    let head_commit = git::head_sha(root);
    let commit_label = |files: &[String]| git::commit_label(root, files);
    let outcomes = compose(&BuildContext {
        root,
        project: &project,
        built_at,
        commit_label: &commit_label,
    });
    let target = SyncTarget {
        key: &key,
        project: &project,
        head_commit,
    };
    sync_packages(&target, outcomes, provider, store)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Freshness {
    /// Outside git or before the first commit: there is no commit to compare with.
    Untracked,
    NeverSynced,
    UpToDate,
    Stale,
}

/// Compares HEAD with the commit the last sync finished on; any newer commit makes it stale.
pub fn notebook_freshness(root: &Path, store: &FileManifestStore) -> Result<Freshness, SyncError> {
    let key = project_key(root)?;
    let Some(head) = git::head_sha(root) else {
        return Ok(Freshness::Untracked);
    };
    Ok(match store.load(&key)?.last_sync {
        None => Freshness::NeverSynced,
        Some(LastSync { commit }) if commit.as_deref() == Some(head.as_str()) => {
            Freshness::UpToDate
        }
        Some(_) => Freshness::Stale,
    })
}

/// Canonical root: a stable manifest key and the true-case folder name.
/// Never handed to git or the composer — on Windows it is a `\\?\` path git cannot use.
fn project_key(root: &Path) -> Result<PathBuf, SyncError> {
    fs::canonicalize(root)
        .ok()
        .filter(|path| path.is_dir())
        .ok_or_else(|| SyncError::RootNotFound(root.to_path_buf()))
}

fn project_name(project_key: &Path, typed_root: &Path) -> String {
    project_key
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| typed_root.display().to_string())
}
