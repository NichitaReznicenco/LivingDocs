//! Tauri commands: a thin adapter from IPC to livingdocs-core.

use std::path::Path;
use std::sync::{Arc, Mutex};

use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::git;
use livingdocs_core::sync::{NotebookRegistry, SyncError, SyncSummary, sync_project};
use serde::Serialize;
use tauri::State;

#[derive(Default)]
pub struct AppState {
    provider: FakeProvider,
    registry: Mutex<NotebookRegistry>,
}

impl AppState {
    fn sync(&self, root: &Path) -> Result<SyncSummary, SyncError> {
        let mut registry = self
            .registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let built_at = chrono::Local::now().fixed_offset();
        sync_project(root, &self.provider, &mut registry, built_at)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    RootNotFound,
    Provider,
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;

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
