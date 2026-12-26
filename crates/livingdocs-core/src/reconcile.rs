//! Reconciler: compares the manifest with the notebook's live sources and applies the writes.
//!
//! The manifest is saved after every provider write, and the live source list is compared with
//! it first, so a sync cut short at any write is finished by the next one. The discussion
//! materials are left as the store has them at each save.

use std::collections::BTreeSet;
use std::path::Path;

use crate::composer::PackageOutcome;
use crate::manifest::{FileManifestStore, LastSync, Manifest, PackageEntry};
use crate::package::Package;
use crate::provider::{Account, NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo};
use crate::sync::{
    PackageStatus, PackageSummary, SyncError, SyncTarget, VANISHED_REASON, denied_notebook,
    lost_notebook_account,
};

pub(crate) struct Reconciler<'a> {
    key: &'a Path,
    project: &'a str,
    provider: &'a dyn NotebookProvider,
    store: &'a FileManifestStore,
    manifest: Manifest,
    live: Vec<SourceInfo>,
}

impl<'a> Reconciler<'a> {
    /// A notebook the manifest points to but the provider no longer has is forgotten together
    /// with the whole manifest but its account, so the sync starts over in a fresh one; unless
    /// the notebook may only be in another account, which stops the sync with nothing changed.
    /// A notebook the provider refuses still exists and always stops the sync with nothing changed.
    /// The account is asked for at most once, and only when it is needed: to compare with a lost
    /// notebook, or to be recorded where none is yet; once recorded it is never replaced.
    pub(crate) fn open_or_reset(
        target: &'a SyncTarget,
        provider: &'a dyn NotebookProvider,
        store: &'a FileManifestStore,
    ) -> Result<Self, SyncError> {
        let mut manifest = store.load(target.key)?;
        if manifest.notebook.is_some() {
            store.begin(target.key)?;
        }
        let mut account = None;
        let live = match &manifest.notebook {
            None => Vec::new(),
            Some(notebook) => match provider.list_sources(notebook) {
                Ok(live) => live,
                Err(ProviderError::NotebookNotFound(_)) => {
                    let current = account.insert(provider.account());
                    lost_notebook_account(manifest.account.as_deref(), current)?;
                    manifest = Manifest {
                        account: manifest.account.take(),
                        ..Manifest::default()
                    };
                    store.save(target.key, &manifest)?;
                    Vec::new()
                }
                Err(ProviderError::NotebookAccessDenied(_)) => {
                    return Err(denied_notebook(
                        manifest.account.as_deref(),
                        &provider.account(),
                    ));
                }
                Err(error) => return Err(error.into()),
            },
        };
        if manifest.account.is_none()
            && let Account::Known(email) = account.unwrap_or_else(|| provider.account())
        {
            manifest.account = Some(email);
            store.save(target.key, &manifest)?;
        }
        Ok(Self {
            key: target.key,
            project: target.project,
            provider,
            store,
            manifest,
            live,
        })
    }

    pub(crate) fn apply(&mut self, outcome: PackageOutcome) -> Result<PackageSummary, SyncError> {
        let mut warnings = Vec::new();
        let (name, status) = match outcome {
            PackageOutcome::Ready(package) => {
                let status = self.upload(&package)?;
                warnings = package.warnings;
                (package.name, status)
            }
            PackageOutcome::Skipped { name, reason, .. } => {
                let status = if self.manifest.packages.contains_key(&name) {
                    self.remove(&name, &reason)?
                } else {
                    PackageStatus::Skipped { reason }
                };
                (name, status)
            }
            PackageOutcome::Failed { name, reason, .. } => (name, PackageStatus::Failed { reason }),
        };
        self.delete_orphans(&name)?;
        Ok(PackageSummary {
            warnings,
            ..PackageSummary::new(name, status)
        })
    }

    /// Removes every manifest package that is not among `current`.
    pub(crate) fn remove_vanished(
        &mut self,
        current: &BTreeSet<String>,
    ) -> Result<Vec<PackageSummary>, SyncError> {
        let vanished: Vec<String> = self
            .manifest
            .packages
            .keys()
            .filter(|name| !current.contains(*name))
            .cloned()
            .collect();
        let mut removed = Vec::with_capacity(vanished.len());
        for name in vanished {
            let status = self.remove(&name, VANISHED_REASON)?;
            self.delete_orphans(&name)?;
            removed.push(PackageSummary::new(name, status));
        }
        Ok(removed)
    }

    /// `None` keeps the previous last sync: a failed package means the notebook does not match
    /// HEAD yet, so it must keep looking stale.
    pub(crate) fn finish(mut self, last_sync: Option<LastSync>) -> Result<(), SyncError> {
        let succeeded = last_sync.is_some();
        if succeeded {
            self.manifest.last_sync = last_sync;
        }
        self.save()?;
        if succeeded {
            self.store.finish(self.key)?;
        }
        Ok(())
    }

    /// Adds the new source before deleting the old one, so the notebook never lacks the package.
    fn upload(&mut self, package: &Package) -> Result<PackageStatus, SyncError> {
        let previous = self.live_entry(&package.name);
        if let Some(entry) = &previous
            && entry.holds(package)
        {
            return Ok(PackageStatus::Unchanged {
                source_id: entry.source_id.clone(),
            });
        }
        let source_id = self.add(package)?;
        Ok(match previous {
            Some(old) => {
                self.delete(&old.source_id)?;
                PackageStatus::Replaced { source_id }
            }
            None => PackageStatus::Added { source_id },
        })
    }

    /// A notebook that lists its sources may still refuse writes, as one shared for viewing does.
    fn refused(&self, error: ProviderError) -> SyncError {
        match error {
            ProviderError::NotebookAccessDenied(_) => {
                denied_notebook(self.manifest.account.as_deref(), &self.provider.account())
            }
            other => other.into(),
        }
    }

    fn add(&mut self, package: &Package) -> Result<SourceId, SyncError> {
        let notebook = self.notebook()?;
        let source_id = self
            .provider
            .add_source(&notebook, &package.name, &package.text)
            .map_err(|error| self.refused(error))?;
        self.live.push(SourceInfo {
            id: source_id.clone(),
            title: package.name.clone(),
        });
        self.manifest.packages.insert(
            package.name.clone(),
            PackageEntry {
                content_hash: package.content_hash.clone(),
                source_id: source_id.clone(),
                commit: Some(package.commit.clone()),
                built_at: Some(package.built_at.clone()),
            },
        );
        self.save()?;
        Ok(source_id)
    }

    /// Deletes the source before forgetting it, so a cut-short removal is retried next time.
    fn remove(&mut self, name: &str, reason: &str) -> Result<PackageStatus, SyncError> {
        if let Some(entry) = self.live_entry(name) {
            self.delete(&entry.source_id)?;
        }
        self.manifest.packages.remove(name);
        self.save()?;
        Ok(PackageStatus::Removed {
            reason: reason.to_string(),
        })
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
        let kept = self
            .manifest
            .packages
            .get(name)
            .map(|e| e.source_id.clone());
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

    /// Keeps the discussion materials as the store has them now: the sync never changes them, and
    /// a summary may record new ones while it runs.
    fn save(&mut self) -> Result<(), SyncError> {
        self.manifest.materials = self.store.load(self.key)?.materials;
        Ok(self.store.save(self.key, &self.manifest)?)
    }
}
