//! Tauri commands: a thin adapter from IPC to livingdocs-core.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, TryLockError};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use livingdocs_core::artifact_store;
use livingdocs_core::chat::{self, ChatAnswer};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::git;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::media::{self, MediaStore};
use livingdocs_core::notebooklm_provider::{NotebookLmProvider, ProcessRunner};
use livingdocs_core::provider::NotebookProvider;
use livingdocs_core::sync::{self as core_sync, Freshness, SyncError, SyncSummary};
use serde::Serialize;
use tauri::State;

use crate::settings::{ProviderChoice, Settings, SettingsStore};

const MANIFEST_DIR: &str = "manifests";
const MEDIA_DIR: &str = "media";
const SETTINGS_FILE: &str = "settings.json";
const PNG_DATA_URL_PREFIX: &str = "data:image/png;base64,";

pub struct AppState {
    /// Lives as long as the app, so switching away and back keeps the fake notebook.
    fake: FakeProvider,
    /// One manifest folder per provider: a fake notebook id must never reset the real manifest.
    manifest_root: PathBuf,
    /// One media folder per provider, for the same reason.
    media_root: PathBuf,
    settings_store: SettingsStore,
    settings: Mutex<Settings>,
    /// One sync at a time: two overlapping syncs of a project would race on its manifest.
    sync_lock: Mutex<()>,
    /// One generation at a time: each one spends the provider's media quota for minutes.
    media_lock: Mutex<()>,
}

/// The kept infographic: where it lies on disk and the image itself, ready for an `<img>`.
#[derive(Debug, Serialize)]
pub struct InfographicImage {
    path: String,
    data_url: String,
}

impl AppState {
    pub fn new(data_dir: &Path) -> Self {
        let settings_store = SettingsStore::new(data_dir.join(SETTINGS_FILE));
        let settings = settings_store.load();
        Self {
            fake: FakeProvider::new(),
            manifest_root: data_dir.join(MANIFEST_DIR),
            media_root: data_dir.join(MEDIA_DIR),
            settings_store,
            settings: Mutex::new(settings),
            sync_lock: Mutex::new(()),
            media_lock: Mutex::new(()),
        }
    }

    pub fn settings(&self) -> Settings {
        self.lock_settings().clone()
    }

    /// Saved first, applied second: the app never runs on settings it could not keep.
    pub fn set_settings(&self, settings: Settings) -> Result<(), CommandError> {
        self.settings_store
            .save(&settings)
            .map_err(|error| CommandError::internal(format!("настройки не сохранены: {error}")))?;
        *self.lock_settings() = settings;
        Ok(())
    }

    fn lock_settings(&self) -> std::sync::MutexGuard<'_, Settings> {
        self.settings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Reads the settings afresh on every call, so a switch applies to the next sync.
    fn with_provider<T>(
        &self,
        run: impl FnOnce(&dyn NotebookProvider, &FileManifestStore, ProviderChoice) -> T,
    ) -> T {
        let settings = self.settings();
        let choice = settings.provider;
        let manifests = self.manifests_for(choice);
        match choice {
            ProviderChoice::Fake => run(&self.fake, &manifests, choice),
            ProviderChoice::NotebookLm => {
                let runner = ProcessRunner::new(settings.notebooklm_program());
                run(&NotebookLmProvider::new(runner), &manifests, choice)
            }
        }
    }

    fn sync(&self, root: &Path) -> Result<SyncSummary, SyncError> {
        let _guard = self
            .sync_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let built_at = chrono::Local::now().fixed_offset();
        let artifacts = project_artifacts(root);
        self.with_provider(|provider, manifests, _| {
            core_sync::sync_project(root, artifacts.as_deref(), provider, manifests, built_at)
        })
    }

    /// No sync lock: the manifest is replaced by an atomic rename, so a read never sees half of it.
    fn ask(&self, root: &Path, question: &str) -> Result<ChatAnswer, SyncError> {
        self.with_provider(|provider, manifests, _| {
            chat::ask_project(root, question, provider, manifests)
        })
    }

    /// Refuses at once while another generation runs, instead of queueing a second one.
    fn infographic(&self, root: &Path) -> Result<InfographicImage, CommandError> {
        let _generating = match self.media_lock.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return Err(CommandError::busy(
                    "Инфографика уже генерируется — дождитесь результата",
                ));
            }
        };
        let path = self.with_provider(|provider, manifests, choice| {
            media::project_infographic(root, provider, manifests, &self.media_for(choice))
        })?;
        let image = fs::read(&path).map_err(|error| {
            CommandError::internal(format!(
                "инфографика {} не прочитана: {error}",
                path.display()
            ))
        })?;
        Ok(InfographicImage {
            path: path.display().to_string(),
            data_url: format!("{PNG_DATA_URL_PREFIX}{}", STANDARD.encode(image)),
        })
    }

    fn media_supported(&self) -> bool {
        self.with_provider(|provider, _, _| provider.media().is_some())
    }

    fn media_for(&self, provider: ProviderChoice) -> MediaStore {
        MediaStore::new(self.media_root.join(provider.key()))
    }

    fn freshness(&self, root: &Path) -> Result<Freshness, SyncError> {
        let manifests = self.manifests_for(self.settings().provider);
        core_sync::notebook_freshness(root, &manifests)
    }

    fn manifests_for(&self, provider: ProviderChoice) -> FileManifestStore {
        FileManifestStore::new(self.manifest_root.join(provider.key()))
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
    NotSynced,
    Busy,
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
            SyncError::NotSynced => ErrorKind::NotSynced,
            SyncError::MediaStore(_) => ErrorKind::Internal,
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

    fn busy(message: &str) -> Self {
        Self {
            kind: ErrorKind::Busy,
            message: message.to_string(),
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
pub async fn ask(
    root: String,
    question: String,
    state: State<'_, Arc<AppState>>,
) -> Result<ChatAnswer, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.ask(Path::new(&root), &question))
        .await
        .map_err(CommandError::internal)?
        .map_err(CommandError::from)
}

#[tauri::command]
pub async fn infographic(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<InfographicImage, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.infographic(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

#[tauri::command]
pub fn media_supported(state: State<'_, Arc<AppState>>) -> bool {
    state.media_supported()
}

#[tauri::command]
pub fn get_settings(state: State<'_, Arc<AppState>>) -> Settings {
    state.settings()
}

#[tauri::command]
pub fn save_settings(
    settings: Settings,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    state.set_settings(settings)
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
    use std::fs;

    use livingdocs_core::manifest::ManifestError;
    use livingdocs_core::sync::PackageStatus;
    use serde_json::json;

    use super::*;
    use crate::settings::ProviderChoice;

    fn project_with_glossary() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("LivingDocs");
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("CONTEXT.md"),
            "# LivingDocs\n\nПакет — единица компоновки.\n",
        )
        .unwrap();
        (dir, root)
    }

    #[test]
    fn switching_providers_takes_effect_without_a_restart() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        state.sync(&root).unwrap();

        state
            .set_settings(Settings {
                provider: ProviderChoice::NotebookLm,
                notebooklm_path: Some(r"Z:\nowhere\notebooklm.exe".into()),
            })
            .unwrap();
        let error = CommandError::from(state.sync(&root).unwrap_err());
        assert_eq!(error.kind, ErrorKind::Provider);
        assert!(
            error.message.contains("notebooklm-py[browser]==0.8.6"),
            "{}",
            error.message
        );

        state.set_settings(Settings::default()).unwrap();
        let summary = state.sync(&root).unwrap();
        assert!(
            summary
                .packages
                .iter()
                .all(|p| !matches!(p.status, PackageStatus::Added { .. })),
            "the fake notebook and its manifest must survive the round trip: {summary:?}"
        );
        assert!(data.path().join("manifests").join("fake").is_dir());
    }

    #[test]
    fn asking_after_a_sync_cites_the_synced_package() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        state.sync(&root).unwrap();

        let answer = state.ask(&root, "Что такое пакет?").unwrap();

        let mut citations = serde_json::to_value(&answer.citations).unwrap();
        let built_at = citations[0]["built_at"].take();
        assert!(built_at.is_string(), "{built_at}");
        assert_eq!(
            citations,
            json!([{
                "number": 1,
                "package": "Глоссарий домена",
                "commit": "вне git",
                "built_at": null,
                "cited_text": "Пакет — единица компоновки."
            }])
        );
    }

    #[test]
    fn asking_before_any_sync_hints_to_sync_first() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());

        let error = CommandError::from(state.ask(&root, "Что такое пакет?").unwrap_err());

        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "kind": "not_synced",
                "message": "Проект ещё не синхронизирован — сначала нажмите «Синхронизировать»"
            })
        );
    }

    #[test]
    fn infographic_after_a_sync_is_kept_per_provider_and_sent_as_a_png_data_url() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        state.sync(&root).unwrap();

        let image = state.infographic(&root).unwrap();

        assert!(
            Path::new(&image.path).starts_with(data.path().join("media").join("fake")),
            "{}",
            image.path
        );
        assert!(Path::new(&image.path).is_file(), "{}", image.path);
        assert!(
            image.data_url.starts_with("data:image/png;base64,iVBOR"),
            "{}",
            &image.data_url[..40.min(image.data_url.len())]
        );
    }

    #[test]
    fn infographic_before_any_sync_hints_to_sync_first() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());

        let error = state.infographic(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::NotSynced);
        assert!(
            error.message.contains("Синхронизировать"),
            "{}",
            error.message
        );
    }

    #[test]
    fn second_infographic_while_one_is_generating_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        state.sync(&root).unwrap();
        let _generating = state.media_lock.lock().unwrap();

        let error = state.infographic(&root).unwrap_err();

        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "kind": "busy",
                "message": "Инфографика уже генерируется — дождитесь результата"
            })
        );
    }

    #[test]
    fn fake_provider_supports_media() {
        let data = tempfile::tempdir().unwrap();

        assert!(AppState::new(data.path()).media_supported());
    }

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
