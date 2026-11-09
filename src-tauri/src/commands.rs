//! Tauri commands: a thin adapter from IPC to livingdocs-core.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use livingdocs_core::artifact_store;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::git;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::sync::{self as core_sync, Freshness, SyncError, SyncSummary};
use serde::Serialize;
use tauri::State;

pub struct AppState {
    provider: FakeProvider,
    manifests: FileManifestStore,
    /// One sync at a time: two overlapping syncs of a project would race on its manifest.
    sync_lock: Mutex<()>,
}

impl AppState {
    pub fn new(manifest_dir: PathBuf) -> Self {
        Self {
            provider: FakeProvider::new(),
            manifests: FileManifestStore::new(manifest_dir),
            sync_lock: Mutex::new(()),
        }
    }

    fn sync(&self, root: &Path) -> Result<SyncSummary, SyncError> {
        let _guard = self
            .sync_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let built_at = chrono::Local::now().fixed_offset();
        let artifacts = project_artifacts(root);
        core_sync::sync_project(
            root,
            artifacts.as_deref(),
            &self.provider,
            &self.manifests,
            built_at,
        )
    }

    fn freshness(&self, root: &Path) -> Result<Freshness, SyncError> {
        core_sync::notebook_freshness(root, &self.manifests)
    }
}

/// Without a home folder there is no artifact store; the composer then skips its packages.
fn project_artifacts(root: &Path) -> Option<PathBuf> {
    std::env::home_dir().map(|home| artifact_store::locate(&home, root))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    RootNotFound,
    Provider,
    Manifest,
    Internal,
}

#[derive(Debug, Serialize)]
pub struct CommandError {
    kind: ErrorKind,
    message: String,
}

impl From<SyncError> for CommandError {
    fn from(error: SyncError) -> Self {
        let kind = match error {
            SyncError::RootNotFound(_) => ErrorKind::RootNotFound,
            SyncError::Provider(_) => ErrorKind::Provider,
            SyncError::Manifest(_) => ErrorKind::Manifest,
        };
        Self {
            kind,
            message: error.to_string(),
        }
    }
}

impl CommandError {
    fn internal(error: impl std::fmt::Display) -> Self {
        Self {
            kind: ErrorKind::Internal,
            message: format!("Внутренняя ошибка: {error}"),
        }
    }
}

#[tauri::command]
pub async fn default_project_root() -> Option<String> {
    tauri::async_runtime::spawn_blocking(|| {
        let cwd = std::env::current_dir().ok()?;
        git::toplevel(&cwd).map(|root| root.display().to_string())
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
pub async fn sync(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<SyncSummary, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.sync(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
        .map_err(CommandError::from)
}

#[tauri::command]
pub async fn notebook_freshness(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Freshness, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.freshness(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
        .map_err(CommandError::from)
}

#[cfg(test)]
mod tests {
    use livingdocs_core::manifest::ManifestError;
    use serde_json::json;

    use super::*;

    #[test]
    fn manifest_errors_reach_the_ui_labelled_manifest() {
        let error = CommandError::from(SyncError::Manifest(ManifestError::Corrupt {
            path: PathBuf::from("C:\\manifests\\ab.json"),
            reason: "EOF while parsing".into(),
        }));

        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "kind": "manifest",
                "message": "Ошибка манифеста: манифест C:\\manifests\\ab.json повреждён: EOF while parsing"
            })
        );
    }

    #[test]
    fn freshness_reaches_the_ui_as_a_tagged_state() {
        assert_eq!(
            serde_json::to_value(Freshness::Stale).unwrap(),
            json!({ "state": "stale" })
        );
    }

    #[test]
    fn sync_errors_reach_the_ui_as_kind_and_message() {
        let error = CommandError::from(SyncError::RootNotFound(PathBuf::from("D:\\LivingDox")));

        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({ "kind": "root_not_found", "message": "Папка проекта не найдена: D:\\LivingDox" })
        );
    }

    #[test]
    fn internal_errors_are_labelled_internal() {
        assert_eq!(
            serde_json::to_value(CommandError::internal("task panicked")).unwrap(),
            json!({ "kind": "internal", "message": "Внутренняя ошибка: task panicked" })
        );
    }
}
