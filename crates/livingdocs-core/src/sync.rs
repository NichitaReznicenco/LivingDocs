//! Sync: compose the project's packages and bring its notebook in line with them.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::composer::{
    BuildContext, DEFAULT_MAX_PACKAGE_BYTES, DEFAULT_MAX_PDF_READING, PackageOutcome, compose,
};
use crate::git;
use crate::manifest::{FileManifestStore, LastSync, Manifest, ManifestError};
use crate::package::PackageKind;
use crate::provider::{Account, NotebookId, NotebookProvider, ProviderError, SourceId};
use crate::reconcile::Reconciler;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

/// Brings the notebook in line with `outcomes`, touching only what changed; a sync cut short
/// at any write is finished by the next one.
pub fn sync_packages(
    target: &SyncTarget,
    outcomes: Vec<PackageOutcome>,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
) -> Result<SyncSummary, SyncError> {
    let mut reconciler = Reconciler::open_or_reset(target, provider, store)?;
    let current: BTreeSet<String> = outcomes.iter().map(|o| o.name().to_string()).collect();

    let mut packages = Vec::with_capacity(outcomes.len());
    for outcome in outcomes {
        packages.push(reconciler.apply(outcome)?);
    }
    packages.extend(reconciler.remove_vanished(&current)?);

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageSummary {
    pub name: String,
    /// Absent in a background sync record written before kinds were reported.
    #[serde(default)]
    pub kind: PackageKind,
    /// Files the package left out and why; absent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(flatten)]
    pub status: PackageStatus,
}

impl PackageSummary {
    pub fn new(name: String, status: PackageStatus) -> Self {
        Self {
            kind: PackageKind::of(&name),
            name,
            warnings: Vec::new(),
            status,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The notebook answered but did not finish the media: its reason alone, without "недоступен".
    #[error("{0}")]
    NotGenerated(ProviderError),
    #[error("Ошибка манифеста: {0}")]
    Manifest(#[from] ManifestError),
    #[error("Проект ещё не синхронизирован — сначала нажмите «Синхронизировать»")]
    NotSynced,
    #[error(
        "Блокнот проекта создан под аккаунтом {recorded}, а вход в Gemini Notebook выполнен \
         под {current}. Войдите под {recorded}: `notebooklm login --browser chrome`"
    )]
    OtherAccount { recorded: String, current: String },
    #[error(
        "Блокнот проекта не найден, а аккаунт Gemini Notebook определить не удалось — \
         проверьте вход: `notebooklm login --browser chrome`"
    )]
    AccountUnknown,
    #[error(
        "Нет доступа к блокноту проекта под текущим аккаунтом Gemini Notebook: доступ мог быть \
         отозван, или блокнот принадлежит другому аккаунту. Проверьте доступ к блокноту на \
         notebooklm.google.com"
    )]
    NotebookAccessDenied,
    #[error("Файл медиа не сохранён: {0}")]
    MediaStore(std::io::Error),
    #[error("Файл не входит в блокнот: {0}")]
    NotInNotebook(String),
    #[error("Отчёт не сохранён: {0}")]
    ReportNotSaved(std::io::Error),
    #[error("Отчёт {path} не прочитан: {reason}")]
    ReportUnreadable { path: String, reason: String },
}

const OTHER_ACCOUNT_WITHOUT_EMAILS: &str = "Блокнот проекта создан под другим Google-аккаунтом, \
                                            чем текущий вход в Gemini Notebook. Подробности — в окне LivingDocs";

impl SyncError {
    /// The message for output the app does not keep to itself (the `Stop` hook's stderr lands in
    /// the Claude Code transcript); `None` when the message holds no personal data.
    pub fn without_personal_data(&self) -> Option<&'static str> {
        match self {
            SyncError::OtherAccount { .. } => Some(OTHER_ACCOUNT_WITHOUT_EMAILS),
            _ => None,
        }
    }
}

/// The notebook a finished sync left in the manifest; without one there is nothing to work from.
pub(crate) fn synced_notebook(manifest: &Manifest) -> Result<&NotebookId, SyncError> {
    match &manifest.notebook {
        Some(notebook) if !manifest.packages.is_empty() => Ok(notebook),
        _ => Err(SyncError::NotSynced),
    }
}

/// Whether a notebook the provider cannot find is truly gone, or only out of sight of the account
/// signed in now; an account that cannot be told is never taken for the recorded one.
pub(crate) fn lost_notebook_account(
    recorded: Option<&str>,
    current: &Account,
) -> Result<(), SyncError> {
    let Some(recorded) = recorded else {
        return Ok(());
    };
    match current {
        Account::NotSupported => Ok(()),
        Account::Unknown => Err(SyncError::AccountUnknown),
        Account::Known(current) if same_account(recorded, current) => Ok(()),
        Account::Known(current) => Err(SyncError::OtherAccount {
            recorded: recorded.to_string(),
            current: current.clone(),
        }),
    }
}

/// Google treats addresses case-insensitively; spaces at the edges are never part of one.
fn same_account(left: &str, right: &str) -> bool {
    left.trim().to_lowercase() == right.trim().to_lowercase()
}

/// A refused notebook still exists, so it is never taken for lost: the accounts are compared as
/// for a lost one, and where they do not explain the refusal it is reported as it is.
pub(crate) fn denied_notebook(recorded: Option<&str>, current: &Account) -> SyncError {
    match lost_notebook_account(recorded, current) {
        Ok(()) => SyncError::NotebookAccessDenied,
        Err(error) => error,
    }
}

/// A notebook the provider no longer knows (the fake one after a restart) needs a new sync,
/// unless it may only be in another account; the account is asked for only then.
pub(crate) fn lost_notebook(
    error: ProviderError,
    manifest: &Manifest,
    provider: &dyn NotebookProvider,
) -> SyncError {
    let recorded = manifest.account.as_deref();
    match error {
        ProviderError::NotebookNotFound(_) => {
            match lost_notebook_account(recorded, &provider.account()) {
                Ok(()) => SyncError::NotSynced,
                Err(error) => error,
            }
        }
        ProviderError::NotebookAccessDenied(_) => denied_notebook(recorded, &provider.account()),
        other => other.into(),
    }
}

pub fn sync_project(
    root: &Path,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
    built_at: DateTime<FixedOffset>,
) -> Result<SyncSummary, SyncError> {
    sync_project_noting_edits(root, provider, store, built_at).map(|(summary, _)| summary)
}

/// The sync, and whether any package it built holds files that differ from HEAD: what the
/// notebook now has, which an unchanged package's label in the manifest may no longer say.
pub(crate) fn sync_project_noting_edits(
    root: &Path,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
    built_at: DateTime<FixedOffset>,
) -> Result<(SyncSummary, bool), SyncError> {
    let key = project_key(root)?;
    let project = project_name(&key, root);
    let head_commit = git::head_sha(root);
    let uncommitted = Cell::new(false);
    let commit_label = |files: &[String]| {
        let label = git::commit_label(root, files);
        if git::is_uncommitted(&label) {
            uncommitted.set(true);
        }
        label
    };
    let outcomes = compose(&BuildContext {
        repo: root,
        project: &project,
        built_at,
        max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
        max_pdf_reading: DEFAULT_MAX_PDF_READING,
        commit_label: &commit_label,
    });
    let target = SyncTarget {
        key: &key,
        project: &project,
        head_commit,
    };
    let summary = sync_packages(&target, outcomes, provider, store)?;
    Ok((summary, uncommitted.get()))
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
pub fn project_key(root: &Path) -> Result<PathBuf, SyncError> {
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

/// One package as the window lists it: the files it is built from, and where it stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PackageFiles {
    pub name: String,
    pub kind: PackageKind,
    pub files: Vec<String>,
    #[serde(flatten)]
    pub state: PackageStanding,
}

impl PackageFiles {
    pub fn new(name: String, files: Vec<String>, state: PackageStanding) -> Self {
        Self {
            kind: PackageKind::of(&name),
            name,
            files,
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
            let (name, files, state) = match outcome {
                PackageOutcome::Ready(package) => {
                    let state = notebook_state(&manifest, &package.name, &package.content_hash);
                    (package.name, package.document_files, state)
                }
                PackageOutcome::Skipped {
                    name,
                    reason,
                    files,
                } => (name, files, PackageStanding::Skipped { reason }),
                PackageOutcome::Failed {
                    name,
                    reason,
                    files,
                } => (name, files, PackageStanding::Failed { reason }),
            };
            PackageFiles::new(name, files, state)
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
