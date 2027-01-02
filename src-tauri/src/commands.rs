//! Tauri commands: a thin adapter from IPC to livingdocs-core.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard, TryLockError};
use std::time::{Duration, Instant, SystemTime};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use livingdocs_core::analysis::{self, AnalysisError, AnalysisStep, Place, SavedReport};
use livingdocs_core::bounded_process::Cancel;
use livingdocs_core::chat::ChatAnswer;
use livingdocs_core::claude_code::CLAUDE_ON_PATH;
use livingdocs_core::claude_code_edit_model::{ClaudeCodeEditModel, claude_runner};
use livingdocs_core::claude_code_layer_model::{ClaudeCodeLayerModel, layers_runner};
use livingdocs_core::consent;
use livingdocs_core::consented::Consented;
use livingdocs_core::discussion::{
    self, Asked, Attachment, ChatEntry, ChatQuery, DiffBlock, Discussion, DiscussionStep,
    DocumentDraft, FileDiscussionStore, ProjectSummary,
};
use livingdocs_core::document::{self, DocumentView};
use livingdocs_core::document_edit::{self, DocumentSource, SaveOutcome};
use livingdocs_core::edits::{self, EditDecisions, EditProposal, EditsWritten};
use livingdocs_core::fake_edit_model::FakeEditModel;
use livingdocs_core::fake_layer_model::FakeLayerModel;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::feed::{self, FeedFolder, FeedItem, FeedKind};
use livingdocs_core::format_settings::{self, FormatSettings};
use livingdocs_core::git;
use livingdocs_core::keepalive::{self, KeepAliveStep};
use livingdocs_core::layer_marking::{self, LayerModel};
use livingdocs_core::layers::{self, FileLayer, FileMark, LayerCounts};
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::media::{self, KeptMedia, Leftover, MediaStore};
use livingdocs_core::mismatches::Decision as MismatchDecision;
use livingdocs_core::notebook_login::{
    CHECK_LIMIT, KEEPALIVE_LIMIT, KeepAlive, LOG_IN_LIMIT, LogIn, LoginCheck, NotebookLogin,
    RESTORE_LIMIT, Restore, login_runner,
};
use livingdocs_core::notebooklm_provider::{NotebookLmProvider, ProcessRunner};
use livingdocs_core::original_versions::{self, OriginalVersion};
use livingdocs_core::problems::{self, FileLink, FileProblems};
use livingdocs_core::project_files::{self as core_project_files, PackageFiles};
use livingdocs_core::provider::{CreationStage, MediaKind, NotebookProvider, ProviderError};
use livingdocs_core::recovering::{LoginGate, Recovering, Restorer};
use livingdocs_core::report_comparison::{self, ReportComparison};
use livingdocs_core::secrets;
use livingdocs_core::sync::{
    self as core_sync, Freshness, PackageStatus, PackageSummary, PreparedSync, SyncError,
    SyncSummary,
};
use livingdocs_core::test_project::{self, ResetError};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::auto_sync::{
    self, AutoSync, IDLE_CHECK, KnowledgeState, KnowledgeStatus, LayersMarking, Snapshot, Watcher,
};
use crate::background::{
    BackgroundOutcome, BackgroundRecord, BackgroundRun, BackgroundStore, HeadlessExit,
};
use crate::settings::{LastProjectStore, Mode, ProviderChoice, Settings, SettingsStore};
use livingdocs_core::auto_sync::{Decision, decide};
use livingdocs_core::bounded_process::BoundedRunner;
use livingdocs_core::provider::Account;

const MANIFEST_DIR: &str = "manifests";
const DISCUSSION_DIR: &str = "discussions";
const MEDIA_DIR: &str = "media";
const BACKGROUND_DIR: &str = "background";
const SYNC_LOCK_FILE: &str = "sync.lock";
/// Held by a sync without the window from its first build to its end; the window never looks at it.
const BACKGROUND_LOCK_FILE: &str = "background.lock";
/// How many times a background sync builds the packages anew because another sync came between.
const REBUILDS: usize = 2;
const TEST_PROJECT_DIR: &str = "test-project";
const NOT_IN_TEST_MODE: &str = "Тестовый проект есть только в тестовом режиме";
const ONLY_TEST_PROJECT: &str = "В тестовом режиме открыт только тестовый проект — для своих проектов выберите обычный режим: профиль внизу слева → «Режим»";
const NO_CONSENT: &str = "Отправка в Gemini Notebook не разрешена для этого проекта — разрешите её в настройках проекта: профиль внизу слева → «Проект»";
const SYNC_BUSY: &str = "Синхронизация или анализ уже идут — дождитесь итога";

#[derive(Clone, Copy)]
enum LockWait {
    Wait,
    Refuse,
}

/// How far a sync without the window goes when no file has changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The `Stop` hook, after every answer: ends without a word to the notebook.
    Changes,
    /// A person's own command: looks at the notebook all the same, and mends it if need be.
    Notebook,
}

/// What a background sync did with the packages it built.
enum Sent {
    Nothing(SyncSummary),
    Packages(SyncSummary),
}

/// Locks the file at `path`, creating it; the OS drops the lock with the file, even if its holder
/// dies.
fn lock_file(path: &Path, wait: LockWait) -> Result<fs::File, CommandError> {
    let unavailable = |error: std::io::Error| {
        CommandError::internal(format!("блокировка синхронизации недоступна: {error}"))
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(unavailable)?;
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(unavailable)?;
    match wait {
        LockWait::Wait => file.lock().map_err(unavailable)?,
        LockWait::Refuse => {
            let deadline = Instant::now() + REFUSE_GRACE;
            loop {
                match file.try_lock() {
                    Ok(()) => break,
                    Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                        std::thread::sleep(REFUSE_RETRY);
                    }
                    Err(fs::TryLockError::WouldBlock) => {
                        return Err(CommandError::busy(SYNC_BUSY));
                    }
                    Err(fs::TryLockError::Error(error)) => return Err(unavailable(error)),
                }
            }
        }
    }
    Ok(file)
}
const FAKE_IN_BACKGROUND: &str = "Фейковый провайдер работает только в окне — для фоновой синхронизации выберите Gemini Notebook";
const SETTINGS_FILE: &str = "settings.json";
const LAST_PROJECT_FILE: &str = "last-project.json";
const PNG_DATA_URL_PREFIX: &str = "data:image/png;base64,";
const MEDIA_BUSY: &str = "Медиа уже генерируется — дождитесь результата";
const NO_EDIT_MODEL_CONSENT: &str = "Отправка в Claude Code не разрешена для этого проекта — разрешите её в настройках проекта: профиль внизу слева → «Проект»";
/// How long a refusing caller (the window's own sync, an analysis) keeps trying the sync lock:
/// past a status check's instant hold, never as long as a real sync.
const REFUSE_GRACE: Duration = Duration::from_millis(300);
const REFUSE_RETRY: Duration = Duration::from_millis(10);
/// `claude --version` answers at once; a hung one must not hold the settings open.
const VERSION_TIMEOUT: Duration = Duration::from_secs(10);
const EDITS_BUSY: &str = "Модель правок уже ищет правки — дождитесь итога или отмените прогон";
const DOCUMENT_BEING_WRITTEN: &str =
    "Блокнот пишет документ — дождитесь черновика или остановите его";
const SUMMARY_BEING_MADE: &str = "Блокнот составляет сводку — дождитесь её или остановите";
const HELD_STILL: &str =
    "Идёт сброс тестового проекта или смена режима — повторите, когда они закончатся";
const ANOTHER_OPERATION: &str = "Идёт другая операция";
const TEST_PROJECT_IN_USE: &str = "Файлы тестового проекта открыты в другой программе — закройте её и повторите сброс. \
     Проект не изменился";

pub struct AppState {
    /// Lives as long as the app, so switching away and back keeps the fake notebook; it answers the
    /// analysis and the summary of the test project as prepared.
    fake: FakeProvider,
    /// The test mode's edit model, with the edits prepared for the test project.
    fake_edits: FakeEditModel,
    /// The test mode's layer model; only tests put another one in.
    fake_layers: Box<dyn LayerModel + Send + Sync>,
    /// One manifest folder per provider: a fake notebook id must never reset the real manifest.
    manifest_root: PathBuf,
    /// One discussion folder per provider: demo answers must never reach the real discussion.
    discussion_root: PathBuf,
    /// One media folder per provider, for the same reason.
    media_root: PathBuf,
    /// One folder of background sync records per provider, for the same reason.
    background_root: PathBuf,
    settings_store: SettingsStore,
    last_project: LastProjectStore,
    settings: Mutex<Settings>,
    /// One sync at a time, across processes: the window and the `Stop` hook would otherwise race
    /// on a project's manifest. A file lock, since the hook runs in a process of its own.
    sync_lock_path: PathBuf,
    background_lock_path: PathBuf,
    /// The project's media folder and the kind a generation is making, if one runs. One at a
    /// time, whatever the kind, since each spends the provider's media quota for minutes; it
    /// outlives a window reload, so the window asks here.
    generating: Mutex<Option<Generating>>,
    /// The analysis running now and the last failure of each project's; both outlive a window
    /// reload, so the window asks here. Kept in memory only: a restart forgets the failures.
    analyses: Mutex<Analyses>,
    /// Each project's last failed generation of media on each provider, until the next one of that
    /// project starts there; kept as the failures of the analyses are.
    media_failures: Mutex<HashMap<FailureKey, MediaFailure>>,
    /// Each project's last failed summary on each provider, until the next one of that project
    /// starts there; kept as the failures of the analyses are.
    summary_failures: Mutex<HashMap<FailureKey, CommandError>>,
    /// The last failed draft of each project's chats, until the next one of that chat starts or the
    /// person closes the window that told it.
    draft_failures: Mutex<HashMap<ChatKey, DraftFailure>>,
    /// The chats' questions not answered yet, so a window that did not ask them still tells of
    /// them.
    questions: Mutex<HashMap<ChatKey, ChatQuestion>>,
    /// `claude` on `PATH`; only tests point it elsewhere.
    edit_model_program: PathBuf,
    /// The edit model's run now, if one runs: one at a time, since each spends the subscription.
    editing: Mutex<Option<ClaudeRun>>,
    /// The marking of the open project's layers, if one runs. It holds neither the sync lock nor
    /// `quiet`: a switch of the mode ends it instead of waiting minutes for it.
    marking: Mutex<Option<ClaudeRun>>,
    /// The step of each project's summary or draft running now, for the window waiting on it to
    /// ask.
    discussion_steps: Mutex<HashMap<PathBuf, DiscussionStep>>,
    /// The way to stop each creation running now, by its project and what it makes; any window,
    /// a reloaded one too, stops it by asking here.
    creations: Mutex<Creations>,
    /// The draft the notebook finished for each project and chat, kept until written or
    /// forgotten: the window that asked may have moved to another chat or been reloaded since.
    finished_drafts: Mutex<HashMap<ChatKey, DocumentDraft>>,
    /// The notebook login as this app keeps it: live, or awaiting a person after a failed repair.
    login: LoginGate,
    /// When the keepalive last refreshed the login, on the wall clock.
    last_keepalive: Mutex<Option<SystemTime>>,
    /// The project open in the window, synced at once and after each quiet pause in its files.
    auto: AutoSync,
    /// Questions being answered now: each writes its chat once the answer comes, so a reset
    /// waits for them.
    asking: Mutex<usize>,
    /// Where the built-in test project is unpacked: the only project of the test mode.
    test_project: PathBuf,
    /// Lets the test mode work on any folder; only tests of other behaviour set it.
    any_folder: bool,
    /// Held shared by every operation on a project's data for its whole run, and alone by a
    /// reset or a switch of the mode: neither starts while one runs, nor one while it holds.
    quiet: RwLock<()>,
    /// One unpacking of the test project at a time: an open and a reset, or two opens (the window
    /// asks twice in development), would otherwise write into one staging folder.
    unpacking: Mutex<()>,
}

/// The app held still by a reset or a switch of the mode until this is dropped.
struct HeldStill<'a> {
    _quiet: RwLockWriteGuard<'a, ()>,
    _sync: fs::File,
}

/// An answer, and whether the project's last auto-sync failed before it was asked, so the
/// notebook may not have the latest files.
#[derive(Debug, Serialize)]
pub struct AskedAnswer {
    #[serde(flatten)]
    answer: ChatAnswer,
    knowledge_may_be_stale: bool,
}

/// The accounts the app works through, for the window to show; logging in is done in a terminal.
#[derive(Debug, Serialize)]
pub struct Accounts {
    notebook: NotebookAccount,
    claude_code: ClaudeCode,
}

/// Whether a call repairs an expired notebook login: the window's calls do; the `Stop` hook's
/// sync, which runs without a window to ask a person, and reads of the saved login do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recovery {
    Repair,
    Off,
}

/// Restores the login through the saved browser profile, as the startup screen does.
struct ProfileRestore<'a> {
    program: &'a str,
}

impl Restorer for ProfileRestore<'_> {
    fn restore(&self) -> bool {
        let runner = login_runner(self.program, RESTORE_LIMIT, Cancel::new());
        NotebookLogin::new(runner, self.program, RESTORE_LIMIT).restore() == Restore::Restored
    }
}

/// A login step's answer, or that the provider has no login (the fake one).
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Login<T> {
    Needed(T),
    NotNeeded(NoLogin),
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum NoLogin {
    NotNeeded,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum NotebookAccount {
    Known { email: String },
    Unknown,
    NotSupported,
}

#[derive(Debug, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ClaudeCode {
    Found { version: String },
    Missing,
}

/// Tells the step of a project's summary or draft and forgets it when that ends, however it ends.
struct DiscussionStepMark<'a> {
    steps: &'a Mutex<HashMap<PathBuf, DiscussionStep>>,
    project: PathBuf,
}

impl DiscussionStepMark<'_> {
    fn step(&self, step: DiscussionStep) {
        lock(self.steps).insert(self.project.clone(), step);
    }
}

impl Drop for DiscussionStepMark<'_> {
    fn drop(&mut self) {
        lock(self.steps).remove(&self.project);
    }
}

/// The project Claude Code runs for and the way to cancel it.
struct ClaudeRun {
    project: PathBuf,
    cancel: Cancel,
}

/// Clears the running edit model's run when it ends, however it ends.
struct EditingMark<'a> {
    editing: &'a Mutex<Option<ClaudeRun>>,
    cancel: Cancel,
}

impl Drop for EditingMark<'_> {
    fn drop(&mut self) {
        *lock(self.editing) = None;
    }
}

/// Clears the running marking of the layers when it ends, however it ends.
struct MarkingMark<'a> {
    marking: &'a Mutex<Option<ClaudeRun>>,
    cancel: Cancel,
}

impl Drop for MarkingMark<'_> {
    fn drop(&mut self) {
        *lock(self.marking) = None;
    }
}

/// What a creation the person may stop is making; ordered as declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreationKind {
    Media,
    Summary,
    Draft,
    Analysis,
}

/// The ways to stop the creations running now, by project and kind: a second one of the same kind,
/// refused as busy or started from another window, keeps its own beside the first.
type Creations = HashMap<(PathBuf, CreationKind), Vec<Cancel>>;

/// Forgets the way to stop its creation when it ends, however it ends, and only its own.
struct CreationMark<'a> {
    creations: &'a Mutex<Creations>,
    key: (PathBuf, CreationKind),
    cancel: Cancel,
}

impl Drop for CreationMark<'_> {
    fn drop(&mut self) {
        let mut creations = lock(self.creations);
        if let Some(cancels) = creations.get_mut(&self.key) {
            cancels.retain(|cancel| !cancel.is(&self.cancel));
            if cancels.is_empty() {
                creations.remove(&self.key);
            }
        }
    }
}

/// The marking was cancelled: its project is closed, or the mode or the consent changed.
struct MarkingCancelled;

/// Which files Claude Code is asked to mark.
#[derive(Clone, Copy)]
enum MarkingScope {
    Project,
    NewFiles,
}

fn marked_now(root: &Path) -> LayersMarking {
    let files = layers::files(root).unwrap_or_default();
    LayersMarking::Marked(LayerCounts::of(
        files.into_iter().filter_map(|file| file.layer),
    ))
}

#[derive(Default)]
struct Analyses {
    running: Option<RunningAnalysis>,
    /// Each project's last failed analysis on each provider, as `analyze` returned it, until the
    /// next one of that project starts there.
    failed: HashMap<FailureKey, CommandError>,
}

/// A provider by its key and a project by its key: as manifests and media, failures do not
/// cross providers.
type FailureKey = (&'static str, PathBuf);

/// A chat of a project at a provider: each provider numbers its chats from the start.
type ChatKey = (FailureKey, String);

/// The project an analysis runs for and the step it is at.
struct RunningAnalysis {
    project: PathBuf,
    step: AnalysisStep,
}

/// Tells the running analysis's step, keeps its failure for its project, and clears it when the
/// analysis ends, however it ends.
struct AnalysisMark<'a> {
    analyses: &'a Mutex<Analyses>,
    failure_key: FailureKey,
}

impl AnalysisMark<'_> {
    fn step(&self, step: &AnalysisStep) {
        if let Some(running) = lock(self.analyses).running.as_mut() {
            running.step = step.clone();
        }
    }

    /// An analysis the person stopped is no failure to tell.
    fn fail(&self, error: &CommandError) {
        if error.kind == ErrorKind::Cancelled {
            return;
        }
        lock(self.analyses)
            .failed
            .insert(self.failure_key.clone(), error.clone());
    }
}

impl Drop for AnalysisMark<'_> {
    fn drop(&mut self) {
        lock(self.analyses).running = None;
    }
}

/// What the window knows of a project's analysis: it runs at a step, it failed and why, or
/// neither — a successful one leaves its report file.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AnalysisState {
    Running { step: String, stage: CreationStage },
    Failed { kind: ErrorKind, message: String },
    Idle,
}

/// A running generation: the media folder of the project and provider it is for, and what it is
/// making now.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Generating {
    folder: PathBuf,
    now: GeneratingNow,
}

/// What a running generation makes and the stage it is at, as the window shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct GeneratingNow {
    kind: MediaKind,
    stage: CreationStage,
}

/// Uncounts a question being answered when it ends, however it ends.
struct AskingMark<'a>(&'a Mutex<usize>);

impl Drop for AskingMark<'_> {
    fn drop(&mut self) {
        *lock(self.0) -= 1;
    }
}

/// Ends the telling of a waiting question, unless another of the chat took its place or the chat
/// was forgotten meanwhile.
struct QuestionMark<'a> {
    questions: &'a Mutex<HashMap<ChatKey, ChatQuestion>>,
    of: ChatKey,
    at: String,
}

impl QuestionMark<'_> {
    /// Keeps why the question was refused; one stopped is no refusal to tell.
    fn refuse(&self, error: &CommandError) {
        if error.kind == ErrorKind::Cancelled {
            return;
        }
        if let Some(question) = lock(self.questions).get_mut(&self.of)
            && question.at == self.at
        {
            question.error = Some(error.clone());
        }
    }
}

impl Drop for QuestionMark<'_> {
    fn drop(&mut self) {
        let mut questions = lock(self.questions);
        if questions
            .get(&self.of)
            .is_some_and(|question| question.at == self.at && question.error.is_none())
        {
            questions.remove(&self.of);
        }
    }
}

/// Clears the running generation when it ends, however it ends.
struct GeneratingMark<'a>(&'a Mutex<Option<Generating>>);

impl GeneratingMark<'_> {
    fn stage(&self, stage: CreationStage) {
        if let Some(running) = lock(self.0).as_mut() {
            running.now.stage = stage;
        }
    }
}

impl Drop for GeneratingMark<'_> {
    fn drop(&mut self) {
        *lock(self.0) = None;
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The kept infographic: where it lies on disk, the image itself, ready for an `<img>`, and when
/// it was made (RFC 3339, local time).
#[derive(Debug, Serialize)]
pub struct InfographicImage {
    path: String,
    data_url: String,
    made_at: String,
}

/// A kept podcast or video: where it lies on disk, for the window to play through the asset
/// protocol (tens of megabytes would not fit an IPC reply), and when it was made (RFC 3339, local
/// time).
#[derive(Debug, Serialize)]
pub struct MediaFile {
    path: String,
    made_at: String,
}

/// A generation that failed: what it was making, and the error as its command returned it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MediaFailure {
    media: MediaKind,
    error: CommandError,
}

/// A document that was not drafted: the file asked for, and the error as its command returned it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DraftFailure {
    path: String,
    error: CommandError,
}

/// A question the notebook has not answered: still waiting, or refused. Told until the answer is
/// in the chat, the next question of the chat starts, or the app closes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChatQuestion {
    question: String,
    attached: Vec<Attachment>,
    /// When it was asked, as its remark in the chat tells it once answered.
    at: String,
    /// `None` while it waits.
    error: Option<CommandError>,
}

/// What the window shows on opening: the project's latest media, and what is being generated for
/// it now and at which stage, since a generation outlives a window reload.
#[derive(Debug, Serialize)]
pub struct MediaState {
    infographic: Option<InfographicImage>,
    podcast: Option<MediaFile>,
    video: Option<MediaFile>,
    generating: Option<GeneratingNow>,
}

/// Whether the project lets its files go to the real notebook; `problem` tells why a consent file
/// that is there could not be read.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ConsentState {
    allowed: bool,
    answered: bool,
    problem: Option<String>,
}

impl AppState {
    pub fn new(data_dir: &Path) -> Self {
        let settings_store = SettingsStore::new(data_dir.join(SETTINGS_FILE));
        let settings = settings_store.load();
        Self {
            fake: FakeProvider::with_prepared(&test_project::PREPARED_ANSWERS),
            fake_edits: FakeEditModel::prepared(test_project::PREPARED_EDITS),
            fake_layers: Box::new(FakeLayerModel),
            manifest_root: data_dir.join(MANIFEST_DIR),
            discussion_root: data_dir.join(DISCUSSION_DIR),
            media_root: data_dir.join(MEDIA_DIR),
            background_root: data_dir.join(BACKGROUND_DIR),
            settings_store,
            last_project: LastProjectStore::new(data_dir.join(LAST_PROJECT_FILE)),
            settings: Mutex::new(settings),
            sync_lock_path: data_dir.join(SYNC_LOCK_FILE),
            background_lock_path: data_dir.join(BACKGROUND_LOCK_FILE),
            generating: Mutex::new(None),
            analyses: Mutex::default(),
            media_failures: Mutex::default(),
            summary_failures: Mutex::default(),
            draft_failures: Mutex::default(),
            questions: Mutex::default(),
            edit_model_program: PathBuf::from(CLAUDE_ON_PATH),
            editing: Mutex::new(None),
            marking: Mutex::new(None),
            discussion_steps: Mutex::default(),
            creations: Mutex::default(),
            finished_drafts: Mutex::default(),
            login: LoginGate::new(),
            last_keepalive: Mutex::new(None),
            auto: AutoSync::default(),
            asking: Mutex::new(0),
            test_project: data_dir.join(TEST_PROJECT_DIR),
            any_folder: false,
            quiet: RwLock::new(()),
            unpacking: Mutex::new(()),
        }
    }

    /// Counts a question as being answered until the mark is dropped.
    fn mark_asking(&self) -> AskingMark<'_> {
        *lock(&self.asking) += 1;
        AskingMark(&self.asking)
    }

    /// The prepared answers fit only the test project, so on any folder the fake notebook and
    /// edit model answer as they do for every project.
    #[cfg(test)]
    pub fn with_any_folder(mut self) -> Self {
        self.any_folder = true;
        self.fake = FakeProvider::new();
        self.fake_edits = FakeEditModel::default();
        self
    }

    /// The test mode's project, unpacked on the first open; a project already there is opened as
    /// it is, edits and all, until a reset.
    pub fn open_test_project(&self) -> Result<PathBuf, CommandError> {
        self.require_test_mode()?;
        let _unpacking = lock(&self.unpacking);
        if !self.test_project.exists() {
            test_project::unpack(&self.test_project).map_err(|error| {
                CommandError::internal(format!("тестовый проект не распакован: {error}"))
            })?;
        }
        Ok(self.test_project.clone())
    }

    /// Brings the test project back as it was built in and forgets what the test mode kept of it
    /// (manifest, chats, media, background sync), so it opens as new. Refused while anything
    /// runs, since that would write into what is being removed, or while another program keeps
    /// a file of it open. The files go first: a reset that cannot bring them back leaves the
    /// project as it was, its chats and knowledge with it.
    pub fn reset_test_project(&self) -> Result<PathBuf, CommandError> {
        self.require_test_mode()?;
        let _held = self.hold_still("сбросить тестовый проект можно после неё")?;
        let _unpacking = lock(&self.unpacking);
        test_project::reset(&self.test_project).map_err(|error| match error {
            ResetError::InUse => CommandError::busy(TEST_PROJECT_IN_USE),
            ResetError::Io(error) => {
                CommandError::internal(format!("тестовый проект не сброшен: {error}"))
            }
        })?;
        if let Ok(key) = core_sync::project_key(&self.test_project) {
            self.auto.forget(&key);
            self.cancel_marking_of_closed();
            self.forget_project(ProviderChoice::Fake, &key)
                .map_err(|error| {
                    CommandError::internal(format!("данные тестового проекта не удалены: {error}"))
                })?;
        }
        Ok(self.test_project.clone())
    }

    /// What runs now and would be cut off by a switch of the mode or a reset, in words.
    pub fn running_operation(&self) -> Option<String> {
        if lock(&self.analyses).running.is_some() {
            return Some("Идёт сверка".into());
        }
        if self.sync_lock_busy() {
            return Some("Идёт синхронизация".into());
        }
        if lock(&self.generating).is_some() {
            return Some("Генерируется медиа".into());
        }
        if lock(&self.editing).is_some() {
            return Some("Модель правок ищет правки".into());
        }
        if *lock(&self.asking) > 0 {
            return Some("Блокнот отвечает на вопрос".into());
        }
        if !lock(&self.discussion_steps).is_empty() {
            return Some("Готовится сводка или документ".into());
        }
        None
    }

    fn require_test_mode(&self) -> Result<(), CommandError> {
        match self.settings().mode {
            Mode::Test => Ok(()),
            Mode::Normal => Err(CommandError::new(
                ErrorKind::Internal,
                NOT_IN_TEST_MODE.to_string(),
            )),
        }
    }

    /// The test mode never touches the person's own projects: whatever writes to a project or
    /// reads it to send is refused there for any folder but the test project.
    fn require_folder_of_mode(&self, root: &Path) -> Result<(), CommandError> {
        if self.any_folder || self.settings().mode == Mode::Normal {
            return Ok(());
        }
        let ours = fs::canonicalize(&self.test_project).ok();
        match fs::canonicalize(root) {
            Ok(asked) if Some(&asked) == ours.as_ref() => Ok(()),
            _ => Err(CommandError::new(
                ErrorKind::Internal,
                ONLY_TEST_PROJECT.to_string(),
            )),
        }
    }

    /// Removes every file a provider keeps for the project: its manifest, chats, media folder
    /// and background sync record are all named after the project's key.
    fn forget_project(&self, provider: ProviderChoice, key: &Path) -> std::io::Result<()> {
        let name = livingdocs_core::store_file::project_key_name(key);
        for root in [
            &self.manifest_root,
            &self.discussion_root,
            &self.media_root,
            &self.background_root,
        ] {
            let dir = root.join(provider.key());
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            for entry in entries {
                let entry = entry?;
                if !entry.file_name().to_string_lossy().starts_with(&name) {
                    continue;
                }
                if entry.file_type()?.is_dir() {
                    fs::remove_dir_all(entry.path())?;
                } else {
                    fs::remove_file(entry.path())?;
                }
            }
        }
        let failure_key = (provider.key(), key.to_path_buf());
        lock(&self.analyses).failed.remove(&failure_key);
        lock(&self.media_failures).remove(&failure_key);
        lock(&self.summary_failures).remove(&failure_key);
        lock(&self.draft_failures).retain(|(of, _), _| *of != failure_key);
        lock(&self.questions).retain(|(of, _), _| *of != failure_key);
        lock(&self.finished_drafts).retain(|(of, _), _| *of != failure_key);
        Ok(())
    }

    /// Opens the project without a file watcher: changes come through `project_changed`.
    #[cfg(test)]
    pub fn open_project(&self, root: &Path) -> Result<(), CommandError> {
        self.open_project_watched(root, self.reserve_opening(), None)
    }

    pub fn reserve_opening(&self) -> u64 {
        self.auto.reserve_opening()
    }

    /// Syncs the project at once, then after each quiet pause the watcher reports.
    pub fn open_project_watched(
        &self,
        root: &Path,
        opening: u64,
        watcher: Option<Watcher>,
    ) -> Result<(), CommandError> {
        self.require_folder_of_mode(root)?;
        let key = core_sync::project_key(root)?;
        self.auto.open(root, key, opening, watcher);
        self.cancel_marking_of_closed();
        Ok(())
    }

    /// Keeps the own folder the window shows for the next start, whether it is synced or not; one that
    /// could not be kept is only chosen anew then. The test project is none: for a moment after the
    /// switch to the normal mode the window still shows it.
    pub fn remember_project(&self, root: &Path) {
        let test = fs::canonicalize(&self.test_project).ok();
        let own = fs::canonicalize(root).is_ok_and(|root| root.is_dir() && Some(root) != test);
        if own && self.settings().mode == Mode::Normal {
            let _ = self.last_project.keep(root);
        }
    }

    /// The folder of the normal mode opened last, if it is still there.
    pub fn last_project(&self) -> Option<PathBuf> {
        self.last_project.load()
    }

    /// Steps the auto-sync of the open project for as long as the app runs.
    pub fn run_auto_sync(state: Arc<Self>) {
        std::thread::spawn(move || {
            loop {
                let wait = state.auto_sync_step(Instant::now());
                if !wait.is_zero() {
                    state.auto.sleep(wait);
                }
            }
        });
    }

    pub fn project_changed(&self, root: &Path, at: Instant) {
        if let Ok(key) = core_sync::project_key(root) {
            self.auto.changed(&key, at);
        }
    }

    /// One step of the open project's auto-sync: syncs when `decide` says so, waiting for a sync
    /// of another process (the `Stop` hook) to end first, and tells how long to wait before the
    /// next step. Files without a layer are marked before the sync. One whose consent was
    /// withdrawn meanwhile is still to be done: it goes on as soon as the consent is back.
    pub fn auto_sync_step(&self, now: Instant) -> Duration {
        let Some((root, key, mut watch)) = self.auto.watch() else {
            return IDLE_CHECK;
        };
        if self.require_folder_of_mode(&root).is_err() {
            return IDLE_CHECK;
        }
        watch.allowed = self.sync_allowed(&root, self.settings().provider());
        match decide(&watch, now) {
            Decision::Idle => IDLE_CHECK,
            Decision::WaitFor(left) => left.min(IDLE_CHECK),
            Decision::SyncNow => {
                if self.auto.begin(&key, now) {
                    if self.mark_layers(&root, &key, watch.just_opened).is_err() {
                        self.auto.abandon(&key);
                        return Duration::ZERO;
                    }
                    let result = self.lock_sync(LockWait::Wait).and_then(|lock| {
                        let synced = self.sync_holding_lock(&root);
                        drop(lock);
                        synced
                    });
                    let refused =
                        matches!(&result, Err(error) if error.kind == ErrorKind::NoConsent);
                    let finished_at = chrono::Local::now().fixed_offset().to_rfc3339();
                    self.auto.finish(&key, result, finished_at);
                    if refused {
                        self.auto.resync();
                    }
                }
                Duration::ZERO
            }
        }
    }

    /// Has the layers marked before a sync: of the whole project on opening it, if Claude Code has
    /// not marked it yet, else of the files that appeared since. Files asked about once are not
    /// asked about again until the person wants it. Whatever stands in the way is told to the
    /// window, and the sync goes on without it.
    fn mark_layers(
        &self,
        root: &Path,
        key: &Path,
        just_opened: bool,
    ) -> Result<(), MarkingCancelled> {
        let to_mark = match layers::unmarked(root) {
            Err(error) => {
                let reason = error.to_string();
                let told = Some(LayersMarking::NotMarked { reason });
                self.auto.layers_settled(key, told, &BTreeSet::new());
                return Ok(());
            }
            Ok(None) => (just_opened && !self.auto.layers_tried(key))
                .then(|| (MarkingScope::Project, layers::candidates(root))),
            Ok(Some(files)) => self
                .auto
                .any_not_asked_of(key, &files)
                .then_some((MarkingScope::NewFiles, files)),
        };
        let mut told = self.auto.layers(key);
        if let Some((scope, files)) = to_mark {
            told = Some(self.mark_unmarked(root, key, scope, files)?);
        }
        let waiting = layers::unmarked(root).ok().flatten();
        let told = match (told, &waiting) {
            (Some(LayersMarking::Marked(_)), Some(_)) => Some(marked_now(root)),
            (Some(LayersMarking::Marked(_)), None) => None,
            (Some(_), Some(files)) if files.is_empty() => Some(marked_now(root)),
            (told, _) => told,
        };
        self.auto
            .layers_settled(key, told, &waiting.unwrap_or_default());
        Ok(())
    }

    fn mark_unmarked(
        &self,
        root: &Path,
        key: &Path,
        scope: MarkingScope,
        files: BTreeSet<String>,
    ) -> Result<LayersMarking, MarkingCancelled> {
        let provider = self.settings().provider();
        if provider == ProviderChoice::NotebookLm {
            let consent = self.edit_model_consent(root);
            if !consent.answered {
                return Ok(LayersMarking::NeedsConsent);
            }
            if !consent.allowed {
                return Ok(LayersMarking::NotMarked {
                    reason: consent
                        .problem
                        .unwrap_or_else(|| NO_EDIT_MODEL_CONSENT.to_string()),
                });
            }
        }
        let run = self.start_marking(key);
        let changed_meanwhile = self.settings().provider() != provider
            || self.require_folder_of_mode(root).is_err()
            || (provider == ProviderChoice::NotebookLm && !self.edit_model_consent(root).allowed)
            || !self.auto.is_open(key);
        if changed_meanwhile {
            return Err(MarkingCancelled);
        }
        let propose = |model: &dyn LayerModel| match scope {
            MarkingScope::Project => layer_marking::propose(root, model),
            MarkingScope::NewFiles => layer_marking::propose_new(root, model),
        };
        let proposed = match provider {
            ProviderChoice::Fake => propose(self.fake_layers.as_ref()),
            ProviderChoice::NotebookLm => {
                let runner = layers_runner(&self.edit_model_program, run.cancel.clone());
                propose(&ClaudeCodeLayerModel::new(runner))
            }
        };
        let _stay = self.stay().map_err(|_| MarkingCancelled)?;
        let _uncancelled = lock(&self.marking);
        if run.cancel.is_cancelled() {
            return Err(MarkingCancelled);
        }
        self.auto.layers_were_asked_of(key, files);
        let kept = proposed
            .map_err(|error| error.to_string())
            .and_then(|marks| {
                let written = match scope {
                    MarkingScope::Project => layers::write_claude_code(root, &marks),
                    MarkingScope::NewFiles => layers::add_claude_code(root, &marks),
                };
                written.map_err(|error| format!("{} не записан: {error}", consent::CONSENT_FILE))
            });
        Ok(match kept {
            Ok(()) => marked_now(root),
            Err(reason) => LayersMarking::NotMarked { reason },
        })
    }

    fn start_marking(&self, project: &Path) -> MarkingMark<'_> {
        let cancel = Cancel::new();
        *lock(&self.marking) = Some(ClaudeRun {
            project: project.to_path_buf(),
            cancel: cancel.clone(),
        });
        MarkingMark {
            marking: &self.marking,
            cancel,
        }
    }

    /// Ends the marking that runs, if `ends` says so of its project. The marks are written under
    /// the same lock, so nothing is written once this returns.
    fn cancel_marking(&self, ends: impl FnOnce(&Path) -> bool) {
        if let Some(run) = lock(&self.marking).as_ref()
            && ends(&run.project)
        {
            run.cancel.cancel();
        }
    }

    fn cancel_marking_of_closed(&self) {
        self.cancel_marking(|project| !self.auto.is_open(project));
    }

    fn marking_now(&self, key: &Path) -> bool {
        lock(&self.marking)
            .as_ref()
            .is_some_and(|run| run.project == key)
    }

    /// Every file a layer may be given to, those waiting for a mark first.
    pub fn project_layers(&self, root: &Path) -> Result<Vec<FileMark>, CommandError> {
        self.require_folder_of_mode(root)?;
        layers::files(root).map_err(CommandError::internal)
    }

    /// Keeps the person's word on the layer of a file or of a folder's files, all of them or none,
    /// and has the project synced by it after the quiet period, so changes in a row cost one sync.
    /// Tells all the layers anew.
    pub fn set_files_layer(
        &self,
        root: &Path,
        paths: &[impl AsRef<str>],
        layer: FileLayer,
    ) -> Result<Vec<FileMark>, CommandError> {
        self.require_folder_of_mode(root)?;
        let _stay = self.stay()?;
        layers::set_by_person(root, paths, layer).map_err(|error| {
            CommandError::internal(format!("{} не записан: {error}", consent::CONSENT_FILE))
        })?;
        self.project_changed(root, Instant::now());
        self.project_layers(root)
    }

    /// Lets Claude Code try once more what it could not mark; a marking that runs goes on.
    pub fn mark_layers_again(&self, root: &Path) -> Result<(), CommandError> {
        self.require_folder_of_mode(root)?;
        let key = core_sync::project_key(root)?;
        if self.auto.is_open(&key) && !self.marking_now(&key) {
            self.auto.start_over();
        }
        Ok(())
    }

    /// The fake provider sends nothing anywhere; the real one only with the project's consent.
    fn sync_allowed(&self, root: &Path, provider: ProviderChoice) -> bool {
        provider == ProviderChoice::Fake || matches!(consent::read(root), Ok(true))
    }

    /// The open project's last sync, the window's or the `Stop` hook's, whichever finished last.
    fn latest_knowledge(&self, root: &Path) -> Option<Snapshot> {
        let key = core_sync::project_key(root).ok()?;
        let mut snapshot = self.auto.snapshot(&key)?;
        let Some(record) = self.last_background_sync(root) else {
            return Some(snapshot);
        };
        let finished = |at: &str| chrono::DateTime::parse_from_rfc3339(at).ok();
        let newer = match snapshot.finished_at.as_deref().and_then(finished) {
            None => true,
            Some(window) => finished(&record.finished_at).is_some_and(|hook| hook > window),
        };
        if newer {
            match record.outcome {
                BackgroundOutcome::Synced { summary } => {
                    snapshot.summary = Some(summary);
                    snapshot.error = None;
                }
                BackgroundOutcome::Failed { error } => snapshot.error = Some(error),
            }
            snapshot.finished_at = Some(record.finished_at);
        }
        Some(snapshot)
    }

    /// Only the notebook has a login: the fake provider never needs one, whatever failed before.
    fn login_needed(&self) -> bool {
        self.settings().provider() == ProviderChoice::NotebookLm && self.login.awaits_person()
    }

    pub fn knowledge_status(&self, root: &Path) -> KnowledgeStatus {
        let Some(snapshot) = self.latest_knowledge(root) else {
            return KnowledgeStatus {
                login_needed: self.login_needed(),
                ..KnowledgeStatus::idle()
            };
        };
        let marking = core_sync::project_key(root).is_ok_and(|key| self.marking_now(&key));
        let state = if marking {
            KnowledgeState::Marking
        } else if snapshot.syncing || self.sync_lock_busy() {
            KnowledgeState::Syncing
        } else if !self.sync_allowed(root, self.settings().provider()) {
            KnowledgeState::NotSent
        } else if snapshot.error.is_some() {
            KnowledgeState::Failed
        } else if snapshot.summary.is_some() {
            KnowledgeState::Fresh
        } else {
            KnowledgeState::Idle
        };
        KnowledgeStatus {
            state,
            summary: snapshot.summary,
            error: snapshot.error,
            finished_at: snapshot.finished_at,
            login_needed: self.login_needed(),
            layers: snapshot.layers,
            unmarked_files: snapshot.unmarked_files,
        }
    }

    /// Asks the notebook CLI who is signed in and `claude` for its version. Only `claude` runs
    /// within a time limit: the notebook CLI runs as for any sync, without one, and with no
    /// stdin, so it cannot wait for a login prompt.
    pub fn accounts(&self) -> Accounts {
        let notebook =
            self.with_provider(Recovery::Off, |provider, _, _| match provider.account() {
                Account::Known(email) => NotebookAccount::Known { email },
                Account::Unknown => NotebookAccount::Unknown,
                Account::NotSupported => NotebookAccount::NotSupported,
            });
        let runner = BoundedRunner::new(&self.edit_model_program, VERSION_TIMEOUT, Cancel::new());
        let claude_code = match runner.run(&["--version"], &std::env::temp_dir(), "") {
            Ok(output) if output.exit_code == Some(0) => ClaudeCode::Found {
                version: output.stdout.trim().to_string(),
            },
            _ => ClaudeCode::Missing,
        };
        Accounts {
            notebook,
            claude_code,
        }
    }

    /// Keeps the notebook login alive for as long as the app runs, minimized or not.
    pub fn run_keepalive(state: Arc<Self>) {
        std::thread::spawn(move || {
            loop {
                let wait = state.keepalive_step(SystemTime::now());
                if !wait.is_zero() {
                    std::thread::sleep(wait);
                }
            }
        });
    }

    /// One step of keeping the login alive: active only for the real provider, an open project
    /// with consent and a login not awaiting a person; while inactive it forgets its last tick, so
    /// becoming active again renews at once. The refresh runs in turn with the window's repairs,
    /// and one that finds the login expired repairs it there; other outcomes wait for the next
    /// tick. Tells how long to wait before the next step.
    pub fn keepalive_step(&self, now: SystemTime) -> Duration {
        let settings = self.settings();
        let active = settings.provider() == ProviderChoice::NotebookLm
            && !self.login.awaits_person()
            && self
                .auto
                .watch()
                .is_some_and(|(root, _, _)| self.sync_allowed(&root, settings.provider()));
        if !active {
            *lock(&self.last_keepalive) = None;
        }
        let last = *lock(&self.last_keepalive);
        match keepalive::decide(last, now, active) {
            KeepAliveStep::Wait(wait) => wait,
            KeepAliveStep::Renew => {
                let program = settings.notebooklm_program();
                self.login.renew(
                    || {
                        let runner = login_runner(program, KEEPALIVE_LIMIT, Cancel::new());
                        NotebookLogin::new(runner, program, KEEPALIVE_LIMIT).keep_alive()
                            == KeepAlive::Expired
                    },
                    &ProfileRestore { program },
                );
                *lock(&self.last_keepalive) = Some(now);
                Duration::ZERO
            }
        }
    }

    pub fn check_login(&self) -> Login<LoginCheck> {
        let checked = self.with_login(CHECK_LIMIT, |login| login.check());
        if matches!(checked, Login::Needed(LoginCheck::SignedIn { .. })) {
            self.login.set_live();
        }
        checked
    }

    pub fn restore_login(&self) -> Login<Restore> {
        let restored = self.with_login(RESTORE_LIMIT, |login| login.restore());
        if matches!(restored, Login::Needed(Restore::Restored)) {
            self.login.set_live();
        }
        restored
    }

    /// A login made by a person also resyncs the open project, which may have failed meanwhile.
    pub fn log_in_notebook(&self) -> Login<LogIn> {
        let logged_in = self.with_login(LOG_IN_LIMIT, |login| login.log_in());
        if matches!(logged_in, Login::Needed(LogIn::Done)) {
            self.login.set_live();
            self.auto.resync();
        }
        logged_in
    }

    /// The fake provider has no login, so nothing runs for it. A closed window ends the step's
    /// whole process tree: the runner keeps it in a job that dies with the app.
    fn with_login<T>(
        &self,
        limit: Duration,
        step: impl FnOnce(&NotebookLogin<BoundedRunner>) -> T,
    ) -> Login<T> {
        let settings = self.settings();
        match settings.provider() {
            ProviderChoice::Fake => Login::NotNeeded(NoLogin::NotNeeded),
            ProviderChoice::NotebookLm => {
                let program = settings.notebooklm_program();
                let runner = login_runner(program, limit, Cancel::new());
                Login::Needed(step(&NotebookLogin::new(runner, program, limit)))
            }
        }
    }

    pub fn settings(&self) -> Settings {
        self.lock_settings().clone()
    }

    /// Saved first, applied second: the app never runs on settings it could not keep. A switch
    /// of the mode is refused while anything runs, since it would carry on with the other
    /// provider's notebook and folders. Another provider or `notebooklm` starts the login over: a
    /// login that awaited a person was the old one's, and a broken one fails again on its next call.
    pub fn set_settings(&self, settings: Settings) -> Result<(), CommandError> {
        let mode_changed = settings.mode != self.settings().mode;
        let _held = if mode_changed {
            Some(self.hold_still("режим можно сменить после неё")?)
        } else {
            None
        };
        self.settings_store
            .save(&settings)
            .map_err(|error| CommandError::internal(format!("настройки не сохранены: {error}")))?;
        let path_changed = {
            let mut current = self.lock_settings();
            let changed = current.notebooklm_path != settings.notebooklm_path;
            *current = settings;
            changed
        };
        if mode_changed || path_changed {
            self.login.set_live();
        }
        if mode_changed {
            self.cancel_marking(|_| true);
            self.auto.start_over();
        } else if path_changed {
            self.auto.resync();
        }
        Ok(())
    }

    /// Refuses while anything runs and holds the app still until the caller is done: no question,
    /// summary, draft, edit run or media starts (`stay` refuses them), and no sync either (the
    /// window's own, the auto-sync's, the `Stop` hook's), the sync lock being held. `then` says
    /// what may follow once the running thing ends. Taking `quiet` first closes the gap between
    /// the check and the hold: an operation holds it shared for its whole run.
    fn hold_still(&self, then: &str) -> Result<HeldStill<'_>, CommandError> {
        let busy = |running: Option<String>| {
            let running = running.unwrap_or_else(|| ANOTHER_OPERATION.to_string());
            CommandError::busy(&format!("{running} — {then}"))
        };
        let quiet = match self.quiet.try_write() {
            Ok(quiet) => quiet,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return Err(busy(self.running_operation())),
        };
        if let Some(running) = self.running_operation() {
            return Err(busy(Some(running)));
        }
        let sync = self
            .lock_sync(LockWait::Refuse)
            .map_err(|error| match error.kind {
                ErrorKind::Busy => busy(Some("Идёт синхронизация".into())),
                _ => error,
            })?;
        Ok(HeldStill {
            _quiet: quiet,
            _sync: sync,
        })
    }

    /// Lets an operation that reads or writes the project's data run, holding `quiet` shared
    /// until it ends; refused at once while a reset or a switch of the mode holds the app still.
    fn stay(&self) -> Result<RwLockReadGuard<'_, ()>, CommandError> {
        match self.quiet.try_read() {
            Ok(guard) => Ok(guard),
            Err(TryLockError::Poisoned(poisoned)) => Ok(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => Err(CommandError::busy(HELD_STILL)),
        }
    }

    fn lock_settings(&self) -> std::sync::MutexGuard<'_, Settings> {
        lock(&self.settings)
    }

    /// Reads the settings afresh on every call, so a switch applies to the next sync. With
    /// `Recovery::Repair` the real provider repairs an expired login and repeats the call once.
    fn with_provider<T>(
        &self,
        recovery: Recovery,
        run: impl FnOnce(&dyn NotebookProvider, &FileManifestStore, ProviderChoice) -> T,
    ) -> T {
        self.with_provider_stopped_by(recovery, &Cancel::new(), None, run)
    }

    /// As `with_provider`, every call of the real CLI ending at once when `cancel` is set, and
    /// each source sent only with the consent `sender` has at that moment; a run that names no
    /// sender sends none. The fake notebook answers at once and sends nothing anywhere: there is
    /// nothing of it to stop.
    fn with_provider_stopped_by<T>(
        &self,
        recovery: Recovery,
        cancel: &Cancel,
        sender: Option<&Path>,
        run: impl FnOnce(&dyn NotebookProvider, &FileManifestStore, ProviderChoice) -> T,
    ) -> T {
        let settings = self.settings();
        let choice = settings.provider();
        let manifests = self.manifests_for(choice);
        match choice {
            ProviderChoice::Fake => run(&self.fake, &manifests, choice),
            ProviderChoice::NotebookLm => {
                let program = settings.notebooklm_program();
                let provider = NotebookLmProvider::new(
                    ProcessRunner::new(program).with_cancel(cancel.clone()),
                );
                let consent = || match sender {
                    Some(root) => self
                        .require_consent(root, choice)
                        .map_err(|error| error.message),
                    None => Err(NO_CONSENT.to_string()),
                };
                let provider = Consented::new(&provider, &consent);
                match recovery {
                    Recovery::Off => run(&provider, &manifests, choice),
                    Recovery::Repair => {
                        let restorer = ProfileRestore { program };
                        let repairing = Recovering::new(&provider, &self.login, &restorer);
                        run(&repairing, &manifests, choice)
                    }
                }
            }
        }
    }

    /// The window refuses at once while another sync runs, rather than freeze its button behind
    /// a `Stop`-hook sync that may take minutes.
    fn sync(&self, root: &Path) -> Result<SyncSummary, CommandError> {
        self.require_folder_of_mode(root)?;
        let _lock = self.lock_sync(LockWait::Refuse)?;
        self.sync_holding_lock(root)
    }

    pub fn consent(&self, root: &Path) -> ConsentState {
        consent_state(consent::read_answer(root))
    }

    #[cfg(test)]
    pub fn set_consent(&self, root: &Path, allowed: bool) -> Result<ConsentState, CommandError> {
        self.set_consent_with(root, allowed, false)
    }

    /// `replace_damaged` is the person's yes to replacing a damaged settings file, which holds
    /// the layers too; without it a consent over such a file is `SettingsDamaged`. A consent
    /// withdrawn ends what asks the notebook of the project; a sync, maybe of another process,
    /// finds it out by itself before its next package.
    pub fn set_consent_with(
        &self,
        root: &Path,
        allowed: bool,
        replace_damaged: bool,
    ) -> Result<ConsentState, CommandError> {
        self.require_folder_of_mode(root)?;
        write_consent(root, || {
            if replace_damaged {
                consent::write_over_damaged(root, allowed)
            } else {
                consent::write(root, allowed)
            }
        })?;
        if !allowed {
            self.stop_asking(root);
        }
        Ok(self.consent(root))
    }

    /// The one gate every sync with the real provider passes — the window, the `Stop` hook — and
    /// it stands before the provider is asked for anything, so nothing leaves without consent.
    /// `provider` is the very choice the sync runs with, never a second reading of the settings.
    /// The fake provider sends nothing anywhere. A folder that is not there has no consent to
    /// read, so the gate refuses it itself rather than let it through.
    fn require_consent(&self, root: &Path, provider: ProviderChoice) -> Result<(), CommandError> {
        if provider != ProviderChoice::NotebookLm {
            return Ok(());
        }
        if !root.is_dir() {
            return Err(SyncError::RootNotFound(root.to_path_buf()).into());
        }
        let consent = self.consent(root);
        if consent.allowed {
            return Ok(());
        }
        Err(CommandError::new(
            ErrorKind::NoConsent,
            consent.problem.unwrap_or_else(|| NO_CONSENT.to_string()),
        ))
    }

    /// Checks the folder against the mode again: a sync that waited for the lock may find the
    /// mode switched meanwhile.
    fn sync_holding_lock(&self, root: &Path) -> Result<SyncSummary, CommandError> {
        self.require_folder_of_mode(root)?;
        let built_at = chrono::Local::now().fixed_offset();
        self.with_provider_stopped_by(
            Recovery::Repair,
            &Cancel::new(),
            Some(root),
            |provider, manifests, choice| {
                self.require_consent(root, choice)?;
                core_sync::sync_project(root, provider, manifests, built_at)
                    .map_err(CommandError::from)
            },
        )
    }

    /// One sync at a time across processes.
    fn lock_sync(&self, wait: LockWait) -> Result<fs::File, CommandError> {
        lock_file(&self.sync_lock_path, wait)
    }

    /// Takes the lock for an instant, to tell whether anyone holds it; never refuses anyone for
    /// long, since a refusing caller retries through `REFUSE_GRACE`.
    fn sync_lock_busy(&self) -> bool {
        let Ok(file) = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&self.sync_lock_path)
        else {
            return false;
        };
        matches!(file.try_lock(), Err(fs::TryLockError::WouldBlock))
    }

    /// A sync without the window, for the `Stop` hook or a person in a console: never uses the fake
    /// provider (its notebook lives only in the window's memory). The packages are built before
    /// the sync lock is taken, since the window holds its buttons while it is. A wait for the lock,
    /// or another sync ended meanwhile, makes them be built anew, again without the lock; after
    /// `REBUILDS` of that the last sync keeps the lock throughout. One such sync at a time builds,
    /// so answers in quick succession do not build the project side by side.
    pub fn sync_in_background(&self, root: &Path, reach: Reach) -> BackgroundRun {
        let _turn = lock_file(&self.background_lock_path, LockWait::Wait);
        for _ in 0..=REBUILDS {
            let built = self.prepare_background(root);
            if let Some(run) = self.sync_what_was_built(root, reach, built) {
                return run;
            }
        }
        let lock = self.lock_sync(LockWait::Wait);
        let built = lock
            .as_ref()
            .map_err(CommandError::clone)
            .and_then(|_| self.prepare_background(root));
        self.finish_built(root, reach, built)
    }

    /// `None` when what was built may no longer answer to the project or the notebook: the lock
    /// had to be waited for, or another sync has written the manifest since. Even a word that
    /// there is nothing to send is then not to be believed: a file may have changed meanwhile.
    fn sync_what_was_built(
        &self,
        root: &Path,
        reach: Reach,
        built: Result<PreparedSync, CommandError>,
    ) -> Option<BackgroundRun> {
        let lock = match self.lock_sync(LockWait::Refuse) {
            Err(error) if error.kind == ErrorKind::Busy => match self.lock_sync(LockWait::Wait) {
                Ok(_) => return None,
                unavailable => unavailable,
            },
            lock => lock,
        };
        let manifests = self.manifests_for(ProviderChoice::NotebookLm);
        let current = lock
            .as_ref()
            .map_err(CommandError::clone)
            .and(built)
            .and_then(|built| Ok(built.is_current(&manifests)?.then_some(built)));
        current
            .transpose()
            .map(|built| self.finish_built(root, reach, built))
    }

    /// Sends what was built, or ends without a word to the notebook when `reach` allows it and
    /// there is nothing to send; the last record then stays. The caller holds the sync lock until
    /// the record is written, so records land in the order the syncs ran.
    fn finish_built(
        &self,
        root: &Path,
        reach: Reach,
        built: Result<PreparedSync, CommandError>,
    ) -> BackgroundRun {
        let sent = built.and_then(|built| {
            self.require_background(root)?;
            self.with_provider_stopped_by(
                Recovery::Off,
                &Cancel::new(),
                Some(root),
                |provider, manifests, _| {
                    if reach == Reach::Changes
                        && !self.last_background_sync_failed(root)
                        && let Some(summary) = built.nothing_to_send(manifests)?
                    {
                        return Ok(Sent::Nothing(summary));
                    }
                    Ok(Sent::Packages(built.send(provider, manifests)?))
                },
            )
        });
        match sent {
            Ok(Sent::Nothing(summary)) => {
                let (exit, report) = background_outcome(root, &summary);
                BackgroundRun { exit, report }
            }
            Ok(Sent::Packages(summary)) => self.finish_background(root, Ok(summary)),
            Err(error) => self.finish_background(root, Err(error)),
        }
    }

    fn prepare_background(&self, root: &Path) -> Result<PreparedSync, CommandError> {
        let provider = self.require_background(root)?;
        let built_at = chrono::Local::now().fixed_offset();
        core_sync::prepare_sync(root, &self.manifests_for(provider), built_at)
            .map_err(CommandError::from)
    }

    /// Whether the project may go to the notebook now. The settings are read from the disk again:
    /// the window may switch the mode while this process builds the packages.
    fn require_background(&self, root: &Path) -> Result<ProviderChoice, CommandError> {
        *self.lock_settings() = self.settings_store.load();
        let provider = self.settings().provider();
        if provider == ProviderChoice::Fake {
            return Err(CommandError::provider(FAKE_IN_BACKGROUND));
        }
        self.require_folder_of_mode(root)?;
        self.require_consent(root, provider)?;
        Ok(provider)
    }

    fn last_background_sync_failed(&self, root: &Path) -> bool {
        self.last_background_sync(root)
            .is_some_and(|record| matches!(record.outcome, BackgroundOutcome::Failed { .. }))
    }

    /// Without a canonical root (the folder is gone) there is nowhere to file a record.
    fn finish_background(
        &self,
        root: &Path,
        result: Result<SyncSummary, CommandError>,
    ) -> BackgroundRun {
        let (exit, mut report) = match &result {
            Ok(summary) => background_outcome(root, summary),
            Err(error) => (
                HeadlessExit::NotSynced,
                error.shareable_message().to_string(),
            ),
        };
        if let Ok(key) = core_sync::project_key(root) {
            let record = BackgroundRecord {
                root: root.display().to_string(),
                finished_at: chrono::Local::now().fixed_offset().to_rfc3339(),
                outcome: match result {
                    Ok(summary) => BackgroundOutcome::Synced { summary },
                    Err(error) => BackgroundOutcome::Failed { error },
                },
            };
            if let Err(error) = self.background_store().save(&key, &record) {
                report.push_str(&format!("; итог для окна не записан: {error}"));
            }
        }
        BackgroundRun { exit, report }
    }

    pub fn last_background_sync(&self, root: &Path) -> Option<BackgroundRecord> {
        let key = core_sync::project_key(root).ok()?;
        self.background_store().load(&key)
    }

    fn background_store(&self) -> BackgroundStore {
        BackgroundStore::new(self.background_root.join(self.settings().provider().key()))
    }

    /// Holds the sync lock from its sync to the last answer, so the notebook cannot change
    /// between its questions: the window is refused at once, the `Stop` hook waits. The consent
    /// gate stands before anything is sent, as for any sync, and is passed again at every step
    /// once that step is marked: withdrawn at the sync, the consent left it to end by itself. Its
    /// step is kept for `analysis_state` until it ends, and its failure after that. A refusal
    /// before it starts is no failure of the project: «busy» comes while an analysis runs, maybe
    /// this very one.
    fn analyze(&self, root: &Path) -> Result<SavedReport, CommandError> {
        self.require_folder_of_mode(root)?;
        let _lock = self.lock_sync(LockWait::Refuse)?;
        self.require_folder_of_mode(root)?;
        let started_at = chrono::Local::now().fixed_offset();
        let creation = self.start_creation(core_sync::project_key(root)?, CreationKind::Analysis);
        self.with_provider_stopped_by(
            Recovery::Repair,
            &creation.cancel,
            Some(root),
            |provider, manifests, choice| {
                self.require_consent(root, choice)?;
                let mark = self.start_analysis(core_sync::project_key(root)?);
                let mut refusal = None;
                analysis::analyze_project(root, provider, manifests, started_at, &mut |step| {
                    mark.step(step);
                    if let Err(refused) = self.require_consent(root, choice) {
                        creation.cancel.cancel();
                        refusal = Some(refused);
                    }
                })
                .map_err(|failure| {
                    let stopped = CommandError::from(failure);
                    let error = creation_error(match refusal {
                        Some(refused) if stopped.kind == ErrorKind::Cancelled => refused,
                        _ => stopped,
                    });
                    mark.fail(&error);
                    error
                })
            },
        )
    }

    /// Only one can run, since it holds the sync lock all along; it forgets the project's last
    /// failure on the provider chosen now.
    fn start_analysis(&self, key: PathBuf) -> AnalysisMark<'_> {
        let failure_key = self.failure_key(key.clone());
        let mut analyses = lock(&self.analyses);
        analyses.failed.remove(&failure_key);
        analyses.running = Some(RunningAnalysis {
            project: key,
            step: AnalysisStep::Syncing,
        });
        AnalysisMark {
            analyses: &self.analyses,
            failure_key,
        }
    }

    fn failure_key(&self, project: PathBuf) -> FailureKey {
        (self.settings().provider().key(), project)
    }

    fn analysis_state(&self, root: &Path) -> AnalysisState {
        let Ok(key) = core_sync::project_key(root) else {
            return AnalysisState::Idle;
        };
        let failure_key = self.failure_key(key.clone());
        let analyses = lock(&self.analyses);
        match (&analyses.running, analyses.failed.get(&failure_key)) {
            (Some(running), _) if running.project == key => AnalysisState::Running {
                step: running.step.to_string(),
                stage: running.step.stage(),
            },
            (_, Some(error)) => AnalysisState::Failed {
                kind: error.kind,
                message: error.message.clone(),
            },
            _ => AnalysisState::Idle,
        }
    }

    fn discussion(&self, root: &Path, chat: &str) -> Result<Discussion, CommandError> {
        let discussions = self.discussions_for(self.settings().provider());
        discussion::read_discussion(root, &discussions.chat(chat)).map_err(CommandError::from)
    }

    fn chats(
        &self,
        root: &Path,
        text: &str,
        archived: bool,
    ) -> Result<Vec<ChatEntry>, CommandError> {
        let discussions = self.discussions_for(self.settings().provider());
        discussion::list_chats(root, &discussions, &ChatQuery { text, archived })
            .map_err(CommandError::from)
    }

    fn create_chat(&self, root: &Path) -> Result<ChatEntry, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let at = chrono::Local::now().fixed_offset();
        let discussions = self.discussions_for(self.settings().provider());
        discussion::create_chat(root, &discussions, at).map_err(CommandError::from)
    }

    fn rename_chat(&self, root: &Path, chat: &str, title: &str) -> Result<(), CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let discussions = self.discussions_for(self.settings().provider());
        discussion::rename_chat(root, &discussions, chat, title).map_err(CommandError::from)
    }

    fn archive_chat(&self, root: &Path, chat: &str, archived: bool) -> Result<(), CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let discussions = self.discussions_for(self.settings().provider());
        discussion::archive_chat(root, &discussions, chat, archived).map_err(CommandError::from)
    }

    fn delete_chat(&self, root: &Path, chat: &str) -> Result<(), CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let discussions = self.discussions_for(self.settings().provider());
        discussion::delete_chat(root, &discussions, chat).map_err(CommandError::from)?;
        let failure_key = self.failure_key(core_sync::project_key(root)?);
        lock(&self.questions).remove(&(failure_key, chat.to_string()));
        Ok(())
    }

    fn start_chats_over(&self, root: &Path) -> Result<String, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let discussions = self.discussions_for(self.settings().provider());
        let kept = discussion::start_chats_over(root, &discussions).map_err(CommandError::from)?;
        // The new chats are numbered from the start: what is kept for an old one is not theirs.
        let failure_key = self.failure_key(core_sync::project_key(root)?);
        lock(&self.draft_failures).retain(|(of, _), _| *of != failure_key);
        lock(&self.questions).retain(|(of, _), _| *of != failure_key);
        lock(&self.finished_drafts).retain(|(of, _), _| *of != failure_key);
        Ok(kept.display().to_string())
    }

    /// No sync lock: the manifest is replaced by an atomic rename, so a read never sees half of it.
    /// No consent: a question carries none of the project's files.
    /// Waits for a running sync (the window's or the `Stop` hook's) to end, so the answer rests
    /// on the latest files, but holds no lock while the notebook answers. An analysis of this
    /// window also holds the lock, for minutes, and is not waited for: its sync is done by the
    /// time it asks the notebook. A failed sync does not hold the question: its answer is marked.
    fn ask_in_discussion<'q>(
        &self,
        root: &Path,
        chat: &str,
        asked: impl Into<Asked<'q>>,
    ) -> Result<AskedAnswer, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let _asking = self.mark_asking();
        let asked = asked.into();
        let at = chrono::Local::now().fixed_offset();
        // Told until this returns: by then the answer is in the chat or the refusal is kept.
        let told = core_sync::project_key(root).ok().map(|key| {
            let question = ChatQuestion {
                question: asked.question.to_string(),
                attached: asked.attached.clone(),
                at: at.to_rfc3339(),
                error: None,
            };
            self.mark_question((self.failure_key(key), chat.to_string()), question)
        });
        self.answer_in_discussion(root, chat, asked, at)
            .inspect_err(|error| {
                if let Some(told) = &told {
                    told.refuse(error);
                }
            })
    }

    fn answer_in_discussion(
        &self,
        root: &Path,
        chat: &str,
        asked: Asked<'_>,
        at: chrono::DateTime<chrono::FixedOffset>,
    ) -> Result<AskedAnswer, CommandError> {
        if lock(&self.analyses).running.is_none() {
            drop(self.lock_sync(LockWait::Wait)?);
        }
        let knowledge_may_be_stale = self
            .latest_knowledge(root)
            .is_some_and(|latest| latest.error.is_some());
        let answer = self
            .with_provider(Recovery::Repair, |provider, manifests, choice| {
                let discussions = self.discussions_for(choice);
                discussion::ask_in_discussion(
                    root,
                    asked.clone(),
                    provider,
                    manifests,
                    &discussions.chat(chat),
                    at,
                )
            })
            .map_err(CommandError::from)?;
        Ok(AskedAnswer {
            answer,
            knowledge_may_be_stale,
        })
    }

    /// The chat's question at the current provider that is waiting or was refused; `None` once it is
    /// answered, so whoever sees it gone finds the answer in the chat.
    fn chat_question(&self, root: &Path, chat: &str) -> Option<ChatQuestion> {
        let key = core_sync::project_key(root).ok()?;
        lock(&self.questions)
            .get(&(self.failure_key(key), chat.to_string()))
            .cloned()
    }

    /// Tells the question as waiting until the mark ends, in place of the chat's last one.
    fn mark_question(&self, of: ChatKey, question: ChatQuestion) -> QuestionMark<'_> {
        let at = question.at.clone();
        lock(&self.questions).insert(of.clone(), question);
        QuestionMark {
            questions: &self.questions,
            of,
            at,
        }
    }

    /// Writes the chat only and sends nothing, so it needs no consent.
    fn keep_decisions(
        &self,
        root: &Path,
        chat: &str,
        decisions: Vec<MismatchDecision>,
    ) -> Result<(), CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let at = chrono::Local::now().fixed_offset();
        let discussions = self.discussions_for(self.settings().provider());
        discussion::keep_decisions(root, decisions, &discussions.chat(chat), at)
            .map_err(CommandError::from)
    }

    /// `chat` is the one open in the window, whose decisions are shown with the report.
    fn compare_report(
        &self,
        root: &Path,
        path: &str,
        chat: Option<&str>,
    ) -> Result<ReportComparison, CommandError> {
        let discussions = self.discussions_for(self.settings().provider());
        match chat {
            Some(chat) => {
                report_comparison::compare_report_in_chat(root, path, &discussions.chat(chat))
            }
            None => report_comparison::compare_report(root, path),
        }
        .map_err(CommandError::from)
    }

    /// Sends the discussion and the document's text, so it passes the consent gate before the
    /// provider is asked anything; no sync lock, as for a question. Its step is kept for
    /// `discussion_step` until it ends.
    fn draft_document(
        &self,
        root: &Path,
        chat: &str,
        path: &str,
    ) -> Result<DocumentDraft, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let key = core_sync::project_key(root)?;
        let creation = self.start_over_materials(key.clone(), CreationKind::Draft)?;
        let failure_key = self.failure_key(key.clone());
        lock(&self.draft_failures).remove(&(failure_key.clone(), chat.to_string()));
        let draft = self
            .with_provider_stopped_by(
                Recovery::Repair,
                &creation.cancel,
                Some(root),
                |provider, manifests, choice| {
                    self.require_consent(root, choice)?;
                    let discussions = self.discussions_for(choice);
                    let mark = self.mark_discussion_step(core_sync::project_key(root)?);
                    discussion::draft_document(
                        root,
                        path,
                        provider,
                        manifests,
                        &discussions.chat(chat),
                        &mut |step| mark.step(step),
                    )
                    .map_err(creation_error)
                },
            )
            .inspect_err(|error| {
                let of = failure_key.clone();
                self.keep_draft_failure(of, chat, path, &creation.cancel, error);
            })?;
        lock(&self.finished_drafts).insert((failure_key, chat.to_string()), draft.clone());
        Ok(draft)
    }

    /// Sends the latest mismatch report, so it passes the consent gate before the provider is
    /// asked anything; no sync lock, as for a question. Its step is kept for `discussion_step`
    /// until it ends.
    fn summarize_project(&self, root: &Path) -> Result<ProjectSummary, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let at = chrono::Local::now().fixed_offset();
        let key = core_sync::project_key(root)?;
        let creation = self.start_over_materials(key.clone(), CreationKind::Summary)?;
        let failure_key = self.failure_key(key);
        lock(&self.summary_failures).remove(&failure_key);
        self.with_provider_stopped_by(
            Recovery::Repair,
            &creation.cancel,
            Some(root),
            |provider, manifests, choice| {
                self.require_consent(root, choice)?;
                let mark = self.mark_discussion_step(core_sync::project_key(root)?);
                discussion::summarize_project(root, provider, manifests, at, &mut |step| {
                    mark.step(step)
                })
                .map_err(creation_error)
            },
        )
        .inspect_err(|error| {
            self.keep_summary_failure(failure_key, &creation.cancel, error);
        })
    }

    /// Why the project's last summary at the current provider failed, until the next one starts.
    fn summary_failure(&self, root: &Path) -> Option<CommandError> {
        let key = core_sync::project_key(root).ok()?;
        lock(&self.summary_failures)
            .get(&self.failure_key(key))
            .cloned()
    }

    /// Kept while the summary still counts as running, so a window that sees it end finds this.
    fn keep_summary_failure(&self, of: FailureKey, cancel: &Cancel, error: &CommandError) {
        self.unless_stopped(cancel, error, || {
            lock(&self.summary_failures).insert(of, error.clone());
        });
    }

    /// Why the chat's last draft at the current provider failed, until the next one starts or the
    /// person closes the window telling it.
    fn draft_failure(&self, root: &Path, chat: &str) -> Option<DraftFailure> {
        let key = core_sync::project_key(root).ok()?;
        lock(&self.draft_failures)
            .get(&(self.failure_key(key), chat.to_string()))
            .cloned()
    }

    /// Kept while the draft still counts as running, as a summary's failure is.
    fn keep_draft_failure(
        &self,
        of: FailureKey,
        chat: &str,
        path: &str,
        cancel: &Cancel,
        error: &CommandError,
    ) {
        self.unless_stopped(cancel, error, || {
            let failure = DraftFailure {
                path: path.to_string(),
                error: error.clone(),
            };
            lock(&self.draft_failures).insert((of, chat.to_string()), failure);
        });
    }

    /// One the person stopped is no failure to tell, however it ended: the next one may have started
    /// already. The lock on the creations keeps a stop, and so that next one, out until it is kept.
    fn unless_stopped(&self, cancel: &Cancel, error: &CommandError, keep: impl FnOnce()) {
        let _no_stop_meanwhile = lock(&self.creations);
        if error.kind != ErrorKind::Cancelled && !cancel.is_cancelled() {
            keep();
        }
    }

    /// A creation starts with a way to stop it of its own, kept beside any other of the project
    /// and kind running now.
    fn start_creation(&self, project: PathBuf, kind: CreationKind) -> CreationMark<'_> {
        self.keep_creation(&mut lock(&self.creations), project, kind)
    }

    /// A summary or a document starts while neither goes on for the project: each replaces the
    /// discussion materials the questions of the other stand on. A stopped one asks nothing more,
    /// so it holds nobody while it unwinds.
    fn start_over_materials(
        &self,
        project: PathBuf,
        kind: CreationKind,
    ) -> Result<CreationMark<'_>, CommandError> {
        let mut creations = lock(&self.creations);
        for (other, told) in [
            (CreationKind::Draft, DOCUMENT_BEING_WRITTEN),
            (CreationKind::Summary, SUMMARY_BEING_MADE),
        ] {
            let goes_on = creations
                .get(&(project.clone(), other))
                .is_some_and(|cancels| cancels.iter().any(|cancel| !cancel.is_cancelled()));
            if goes_on {
                return Err(CommandError::busy(told));
            }
        }
        Ok(self.keep_creation(&mut creations, project, kind))
    }

    fn keep_creation(
        &self,
        creations: &mut Creations,
        project: PathBuf,
        kind: CreationKind,
    ) -> CreationMark<'_> {
        let cancel = Cancel::new();
        creations
            .entry((project.clone(), kind))
            .or_default()
            .push(cancel.clone());
        CreationMark {
            creations: &self.creations,
            key: (project, kind),
            cancel,
        }
    }

    /// Stops every creation of `kind` running for the project now; none running, nothing happens.
    fn cancel_creation(&self, root: &Path, kind: CreationKind) {
        let Ok(key) = core_sync::project_key(root) else {
            return;
        };
        for cancel in lock(&self.creations)
            .get(&(key, kind))
            .into_iter()
            .flatten()
        {
            cancel.cancel();
        }
    }

    /// Stops what asks the notebook of the project, whose consent is withdrawn: at once, but for
    /// an analysis still at its sync. Cut short there, it could leave two versions of a package
    /// in the notebook; it stops by itself once the package under way is there.
    fn stop_asking(&self, root: &Path) {
        self.cancel_creation(root, CreationKind::Summary);
        self.cancel_creation(root, CreationKind::Draft);
        let syncing = core_sync::project_key(root).is_ok_and(|key| {
            lock(&self.analyses)
                .running
                .as_ref()
                .is_some_and(|running| {
                    running.project == key && running.step == AnalysisStep::Syncing
                })
        });
        if !syncing {
            self.cancel_creation(root, CreationKind::Analysis);
        }
    }

    /// The kinds of creation running for the project now, in their declared order.
    fn creations_running(&self, root: &Path) -> Vec<CreationKind> {
        let Ok(key) = core_sync::project_key(root) else {
            return Vec::new();
        };
        let mut kinds: Vec<CreationKind> = lock(&self.creations)
            .keys()
            .filter(|(project, _)| *project == key)
            .map(|(_, kind)| *kind)
            .collect();
        kinds.sort();
        kinds
    }

    /// The draft the notebook finished for this chat, kept until written or forgotten, so a window
    /// opened since still shows it.
    fn finished_draft(&self, root: &Path, chat: &str) -> Option<DocumentDraft> {
        let key = core_sync::project_key(root).ok()?;
        lock(&self.finished_drafts)
            .get(&(self.failure_key(key), chat.to_string()))
            .cloned()
    }

    /// The person closed the finished draft without writing it, or the window telling why there is
    /// none.
    fn forget_draft(&self, root: &Path, chat: &str) {
        if let Ok(key) = core_sync::project_key(root) {
            let of = (self.failure_key(key), chat.to_string());
            lock(&self.draft_failures).remove(&of);
            lock(&self.finished_drafts).remove(&of);
        }
    }

    fn mark_discussion_step(&self, project: PathBuf) -> DiscussionStepMark<'_> {
        DiscussionStepMark {
            steps: &self.discussion_steps,
            project,
        }
    }

    fn discussion_step(&self, root: &Path) -> Option<DiscussionStep> {
        let key = core_sync::project_key(root).ok()?;
        lock(&self.discussion_steps).get(&key).copied()
    }

    /// Sends nothing, so it needs no consent.
    fn write_draft(
        &self,
        root: &Path,
        chat: &str,
        draft: &DocumentDraft,
    ) -> Result<(), CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let at = chrono::Local::now().fixed_offset();
        let discussions = self.discussions_for(self.settings().provider());
        discussion::write_draft(root, draft, &discussions.chat(chat), at)
            .map_err(CommandError::from)?;
        self.forget_draft(root, chat);
        Ok(())
    }

    /// The fake edit model sends nothing anywhere, so it needs no consent. The real one sends the
    /// mirror to Anthropic, so its own consent is asked before `claude` is started, and the
    /// notebook's neither stands in for it nor is needed. The consent is read again once the run
    /// is marked: withdrawn before that, it found no run to end. One run at a time, cancelled by
    /// `cancel_edits` or with the consent. Reads and writes nothing a sync does, so no sync lock.
    fn propose_edits(&self, root: &Path, chat: &str) -> Result<EditProposal, CommandError> {
        self.propose(root, chat, None)
    }

    /// As `propose_edits`, from a task typed on a chip of the chat: the task is kept as the
    /// chat's next remark only once consent and the one-run guard have let the run go on, so a
    /// refusal leaves the chat as it was.
    fn propose_task_edits(
        &self,
        root: &Path,
        chat: &str,
        task: &str,
    ) -> Result<EditProposal, CommandError> {
        self.propose(root, chat, Some(task))
    }

    fn propose(
        &self,
        root: &Path,
        chat: &str,
        task: Option<&str>,
    ) -> Result<EditProposal, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let choice = self.settings().provider();
        let manifests = self.manifests_for(choice);
        let store = self.discussions_for(choice);
        let discussions = store.chat(chat);
        let keep_task = || match task {
            Some(task) => discussion::keep_task(
                root,
                task,
                &discussions,
                chrono::Local::now().fixed_offset(),
            ),
            None => Ok(()),
        };
        let proposal = match choice {
            ProviderChoice::Fake => keep_task().and_then(|()| {
                edits::propose_edits(root, &self.fake_edits, &manifests, &discussions)
            }),
            ProviderChoice::NotebookLm => {
                self.require_edit_model_consent(root)?;
                let running = self.start_editing(core_sync::project_key(root)?)?;
                self.require_edit_model_consent(root)?;
                let runner = claude_runner(&self.edit_model_program, running.cancel.clone());
                let model = ClaudeCodeEditModel::new(runner);
                keep_task()
                    .and_then(|()| edits::propose_edits(root, &model, &manifests, &discussions))
            }
        };
        proposal.map_err(CommandError::from)
    }

    /// Writes files of the project and the discussion only and sends nothing, so it needs no
    /// consent; reads and writes nothing a sync does, so no sync lock.
    fn write_edits(
        &self,
        root: &Path,
        chat: &str,
        proposal: &EditProposal,
        accepted: &[u32],
        rejected: &[u32],
    ) -> Result<EditsWritten, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let at = chrono::Local::now().fixed_offset();
        let choice = self.settings().provider();
        let decisions = EditDecisions {
            accepted: accepted.to_vec(),
            rejected: rejected.to_vec(),
        };
        edits::write_accepted(
            root,
            proposal,
            &decisions,
            &self.manifests_for(choice),
            &self.discussions_for(choice).chat(chat),
            at,
        )
        .map_err(CommandError::from)
    }

    /// Points the real edit model at another program than `claude` on `PATH`.
    #[cfg(test)]
    pub fn with_edit_model_program(mut self, program: impl Into<PathBuf>) -> Self {
        self.edit_model_program = program.into();
        self
    }

    /// Puts another layer model in place of the test mode's.
    #[cfg(test)]
    pub fn with_layer_model(mut self, model: impl LayerModel + Send + Sync + 'static) -> Self {
        self.fake_layers = Box::new(model);
        self
    }

    /// As the notebook's consent, but its own mark.
    pub fn edit_model_consent(&self, root: &Path) -> ConsentState {
        consent_state(consent::read_edit_model_answer(root))
    }

    #[cfg(test)]
    pub fn set_edit_model_consent(
        &self,
        root: &Path,
        allowed: bool,
    ) -> Result<ConsentState, CommandError> {
        self.set_edit_model_consent_with(root, allowed, false)
    }

    /// A consent given has the open project's layers marked, if they are not yet, and the project
    /// synced again; one withdrawn ends the marking and the edits that run. `replace_damaged` as
    /// for the notebook's consent.
    pub fn set_edit_model_consent_with(
        &self,
        root: &Path,
        allowed: bool,
        replace_damaged: bool,
    ) -> Result<ConsentState, CommandError> {
        self.require_folder_of_mode(root)?;
        write_consent(root, || {
            if replace_damaged {
                consent::write_edit_model_over_damaged(root, allowed)
            } else {
                consent::write_edit_model(root, allowed)
            }
        })?;
        let key = core_sync::project_key(root)?;
        if !allowed {
            self.cancel_marking(|project| project == key);
            self.cancel_edits(root);
        } else if self.auto.is_open(&key) && layers_wait_for_claude_code(root) {
            self.auto.start_over();
        }
        Ok(self.edit_model_consent(root))
    }

    fn require_edit_model_consent(&self, root: &Path) -> Result<(), CommandError> {
        if !root.is_dir() {
            return Err(SyncError::RootNotFound(root.to_path_buf()).into());
        }
        let consent = self.edit_model_consent(root);
        if consent.allowed {
            return Ok(());
        }
        Err(CommandError::new(
            ErrorKind::NoConsent,
            consent
                .problem
                .unwrap_or_else(|| NO_EDIT_MODEL_CONSENT.to_string()),
        ))
    }

    /// Refuses at once while another run of the edit model goes on, whatever its project.
    fn start_editing(&self, project: PathBuf) -> Result<EditingMark<'_>, CommandError> {
        let mut editing = lock(&self.editing);
        if editing.is_some() {
            return Err(CommandError::busy(EDITS_BUSY));
        }
        let cancel = Cancel::new();
        *editing = Some(ClaudeRun {
            project,
            cancel: cancel.clone(),
        });
        Ok(EditingMark {
            editing: &self.editing,
            cancel,
        })
    }

    /// Ends the run of this project, if one goes on; anything else is left alone.
    fn cancel_edits(&self, root: &Path) {
        let Ok(key) = core_sync::project_key(root) else {
            return;
        };
        if let Some(running) = lock(&self.editing).as_ref()
            && running.project == key
        {
            running.cancel.cancel();
        }
    }

    /// Reads the project only, so it needs no consent.
    fn draftable_documents(&self, root: &Path) -> Result<Vec<String>, CommandError> {
        let manifests = self.manifests_for(self.settings().provider());
        discussion::draftable_documents(root, &manifests).map_err(CommandError::from)
    }

    fn discussions_for(&self, provider: ProviderChoice) -> FileDiscussionStore {
        FileDiscussionStore::new(self.discussion_root.join(provider.key()))
    }

    fn infographic(&self, root: &Path) -> Result<InfographicImage, CommandError> {
        let kept = self.generate(root, MediaKind::Infographic)?;
        infographic_image(&kept).map_err(|error| {
            CommandError::internal(format!(
                "инфографика {} не прочитана: {error}",
                kept.path.display()
            ))
        })
    }

    fn podcast(&self, root: &Path) -> Result<MediaFile, CommandError> {
        self.generate(root, MediaKind::Podcast)
            .map(|kept| media_file(&kept))
    }

    fn video(&self, root: &Path) -> Result<MediaFile, CommandError> {
        self.generate(root, MediaKind::Video)
            .map(|kept| media_file(&kept))
    }

    /// Refuses at once while another generation of any kind runs, instead of queueing one more.
    fn generate(&self, root: &Path, kind: MediaKind) -> Result<KeptMedia, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let key = core_sync::project_key(root)?;
        let creation = self.start_creation(key.clone(), CreationKind::Media);
        let generated = self.with_provider_stopped_by(
            Recovery::Repair,
            &creation.cancel,
            None,
            |provider, manifests, choice| {
                let media = self.media_for(choice);
                let generating = self.start_generating(media.dir(&key), kind)?;
                let failure_key = (choice.key(), key.clone());
                lock(&self.media_failures).remove(&failure_key);
                let at = chrono::Local::now().fixed_offset();
                let path = match media::project_media(
                    root,
                    kind,
                    provider,
                    manifests,
                    &media,
                    at,
                    &mut |stage| generating.stage(stage),
                ) {
                    Err(SyncError::Provider(ProviderError::Cancelled { started })) => {
                        return Ok(Err(started));
                    }
                    made => made.map_err(CommandError::from).inspect_err(|error| {
                        self.keep_media_failure(failure_key, kind, error);
                    })?,
                };
                let kept = media.list(&key).into_iter().find(|kept| kept.path == path);
                Ok::<_, CommandError>(Ok((path, kept)))
            },
        )?;
        let (path, kept) = match generated {
            Ok(made) => made,
            Err(started) => {
                drop(creation);
                let leftover = self.with_provider(Recovery::Repair, |provider, manifests, _| {
                    media::discard_leftover(root, provider, manifests, started.as_ref())
                });
                return Err(cancelled_media(kind, &leftover));
            }
        };
        kept.ok_or_else(|| {
            CommandError::internal(format!(
                "медиа {} не найдено после генерации",
                path.display()
            ))
        })
    }

    /// Reads only what is kept on disk: no provider call, no quota spent. A folder that is gone
    /// or a file that cannot be read leaves the panel empty rather than failing it.
    fn media_state(&self, root: &Path) -> MediaState {
        let Ok(key) = core_sync::project_key(root) else {
            return MediaState {
                infographic: None,
                podcast: None,
                video: None,
                generating: None,
            };
        };
        let media = self.media_for(self.settings().provider());
        let generating = self.media_generating(root);
        let infographic = media
            .kept(&key, MediaKind::Infographic)
            .and_then(|kept| infographic_image(&kept).ok());
        let podcast = media
            .kept(&key, MediaKind::Podcast)
            .map(|kept| media_file(&kept));
        let video = media
            .kept(&key, MediaKind::Video)
            .map(|kept| media_file(&kept));
        MediaState {
            infographic,
            podcast,
            video,
            generating,
        }
    }

    /// What is generated for the project at the current provider now, from memory only: cheap
    /// enough for the window to ask each second.
    fn media_generating(&self, root: &Path) -> Option<GeneratingNow> {
        let key = core_sync::project_key(root).ok()?;
        let folder = self.media_for(self.settings().provider()).dir(&key);
        lock(&self.generating)
            .as_ref()
            .filter(|running| running.folder == folder)
            .map(|running| running.now)
    }

    /// Why the project's last generation at the current provider failed, until the next one starts:
    /// a window reloaded meanwhile did not hear it from its own command.
    fn media_failure(&self, root: &Path) -> Option<MediaFailure> {
        let key = core_sync::project_key(root).ok()?;
        lock(&self.media_failures)
            .get(&self.failure_key(key))
            .cloned()
    }

    /// Kept while the generation still counts as running, so a window that sees it end finds this. One
    /// the person stopped is no failure to tell.
    fn keep_media_failure(&self, of: FailureKey, media: MediaKind, error: &CommandError) {
        if error.kind == ErrorKind::Cancelled {
            return;
        }
        let error = error.clone();
        lock(&self.media_failures).insert(of, MediaFailure { media, error });
    }

    fn start_generating(
        &self,
        folder: PathBuf,
        kind: MediaKind,
    ) -> Result<GeneratingMark<'_>, CommandError> {
        let mut generating = lock(&self.generating);
        if generating.is_some() {
            return Err(CommandError::busy(MEDIA_BUSY));
        }
        *generating = Some(Generating {
            folder,
            now: GeneratingNow {
                kind,
                stage: CreationStage::Sending,
            },
        });
        Ok(GeneratingMark(&self.generating))
    }

    /// Reads only what is on disk, so it needs no consent and spends nothing.
    fn project_feed(&self, root: &Path) -> Result<Vec<FeedItem>, CommandError> {
        let choice = self.settings().provider();
        feed::project_feed(root, &self.media_for(choice), &self.discussions_for(choice))
            .map_err(CommandError::from)
    }

    fn delete_feed_item(
        &self,
        root: &Path,
        kind: FeedKind,
        path: &str,
    ) -> Result<(), CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let choice = self.settings().provider();
        feed::delete_feed_item(
            root,
            &self.media_for(choice),
            &self.discussions_for(choice),
            kind,
            path,
        )
        .map_err(CommandError::from)
    }

    fn rename_feed_item(
        &self,
        root: &Path,
        kind: FeedKind,
        path: &str,
        name: &str,
    ) -> Result<String, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        let choice = self.settings().provider();
        let every: Vec<FileDiscussionStore> = ProviderChoice::ALL
            .into_iter()
            .map(|provider| self.discussions_for(provider))
            .collect();
        let every_chats: Vec<&FileDiscussionStore> = every.iter().collect();
        feed::rename_feed_item(
            root,
            &self.media_for(choice),
            &self.discussions_for(choice),
            &every_chats,
            kind,
            path,
            name,
        )
        .map_err(CommandError::from)
    }

    /// Reads only what is on disk, like the feed itself.
    fn feed_folder(
        &self,
        root: &Path,
        kind: FeedKind,
        path: &str,
    ) -> Result<FeedFolder, CommandError> {
        let choice = self.settings().provider();
        feed::feed_folder(
            root,
            &self.media_for(choice),
            &self.discussions_for(choice),
            kind,
            path,
        )
        .map_err(CommandError::from)
    }

    fn media_supported(&self) -> bool {
        self.with_provider(Recovery::Off, |provider, _, _| provider.media().is_some())
    }

    fn media_for(&self, provider: ProviderChoice) -> MediaStore {
        MediaStore::new(self.media_root.join(provider.key()))
    }

    fn open_file(&self, root: &Path, path: &str) -> Result<DocumentView, SyncError> {
        document::open_file(root, path)
    }

    /// The file whole, as it lies, for the window to edit: the window is local, so nothing is cut
    /// out as a secret, and a save must not write cut lines back.
    fn document_source(&self, root: &Path, path: &str) -> Result<DocumentSource, CommandError> {
        document_edit::read_source(root, path).map_err(CommandError::from)
    }

    fn document_changes(
        &self,
        root: &Path,
        path: &str,
        text: &str,
    ) -> Result<Vec<DiffBlock>, CommandError> {
        document_edit::document_changes(root, path, text).map_err(CommandError::from)
    }

    /// Writes to the project, so it waits for no reset and keeps to the test project in the test
    /// mode, like a draft's write. Neither commits nor syncs: watching the files picks it up.
    fn save_document(
        &self,
        root: &Path,
        path: &str,
        text: &str,
        base: &str,
    ) -> Result<SaveOutcome, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        document_edit::save_document(root, path, text, base).map_err(CommandError::from)
    }

    /// Writes to the project like a save.
    fn restore_version(
        &self,
        root: &Path,
        path: &str,
        version: &str,
        base: &str,
    ) -> Result<SaveOutcome, CommandError> {
        let _stay = self.stay()?;
        self.require_folder_of_mode(root)?;
        document_edit::restore_version(root, path, version, base).map_err(CommandError::from)
    }

    fn open_citation(
        &self,
        root: &Path,
        package: &str,
        path: Option<&str>,
        page: Option<u32>,
        cited_text: &str,
    ) -> Result<DocumentView, SyncError> {
        match path {
            Some(path) => document::open_citation_at(root, package, path, page, cited_text),
            None => document::open_citation(root, package, cited_text),
        }
    }

    /// Marked against the current provider's manifest, like the freshness check.
    fn project_files(&self, root: &Path) -> Result<Vec<PackageFiles>, SyncError> {
        let manifests = self.manifests_for(self.settings().provider());
        core_project_files::project_files(root, &manifests)
    }

    fn freshness(&self, root: &Path) -> Result<Freshness, SyncError> {
        let manifests = self.manifests_for(self.settings().provider());
        core_sync::notebook_freshness(root, &manifests)
    }

    fn manifests_for(&self, provider: ProviderChoice) -> FileManifestStore {
        FileManifestStore::new(self.manifest_root.join(provider.key()))
    }
}

/// "Проект LivingDocs: пакетов 5, с ошибкой 1", the skipped and warning counts when there are
/// any, then a line per note the window's summary shows, in package order. Only a failed
/// package makes the exit code partial.
fn background_report(summary: &SyncSummary) -> (HeadlessExit, String) {
    let count = |wanted: fn(&PackageStatus) -> bool| {
        summary
            .packages
            .iter()
            .filter(|package| wanted(&package.status))
            .count()
    };
    let failed = count(|status| matches!(status, PackageStatus::Failed { .. }));
    let skipped = count(|status| matches!(status, PackageStatus::Skipped { .. }));
    let warnings: usize = summary
        .packages
        .iter()
        .map(|package| package.warnings.len())
        .sum();
    let exit = if failed == 0 {
        HeadlessExit::Synced
    } else {
        HeadlessExit::PartlySynced
    };
    let mut headline = format!(
        "Проект {}: пакетов {}, с ошибкой {failed}",
        summary.project,
        summary.packages.len()
    );
    if skipped > 0 {
        headline.push_str(&format!(", пропущено {skipped}"));
    }
    if warnings > 0 {
        headline.push_str(&format!(", предупреждений {warnings}"));
    }
    let lines: Vec<String> = std::iter::once(headline)
        .chain(summary.packages.iter().flat_map(attention_lines))
        .collect();
    (exit, lines.join("\n"))
}

/// The report of a sync of `root`, with the files it left waiting for a layer.
fn background_outcome(root: &Path, summary: &SyncSummary) -> (HeadlessExit, String) {
    let (exit, mut report) = background_report(summary);
    if let Some(line) = unmarked_line(root) {
        report.push('\n');
        report.push_str(&line);
    }
    (exit, report)
}

/// How many files the report names before it only counts the rest.
const MAX_NAMED_UNMARKED: usize = 10;

/// A sync without the window never runs Claude Code, so it names the files it left waiting.
fn unmarked_line(root: &Path) -> Option<String> {
    let files = layers::unmarked(root).ok().flatten()?;
    if files.is_empty() {
        return None;
    }
    let named: Vec<&str> = files
        .iter()
        .take(MAX_NAMED_UNMARKED)
        .map(String::as_str)
        .collect();
    let mut line = format!(
        "Не размечено файлов: {} — в блокнот не отправлены, слои им определит окно LivingDocs: {}",
        files.len(),
        named.join(", ")
    );
    if files.len() > named.len() {
        line.push_str(&format!(" и ещё {}", files.len() - named.len()));
    }
    Some(line)
}

/// Whether a run of Claude Code would have anything to mark.
fn layers_wait_for_claude_code(root: &Path) -> bool {
    match layers::unmarked(root) {
        Ok(None) => true,
        Ok(Some(files)) => !files.is_empty(),
        Err(_) => false,
    }
}

/// The window's `attentionNotes` for one package: its reason, then a warning per left-out file.
fn attention_lines(package: &PackageSummary) -> impl Iterator<Item = String> + '_ {
    let reason = match &package.status {
        PackageStatus::Removed { reason } => Some(format!("удалён: {reason}")),
        PackageStatus::Skipped { reason } => Some(format!("пропущен: {reason}")),
        PackageStatus::Failed { reason } => Some(format!("ошибка: {reason}")),
        PackageStatus::Added { .. }
        | PackageStatus::Replaced { .. }
        | PackageStatus::Unchanged { .. } => None,
    };
    let warnings = package
        .warnings
        .iter()
        .map(|warning| format!("предупреждение: {warning}"));
    reason
        .into_iter()
        .chain(warnings)
        .map(move |note| format!("{} — {note}", package.name))
}

/// A consent file that cannot be read counts as a refusal, with the reason to show; it counts as
/// answered, so the window shows the problem instead of asking over it.
fn consent_state(read: Result<Option<bool>, consent::ConsentError>) -> ConsentState {
    match read {
        Ok(answer) => ConsentState {
            allowed: answer == Some(true),
            answered: answer.is_some(),
            problem: None,
        },
        Err(error) => ConsentState {
            allowed: false,
            answered: true,
            problem: Some(format!("{error} — отправка не разрешена")),
        },
    }
}

/// Never creates the folder: a mistyped path must not leave a consent file behind.
fn write_consent(
    root: &Path,
    write: impl FnOnce() -> Result<(), consent::WriteError>,
) -> Result<(), CommandError> {
    if !root.is_dir() {
        return Err(SyncError::RootNotFound(root.to_path_buf()).into());
    }
    write().map_err(|error| match error {
        consent::WriteError::Damaged(_) => {
            CommandError::new(ErrorKind::SettingsDamaged, error.to_string())
        }
        consent::WriteError::Io(error) => {
            CommandError::internal(format!("{} не записан: {error}", consent::CONSENT_FILE))
        }
    })
}

fn infographic_image(kept: &KeptMedia) -> std::io::Result<InfographicImage> {
    let image = fs::read(&kept.path)?;
    Ok(InfographicImage {
        path: kept.path.display().to_string(),
        data_url: format!("{PNG_DATA_URL_PREFIX}{}", STANDARD.encode(image)),
        made_at: local_rfc3339(kept.made_at),
    })
}

fn media_file(kept: &KeptMedia) -> MediaFile {
    MediaFile {
        path: kept.path.display().to_string(),
        made_at: local_rfc3339(kept.made_at),
    }
}

fn local_rfc3339(time: std::time::SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(time)
        .fixed_offset()
        .to_rfc3339()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    RootNotFound,
    Provider,
    Manifest,
    NotSynced,
    Busy,
    NoConsent,
    /// A document the discussion may not draft or write there, or not now.
    Refused,
    /// The edit model is missing, signed out, timed out, cancelled or answered badly.
    EditModel,
    /// The notebook login expired and could not be repaired without a person.
    LoginRequired,
    /// The person stopped the creation: not a failure, the window says it was stopped.
    Cancelled,
    /// A consent was not written over a damaged settings file: the window asks before replacing it.
    SettingsDamaged,
    Internal,
}

const CANCELLED: &str = "Создание отменено";

impl CommandError {
    fn cancelled(message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Cancelled,
            message: message.into(),
            redacted: None,
        }
    }
}

/// What the window says of media the person stopped, by what it left in the notebook.
fn cancelled_media(kind: MediaKind, leftover: &Leftover) -> CommandError {
    let (name, accusative, it, left, begun) = match kind {
        MediaKind::Infographic => ("инфографика", "инфографику", "её", "осталась", "начатая"),
        MediaKind::Podcast => ("подкаст", "подкаст", "его", "остался", "начатый"),
        MediaKind::Video => ("видео", "видео", "его", "осталось", "начатое"),
    };
    CommandError::cancelled(match leftover {
        Leftover::Discarded => CANCELLED.to_string(),
        Leftover::KeptReady => format!("{CANCELLED}, {name} {left} в блокноте"),
        Leftover::Unknown => format!(
            "{CANCELLED}. Если блокнот успел начать {accusative}, удалите {it} в Gemini Notebook"
        ),
        Leftover::NotDiscarded(reason) => format!(
            "{CANCELLED}, но в блокноте {left} {begun} {name} — удалите {it} в Gemini Notebook \
             ({reason})"
        ),
    })
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandError {
    kind: ErrorKind,
    message: String,
    /// Stands in for `message` where personal data must not go (the hook's stderr); neither sent
    /// to the window nor saved.
    #[serde(skip)]
    redacted: Option<String>,
}

impl From<SyncError> for CommandError {
    fn from(error: SyncError) -> Self {
        let error = match error {
            SyncError::Provider(ProviderError::Cancelled { .. })
            | SyncError::NotGenerated(ProviderError::Cancelled { .. }) => {
                return Self::cancelled(CANCELLED);
            }
            SyncError::Provider(ProviderError::NotAllowed(reason)) => {
                return Self::new(ErrorKind::NoConsent, reason);
            }
            other => other,
        };
        let kind = match error {
            SyncError::RootNotFound(_) => ErrorKind::RootNotFound,
            SyncError::Provider(ProviderError::AuthRequired)
            | SyncError::NotGenerated(ProviderError::AuthRequired) => ErrorKind::LoginRequired,
            SyncError::Provider(_)
            | SyncError::NotGenerated(_)
            | SyncError::OtherAccount { .. }
            | SyncError::AccountUnknown
            | SyncError::NotebookAccessDenied => ErrorKind::Provider,
            SyncError::Manifest(_) => ErrorKind::Manifest,
            SyncError::NotSynced => ErrorKind::NotSynced,
            SyncError::Refused(_) | SyncError::DraftNotComposed(_) => ErrorKind::Refused,
            SyncError::EditModel(_) => ErrorKind::EditModel,
            SyncError::Discussion(_)
            | SyncError::DocumentNotWritten { .. }
            | SyncError::MediaStore(_)
            | SyncError::NotInNotebook(_)
            | SyncError::ReportNotSaved(_)
            | SyncError::SummaryNotSaved(_)
            | SyncError::ReportUnreadable { .. }
            | SyncError::MirrorNotBuilt(_) => ErrorKind::Internal,
        };
        Self {
            kind,
            message: error.to_string(),
            redacted: error.without_personal_data().map(str::to_string),
        }
    }
}

/// Of the kind of its cause, worded with the step it stopped at.
impl From<AnalysisError> for CommandError {
    fn from(failure: AnalysisError) -> Self {
        let message = failure.to_string();
        let error = Self::from(failure.error);
        if matches!(error.kind, ErrorKind::Cancelled | ErrorKind::NoConsent) {
            return error;
        }
        Self { message, ..error }
    }
}

/// How a creation under way failed; one whose consent was withdrawn meanwhile was stopped by the
/// person, as by «Отменить». A consent that cannot be read is told as it is: nobody withdrew it.
fn creation_error(failure: impl Into<CommandError>) -> CommandError {
    let error = failure.into();
    if error.kind == ErrorKind::NoConsent && error.message == NO_CONSENT {
        return CommandError::cancelled(CANCELLED);
    }
    error
}

impl CommandError {
    fn new(kind: ErrorKind, message: String) -> Self {
        Self {
            kind,
            message,
            redacted: None,
        }
    }

    pub(crate) fn internal(error: impl std::fmt::Display) -> Self {
        Self::new(ErrorKind::Internal, format!("Внутренняя ошибка: {error}"))
    }

    fn provider(message: &str) -> Self {
        Self::new(ErrorKind::Provider, message.to_string())
    }

    fn busy(message: &str) -> Self {
        Self::new(ErrorKind::Busy, message.to_string())
    }

    /// The message as output the app does not keep to itself may carry it.
    fn shareable_message(&self) -> &str {
        self.redacted.as_deref().unwrap_or(&self.message)
    }
}

/// The test mode's project, unpacked on its first open.
#[tauri::command]
pub async fn open_test_project(state: State<'_, Arc<AppState>>) -> Result<String, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.open_test_project())
        .await
        .map_err(CommandError::internal)?
        .map(|root| root.display().to_string())
}

/// The test project as it was built in, without the chats, media and manifest kept of it.
#[tauri::command]
pub async fn reset_test_project(state: State<'_, Arc<AppState>>) -> Result<String, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.reset_test_project())
        .await
        .map_err(CommandError::internal)?
        .map(|root| root.display().to_string())
}

/// What runs now, in words, for the window to hold the mode and the reset until it ends.
#[tauri::command]
pub async fn running_operation(
    state: State<'_, Arc<AppState>>,
) -> Result<Option<String>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.running_operation())
        .await
        .map_err(CommandError::internal)
}

#[tauri::command]
pub async fn default_project_root(state: State<'_, Arc<AppState>>) -> Result<Option<String>, ()> {
    let state = Arc::clone(&state);
    let root = tauri::async_runtime::spawn_blocking(move || {
        state.last_project().or_else(|| {
            let cwd = std::env::current_dir().ok()?;
            git::toplevel(&cwd)
        })
    })
    .await
    .ok()
    .flatten();
    Ok(root.map(|root| root.display().to_string()))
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
}

#[tauri::command]
pub async fn analyze(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<SavedReport, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.analyze(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

/// Whether this project's analysis runs and at which step, or failed and why: it outlives a
/// window reload.
#[tauri::command]
pub async fn analysis_state(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<AnalysisState, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.analysis_state(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

/// One chat of the project on the current provider, for the window to show on opening it.
#[tauri::command]
pub async fn discussion(
    root: String,
    chat: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Discussion, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.discussion(Path::new(&root), &chat))
        .await
        .map_err(CommandError::internal)?
}

/// The project's chats on the current provider that `text` finds, active or archived, newest
/// last remark first.
#[tauri::command]
pub async fn chats(
    root: String,
    text: String,
    archived: bool,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<ChatEntry>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.chats(Path::new(&root), &text, archived))
        .await
        .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn create_chat(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<ChatEntry, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.create_chat(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn rename_chat(
    root: String,
    chat: String,
    title: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.rename_chat(Path::new(&root), &chat, &title))
        .await
        .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn archive_chat(
    root: String,
    chat: String,
    archived: bool,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.archive_chat(Path::new(&root), &chat, archived)
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn delete_chat(
    root: String,
    chat: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.delete_chat(Path::new(&root), &chat))
        .await
        .map_err(CommandError::internal)?
}

/// Sets the project's damaged record of chats aside and starts an empty one; the path where the
/// damaged one is kept.
#[tauri::command]
pub async fn start_chats_over(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<String, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.start_chats_over(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

/// The window's one way to ask the notebook: the answer, kept in the chat.
#[tauri::command]
pub async fn ask_in_discussion(
    root: String,
    chat: String,
    question: String,
    attached: Vec<Attachment>,
    state: State<'_, Arc<AppState>>,
) -> Result<AskedAnswer, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let asked = Asked {
            question: &question,
            attached,
        };
        state.ask_in_discussion(Path::new(&root), &chat, asked)
    })
    .await
    .map_err(CommandError::internal)?
}

/// The chat's question still waiting or refused, so a window that did not ask it tells of it.
#[tauri::command]
pub async fn chat_question(
    root: String,
    chat: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<ChatQuestion>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.chat_question(Path::new(&root), &chat))
        .await
        .map_err(CommandError::internal)
}

/// The step of this project's summary or draft running now, `null` while none runs; the window
/// asks it while it waits for either.
#[tauri::command]
pub async fn discussion_step(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<DiscussionStep>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.discussion_step(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

/// The notebook's summary of the project, saved as its file.
#[tauri::command]
pub async fn summarize_project(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<ProjectSummary, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.summarize_project(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

/// The notebook's draft of a document at `path` from the chat, for the window to show before
/// writing it.
#[tauri::command]
pub async fn draft_document(
    root: String,
    chat: String,
    path: String,
    state: State<'_, Arc<AppState>>,
) -> Result<DocumentDraft, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.draft_document(Path::new(&root), &chat, &path)
    })
    .await
    .map_err(CommandError::internal)?
}

/// The Markdown files a draft may rewrite, for the window to offer beside a new path.
#[tauri::command]
pub async fn draftable_documents(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<String>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.draftable_documents(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

/// The edit model's edits of the project from the chat, checked, for the window to list.
#[tauri::command]
pub async fn propose_edits(
    root: String,
    chat: String,
    state: State<'_, Arc<AppState>>,
) -> Result<EditProposal, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.propose_edits(Path::new(&root), &chat))
        .await
        .map_err(CommandError::internal)?
}

/// The edit model's edits of the project from a task typed on a chip of the chat, the task kept
/// in the chat first.
#[tauri::command]
pub async fn propose_task_edits(
    root: String,
    chat: String,
    task: String,
    state: State<'_, Arc<AppState>>,
) -> Result<EditProposal, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.propose_task_edits(Path::new(&root), &chat, &task)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Ends the edit model's run for this project, if one goes on; its `propose_edits` then fails as
/// cancelled.
#[tauri::command]
pub async fn cancel_edits(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.cancel_edits(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

/// Stops the creation of `kind` running for this project, if one goes on; the command that runs
/// it then fails as cancelled.
#[tauri::command]
pub async fn cancel_creation(
    root: String,
    kind: CreationKind,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.cancel_creation(Path::new(&root), kind))
        .await
        .map_err(CommandError::internal)
}

/// The draft the notebook finished for this chat and nobody wrote or closed yet, if any.
#[tauri::command]
pub async fn finished_draft(
    root: String,
    chat: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<DocumentDraft>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.finished_draft(Path::new(&root), &chat))
        .await
        .map_err(CommandError::internal)
}

/// Forgets the finished draft of this chat, or why there is none: the person closed it.
#[tauri::command]
pub async fn forget_draft(
    root: String,
    chat: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.forget_draft(Path::new(&root), &chat))
        .await
        .map_err(CommandError::internal)
}

/// Why the project's last summary failed, for a window opened or reloaded since.
#[tauri::command]
pub async fn summary_failure(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<CommandError>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.summary_failure(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

/// Why this chat's last draft failed, for a window opened or reloaded since.
#[tauri::command]
pub async fn draft_failure(
    root: String,
    chat: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<DraftFailure>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.draft_failure(Path::new(&root), &chat))
        .await
        .map_err(CommandError::internal)
}

/// The kinds of creation running for this project now, so a window opened since picks them up.
#[tauri::command]
pub async fn creations_running(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<CreationKind>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.creations_running(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

/// Writes the accepted edits of the proposal the window was shown, the numbers of the rejected
/// named beside them, and keeps the outcome in the chat.
#[tauri::command]
pub async fn write_edits(
    root: String,
    chat: String,
    proposal: EditProposal,
    accepted: Vec<u32>,
    rejected: Vec<u32>,
    state: State<'_, Arc<AppState>>,
) -> Result<EditsWritten, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.write_edits(Path::new(&root), &chat, &proposal, &accepted, &rejected)
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn write_draft(
    root: String,
    chat: String,
    draft: DocumentDraft,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.write_draft(Path::new(&root), &chat, &draft))
        .await
        .map_err(CommandError::internal)?
}

/// The project's files that differ from git's HEAD, for the tree's «Изменены».
#[tauri::command]
pub async fn changed_files(root: String) -> Result<Vec<String>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || git::uncommitted_files(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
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
pub async fn podcast(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<MediaFile, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.podcast(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn video(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<MediaFile, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.video(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn media_state(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<MediaState, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.media_state(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

/// What is generated for the project now and at which stage, without reading any media file.
/// Why the project's last generation failed, for a window opened or reloaded since.
#[tauri::command]
pub async fn media_failure(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<MediaFailure>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.media_failure(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

#[tauri::command]
pub async fn media_generating(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<GeneratingNow>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.media_generating(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

/// Everything made in the project, newest first, read anew from disk.
#[tauri::command]
pub async fn project_feed(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<FeedItem>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.project_feed(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

/// The folder a thing of the feed lies in, with its files and their sizes.
#[tauri::command]
pub async fn feed_folder(
    root: String,
    kind: FeedKind,
    path: String,
    state: State<'_, Arc<AppState>>,
) -> Result<FeedFolder, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.feed_folder(Path::new(&root), kind, &path))
        .await
        .map_err(CommandError::internal)?
}

/// Deletes one thing of the feed: media from the app's data, a report, a summary or a document
/// from the project.
#[tauri::command]
pub async fn delete_feed_item(
    root: String,
    kind: FeedKind,
    path: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.delete_feed_item(Path::new(&root), kind, &path)
    })
    .await
    .map_err(CommandError::internal)?
}

/// Renames the file of one thing of the feed and returns its new path; the chats naming it follow.
#[tauri::command]
pub async fn rename_feed_item(
    root: String,
    kind: FeedKind,
    path: String,
    name: String,
    state: State<'_, Arc<AppState>>,
) -> Result<String, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.rename_feed_item(Path::new(&root), kind, &path, &name)
    })
    .await
    .map_err(CommandError::internal)?
}

/// A summary of the feed, whole; a report is shown by `compare_report`.
#[tauri::command]
pub async fn open_created(
    root: String,
    kind: FeedKind,
    path: String,
) -> Result<DocumentView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || feed::open_created(Path::new(&root), kind, &path))
        .await
        .map_err(CommandError::internal)?
        .map_err(CommandError::from)
}

/// What the last `Stop`-hook sync did to this project, for the window's poll.
#[tauri::command]
pub async fn last_background_sync(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Option<BackgroundRecord>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.last_background_sync(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

#[tauri::command]
pub async fn get_consent(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<ConsentState, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.consent(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

#[tauri::command]
pub async fn set_consent(
    root: String,
    allowed: bool,
    replace_damaged: bool,
    state: State<'_, Arc<AppState>>,
) -> Result<ConsentState, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.set_consent_with(Path::new(&root), allowed, replace_damaged)
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn get_edit_model_consent(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<ConsentState, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.edit_model_consent(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

#[tauri::command]
pub async fn set_edit_model_consent(
    root: String,
    allowed: bool,
    replace_damaged: bool,
    state: State<'_, Arc<AppState>>,
) -> Result<ConsentState, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.set_edit_model_consent_with(Path::new(&root), allowed, replace_damaged)
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn project_layers(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<FileMark>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.project_layers(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn set_files_layer(
    root: String,
    paths: Vec<String>,
    layer: FileLayer,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<FileMark>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.set_files_layer(Path::new(&root), &paths, layer)
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn mark_layers_again(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.mark_layers_again(Path::new(&root)))
        .await
        .map_err(CommandError::internal)?
}

#[tauri::command]
pub fn media_supported(state: State<'_, Arc<AppState>>) -> bool {
    state.media_supported()
}

/// Not async, so folders shown one after another are kept in that order.
#[tauri::command]
pub fn remember_project(root: String, state: State<'_, Arc<AppState>>) {
    state.remember_project(Path::new(&root));
}

/// Opens the project in the window: watches its files and syncs it at once, then after each
/// quiet pause. The watcher holds the state weakly, so it never keeps the app alive.
#[tauri::command]
pub async fn open_project(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<KnowledgeStatus, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let root = PathBuf::from(root);
        let opening = state.reserve_opening();
        let watched = Arc::downgrade(&state);
        let changed_root = root.clone();
        let watcher = auto_sync::watch_files(&root, move || {
            if let Some(state) = watched.upgrade() {
                state.project_changed(&changed_root, Instant::now());
            }
        });
        state.open_project_watched(&root, opening, watcher)?;
        Ok(state.knowledge_status(&root))
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn knowledge_status(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<KnowledgeStatus, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.knowledge_status(Path::new(&root)))
        .await
        .map_err(CommandError::internal)
}

/// Asks the server, which takes a few seconds.
#[tauri::command]
pub async fn check_login(
    state: State<'_, Arc<AppState>>,
) -> Result<Login<LoginCheck>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.check_login())
        .await
        .map_err(CommandError::internal)
}

/// Opens the saved browser profile headless, which takes up to a minute.
#[tauri::command]
pub async fn restore_login(
    state: State<'_, Arc<AppState>>,
) -> Result<Login<Restore>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.restore_login())
        .await
        .map_err(CommandError::internal)
}

/// Waits for a person to log in through Chrome, up to about five minutes.
#[tauri::command]
pub async fn log_in_notebook(
    state: State<'_, Arc<AppState>>,
) -> Result<Login<LogIn>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.log_in_notebook())
        .await
        .map_err(CommandError::internal)
}

/// Asks the notebook CLI and `claude`, which may take a few seconds.
#[tauri::command]
pub async fn accounts(state: State<'_, Arc<AppState>>) -> Result<Accounts, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.accounts())
        .await
        .map_err(CommandError::internal)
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
pub async fn open_file(
    root: String,
    path: String,
    state: State<'_, Arc<AppState>>,
) -> Result<DocumentView, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.open_file(Path::new(&root), &path))
        .await
        .map_err(CommandError::internal)?
        .map_err(CommandError::from)
}

#[tauri::command]
pub async fn document_source(
    root: String,
    path: String,
    state: State<'_, Arc<AppState>>,
) -> Result<DocumentSource, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.document_source(Path::new(&root), &path))
        .await
        .map_err(CommandError::internal)?
}

/// The text typed in the window as its file is shown for reading: every line like a secret cut out,
/// as out of a file being opened.
#[tauri::command]
pub async fn readable_text(text: String) -> Result<String, CommandError> {
    tauri::async_runtime::spawn_blocking(move || secrets::redact(&text))
        .await
        .map_err(CommandError::internal)
}

/// How the project asks the file at `path` to be aligned, for the window to align its text by.
#[tauri::command]
pub async fn format_settings(root: String, path: String) -> Result<FormatSettings, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        format_settings::format_settings(Path::new(&root), &path)
    })
    .await
    .map_err(CommandError::internal)?
    .map_err(CommandError::from)
}

#[tauri::command]
pub async fn document_changes(
    root: String,
    path: String,
    text: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<DiffBlock>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.document_changes(Path::new(&root), &path, &text)
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn save_document(
    root: String,
    path: String,
    text: String,
    base: String,
    state: State<'_, Arc<AppState>>,
) -> Result<SaveOutcome, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.save_document(Path::new(&root), &path, &text, &base)
    })
    .await
    .map_err(CommandError::internal)?
}

/// The versions kept of the client's original at `path`; none for an original never edited and for
/// a file that is no original.
#[tauri::command]
pub async fn original_versions(
    root: String,
    path: String,
) -> Result<Vec<OriginalVersion>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        original_versions::original_versions(Path::new(&root), &path)
    })
    .await
    .map_err(CommandError::internal)?
    .map_err(CommandError::from)
}

#[tauri::command]
pub async fn version_changes(
    root: String,
    path: String,
    version: String,
) -> Result<Vec<DiffBlock>, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        original_versions::version_changes(Path::new(&root), &path, &version)
    })
    .await
    .map_err(CommandError::internal)?
    .map_err(CommandError::from)
}

#[tauri::command]
pub async fn restore_version(
    root: String,
    path: String,
    version: String,
    base: String,
    state: State<'_, Arc<AppState>>,
) -> Result<SaveOutcome, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.restore_version(Path::new(&root), &path, &version, &base)
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn open_citation(
    root: String,
    package: String,
    path: Option<String>,
    page: Option<u32>,
    cited_text: String,
    state: State<'_, Arc<AppState>>,
) -> Result<DocumentView, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.open_citation(
            Path::new(&root),
            &package,
            path.as_deref(),
            page,
            &cited_text,
        )
    })
    .await
    .map_err(CommandError::internal)?
    .map_err(CommandError::from)
}

/// The file a place of a mismatch or of an answer names, with its quote marked when it still holds it.
#[tauri::command]
pub async fn open_place(root: String, place: Place) -> Result<DocumentView, CommandError> {
    tauri::async_runtime::spawn_blocking(move || document::open_place(Path::new(&root), &place))
        .await
        .map_err(CommandError::internal)?
        .map_err(CommandError::from)
}

/// The problems of an opened file, asked for once the window shows it, so opening never waits for
/// them, and again after a pause in the typing with the `text` typed; `links` are the file's own as
/// the window parsed them.
#[tauri::command]
pub async fn file_problems(
    root: String,
    path: String,
    page: Option<u32>,
    text: Option<String>,
    links: Vec<FileLink>,
) -> Result<FileProblems, CommandError> {
    tauri::async_runtime::spawn_blocking(move || {
        problems::file_problems(Path::new(&root), &path, page, text.as_deref(), &links)
    })
    .await
    .map_err(CommandError::internal)?
    .map_err(CommandError::from)
}

/// The report of the feed at `path` with the files its places quote, as they read now; `path` is
/// checked again in the core, since it comes from the window.
#[tauri::command]
pub async fn compare_report(
    root: String,
    path: String,
    chat: Option<String>,
    state: State<'_, Arc<AppState>>,
) -> Result<ReportComparison, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.compare_report(Path::new(&root), &path, chat.as_deref())
    })
    .await
    .map_err(CommandError::internal)?
}

/// Keeps who is right in each mismatch, as the person decided, as the chat's next remarks.
#[tauri::command]
pub async fn keep_decisions(
    root: String,
    chat: String,
    decisions: Vec<MismatchDecision>,
    state: State<'_, Arc<AppState>>,
) -> Result<(), CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        state.keep_decisions(Path::new(&root), &chat, decisions)
    })
    .await
    .map_err(CommandError::internal)?
}

#[tauri::command]
pub async fn project_files(
    root: String,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<PackageFiles>, CommandError> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || state.project_files(Path::new(&root)))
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
    use std::fs;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use livingdocs_core::manifest::ManifestError;
    use livingdocs_core::sync::{PackageStatus, PackageSummary};
    use serde_json::json;

    use livingdocs_core::claude_code::ClaudeCodeError;
    use livingdocs_core::layer_marking::LayerRule;

    use super::*;
    use crate::settings::{Mode, ProviderChoice, SettingsStore};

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

    fn normal_mode() -> Settings {
        Settings {
            mode: Mode::Normal,
            ..Settings::default()
        }
    }

    fn files_named_after(dir: &Path, key: &Path) -> Vec<String> {
        let name = livingdocs_core::store_file::project_key_name(key);
        fs::read_dir(dir)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .filter(|file| file.starts_with(&name))
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn the_test_project_is_unpacked_on_first_open_and_kept_after() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());

        let root = state.open_test_project().unwrap();
        assert_eq!(root, data.path().join("test-project"));
        assert!(
            root.join("docs/client/features/F-001-order-at-counter.md")
                .is_file()
        );
        fs::write(root.join("README.md"), "мой текст").unwrap();
        state.open_test_project().unwrap();

        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "мой текст"
        );
    }

    #[test]
    fn the_test_mode_finds_the_mismatches_planted_in_the_test_project() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();

        let saved = serde_json::to_value(state.analyze(&root).unwrap()).unwrap();

        let pairs = saved["report"]["pairs"].as_array().unwrap();
        assert_eq!(pairs.len(), 3, "{saved}");
        for pair in pairs {
            assert_eq!(pair["state"], "checked", "{pair}");
            for item in pair["items"].as_array().unwrap() {
                assert!(item["kind"].is_string(), "{item}");
                assert!(!item["places"].as_array().unwrap().is_empty(), "{item}");
            }
        }
    }

    #[test]
    fn the_normal_mode_has_no_test_project() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        state.set_settings(normal_mode()).unwrap();

        assert!(state.open_test_project().is_err());
        assert!(!data.path().join("test-project").exists());
    }

    #[test]
    fn the_test_mode_works_on_the_test_project_only() {
        let data = tempfile::tempdir().unwrap();
        let (_project, other) = project_with_glossary();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();

        state.sync(&root).unwrap();
        let refused = state.sync(&other).unwrap_err();

        assert!(
            refused.message.contains("тестовом режиме"),
            "{}",
            refused.message
        );
        assert!(state.open_project(&other).is_err());
        let analysis = state.analyze(&other).unwrap_err();
        assert!(
            analysis.message.contains("тестовом режиме"),
            "{}",
            analysis.message
        );
    }

    #[test]
    fn the_normal_mode_works_on_any_folder() {
        let data = tempfile::tempdir().unwrap();
        let (_project, other) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(normal_mode()).unwrap();

        assert!(state.open_project(&other).is_ok());
    }

    #[test]
    fn the_folder_of_the_normal_mode_opened_last_is_known_after_a_restart() {
        let data = tempfile::tempdir().unwrap();
        let (_first, first) = project_with_glossary();
        let (_second, second) = project_with_glossary();
        let state = AppState::new(data.path());
        assert_eq!(state.last_project(), None);
        state.set_settings(normal_mode()).unwrap();
        state.remember_project(&first);
        state.remember_project(&second);
        state.remember_project(&second.join("нет такой папки"));

        assert_eq!(AppState::new(data.path()).last_project(), Some(second));
    }

    #[test]
    fn the_test_project_never_takes_the_place_of_the_own_folder_opened_last() {
        let data = tempfile::tempdir().unwrap();
        let (_project, own) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(normal_mode()).unwrap();
        state.remember_project(&own);

        state.set_settings(Settings::default()).unwrap();
        let test = state.open_test_project().unwrap();
        state.remember_project(&test);
        state.set_settings(normal_mode()).unwrap();
        state.remember_project(&test);

        assert_eq!(AppState::new(data.path()).last_project(), Some(own));
    }

    #[test]
    fn a_folder_no_longer_there_is_not_the_last_project() {
        let data = tempfile::tempdir().unwrap();
        let (project, own) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(normal_mode()).unwrap();
        state.remember_project(&own);
        assert_eq!(state.last_project(), Some(own.clone()));

        project.close().unwrap();

        assert!(!own.exists());
        assert_eq!(AppState::new(data.path()).last_project(), None);
    }

    #[test]
    fn a_damaged_record_of_the_last_project_is_none() {
        let data = tempfile::tempdir().unwrap();
        fs::write(data.path().join("last-project.json"), "{ root: ").unwrap();

        assert_eq!(AppState::new(data.path()).last_project(), None);
    }

    #[test]
    fn switching_the_mode_while_a_sync_runs_is_refused_and_keeps_the_mode() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let held = state.lock_sync(LockWait::Wait).unwrap();

        let refused = state.set_settings(normal_mode()).unwrap_err();

        assert_eq!(refused.kind, ErrorKind::Busy);
        assert_eq!(state.settings().mode, Mode::Test);
        assert!(state.running_operation().is_some());
        drop(held);
        assert_eq!(state.running_operation(), None);
        state.set_settings(normal_mode()).unwrap();
    }

    #[test]
    fn changing_the_theme_while_a_sync_runs_is_not_refused() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let _held = state.lock_sync(LockWait::Wait).unwrap();

        state
            .set_settings(Settings {
                theme: crate::settings::Theme::Dark,
                ..Settings::default()
            })
            .unwrap();
    }

    #[test]
    fn a_reset_brings_back_the_files_and_forgets_the_projects_data() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        let original = fs::read_to_string(root.join("README.md")).unwrap();
        state.sync(&root).unwrap();
        state.create_chat(&root).unwrap();
        let key = core_sync::project_key(&root).unwrap();
        fs::write(root.join("README.md"), "правка").unwrap();

        let again = state.reset_test_project().unwrap();

        assert_eq!(again, root);
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            original
        );
        for dir in [MANIFEST_DIR, DISCUSSION_DIR, MEDIA_DIR, BACKGROUND_DIR] {
            let left = files_named_after(&data.path().join(dir).join("fake"), &key);
            assert!(left.is_empty(), "{dir}: {left:?}");
        }
    }

    #[test]
    fn switching_to_the_test_mode_never_syncs_the_project_open_before() {
        let data = tempfile::tempdir().unwrap();
        let (_project, own) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(normal_mode()).unwrap();
        state.open_project(&own).unwrap();

        state.set_settings(Settings::default()).unwrap();
        state.auto_sync_step(Instant::now());

        let key = core_sync::project_key(&own).unwrap();
        let fake_manifests = data.path().join(MANIFEST_DIR).join("fake");
        assert!(files_named_after(&fake_manifests, &key).is_empty());
    }

    #[test]
    fn an_auto_sync_waiting_out_a_switch_to_the_test_mode_never_syncs_the_own_project() {
        let data = tempfile::tempdir().unwrap();
        let (_project, own) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(normal_mode()).unwrap();
        state.set_consent(&own, true).unwrap();
        state.open_project(&own).unwrap();
        let held = state.hold_still("режим можно сменить после неё").unwrap();

        std::thread::scope(|scope| {
            let step = scope.spawn(|| state.auto_sync_step(Instant::now()));
            std::thread::sleep(Duration::from_millis(500));
            *state.lock_settings() = Settings::default();
            drop(held);
            step.join().unwrap();
        });

        let key = core_sync::project_key(&own).unwrap();
        let fake_manifests = data.path().join(MANIFEST_DIR).join("fake");
        assert!(files_named_after(&fake_manifests, &key).is_empty());
    }

    #[test]
    fn the_test_mode_keeps_no_chats_or_media_of_another_folder() {
        let data = tempfile::tempdir().unwrap();
        let (_project, own) = project_with_glossary();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        state.sync(&root).unwrap();

        let refusals = [
            state.create_chat(&own).map(|_| ()),
            state
                .ask_in_discussion(&own, "1", "Что такое пакет?")
                .map(|_| ()),
            state.generate(&own, MediaKind::Infographic).map(|_| ()),
        ];

        for (number, outcome) in refusals.into_iter().enumerate() {
            let error = outcome.expect_err(&format!("operation {number} ran"));
            assert_eq!(error.message, ONLY_TEST_PROJECT, "operation {number}");
        }
        let key = core_sync::project_key(&own).unwrap();
        for dir in [DISCUSSION_DIR, MEDIA_DIR] {
            let left = files_named_after(&data.path().join(dir).join("fake"), &key);
            assert!(left.is_empty(), "{dir}: {left:?}");
        }
    }

    #[test]
    fn the_test_mode_writes_no_consent_into_another_folder() {
        let data = tempfile::tempdir().unwrap();
        let (_project, own) = project_with_glossary();
        let state = AppState::new(data.path());

        assert!(state.set_consent(&own, true).is_err());
        assert!(state.set_edit_model_consent(&own, true).is_err());
        assert!(!own.join(".livingdocs.json").exists());
    }

    #[test]
    fn a_reset_forgets_what_the_window_was_told_of_the_knowledge() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        state.open_project(&root).unwrap();
        state.auto_sync_step(Instant::now());
        assert_eq!(state.knowledge_status(&root).state, KnowledgeState::Fresh);

        state.reset_test_project().unwrap();

        assert_eq!(state.knowledge_status(&root).state, KnowledgeState::Idle);
    }

    #[test]
    fn a_reset_that_cannot_unpack_keeps_the_projects_files_chats_and_knowledge() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        state.open_project(&root).unwrap();
        state.auto_sync_step(Instant::now());
        let chat = state.create_chat(&root).unwrap().id;
        fs::write(root.join("README.md"), "правка").unwrap();
        fs::write(data.path().join("test-project.unpacking"), "не папка").unwrap();

        assert!(state.reset_test_project().is_err());

        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "правка"
        );
        state.discussion(&root, &chat).unwrap();
        assert_eq!(state.knowledge_status(&root).state, KnowledgeState::Fresh);
    }

    #[cfg(windows)]
    #[test]
    fn a_reset_of_a_test_project_kept_open_is_refused_in_plain_words() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        let chat = state.create_chat(&root).unwrap().id;
        let _kept = fs::File::open(root.join("src/discount.ts")).unwrap();

        let error = state.reset_test_project().unwrap_err();

        assert_eq!(error.kind, ErrorKind::Busy, "{}", error.message);
        assert_eq!(
            error.message,
            "Файлы тестового проекта открыты в другой программе — закройте её и повторите сброс. \
             Проект не изменился"
        );
        state.discussion(&root, &chat).unwrap();
    }

    #[test]
    fn the_test_project_opened_twice_at_once_opens_both_times() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let start = std::sync::Barrier::new(4);

        let opened: Vec<_> = std::thread::scope(|scope| {
            let runs: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        state.open_test_project()
                    })
                })
                .collect();
            runs.into_iter().map(|run| run.join().unwrap()).collect()
        });

        for outcome in opened {
            outcome.unwrap();
        }
    }

    #[test]
    fn chats_are_not_changed_while_a_reset_holds_the_app_still() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        let chat = state.create_chat(&root).unwrap().id;
        let held = state.hold_still("сбросить можно после неё").unwrap();

        let refusals = [
            state.create_chat(&root).map(|_| ()),
            state.rename_chat(&root, &chat, "Другое имя"),
            state.delete_chat(&root, &chat).map(|_| ()),
        ];

        drop(held);
        for (number, outcome) in refusals.into_iter().enumerate() {
            let error = outcome.expect_err(&format!("chat operation {number} ran"));
            assert_eq!(
                error.kind,
                ErrorKind::Busy,
                "chat operation {number}: {error:?}"
            );
        }
    }

    #[test]
    fn nothing_starts_while_a_reset_or_a_mode_switch_holds_the_app_still() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        state.sync(&root).unwrap();
        let chat = state.create_chat(&root).unwrap().id;
        state
            .ask_in_discussion(&root, &chat, "Что такое заказ?")
            .unwrap();
        let proposal = state.propose_edits(&root, &chat).unwrap();
        let (state, root, chat) = (&state, &root, &chat);
        let held = state.hold_still("сбросить можно после неё").unwrap();

        let (others, asked) = std::thread::scope(|scope| {
            let (sender, receiver) = std::sync::mpsc::channel();
            scope.spawn(move || {
                let _ = sender.send(
                    state
                        .ask_in_discussion(root, chat, "Что такое меню?")
                        .map(|_| ()),
                );
            });
            let others = [
                state.summarize_project(root).map(|_| ()),
                state
                    .draft_document(root, chat, "docs/notes.md")
                    .map(|_| ()),
                state.propose_edits(root, chat).map(|_| ()),
                state
                    .write_edits(root, chat, &proposal, &[1], &[])
                    .map(|_| ()),
                state.generate(root, MediaKind::Infographic).map(|_| ()),
            ];
            let asked = receiver.recv_timeout(ENDS_WITHIN);
            drop(held);
            (others, asked)
        });

        for (number, outcome) in others.into_iter().enumerate() {
            let error = outcome.expect_err(&format!("operation {number} ran"));
            assert_eq!(error.kind, ErrorKind::Busy, "operation {number}: {error:?}");
        }
        match asked {
            Ok(Err(error)) => assert_eq!(error.kind, ErrorKind::Busy, "{error:?}"),
            other => panic!("the question was not refused at once: {other:?}"),
        }
        assert_eq!(
            fs::read_to_string(root.join("src/discount.ts")).unwrap(),
            test_project::FILES
                .iter()
                .find(|(path, _)| *path == "src/discount.ts")
                .unwrap()
                .1
        );
    }

    #[test]
    fn a_reset_waits_for_a_question_being_answered() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        state.open_test_project().unwrap();
        let asking = state.mark_asking();

        let refused = state.reset_test_project().unwrap_err();

        assert_eq!(refused.kind, ErrorKind::Busy);
        drop(asking);
        state.reset_test_project().unwrap();
    }

    #[test]
    fn a_reset_while_a_sync_runs_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        fs::write(root.join("README.md"), "правка").unwrap();
        let _held = state.lock_sync(LockWait::Wait).unwrap();

        let refused = state.reset_test_project().unwrap_err();

        assert_eq!(refused.kind, ErrorKind::Busy);
        assert_eq!(
            fs::read_to_string(root.join("README.md")).unwrap(),
            "правка"
        );
    }

    #[test]
    fn switching_providers_takes_effect_without_a_restart() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();

        state.set_consent(&root, true).unwrap();
        state
            .set_settings(Settings {
                mode: Mode::Normal,
                notebooklm_path: Some(r"Z:\nowhere\notebooklm.exe".into()),
                ..Settings::default()
            })
            .unwrap();
        let error = state.sync(&root).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Provider);
        assert!(
            error.message.contains("notebooklm-py[browser]==0.8.7"),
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

    fn glossary_citation() -> serde_json::Value {
        json!({
            "number": 1,
            "package": "Глоссарий домена",
            "kind": "docs",
            "commit": "вне git",
            "built_at": null,
            "cited_text": "Пакет — единица компоновки.",
            "page": null
        })
    }

    /// The project's first active chat on the current provider, made when there is none; a
    /// folder that is not there gets an id no chat has.
    fn first_chat(state: &AppState, root: &Path) -> String {
        if let Ok(chats) = state.chats(root, "", false)
            && let Some(first) = chats.into_iter().last()
        {
            return first.id;
        }
        state
            .create_chat(root)
            .map(|chat| chat.id)
            .unwrap_or_else(|_| "1".to_string())
    }
    /// The discussion as the window gets it, with the times and build dates, which change from
    /// run to run, checked to be there and then left out.
    fn discussion_json(state: &AppState, root: &Path) -> serde_json::Value {
        let mut discussion =
            serde_json::to_value(state.discussion(root, &first_chat(state, root)).unwrap())
                .unwrap();
        for remark in discussion["remarks"].as_array_mut().unwrap() {
            let at = remark["at"].take();
            assert!(at.is_string(), "{at}");
            for citation in remark["citations"].as_array_mut().unwrap() {
                let built_at = citation["built_at"].take();
                assert!(built_at.is_string(), "{built_at}");
            }
        }
        discussion
    }

    #[test]
    fn a_question_after_a_sync_cites_the_synced_package_and_is_kept_in_the_discussion() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();

        let answer = state
            .ask_in_discussion(&root, &first_chat(&state, &root), "Что такое пакет?")
            .unwrap();

        let mut citations = serde_json::to_value(&answer.answer.citations).unwrap();
        let built_at = citations[0]["built_at"].take();
        assert!(built_at.is_string(), "{built_at}");
        assert_eq!(citations, json!([glossary_citation()]));
        let restarted = AppState::new(data.path()).with_any_folder();
        assert_eq!(
            discussion_json(&restarted, &root),
            json!({
                "remarks": [
                    { "kind": "question", "text": "Что такое пакет?", "citations": [], "at": null },
                    {
                        "kind": "answer",
                        "text": answer.answer.answer,
                        "citations": [glossary_citation()],
                        "at": null,
                        "sources": [{
                            "number": 1,
                            "path": "CONTEXT.md",
                            "package": "Глоссарий домена",
                            "kind": "docs",
                            "lines": [{ "from": 3, "to": 3 }],
                            "footnotes": [1]
                        }]
                    }
                ]
            })
        );
    }

    #[test]
    fn asking_before_any_sync_hints_to_sync_first_and_keeps_nothing() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let error = state
            .ask_in_discussion(&root, &first_chat(&state, &root), "Что такое пакет?")
            .unwrap_err();

        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "kind": "not_synced",
                "message": "Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата"
            })
        );
        assert_eq!(discussion_json(&state, &root), json!({ "remarks": [] }));
    }

    #[test]
    fn a_second_chat_keeps_its_own_history_after_a_restart() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let first = first_chat(&state, &root);
        let second = state.create_chat(&root).unwrap().id;
        state
            .ask_in_discussion(&root, &first, "Что такое пакет?")
            .unwrap();
        state
            .ask_in_discussion(&root, &second, "А компоновка?")
            .unwrap();

        let restarted = AppState::new(data.path()).with_any_folder();

        let questions = |chat: &str| -> Vec<String> {
            restarted
                .discussion(&root, chat)
                .unwrap()
                .remarks
                .iter()
                .filter(|remark| remark.kind == discussion::RemarkKind::Question)
                .map(|remark| remark.text.clone())
                .collect()
        };
        assert_eq!(questions(&first), vec!["Что такое пакет?".to_string()]);
        assert_eq!(questions(&second), vec!["А компоновка?".to_string()]);
        let listed = restarted.chats(&root, "", false).unwrap();
        assert_eq!(
            listed
                .iter()
                .map(|chat| chat.title.as_str())
                .collect::<Vec<_>>(),
            vec!["А компоновка?", "Что такое пакет?"]
        );
    }

    #[test]
    fn chats_are_archived_renamed_and_deleted_through_the_app() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let chat = state.create_chat(&root).unwrap().id;

        state.rename_chat(&root, &chat, "Выбор языка").unwrap();
        state.archive_chat(&root, &chat, true).unwrap();
        let shelf = serde_json::to_value(state.chats(&root, "языка", true).unwrap()).unwrap();
        state.delete_chat(&root, &chat).unwrap();

        assert_eq!(shelf[0]["title"], "Выбор языка");
        assert_eq!(shelf[0]["archived"], true);
        assert_eq!(state.chats(&root, "", true).unwrap(), Vec::new());
        assert_eq!(
            state.discussion(&root, &chat).unwrap_err().message,
            "Ошибка обсуждения: чата больше нет — возможно, его удалили"
        );
    }

    #[test]
    fn changed_files_are_the_uncommitted_ones_of_the_project() {
        let (_project, root) = project_with_glossary();
        for args in [
            &["init", "-q"][..],
            &[
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "user.name=T",
                "add",
                ".",
            ],
            &[
                "-c",
                "user.email=t@example.invalid",
                "-c",
                "user.name=T",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "-m",
                "init",
            ],
        ] {
            let status = std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(args)
                .status()
                .unwrap();
            assert!(status.success(), "git {args:?}");
        }
        fs::write(root.join("CONTEXT.md"), "# Глоссарий\n\nИзменено.\n").unwrap();

        assert_eq!(
            git::uncommitted_files(&root),
            vec!["CONTEXT.md".to_string()]
        );
    }

    /// A synced project with a decision of its own, discussed once on the fake provider.
    fn discussed_project_with_a_decision(state: &AppState) -> (tempfile::TempDir, PathBuf) {
        let (project, root) = project_with_glossary();
        fs::create_dir_all(root.join("docs/adr")).unwrap();
        fs::write(
            root.join("docs/adr/0001-core.md"),
            "# Ядро на Rust\n\nЯдро на Rust.\n",
        )
        .unwrap();
        state.sync(&root).unwrap();
        state
            .ask_in_discussion(&root, &first_chat(state, &root), "Почему ядро на Rust?")
            .unwrap();
        (project, root)
    }

    #[test]
    fn proposing_edits_with_the_fake_model_sends_the_checked_edits_as_json() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path()).with_any_folder();
        let (_project, root) = discussed_project_with_a_decision(&state);

        let proposal = serde_json::to_value(
            state
                .propose_edits(&root, &first_chat(&state, &root))
                .unwrap(),
        )
        .unwrap();

        let edits = proposal["edits"].as_array().unwrap();
        assert_eq!(edits.len(), 5, "{proposal}");
        assert_eq!(edits[0]["number"], 1);
        assert_eq!(edits[0]["path"], "docs/adr/0001-core.md");
        assert_eq!(edits[0]["layer"], "tech_docs");
        assert_eq!(edits[0]["state"], "fit");
        assert_eq!(edits[0]["remark"], 1);
        assert_eq!(
            edits[0]["diff"][0],
            json!({ "kind": "removed", "old_start": 1, "new_start": 1, "lines": ["# Ядро на Rust"] })
        );
        assert!(edits[0]["rationale"].is_string(), "{proposal}");
        assert_eq!(edits[1]["state"], "fit");
        assert_eq!(edits[2]["state"], "stale");
        assert!(edits[2]["reason"].is_string(), "{proposal}");
        assert_ne!(edits[2]["reason"], edits[2]["rationale"], "{proposal}");
        assert_eq!(edits[3]["path"], "docs/client/originals/brief.md");
        assert_eq!(edits[3]["state"], "refused");
        assert!(edits[3]["reason"].is_string(), "{proposal}");
        assert_eq!(edits[4]["state"], "fit");
        assert_eq!(edits[0]["overlaps"], json!([5]));
        assert_eq!(edits[1]["overlaps"], json!([]));
        assert_eq!(edits[4]["overlaps"], json!([1]));
        assert!(
            proposal["file_hashes"]["docs/adr/0001-core.md"].is_string(),
            "{proposal}"
        );
        assert_eq!(proposal["warnings"], json!([]));
    }

    #[test]
    fn writing_edits_with_the_fake_model_sends_the_outcome_as_json_and_marks_the_discussion() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path()).with_any_folder();
        let (_project, root) = discussed_project_with_a_decision(&state);
        let proposal = state
            .propose_edits(&root, &first_chat(&state, &root))
            .unwrap();
        let proposed = serde_json::to_value(&proposal).unwrap();

        let written = state
            .write_edits(&root, &first_chat(&state, &root), &proposal, &[1], &[2])
            .unwrap();

        let summary = "Итог правок: предложено 5, записано 1, отклонено 1, отпало 2. Изменены \
                       файлы: `docs/adr/0001-core.md`.";
        assert_eq!(
            serde_json::to_value(&written).unwrap(),
            json!({
                "edits": [
                    { "number": 1, "outcome": "written" },
                    { "number": 2, "outcome": "rejected" },
                    { "number": 3, "outcome": "dropped", "reason": proposed["edits"][2]["reason"] },
                    { "number": 4, "outcome": "dropped", "reason": proposed["edits"][3]["reason"] },
                    { "number": 5, "outcome": "undecided" }
                ],
                "counts": { "proposed": 5, "written": 1, "rejected": 1, "dropped": 2 },
                "summary": summary,
                "warnings": []
            })
        );
        assert_eq!(
            fs::read_to_string(root.join("docs/adr/0001-core.md")).unwrap(),
            "# Ядро на Rust — по итогам обсуждения\n\nЯдро на Rust.\n"
        );
        let remarks = discussion_json(&state, &root)["remarks"].clone();
        assert_eq!(
            remarks[2],
            json!({
                "kind": "edits",
                "text": summary,
                "citations": [],
                "at": null,
                "rejected": [{
                    "path": "docs/adr/0001-core.md",
                    "rationale": "Договорились уточнить начало документа",
                    "old_text": "Ядро на Rust.",
                    "new_text": "Ядро на Rust. — по итогам обсуждения"
                }]
            })
        );
    }

    #[test]
    fn writing_edits_sends_nothing_and_needs_no_consent() {
        let data = tempfile::tempdir().unwrap();
        let (state, _project, root) = discussed_on_the_real_notebook(data.path());
        let choice = ProviderChoice::NotebookLm;
        let proposal = edits::propose_edits(
            &root,
            &FakeEditModel::default(),
            &state.manifests_for(choice),
            &state
                .discussions_for(choice)
                .chat(&first_chat(&state, &root)),
        )
        .unwrap();

        let written = state
            .write_edits(&root, &first_chat(&state, &root), &proposal, &[2], &[])
            .unwrap();

        assert_eq!(written.counts.written, 1, "{written:?}");
        assert_eq!(
            fs::read_to_string(root.join("docs/adr/0001-core.md")).unwrap(),
            "# Ядро на Rust\n\nЯдро на Rust. — по итогам обсуждения\n"
        );
    }

    const CLAUDE_NOWHERE: &str = r"Z:\nowhere\claude.exe";
    const NO_EDIT_MODEL_CONSENT_SHOWN: &str = "Отправка в Claude Code не разрешена для этого проекта — разрешите её в настройках проекта: профиль внизу слева → «Проект»";

    /// The project discussed and synced on the fake notebook, then taken as the real notebook's
    /// by copying its manifest and discussion over, since the real one cannot run here.
    fn discussed_on_the_real_notebook(data: &Path) -> (AppState, tempfile::TempDir, PathBuf) {
        let state = AppState::new(data)
            .with_any_folder()
            .with_edit_model_program(CLAUDE_NOWHERE);
        let (project, root) = discussed_project_with_a_decision(&state);
        for dir in [MANIFEST_DIR, DISCUSSION_DIR] {
            let real = data.join(dir).join(ProviderChoice::NotebookLm.key());
            fs::create_dir_all(&real).unwrap();
            for entry in fs::read_dir(data.join(dir).join(ProviderChoice::Fake.key())).unwrap() {
                let entry = entry.unwrap();
                fs::copy(entry.path(), real.join(entry.file_name())).unwrap();
            }
        }
        state.set_settings(real_provider_without_cli()).unwrap();
        (state, project, root)
    }

    #[test]
    fn a_task_from_an_empty_chat_is_kept_as_its_first_remark_and_proposed_from() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path()).with_any_folder();
        let (_project, root) = discussed_project_with_a_decision(&state);
        let chat = state.create_chat(&root).unwrap().id;

        let proposal = state
            .propose_task_edits(&root, &chat, "  Обнови ADR про ядро  ")
            .unwrap();

        assert!(!proposal.edits.is_empty());
        let remarks = state.discussion(&root, &chat).unwrap().remarks;
        assert_eq!(remarks.len(), 1);
        assert_eq!(remarks[0].kind, discussion::RemarkKind::Task);
        assert_eq!(remarks[0].text, "Обнови ADR про ядро");
        assert_eq!(
            serde_json::to_value(&remarks[0]).unwrap()["kind"],
            json!("task")
        );
    }

    #[test]
    fn a_task_refused_for_want_of_consent_or_while_a_run_goes_on_is_not_kept() {
        let data = tempfile::tempdir().unwrap();
        let (state, _project, root) = discussed_on_the_real_notebook(data.path());
        let chat = state.create_chat(&root).unwrap().id;

        let refused = state
            .propose_task_edits(&root, &chat, "Обнови README")
            .unwrap_err();
        state.set_edit_model_consent(&root, true).unwrap();
        let running = state
            .start_editing(core_sync::project_key(&root).unwrap())
            .unwrap();
        let busy = state
            .propose_task_edits(&root, &chat, "Обнови README")
            .unwrap_err();
        drop(running);

        assert_eq!(refused.kind, ErrorKind::NoConsent, "{}", refused.message);
        assert_eq!(busy.kind, ErrorKind::Busy, "{}", busy.message);
        assert!(state.discussion(&root, &chat).unwrap().remarks.is_empty());
    }

    #[test]
    fn real_edits_without_their_consent_refuse_before_looking_for_claude_even_with_the_notebooks() {
        let data = tempfile::tempdir().unwrap();
        let (state, _project, root) = discussed_on_the_real_notebook(data.path());
        state.set_consent(&root, true).unwrap();

        let error = state
            .propose_edits(&root, &first_chat(&state, &root))
            .unwrap_err();

        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({ "kind": "no_consent", "message": NO_EDIT_MODEL_CONSENT_SHOWN })
        );
    }

    #[test]
    fn real_edits_with_their_consent_go_on_to_claude_without_the_notebooks() {
        let data = tempfile::tempdir().unwrap();
        let (state, _project, root) = discussed_on_the_real_notebook(data.path());
        state.set_edit_model_consent(&root, true).unwrap();

        let error = state
            .propose_edits(&root, &first_chat(&state, &root))
            .unwrap_err();

        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "kind": "edit_model",
                "message": "Нужен Claude Code: установите и войдите. Ставили через npm — выполните «claude install»"
            })
        );
    }

    #[test]
    fn edit_model_consent_is_kept_apart_from_the_notebooks() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let allowed = state.set_edit_model_consent(&root, true).unwrap();

        assert_eq!(
            serde_json::to_value(&allowed).unwrap(),
            json!({ "allowed": true, "answered": true, "problem": null })
        );
        assert_eq!(
            serde_json::to_value(state.consent(&root)).unwrap(),
            json!({ "allowed": false, "answered": false, "problem": null })
        );
        assert_eq!(state.edit_model_consent(&root), allowed);
        assert!(!state.consent(&root).allowed);
        state.set_consent(&root, true).unwrap();
        let withdrawn = state.set_edit_model_consent(&root, false).unwrap();
        assert!(!withdrawn.allowed);
        assert!(state.consent(&root).allowed);
    }

    #[test]
    fn edit_model_consent_for_a_missing_folder_is_not_found_and_creates_nothing() {
        let data = tempfile::tempdir().unwrap();
        let (project, _root) = project_with_glossary();
        let gone = project.path().join("Gone");
        let state = AppState::new(data.path()).with_any_folder();

        let error = state.set_edit_model_consent(&gone, true).unwrap_err();

        assert_eq!(error.kind, ErrorKind::RootNotFound);
        assert!(!gone.exists());
    }

    #[test]
    fn a_second_run_of_the_edit_model_while_one_runs_is_busy() {
        let data = tempfile::tempdir().unwrap();
        let (state, _project, root) = discussed_on_the_real_notebook(data.path());
        state.set_edit_model_consent(&root, true).unwrap();
        let _running = state
            .start_editing(core_sync::project_key(&root).unwrap())
            .unwrap();

        let error = state
            .propose_edits(&root, &first_chat(&state, &root))
            .unwrap_err();

        assert_eq!(error.kind, ErrorKind::Busy, "{}", error.message);
    }

    #[test]
    fn cancelling_a_creation_stops_that_project_and_kind_only_while_it_runs() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other, elsewhere) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let key = core_sync::project_key(&root).unwrap();
        let media = state.start_creation(key.clone(), CreationKind::Media);
        let summary = state.start_creation(key.clone(), CreationKind::Summary);

        state.cancel_creation(&elsewhere, CreationKind::Media);
        state.cancel_creation(&root, CreationKind::Analysis);
        assert!(!media.cancel.is_cancelled());
        assert!(!summary.cancel.is_cancelled());
        state.cancel_creation(&root, CreationKind::Media);
        assert!(media.cancel.is_cancelled());
        assert!(!summary.cancel.is_cancelled());

        drop(summary);
        state.cancel_creation(&root, CreationKind::Summary);
        let next = state.start_creation(key, CreationKind::Summary);
        assert!(!next.cancel.is_cancelled());
    }

    #[test]
    fn a_second_creation_of_the_same_kind_neither_takes_nor_drops_the_stop_of_the_first() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let key = core_sync::project_key(&root).unwrap();
        let first = state.start_creation(key.clone(), CreationKind::Media);
        let refused = state.start_creation(key, CreationKind::Media);

        drop(refused);
        state.cancel_creation(&root, CreationKind::Media);

        assert!(first.cancel.is_cancelled());
    }

    #[test]
    fn the_creations_running_in_a_project_are_told_while_they_run_and_no_longer() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other, elsewhere) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let key = core_sync::project_key(&root).unwrap();
        let draft = state.start_creation(key.clone(), CreationKind::Draft);
        let summary = state.start_creation(key, CreationKind::Summary);

        assert_eq!(
            state.creations_running(&root),
            vec![CreationKind::Summary, CreationKind::Draft]
        );
        assert_eq!(state.creations_running(&elsewhere), Vec::new());
        assert_eq!(
            serde_json::to_value(state.creations_running(&root)).unwrap(),
            json!(["summary", "draft"])
        );

        drop(summary);
        assert_eq!(state.creations_running(&root), vec![CreationKind::Draft]);
        drop(draft);
        assert_eq!(state.creations_running(&root), Vec::new());
    }

    #[test]
    fn materials_a_document_stands_on_refuse_a_summary_and_a_second_document() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let chat = first_chat(&state, &root);
        let key = core_sync::project_key(&root).unwrap();
        let writing = state.start_creation(key, CreationKind::Draft);

        let summary = state.summarize_project(&root).unwrap_err();
        let second = state
            .draft_document(&root, &chat, "docs/decision.md")
            .unwrap_err();

        for refused in [summary, second] {
            assert_eq!(refused.kind, ErrorKind::Busy, "{}", refused.message);
            assert_eq!(
                refused.message,
                "Блокнот пишет документ — дождитесь черновика или остановите его"
            );
        }
        assert_eq!(state.creations_running(&root), vec![CreationKind::Draft]);
        drop(writing);
        state.summarize_project(&root).unwrap();
    }

    #[test]
    fn materials_a_summary_stands_on_refuse_a_document() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let chat = first_chat(&state, &root);
        let key = core_sync::project_key(&root).unwrap();
        let summary = state.start_creation(key, CreationKind::Summary);

        let refused = state
            .draft_document(&root, &chat, "docs/decision.md")
            .unwrap_err();

        assert_eq!(refused.kind, ErrorKind::Busy, "{}", refused.message);
        assert_eq!(
            refused.message,
            "Блокнот составляет сводку — дождитесь её или остановите"
        );
        drop(summary);
        state
            .draft_document(&root, &chat, "docs/decision.md")
            .unwrap();
    }

    #[test]
    fn materials_of_a_stopped_document_are_free_before_it_unwinds() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let key = core_sync::project_key(&root).unwrap();
        let _unwinding = state.start_creation(key, CreationKind::Draft);

        state.cancel_creation(&root, CreationKind::Draft);

        state.summarize_project(&root).unwrap();
    }

    #[test]
    fn materials_of_one_project_hold_no_summary_of_another() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other, elsewhere) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let key = core_sync::project_key(&elsewhere).unwrap();
        let _writing = state.start_creation(key, CreationKind::Draft);

        state.summarize_project(&root).unwrap();
    }

    #[test]
    fn a_creation_stopped_by_the_person_reaches_the_window_as_cancelled() {
        for error in [
            SyncError::Provider(ProviderError::Cancelled { started: None }),
            SyncError::NotGenerated(ProviderError::Cancelled { started: None }),
        ] {
            let error = CommandError::from(error);

            assert_eq!(error.kind, ErrorKind::Cancelled);
            assert_eq!(error.message, "Создание отменено");
        }
    }

    #[test]
    fn a_stopped_media_tells_what_it_left_in_the_notebook() {
        for (kind, leftover, expected) in [
            (MediaKind::Podcast, Leftover::Discarded, "Создание отменено"),
            (
                MediaKind::Podcast,
                Leftover::KeptReady,
                "Создание отменено, подкаст остался в блокноте",
            ),
            (
                MediaKind::Infographic,
                Leftover::KeptReady,
                "Создание отменено, инфографика осталась в блокноте",
            ),
            (
                MediaKind::Video,
                Leftover::Unknown,
                "Создание отменено. Если блокнот успел начать видео, удалите его в Gemini Notebook",
            ),
            (
                MediaKind::Infographic,
                Leftover::NotDiscarded("Блокнот недоступен: нет сети".into()),
                "Создание отменено, но в блокноте осталась начатая инфографика — удалите её в \
                 Gemini Notebook (Блокнот недоступен: нет сети)",
            ),
        ] {
            let error = cancelled_media(kind, &leftover);

            assert_eq!(error.kind, ErrorKind::Cancelled, "{kind:?} {leftover:?}");
            assert_eq!(error.message, expected, "{kind:?} {leftover:?}");
        }
    }

    #[test]
    fn a_stopped_analysis_is_not_kept_as_a_failure() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let mark = state.start_analysis(core_sync::project_key(&root).unwrap());

        mark.fail(&CommandError::from(SyncError::Provider(
            ProviderError::Cancelled { started: None },
        )));
        drop(mark);

        assert_eq!(
            serde_json::to_value(state.analysis_state(&root)).unwrap(),
            idle()
        );
    }

    #[test]
    fn cancelling_edits_ends_the_run_of_that_project_only() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other, elsewhere) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.cancel_edits(&root);
        let running = state
            .start_editing(core_sync::project_key(&root).unwrap())
            .unwrap();

        state.cancel_edits(&elsewhere);
        assert!(!running.cancel.is_cancelled());
        state.cancel_edits(&root);
        assert!(running.cancel.is_cancelled());

        drop(running);
        assert!(
            state
                .start_editing(core_sync::project_key(&root).unwrap())
                .is_ok()
        );
    }

    #[test]
    fn withdrawing_claude_codes_consent_ends_the_edits_of_that_project_only() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other, elsewhere) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_edit_model_consent(&root, true).unwrap();
        state.set_edit_model_consent(&elsewhere, true).unwrap();
        let running = state
            .start_editing(core_sync::project_key(&root).unwrap())
            .unwrap();

        state.set_edit_model_consent(&elsewhere, false).unwrap();
        state.set_edit_model_consent(&root, true).unwrap();
        assert!(!running.cancel.is_cancelled());
        state.set_edit_model_consent(&root, false).unwrap();
        assert!(
            running.cancel.is_cancelled(),
            "the edits go on without consent"
        );
    }

    #[test]
    fn a_consent_withdrawn_before_the_run_is_marked_keeps_the_edits_from_starting() {
        let data = tempfile::tempdir().unwrap();
        let (state, _project, root) = discussed_on_the_real_notebook(data.path());
        let chat = first_chat(&state, &root);
        state.set_edit_model_consent(&root, true).unwrap();

        let error = std::thread::scope(|scope| {
            let unmarked = lock(&state.editing);
            let run = scope.spawn(|| state.propose_edits(&root, &chat).unwrap_err());
            std::thread::sleep(Duration::from_millis(500));
            consent::write_edit_model(&root, false).unwrap();
            drop(unmarked);
            run.join().unwrap()
        });

        assert_eq!(error.kind, ErrorKind::NoConsent, "{}", error.message);
    }

    #[test]
    fn the_fake_providers_discussion_stays_out_of_the_real_one() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        state
            .ask_in_discussion(&root, &first_chat(&state, &root), "Что такое пакет?")
            .unwrap();

        state.set_settings(real_provider_without_cli()).unwrap();

        assert_eq!(discussion_json(&state, &root), json!({ "remarks": [] }));
        assert!(data.path().join("discussions").join("fake").is_dir());
    }

    /// A project synced to the real notebook earlier, without a consent file: the question gets as
    /// far as the CLI, which is not installed here.
    #[test]
    fn a_question_to_the_real_provider_needs_no_consent() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        let manifest = livingdocs_core::manifest::Manifest {
            notebook: Some(livingdocs_core::provider::NotebookId("notebook-1".into())),
            packages: [(
                "Глоссарий домена".to_string(),
                livingdocs_core::manifest::PackageEntry {
                    content_hash: "hash".into(),
                    source_id: livingdocs_core::provider::SourceId("source-1".into()),
                    commit: None,
                    built_at: None,
                },
            )]
            .into(),
            ..Default::default()
        };
        state
            .manifests_for(ProviderChoice::NotebookLm)
            .save(&fs::canonicalize(&root).unwrap(), &manifest)
            .unwrap();

        let error = state
            .ask_in_discussion(&root, &first_chat(&state, &root), "Что такое пакет?")
            .unwrap_err();

        assert_eq!(error.kind, ErrorKind::Provider, "{}", error.message);
        assert!(
            error.message.contains("notebooklm-py[browser]==0.8.7"),
            "{}",
            error.message
        );
        assert_eq!(discussion_json(&state, &root), json!({ "remarks": [] }));
    }

    #[test]
    fn a_damaged_record_of_chats_reaches_the_window_naming_its_file_and_can_be_started_over() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        state
            .ask_in_discussion(&root, &first_chat(&state, &root), "Что такое пакет?")
            .unwrap();
        let files: Vec<PathBuf> = fs::read_dir(data.path().join("discussions").join("fake"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(files.len(), 1, "{files:?}");
        fs::write(&files[0], "{ \"remarks\": [").unwrap();

        let error = state
            .discussion(&root, &first_chat(&state, &root))
            .unwrap_err();

        assert_eq!(error.kind, ErrorKind::Internal);
        assert!(
            error.message.starts_with(&format!(
                "Ошибка обсуждения: обсуждение {} повреждено: ",
                files[0].display()
            )),
            "{}",
            error.message
        );

        let key = core_sync::project_key(&root).unwrap();
        state.keep_draft_failure(
            state.failure_key(key),
            "1",
            "docs/decision.md",
            &Cancel::new(),
            &CommandError::internal("the notebook refused"),
        );

        let kept = state.start_chats_over(&root).unwrap();

        assert_eq!(
            state.draft_failure(&root, "1"),
            None,
            "the new chats are numbered from the start"
        );
        assert_eq!(fs::read_to_string(&kept).unwrap(), "{ \"remarks\": [");
        assert_eq!(state.chats(&root, "", false).unwrap(), Vec::new());
    }

    #[test]
    fn infographic_after_a_sync_is_kept_per_provider_and_sent_as_a_png_data_url() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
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
        let state = AppState::new(data.path()).with_any_folder();

        let error = state.infographic(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::NotSynced);
        assert!(
            error.message.contains("Знания актуальны"),
            "{}",
            error.message
        );
    }

    #[test]
    fn second_infographic_while_one_is_generating_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let _generating = state
            .start_generating(
                PathBuf::from("another project's media"),
                MediaKind::Infographic,
            )
            .unwrap();

        let error = state.infographic(&root).unwrap_err();

        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "kind": "busy",
                "message": "Медиа уже генерируется — дождитесь результата"
            })
        );
    }

    #[test]
    fn nothing_is_kept_before_any_sync_or_for_a_missing_folder() {
        let data = tempfile::tempdir().unwrap();
        let (project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let before = state.media_state(&root);
        let missing = state.media_state(&project.path().join("gone"));

        for answer in [before, missing] {
            assert_eq!(
                serde_json::to_value(answer).unwrap(),
                json!({ "infographic": null, "podcast": null, "video": null, "generating": null })
            );
        }
    }

    #[test]
    fn kept_infographic_is_found_again_with_when_it_was_made() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let generated = state.infographic(&root).unwrap();

        let answer = state.media_state(&root);

        assert_eq!(answer.generating, None);
        let image = answer
            .infographic
            .expect("the generated infographic is kept");
        assert_eq!(image.path, generated.path);
        assert!(
            image.data_url.starts_with("data:image/png;base64,iVBOR"),
            "{}",
            &image.data_url[..40.min(image.data_url.len())]
        );
        assert!(
            chrono::DateTime::parse_from_rfc3339(&image.made_at).is_ok(),
            "made_at: {:?}",
            image.made_at
        );
        assert!(
            chrono::DateTime::parse_from_rfc3339(&generated.made_at).is_ok(),
            "a fresh run says when it was made too: {:?}",
            generated.made_at
        );
    }

    #[test]
    fn generation_still_running_is_reported_along_with_the_kept_image() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let kept = state.infographic(&root).unwrap();
        let folder = Path::new(&kept.path).parent().unwrap().to_path_buf();
        let _generating = state
            .start_generating(folder, MediaKind::Infographic)
            .unwrap();

        let answer = state.media_state(&root);

        assert_eq!(
            answer.generating.map(|now| now.kind),
            Some(MediaKind::Infographic)
        );
        assert!(answer.infographic.is_some());
    }

    #[test]
    fn running_generation_reaches_the_window_with_each_stage_in_order_and_nothing_after() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let shown =
            || serde_json::to_value(state.media_state(&root)).unwrap()["generating"].clone();
        state.video(&root).unwrap();
        assert_eq!(shown(), serde_json::Value::Null, "a finished generation");
        let folder = state
            .media_for(state.settings().provider())
            .dir(&core_sync::project_key(&root).unwrap());

        let mark = state.start_generating(folder, MediaKind::Video).unwrap();
        assert_eq!(shown(), json!({ "kind": "video", "stage": "sending" }));
        mark.stage(CreationStage::Generating);
        assert_eq!(shown(), json!({ "kind": "video", "stage": "generating" }));
        mark.stage(CreationStage::Saving);
        assert_eq!(shown(), json!({ "kind": "video", "stage": "saving" }));

        drop(mark);
        assert_eq!(shown(), serde_json::Value::Null, "however it ended");
    }

    #[test]
    fn media_generating_tells_only_the_running_generation_and_its_stage() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        state.infographic(&root).unwrap();
        let shown = || serde_json::to_value(state.media_generating(&root)).unwrap();
        assert_eq!(shown(), serde_json::Value::Null);
        let folder = state
            .media_for(state.settings().provider())
            .dir(&core_sync::project_key(&root).unwrap());

        let mark = state.start_generating(folder, MediaKind::Podcast).unwrap();
        mark.stage(CreationStage::Generating);

        assert_eq!(shown(), json!({ "kind": "podcast", "stage": "generating" }));
        drop(mark);
        assert_eq!(shown(), serde_json::Value::Null);
        assert_eq!(
            state.media_generating(&project_with_glossary().1),
            None,
            "a folder that is not this project's"
        );
    }

    #[test]
    fn a_failed_generation_is_told_until_the_next_one_of_the_project_starts() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other, other_root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let error = state.podcast(&root).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSynced);

        assert_eq!(
            serde_json::to_value(state.media_failure(&root)).unwrap(),
            json!({
                "media": "podcast",
                "error": { "kind": "not_synced", "message": error.message }
            })
        );
        assert_eq!(state.media_failure(&other_root), None, "another project");

        state.sync(&root).unwrap();
        state.infographic(&root).unwrap();

        assert_eq!(state.media_failure(&root), None, "after the next one");
    }

    #[test]
    fn a_generation_refused_or_stopped_is_no_failure_to_tell() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let generating = state
            .start_generating(PathBuf::from("another project's media"), MediaKind::Podcast)
            .unwrap();

        let refused = state.podcast(&root).unwrap_err();
        assert_eq!(refused.kind, ErrorKind::Busy);
        assert_eq!(state.media_failure(&root), None, "refused as busy");

        drop(generating);
        let key = core_sync::project_key(&root).unwrap();
        let stopped = CommandError::from(SyncError::Provider(ProviderError::Cancelled {
            started: None,
        }));
        state.keep_media_failure(state.failure_key(key), MediaKind::Podcast, &stopped);

        assert_eq!(state.media_failure(&root), None, "stopped by the person");
    }

    #[test]
    fn a_failed_generation_belongs_to_the_provider_it_failed_at() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.video(&root).unwrap_err();
        assert!(state.media_failure(&root).is_some());

        state.set_settings(real_provider_without_cli()).unwrap();

        assert_eq!(state.media_failure(&root), None);
    }

    #[test]
    fn a_failed_summary_is_told_until_the_next_one_of_the_project_starts() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other, other_root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let error = state.summarize_project(&root).unwrap_err();
        assert_eq!(error.kind, ErrorKind::NotSynced);

        assert_eq!(state.summary_failure(&root), Some(error), "of this project");
        assert_eq!(state.summary_failure(&other_root), None, "another project");

        state.sync(&root).unwrap();
        state.summarize_project(&root).unwrap();

        assert_eq!(state.summary_failure(&root), None, "after the next one");
    }

    #[test]
    fn a_failed_summary_stays_while_the_next_one_is_refused_as_busy() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let error = state.summarize_project(&root).unwrap_err();
        let key = core_sync::project_key(&root).unwrap();
        let _drafting = state.start_creation(key, CreationKind::Draft);

        let refused = state.summarize_project(&root).unwrap_err();

        assert_eq!(refused.kind, ErrorKind::Busy);
        assert_eq!(state.summary_failure(&root), Some(error));
    }

    #[test]
    fn a_summary_stopped_by_the_person_is_no_failure_to_tell() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let key = core_sync::project_key(&root).unwrap();
        let running = Cancel::new();

        let cancelled = CommandError::cancelled(CANCELLED);
        state.keep_summary_failure(state.failure_key(key.clone()), &running, &cancelled);
        assert_eq!(state.summary_failure(&root), None, "told as cancelled");

        let stopped = Cancel::new();
        stopped.cancel();
        let late = CommandError::internal("the notebook failed while unwinding");
        state.keep_summary_failure(state.failure_key(key), &stopped, &late);
        assert_eq!(state.summary_failure(&root), None, "failed after its stop");
    }

    #[test]
    fn a_failed_summary_belongs_to_its_provider_and_goes_with_the_projects_data() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.summarize_project(&root).unwrap_err();
        let chat = first_chat(&state, &root);
        state.draft_document(&root, &chat, "src/x.md").unwrap_err();
        let fake = state.settings().clone();

        state.set_settings(real_provider_without_cli()).unwrap();
        assert_eq!(state.summary_failure(&root), None, "another provider");
        assert_eq!(state.draft_failure(&root, &chat), None, "another provider");

        state.set_settings(fake).unwrap();
        assert!(state.summary_failure(&root).is_some(), "back at its own");
        assert!(
            state.draft_failure(&root, &chat).is_some(),
            "back at its own"
        );

        let key = core_sync::project_key(&root).unwrap();
        state.forget_project(ProviderChoice::Fake, &key).unwrap();
        assert_eq!(state.summary_failure(&root), None, "data reset");
        assert_eq!(state.draft_failure(&root, &chat), None, "data reset");
    }

    /// Looks until the question of the chat is told as waiting.
    fn told_waiting(state: &AppState, root: &Path, chat: &str) -> ChatQuestion {
        for _ in 0..500 {
            if let Some(question) = state.chat_question(root, chat) {
                return question;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("the question was never told");
    }

    #[test]
    fn a_question_is_told_as_waiting_until_its_answer_is_in_the_chat() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let chat = first_chat(&state, &root);
        let attached = vec![Attachment::Step {
            title: None,
            text: "Проверить оплату".into(),
        }];
        let held = state.lock_sync(LockWait::Wait).unwrap();

        thread::scope(|scope| {
            let asking = scope.spawn(|| {
                let asked = Asked {
                    question: "Что такое пакет?",
                    attached: attached.clone(),
                };
                state.ask_in_discussion(&root, &chat, asked)
            });
            let told = told_waiting(&state, &root, &chat);
            let elsewhere = state.chat_question(&root, "another-chat");
            drop(held);
            asking.join().unwrap().unwrap();

            assert_eq!(told.question, "Что такое пакет?");
            assert_eq!(told.attached, attached);
            assert_eq!(told.error, None);
            assert_eq!(elsewhere, None);
            let kept = state.discussion(&root, &chat).unwrap();
            assert_eq!(
                kept.remarks[0].at, told.at,
                "the remark tells the same time"
            );
        });

        assert_eq!(state.chat_question(&root, &chat), None, "answered");
    }

    #[test]
    fn a_refused_question_is_told_with_why_until_the_next_one_of_its_chat() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let chat = first_chat(&state, &root);
        let long = "а".repeat(100_000);

        let error = state
            .ask_in_discussion(&root, &chat, long.as_str())
            .unwrap_err();

        let told = serde_json::to_value(state.chat_question(&root, &chat)).unwrap();
        assert_eq!(told["question"], json!(long));
        assert_eq!(told["error"], serde_json::to_value(&error).unwrap());

        let other = state.create_chat(&root).unwrap().id;
        state
            .ask_in_discussion(&root, &other, "Что такое меню?")
            .unwrap();
        assert!(
            state.chat_question(&root, &chat).is_some(),
            "another chat's"
        );

        state
            .ask_in_discussion(&root, &chat, "Что такое пакет?")
            .unwrap();
        assert_eq!(
            state.chat_question(&root, &chat),
            None,
            "after the next one"
        );
    }

    #[test]
    fn a_refused_question_belongs_to_its_provider_and_goes_with_its_chat_and_data() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let long = "а".repeat(100_000);
        let refused_in = |chat: &str| {
            state
                .ask_in_discussion(&root, chat, long.as_str())
                .unwrap_err();
            assert!(state.chat_question(&root, chat).is_some(), "told");
        };
        let fake = state.settings().clone();

        let chat = first_chat(&state, &root);
        refused_in(&chat);
        state.set_settings(real_provider_without_cli()).unwrap();
        assert_eq!(state.chat_question(&root, &chat), None, "another provider");
        state.set_settings(fake).unwrap();
        state.delete_chat(&root, &chat).unwrap();
        assert_eq!(state.chat_question(&root, &chat), None, "deleted chat");

        let chat = state.create_chat(&root).unwrap().id;
        refused_in(&chat);
        let key = core_sync::project_key(&root).unwrap();
        state.forget_project(ProviderChoice::Fake, &key).unwrap();
        assert_eq!(state.chat_question(&root, &chat), None, "data reset");

        let chat = state.create_chat(&root).unwrap().id;
        refused_in(&chat);
        damage_chats(data.path());
        state.start_chats_over(&root).unwrap();
        assert_eq!(
            state.chat_question(&root, &chat),
            None,
            "chats started over"
        );
    }

    #[test]
    fn a_question_of_a_chat_deleted_while_it_waits_leaves_nothing_to_tell() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let chat = first_chat(&state, &root);
        let held = state.lock_sync(LockWait::Wait).unwrap();

        thread::scope(|scope| {
            let asking = scope.spawn(|| state.ask_in_discussion(&root, &chat, "Что такое пакет?"));
            told_waiting(&state, &root, &chat);
            state.delete_chat(&root, &chat).unwrap();
            drop(held);
            asking.join().unwrap().unwrap_err();
        });

        assert_eq!(state.chat_question(&root, &chat), None);
    }

    /// Spoils the record of the fake notebook's chats, as `start_chats_over` requires.
    fn damage_chats(data: &Path) {
        let files: Vec<PathBuf> = fs::read_dir(data.join(DISCUSSION_DIR).join("fake"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension == "json")
            })
            .collect();
        fs::write(&files[0], "{ \"remarks\": [").unwrap();
    }

    #[test]
    fn a_finished_draft_goes_with_the_chats_started_over_and_the_projects_data() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let drafted = || {
            let chat = first_chat(&state, &root);
            state
                .ask_in_discussion(&root, &chat, "Что такое пакет?")
                .unwrap();
            state
                .draft_document(&root, &chat, "docs/decision.md")
                .unwrap();
            assert!(state.finished_draft(&root, &chat).is_some(), "kept");
            chat
        };

        let chat = drafted();
        damage_chats(data.path());
        state.start_chats_over(&root).unwrap();
        assert_eq!(
            state.finished_draft(&root, &chat),
            None,
            "chats started over"
        );

        let chat = drafted();
        let key = core_sync::project_key(&root).unwrap();
        state.forget_project(ProviderChoice::Fake, &key).unwrap();
        assert_eq!(state.finished_draft(&root, &chat), None, "data reset");
    }

    #[test]
    fn a_finished_draft_belongs_to_its_provider() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let chat = first_chat(&state, &root);
        state
            .ask_in_discussion(&root, &chat, "Что такое пакет?")
            .unwrap();
        state
            .draft_document(&root, &chat, "docs/decision.md")
            .unwrap();
        let fake = state.settings().clone();

        state.set_settings(real_provider_without_cli()).unwrap();
        assert_eq!(state.finished_draft(&root, &chat), None, "another provider");

        state.set_settings(fake).unwrap();
        assert!(
            state.finished_draft(&root, &chat).is_some(),
            "back at its own"
        );
    }

    #[test]
    fn a_failed_draft_is_told_for_its_chat_until_the_next_one_or_forgotten() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let chat = first_chat(&state, &root);
        state
            .ask_in_discussion(&root, &chat, "Что такое пакет?")
            .unwrap();
        let error = state.draft_document(&root, &chat, "src/x.md").unwrap_err();

        assert_eq!(
            serde_json::to_value(state.draft_failure(&root, &chat)).unwrap(),
            json!({ "path": "src/x.md", "error": serde_json::to_value(&error).unwrap() })
        );
        assert_eq!(state.draft_failure(&root, "another-chat"), None);

        let key = core_sync::project_key(&root).unwrap();
        let summarizing = state.start_creation(key, CreationKind::Summary);
        state
            .draft_document(&root, &chat, "docs/decision.md")
            .unwrap_err();
        assert_eq!(
            state.draft_failure(&root, &chat).unwrap().path,
            "src/x.md",
            "refused as busy"
        );
        drop(summarizing);

        state
            .draft_document(&root, &chat, "docs/decision.md")
            .unwrap();
        assert_eq!(
            state.draft_failure(&root, &chat),
            None,
            "after the next one"
        );

        state.draft_document(&root, &chat, "src/x.md").unwrap_err();
        state.forget_draft(&root, &chat);
        assert_eq!(state.draft_failure(&root, &chat), None, "forgotten");
    }

    #[test]
    fn generation_for_another_project_or_provider_is_not_this_ones() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other, other_root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&other_root).unwrap();
        let other_image = state.infographic(&other_root).unwrap();
        let folder = Path::new(&other_image.path).parent().unwrap().to_path_buf();
        let generating = state
            .start_generating(folder.clone(), MediaKind::Infographic)
            .unwrap();

        assert!(
            state.media_state(&root).generating.is_none(),
            "another project"
        );

        drop(generating);
        state.set_settings(real_provider_without_cli()).unwrap();
        let _generating = state
            .start_generating(folder, MediaKind::Infographic)
            .unwrap();
        assert!(
            state.media_state(&other_root).generating.is_none(),
            "the same project at another provider"
        );
    }

    #[test]
    fn kept_infographic_belongs_to_the_provider_that_made_it() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        state.infographic(&root).unwrap();

        state.set_settings(real_provider_without_cli()).unwrap();

        assert!(state.media_state(&root).infographic.is_none());
    }

    #[test]
    fn damaged_image_file_is_still_handed_over_for_the_window_to_judge() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let generated = state.infographic(&root).unwrap();
        fs::write(&generated.path, b"not a png").unwrap();

        let answer = state.media_state(&root);

        assert!(answer.infographic.is_some(), "{answer:?}");
    }

    #[test]
    fn podcast_after_a_sync_is_kept_per_provider_as_m4a_and_sent_as_its_path() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();

        let podcast = state.podcast(&root).unwrap();

        let path = Path::new(&podcast.path);
        assert!(
            path.starts_with(data.path().join("media").join("fake")),
            "{}",
            podcast.path
        );
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(
            name.starts_with("podcast-") && name.ends_with(".m4a"),
            "{name}"
        );
        assert!(path.is_file(), "{}", podcast.path);
        assert!(
            chrono::DateTime::parse_from_rfc3339(&podcast.made_at).is_ok(),
            "made_at: {:?}",
            podcast.made_at
        );
    }

    #[test]
    fn podcast_before_any_sync_hints_to_sync_first() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let error = state.podcast(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::NotSynced, "{}", error.message);
    }

    #[test]
    fn podcast_while_the_infographic_is_generating_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let image = state.infographic(&root).unwrap();
        let _generating = state
            .start_generating(
                Path::new(&image.path).parent().unwrap().to_path_buf(),
                MediaKind::Infographic,
            )
            .unwrap();

        let error = state.podcast(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::Busy, "{}", error.message);
    }

    #[test]
    fn kept_podcast_and_its_running_generation_reach_the_window() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let generated = state.podcast(&root).unwrap();
        let _generating = state
            .start_generating(
                Path::new(&generated.path).parent().unwrap().to_path_buf(),
                MediaKind::Podcast,
            )
            .unwrap();

        let answer = state.media_state(&root);

        assert_eq!(
            answer.generating.map(|now| now.kind),
            Some(MediaKind::Podcast)
        );
        let podcast = answer.podcast.expect("the generated podcast is kept");
        assert_eq!(podcast.path, generated.path);
        assert!(answer.infographic.is_none(), "no infographic was made");
    }

    #[test]
    fn video_after_a_sync_is_kept_per_provider_as_mp4_and_sent_as_its_path() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();

        let video = state.video(&root).unwrap();

        let path = Path::new(&video.path);
        assert!(
            path.starts_with(data.path().join("media").join("fake")),
            "{}",
            video.path
        );
        let name = path.file_name().unwrap().to_string_lossy();
        assert!(
            name.starts_with("video-") && name.ends_with(".mp4"),
            "{name}"
        );
        assert!(path.is_file(), "{}", video.path);
        assert!(
            chrono::DateTime::parse_from_rfc3339(&video.made_at).is_ok(),
            "made_at: {:?}",
            video.made_at
        );
    }

    #[test]
    fn video_before_any_sync_hints_to_sync_first() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let error = state.video(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::NotSynced, "{}", error.message);
    }

    #[test]
    fn video_while_the_podcast_is_generating_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let podcast = state.podcast(&root).unwrap();
        let _generating = state
            .start_generating(
                Path::new(&podcast.path).parent().unwrap().to_path_buf(),
                MediaKind::Podcast,
            )
            .unwrap();

        let error = state.video(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::Busy, "{}", error.message);
    }

    #[test]
    fn kept_video_and_its_running_generation_reach_the_window() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let generated = state.video(&root).unwrap();
        let _generating = state
            .start_generating(
                Path::new(&generated.path).parent().unwrap().to_path_buf(),
                MediaKind::Video,
            )
            .unwrap();

        let answer = state.media_state(&root);

        assert_eq!(
            answer.generating.map(|now| now.kind),
            Some(MediaKind::Video)
        );
        let video = answer.video.expect("the generated video is kept");
        assert_eq!(video.path, generated.path);
        assert!(answer.podcast.is_none(), "no podcast was made");
    }

    #[test]
    fn project_files_reach_the_window_marked_by_the_current_providers_notebook() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();

        let listed = serde_json::to_value(state.project_files(&root).unwrap()).unwrap();

        let glossary = listed
            .as_array()
            .unwrap()
            .iter()
            .find(|package| package["name"] == "Глоссарий домена")
            .cloned();
        assert_eq!(
            glossary,
            Some(
                json!({ "name": "Глоссарий домена", "kind": "docs", "files": ["CONTEXT.md"], "state": "in_notebook" })
            )
        );

        state.set_settings(real_provider_without_cli()).unwrap();
        let elsewhere = serde_json::to_value(state.project_files(&root).unwrap()).unwrap();
        assert!(
            elsewhere
                .as_array()
                .unwrap()
                .iter()
                .all(|package| package["state"] != "in_notebook"),
            "another provider's notebook has nothing yet: {elsewhere}"
        );
    }

    fn real_provider_without_cli() -> Settings {
        Settings {
            mode: Mode::Normal,
            notebooklm_path: Some(r"Z:\nowhere\notebooklm.exe".into()),
            ..Settings::default()
        }
    }

    const NO_CONSENT_SHOWN: &str = "Отправка в Gemini Notebook не разрешена для этого проекта — разрешите её в настройках проекта: профиль внизу слева → «Проект»";

    #[test]
    fn real_provider_without_consent_refuses_before_looking_for_the_cli() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();

        let error = state.sync(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::NoConsent);
        assert_eq!(error.message, NO_CONSENT_SHOWN);
    }

    #[test]
    fn analysis_with_the_real_provider_without_consent_refuses_before_looking_for_the_cli() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();

        let error = state.analyze(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::NoConsent);
        assert_eq!(error.message, NO_CONSENT_SHOWN);
    }

    #[test]
    fn analysis_reaches_the_window_as_a_report_of_three_pairs() {
        let data = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let root = project.path().join("LivingDocs");
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("CONTEXT.md"),
            "# Глоссарий\n\nОписание проекта: глоссарий, спеки и тикеты.\n",
        )
        .unwrap();
        fs::write(
            root.join("main.rs"),
            "// пакеты кода проекта\nfn main() {}\n",
        )
        .unwrap();
        let state = AppState::new(data.path()).with_any_folder();

        let saved = serde_json::to_value(state.analyze(&root).unwrap()).unwrap();

        let path = saved["path"].as_str().unwrap();
        assert!(
            path.starts_with("docs/mismatches/") && path.ends_with(".md"),
            "{path}"
        );
        assert!(root.join(path).is_file(), "{path} is not in the project");
        assert!(root.join(path.replace(".md", ".json")).is_file());
        let shown = serde_json::to_value(state.compare_report(&root, path, None).unwrap()).unwrap();
        assert_eq!(shown["report"], saved["report"]);
        assert_eq!(shown["mismatches"].as_array().unwrap().len(), 1, "{shown}");
        let mut report = saved["report"].clone();
        let started_at = report["started_at"].take();
        assert!(started_at.is_string(), "{started_at}");
        assert_eq!(
            report,
            json!({
                "started_at": null,
                "commit": null,
                "pairs": [
                    {"left": "client", "right": "tech_docs", "state": "not_checked", "missing": "client"},
                    {"left": "client", "right": "code", "state": "not_checked", "missing": "client"},
                    {
                        "left": "tech_docs",
                        "right": "code",
                        "state": "checked",
                        "items": [{
                            "number": 1,
                            "kind": null,
                            "text": "Фейковый блокнот: ответ найден в «Глоссарий домена» [1], «Код: корень» [2].",
                            "places": [
                                {
                                    "layer": "tech_docs",
                                    "package": "Глоссарий домена",
                                    "path": "CONTEXT.md",
                                    "line_from": 3,
                                    "line_to": 3,
                                    "cited_text": "Описание проекта: глоссарий, спеки и тикеты.",
                                    "footnotes": [1]
                                },
                                {
                                    "layer": "code",
                                    "package": "Код: корень",
                                    "path": "main.rs",
                                    "line_from": 1,
                                    "line_to": 1,
                                    "cited_text": "// пакеты кода проекта",
                                    "footnotes": [2]
                                }
                            ]
                        }]
                    }
                ]
            })
        );
    }

    #[test]
    fn analysis_step_is_told_for_its_project_while_it_runs_and_forgotten_after() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other_project, other) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let shown = |root: &Path| serde_json::to_value(state.analysis_state(root)).unwrap();
        assert_eq!(shown(&root), idle());

        let mark = state.start_analysis(core_sync::project_key(&root).unwrap());
        assert_eq!(
            shown(&root),
            json!({ "state": "running", "step": "синхронизация", "stage": "sending" })
        );
        mark.step(&AnalysisStep::Asking {
            number: 2,
            of: 3,
            left: analysis::Layer::Client,
            right: analysis::Layer::Code,
        });

        assert_eq!(
            shown(&root),
            json!({
                "state": "running",
                "step": "вопрос 2 из 3: документация заказчика ↔ код",
                "stage": "generating"
            })
        );
        mark.step(&AnalysisStep::Writing);
        assert_eq!(
            shown(&root),
            json!({ "state": "running", "step": "запись отчёта", "stage": "saving" })
        );
        assert_eq!(shown(&other), idle());
        drop(mark);
        assert_eq!(shown(&root), idle());
    }

    fn idle() -> serde_json::Value {
        json!({ "state": "idle" })
    }

    /// A project whose report cannot be written: its analysis fails at the last step.
    fn project_whose_analysis_fails() -> (tempfile::TempDir, PathBuf) {
        let (project, root) = project_with_glossary();
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/mismatches"), "не папка").unwrap();
        (project, root)
    }

    #[test]
    fn failed_analysis_is_told_for_its_project_with_the_message_analyze_returned() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_whose_analysis_fails();
        let (_other_project, other) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let error = state.analyze(&root).unwrap_err();

        assert!(
            error
                .message
                .starts_with("Анализ остановился на шаге «запись отчёта»: "),
            "{}",
            error.message
        );
        assert_eq!(
            serde_json::to_value(state.analysis_state(&root)).unwrap(),
            json!({ "state": "failed", "kind": "internal", "message": error.message })
        );
        assert_eq!(
            serde_json::to_value(state.analysis_state(&other)).unwrap(),
            idle()
        );
    }

    #[test]
    fn failure_of_an_analysis_on_one_provider_is_not_told_on_another() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_whose_analysis_fails();
        let state = AppState::new(data.path()).with_any_folder();
        state.analyze(&root).unwrap_err();

        state.set_settings(real_provider_without_cli()).unwrap();

        assert_eq!(
            serde_json::to_value(state.analysis_state(&root)).unwrap(),
            idle()
        );
    }

    #[test]
    fn next_analysis_of_the_project_clears_its_failure_and_a_success_leaves_it_idle() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_whose_analysis_fails();
        let state = AppState::new(data.path()).with_any_folder();
        let shown = |root: &Path| serde_json::to_value(state.analysis_state(root)).unwrap();
        state.analyze(&root).unwrap_err();

        let mark = state.start_analysis(core_sync::project_key(&root).unwrap());
        assert_eq!(
            shown(&root),
            json!({ "state": "running", "step": "синхронизация", "stage": "sending" })
        );
        drop(mark);
        assert_eq!(shown(&root), idle());
        fs::remove_file(root.join("docs/mismatches")).unwrap();
        state.analyze(&root).unwrap();

        assert_eq!(shown(&root), idle());
    }

    #[test]
    fn refusal_while_another_analysis_runs_is_not_a_failure_of_the_project() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let held = hold_sync_lock(data.path());

        let error = state.analyze(&root).unwrap_err();
        drop(held);

        assert_eq!(error.kind, ErrorKind::Busy);
        assert_eq!(
            serde_json::to_value(state.analysis_state(&root)).unwrap(),
            idle()
        );
    }

    #[test]
    fn a_corrupt_report_reaches_the_window_naming_its_file() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        fs::create_dir_all(root.join("docs/mismatches")).unwrap();
        fs::write(root.join("docs/mismatches/2026-11-16-1200.json"), "{ обрыв").unwrap();
        let state = AppState::new(data.path()).with_any_folder();

        fs::write(root.join("docs/mismatches/2026-11-16-1200.md"), "# Отчёт\n").unwrap();

        let error = state
            .compare_report(&root, "docs/mismatches/2026-11-16-1200.md", None)
            .unwrap_err();

        assert_eq!(error.kind, ErrorKind::Internal);
        assert!(
            error
                .message
                .starts_with("Отчёт docs/mismatches/2026-11-16-1200.json не прочитан: "),
            "{}",
            error.message
        );
    }

    /// The shape the window reads and sends: `src/api.ts` words it in TypeScript.
    #[test]
    fn who_is_right_goes_from_the_window_into_the_chat_and_back_onto_the_report() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        let report = state.analyze(&root).unwrap().path;
        let chat = first_chat(&state, &root);
        let shown = |chat: Option<&str>| {
            serde_json::to_value(state.compare_report(&root, &report, chat).unwrap()).unwrap()
                ["mismatches"][0]
                .clone()
        };
        let open = shown(Some(&chat));
        assert_eq!(open["mismatch"]["kind"], json!("contradiction"));
        assert_eq!(open["mismatch"]["silent"], json!([]));
        assert_eq!(open["verdict"], json!(null));
        let verdict = json!({ "by": "layer", "layer": "client" });
        let decisions =
            serde_json::from_value(json!([{ "mismatch": open["mismatch"], "verdict": verdict }]))
                .unwrap();

        state.keep_decisions(&root, &chat, decisions).unwrap();

        assert_eq!(shown(Some(&chat))["verdict"], verdict);
        assert_eq!(shown(None)["verdict"], json!(null));
        let remark = discussion_json(&state, &root)["remarks"][0].clone();
        assert_eq!(remark["kind"], json!("decision"));
        assert_eq!(remark["decision"]["verdict"], verdict);
        assert_eq!(remark.get("replaced"), None, "{remark}");
        let blank = serde_json::from_value(
            json!([{ "mismatch": open["mismatch"], "verdict": { "by": "own", "text": " " } }]),
        )
        .unwrap();
        let error = state.keep_decisions(&root, &chat, blank).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Refused);
    }

    #[test]
    fn failed_analysis_keeps_the_kind_of_its_cause_and_names_its_step() {
        let error = CommandError::from(AnalysisError {
            step: AnalysisStep::Asking {
                number: 1,
                of: 1,
                left: analysis::Layer::TechDocs,
                right: analysis::Layer::Code,
            },
            error: SyncError::NotSynced,
        });

        assert_eq!(error.kind, ErrorKind::NotSynced);
        assert_eq!(
            error.message,
            "Анализ остановился на шаге «вопрос 1 из 1: техническая документация ↔ код»: Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата"
        );
    }

    #[test]
    fn real_provider_with_consent_goes_on_to_the_cli() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();

        let error = state.sync(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::Provider);
    }

    #[test]
    fn withdrawn_consent_refuses_the_next_sync() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();
        state.set_consent(&root, false).unwrap();

        let error = state.sync(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::NoConsent);
    }

    #[test]
    fn fake_provider_syncs_without_consent() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let summary = state.sync(&root).unwrap();

        assert_eq!(summary.project, "LivingDocs");
        assert!(!root.join(".livingdocs.json").exists());
    }

    #[test]
    fn background_sync_without_consent_exits_1_and_records_why() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();

        let run = state.sync_in_background(&root, Reach::Changes);

        assert_eq!(run.exit.code(), 1);
        assert_eq!(run.report, NO_CONSENT_SHOWN);
        let record = state
            .last_background_sync(&root)
            .expect("a record for the window");
        assert_eq!(
            serde_json::to_value(&record.outcome).unwrap(),
            json!({ "result": "failed", "error": { "kind": "no_consent", "message": NO_CONSENT_SHOWN } })
        );
    }

    #[test]
    fn consent_is_kept_in_the_project_and_read_back() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        assert_eq!(
            serde_json::to_value(state.consent(&root)).unwrap(),
            json!({ "allowed": false, "answered": false, "problem": null })
        );

        let allowed = state.set_consent(&root, true).unwrap();

        assert_eq!(
            serde_json::to_value(&allowed).unwrap(),
            json!({ "allowed": true, "answered": true, "problem": null })
        );
        assert_eq!(state.consent(&root), allowed);
        assert!(root.join(".livingdocs.json").is_file());

        let withdrawn = state.set_consent(&root, false).unwrap();

        assert_eq!(
            serde_json::to_value(&withdrawn).unwrap(),
            json!({ "allowed": false, "answered": true, "problem": null })
        );
        assert!(root.join(".livingdocs.json").is_file());
    }

    #[test]
    fn unreadable_consent_file_is_a_refusal_that_names_the_file() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();

        let consent = state.consent(&root);
        let error = state.sync(&root).unwrap_err();

        assert!(!consent.allowed);
        assert!(
            consent.answered,
            "a broken file is shown as a problem, not asked over"
        );
        let problem = consent.problem.expect("a problem to show");
        assert!(problem.contains(".livingdocs.json"), "{problem}");
        assert_eq!(error.kind, ErrorKind::NoConsent);
        assert!(
            error.message.contains(".livingdocs.json"),
            "{}",
            error.message
        );
    }

    #[test]
    fn consent_over_a_damaged_file_is_asked_first_and_the_file_left_until_agreed() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();
        let state = AppState::new(data.path()).with_any_folder();

        let notebook = state.set_consent(&root, true).unwrap_err();
        let edit_model = state.set_edit_model_consent(&root, true).unwrap_err();

        assert_eq!(notebook.kind, ErrorKind::SettingsDamaged);
        assert_eq!(edit_model.kind, ErrorKind::SettingsDamaged);
        assert!(
            notebook.message.contains(".livingdocs.json"),
            "{}",
            notebook.message
        );
        assert_eq!(
            fs::read_to_string(root.join(".livingdocs.json")).unwrap(),
            "{ not json"
        );
        assert!(!state.consent(&root).allowed);

        let allowed = state.set_consent_with(&root, true, true).unwrap();

        assert!(allowed.allowed);
        assert_eq!(
            fs::read_to_string(root.join(".livingdocs.damaged.json")).unwrap(),
            "{ not json"
        );
    }

    #[test]
    fn edit_model_consent_over_a_damaged_file_once_agreed_keeps_the_old_one_beside() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();
        let state = AppState::new(data.path()).with_any_folder();

        let allowed = state
            .set_edit_model_consent_with(&root, true, true)
            .unwrap();

        assert!(allowed.allowed);
        assert_eq!(
            fs::read_to_string(root.join(".livingdocs.damaged.json")).unwrap(),
            "{ not json"
        );
    }

    #[test]
    fn refusal_over_a_damaged_file_is_written_without_asking() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();
        let state = AppState::new(data.path()).with_any_folder();

        let refused = state.set_consent(&root, false).unwrap();

        assert_eq!(
            serde_json::to_value(&refused).unwrap(),
            json!({ "allowed": false, "answered": true, "problem": null })
        );
    }

    #[test]
    fn consent_for_a_missing_folder_is_not_found_and_creates_nothing() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path()).with_any_folder();
        let gone = data.path().join("nowhere");

        let error = state.set_consent(&gone, true).unwrap_err();

        assert_eq!(error.kind, ErrorKind::RootNotFound);
        assert!(!gone.exists());
    }

    #[test]
    fn finished_background_sync_is_recorded_for_the_window_and_exits_0() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let summary = state.sync(&root).unwrap();

        let run = state.finish_background(&root, Ok(summary.clone()));

        assert_eq!(run.exit.code(), 0);
        let record = state
            .last_background_sync(&root)
            .expect("a record for the window");
        assert_eq!(record.root, root.display().to_string());
        assert_eq!(record.outcome, BackgroundOutcome::Synced { summary });
        assert!(
            chrono::DateTime::parse_from_rfc3339(&record.finished_at).is_ok(),
            "{}",
            record.finished_at
        );
    }

    #[test]
    fn background_sync_with_a_failed_package_exits_3() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let summary = SyncSummary {
            project: "LivingDocs".into(),
            packages: vec![PackageSummary::new(
                "Глоссарий домена".into(),
                PackageStatus::Failed {
                    reason: "CONTEXT.md не в кодировке UTF-8".into(),
                },
            )],
        };

        let run = state.finish_background(&root, Ok(summary));

        assert_eq!(run.exit.code(), 3);
        assert_eq!(
            run.report,
            "Проект LivingDocs: пакетов 1, с ошибкой 1\n\
             Глоссарий домена — ошибка: CONTEXT.md не в кодировке UTF-8"
        );
    }

    fn unchanged_with_warnings(name: &str, warnings: &[&str]) -> PackageSummary {
        let mut package = PackageSummary::new(
            name.into(),
            PackageStatus::Unchanged {
                source_id: livingdocs_core::provider::SourceId("source-1".into()),
            },
        );
        package.warnings = warnings.iter().map(|warning| warning.to_string()).collect();
        package
    }

    fn summary_of(packages: Vec<PackageSummary>) -> SyncSummary {
        SyncSummary {
            project: "LivingDocs".into(),
            packages,
        }
    }

    #[test]
    fn background_report_names_a_left_out_file_and_still_exits_0() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let summary = summary_of(vec![unchanged_with_warnings(
            "Код: src",
            &["src/legacy.ts — не в кодировке UTF-8, файл пропущен"],
        )]);

        let run = state.finish_background(&root, Ok(summary));

        assert_eq!(run.exit.code(), 0);
        assert_eq!(
            run.report,
            "Проект LivingDocs: пакетов 1, с ошибкой 0, предупреждений 1\n\
             Код: src — предупреждение: src/legacy.ts — не в кодировке UTF-8, файл пропущен"
        );
    }

    #[test]
    fn background_report_names_a_skipped_package_and_still_exits_0() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let summary = summary_of(vec![PackageSummary::new(
            "Обзор проекта".into(),
            PackageStatus::Skipped {
                reason: "нет README.md".into(),
            },
        )]);

        let run = state.finish_background(&root, Ok(summary));

        assert_eq!(run.exit.code(), 0);
        assert_eq!(
            run.report,
            "Проект LivingDocs: пакетов 1, с ошибкой 0, пропущено 1\n\
             Обзор проекта — пропущен: нет README.md"
        );
    }

    #[test]
    fn background_report_lists_notes_in_package_order_after_both_counts() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let summary = summary_of(vec![
            PackageSummary::new(
                "Спеки и тикеты".into(),
                PackageStatus::Removed {
                    reason: "пакета больше нет".into(),
                },
            ),
            PackageSummary::new(
                "Обзор проекта".into(),
                PackageStatus::Skipped {
                    reason: "нет README.md".into(),
                },
            ),
            unchanged_with_warnings(
                "Документация заказчика",
                &[
                    "docs/client/scan.pdf — нет текстового слоя, файл пропущен",
                    "docs/client/old.pdf — нет текстового слоя, файл пропущен",
                ],
            ),
        ]);

        let run = state.finish_background(&root, Ok(summary));

        assert_eq!(run.exit.code(), 0);
        assert_eq!(
            run.report,
            "Проект LivingDocs: пакетов 3, с ошибкой 0, пропущено 1, предупреждений 2\n\
             Спеки и тикеты — удалён: пакета больше нет\n\
             Обзор проекта — пропущен: нет README.md\n\
             Документация заказчика — предупреждение: docs/client/scan.pdf — нет текстового слоя, файл пропущен\n\
             Документация заказчика — предупреждение: docs/client/old.pdf — нет текстового слоя, файл пропущен"
        );
    }

    #[test]
    fn unwritten_background_record_note_ends_the_whole_report() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        fs::write(data.path().join("background"), "not a folder").unwrap();
        let summary = summary_of(vec![unchanged_with_warnings(
            "Код: src",
            &["src/legacy.ts — не в кодировке UTF-8, файл пропущен"],
        )]);

        let run = state.finish_background(&root, Ok(summary));

        let lines: Vec<&str> = run.report.lines().collect();
        assert_eq!(lines.len(), 2, "{}", run.report);
        assert_eq!(
            lines[0],
            "Проект LivingDocs: пакетов 1, с ошибкой 0, предупреждений 1"
        );
        assert!(
            lines[1].starts_with(
                "Код: src — предупреждение: src/legacy.ts — не в кодировке UTF-8, файл пропущен; \
                 итог для окна не записан: "
            ),
            "{}",
            run.report
        );
    }

    fn notebook_in_another_account() -> SyncError {
        SyncError::OtherAccount {
            recorded: "owner@example.com".into(),
            current: "colleague@example.com".into(),
        }
    }

    #[test]
    fn notebook_in_another_account_reaches_the_window_as_a_provider_error_naming_both() {
        let error = CommandError::from(notebook_in_another_account());

        assert_eq!(error.kind, ErrorKind::Provider);
        assert!(
            error.message.contains("owner@example.com")
                && error.message.contains("colleague@example.com"),
            "{}",
            error.message
        );
    }

    #[test]
    fn unknown_account_reaches_the_window_as_a_provider_error() {
        let error = CommandError::from(SyncError::AccountUnknown);

        assert_eq!(error.kind, ErrorKind::Provider);
    }

    #[test]
    fn notebook_access_denied_reaches_the_window_as_a_provider_error_with_nothing_to_redact() {
        let error = CommandError::from(SyncError::NotebookAccessDenied);

        assert_eq!(error.kind, ErrorKind::Provider);
        assert!(
            error.message.starts_with("Нет доступа к блокноту проекта"),
            "{}",
            error.message
        );
        assert_eq!(error.redacted, None);
    }

    #[test]
    fn background_sync_stopped_by_another_account_keeps_the_emails_out_of_its_report() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let error = CommandError::from(notebook_in_another_account());

        let run = state.finish_background(&root, Err(error.clone()));

        assert_eq!(run.exit.code(), 1);
        assert_eq!(
            run.report,
            "Блокнот проекта создан под другим Google-аккаунтом, чем текущий вход в Gemini \
             Notebook. Подробности — в окне LivingDocs"
        );
        let record = state
            .last_background_sync(&root)
            .expect("a record for the window");
        let BackgroundOutcome::Failed { error: recorded } = record.outcome else {
            panic!("expected a failed record, got {:?}", record.outcome);
        };
        assert_eq!(recorded.message, error.message);
    }

    #[test]
    fn background_sync_the_notebook_refuses_exits_1_and_records_the_error() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();

        let run = state.sync_in_background(&root, Reach::Changes);

        assert_eq!(run.exit.code(), 1);
        let record = state
            .last_background_sync(&root)
            .expect("a record for the window");
        let BackgroundOutcome::Failed { error } = record.outcome else {
            panic!("expected a failed record: {record:?}");
        };
        assert_eq!(error.kind, ErrorKind::Provider);
        assert_eq!(run.report, error.message);
    }

    #[test]
    fn background_sync_refuses_the_fake_provider_without_touching_its_manifest() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let run = state.sync_in_background(&root, Reach::Changes);

        let refusal = "Фейковый провайдер работает только в окне — для фоновой синхронизации выберите Gemini Notebook";
        assert_eq!(run.exit.code(), 1);
        assert_eq!(run.report, refusal);
        assert!(!data.path().join("manifests").exists());
        let record = state
            .last_background_sync(&root)
            .expect("a record for the window");
        assert_eq!(
            serde_json::to_value(&record.outcome).unwrap(),
            json!({ "result": "failed", "error": { "kind": "provider", "message": refusal } })
        );
    }

    #[test]
    fn background_sync_of_a_missing_folder_exits_1_without_a_record() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();

        let run = state.sync_in_background(&data.path().join("nowhere"), Reach::Changes);

        assert_eq!(run.exit.code(), 1);
        assert!(
            run.report.starts_with("Папка проекта не найдена"),
            "{}",
            run.report
        );
        assert!(!data.path().join("background").exists());
    }

    /// For what must end though the lock is held: waiting for it would take for ever, so only a broken
    /// run takes this long. A short limit would judge the machine, which may stand still for seconds.
    const ENDS_WITHIN: Duration = Duration::from_secs(30);

    /// For what must wait for the lock: how long it is watched to be still waiting. Unlocked, a fake
    /// sync of a small folder spawns a few `git` processes and ends well under this.
    const SEEN_WAITING_FOR: Duration = Duration::from_secs(2);

    /// The sync lock as another process — the `Stop` hook or the window — would hold it.
    fn hold_sync_lock(data: &Path) -> fs::File {
        let held = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(data.join("sync.lock"))
            .unwrap();
        held.lock().unwrap();
        held
    }

    #[test]
    fn window_sync_is_refused_at_once_while_another_process_holds_the_sync_lock() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = Arc::new(AppState::new(data.path()).with_any_folder());
        let held = hold_sync_lock(data.path());

        let (finished, done) = mpsc::channel();
        let worker = {
            let state = Arc::clone(&state);
            thread::spawn(move || finished.send(state.sync(&root).map(|_| ())).unwrap())
        };

        let outcome = done.recv_timeout(ENDS_WITHIN);
        drop(held);
        worker.join().unwrap();
        assert_eq!(
            outcome.expect("the window sync waited for the lock instead of refusing"),
            Err(CommandError::busy(BUSY_SHOWN))
        );
    }

    const BUSY_SHOWN: &str = "Синхронизация или анализ уже идут — дождитесь итога";

    #[test]
    fn analysis_is_refused_at_once_while_another_process_holds_the_sync_lock() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = Arc::new(AppState::new(data.path()).with_any_folder());
        let held = hold_sync_lock(data.path());

        let (finished, done) = mpsc::channel();
        let worker = {
            let state = Arc::clone(&state);
            thread::spawn(move || finished.send(state.analyze(&root).map(|_| ())).unwrap())
        };

        let outcome = done.recv_timeout(ENDS_WITHIN);
        drop(held);
        worker.join().unwrap();
        assert_eq!(
            outcome.expect("the analysis waited for the lock instead of refusing"),
            Err(CommandError::busy(BUSY_SHOWN))
        );
    }

    #[test]
    fn background_sync_waits_while_another_process_holds_the_sync_lock() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = Arc::new(AppState::new(data.path()).with_any_folder());
        state.set_settings(real_provider_without_cli()).unwrap();
        let held = hold_sync_lock(data.path());

        let (finished, done) = mpsc::channel();
        let worker = {
            let state = Arc::clone(&state);
            thread::spawn(move || {
                finished
                    .send(state.sync_in_background(&root, Reach::Changes).exit)
                    .unwrap()
            })
        };

        assert!(
            done.recv_timeout(SEEN_WAITING_FOR).is_err(),
            "background sync finished while another process held the lock"
        );
        drop(held);
        assert_eq!(
            done.recv_timeout(Duration::from_secs(10)),
            Ok(HeadlessExit::NotSynced)
        );
        worker.join().unwrap();
    }

    /// The project as the `Stop` hook finds it after a finished sync with the real provider, whose
    /// CLI is then nowhere: any call of it fails the sync.
    fn synced_project_without_cli(data: &Path, root: &Path) -> AppState {
        let state = AppState::new(data).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(root, true).unwrap();
        core_sync::sync_project(
            root,
            &FakeProvider::new(),
            &state.manifests_for(ProviderChoice::NotebookLm),
            chrono::Local::now().fixed_offset(),
        )
        .unwrap();
        state
    }

    #[test]
    fn background_sync_with_nothing_to_send_leaves_the_notebook_alone() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);

        let run = state.sync_in_background(&root, Reach::Changes);

        assert_eq!(run.exit, HeadlessExit::Synced, "{}", run.report);
        assert!(
            run.report
                .starts_with("Проект LivingDocs: пакетов 7, с ошибкой 0"),
            "{}",
            run.report
        );
    }

    #[test]
    fn a_persons_own_sync_looks_at_the_notebook_with_nothing_changed() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);

        let run = state.sync_in_background(&root, Reach::Notebook);

        assert_eq!(run.exit, HeadlessExit::NotSynced, "{}", run.report);
        assert!(run.report.contains("notebooklm-py"), "{}", run.report);
    }

    #[test]
    fn the_packages_of_a_background_sync_are_built_while_another_process_holds_the_lock() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);
        let _held = hold_sync_lock(data.path());

        assert!(state.prepare_background(&root).is_ok());
    }

    #[test]
    fn background_syncs_build_one_at_a_time() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);
        let other = lock_file(&state.background_lock_path, LockWait::Wait).unwrap();

        let (finished, done) = mpsc::channel();
        let worker = {
            let root = root.clone();
            thread::spawn(move || {
                finished
                    .send(state.sync_in_background(&root, Reach::Changes).exit)
                    .unwrap()
            })
        };
        assert!(done.recv_timeout(Duration::from_secs(4)).is_err());
        drop(other);

        assert_eq!(
            done.recv_timeout(Duration::from_secs(20)),
            Ok(HeadlessExit::Synced)
        );
        worker.join().unwrap();
    }

    #[test]
    fn background_sync_after_a_failed_one_of_the_window_asks_the_notebook_again() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);
        state.sync(&root).unwrap_err();

        let run = state.sync_in_background(&root, Reach::Changes);

        assert_eq!(run.exit, HeadlessExit::NotSynced);
        assert!(run.report.contains("notebooklm-py"), "{}", run.report);
    }

    #[test]
    fn background_sync_after_a_failed_one_asks_the_notebook_again() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);
        state.finish_background(&root, Err(CommandError::provider("нет связи")));

        let run = state.sync_in_background(&root, Reach::Changes);

        assert_eq!(run.exit, HeadlessExit::NotSynced);
        assert!(run.report.contains("notebooklm-py"), "{}", run.report);
    }

    #[test]
    fn background_sync_with_nothing_to_send_still_needs_the_consent() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);
        state.set_consent(&root, false).unwrap();

        let run = state.sync_in_background(&root, Reach::Changes);

        assert_eq!(run.exit, HeadlessExit::NotSynced);
        assert_eq!(run.report, NO_CONSENT_SHOWN);
    }

    /// A `notebooklm` that takes every source and keeps the text of the last one in `sent.txt`.
    #[cfg(windows)]
    fn recording_cli(folder: &Path) -> Settings {
        let batch = folder.join("notebooklm.bat");
        fs::write(
            &batch,
            "@echo off\r\n\
             if \"%1 %2\"==\"source list\" echo {\"sources\": []}\r\n\
             if \"%1 %2\"==\"source wait\" echo {}\r\n\
             if \"%1\"==\"auth\" echo {}\r\n\
             if not \"%1 %2\"==\"source add\" exit /b 0\r\n\
             findstr \"^\" > \"%~dp0sent.txt\"\r\n\
             echo {\"source\": {\"id\": \"s1\"}}\r\n",
        )
        .unwrap();
        Settings {
            mode: Mode::Normal,
            notebooklm_path: Some(batch.display().to_string()),
            ..Settings::default()
        }
    }

    /// A project with a package of each layer: three to send, and pairs for an analysis to ask of.
    #[cfg(windows)]
    fn project_of_three_packages() -> (tempfile::TempDir, PathBuf) {
        let (project, root) = project_with_glossary();
        for (path, text) in [
            (
                "docs/client/project.md",
                "# Заказ\n\nНужна оплата картой.\n",
            ),
            ("src/payment.ts", "export const card = false;\n"),
        ] {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        (project, root)
    }

    const WITHDRAWN: &str = "{\"notebook_upload\": false}";
    const DAMAGED: &str = "{ merge left half done";

    /// A `notebooklm` during whose first call of `during` ("source add", "source list") the
    /// notebook's consent is withdrawn in the project's file.
    #[cfg(windows)]
    fn cli_withdrawing_during(folder: &Path, root: &Path, during: &str, live: &[&str]) -> Settings {
        cli_leaving(WITHDRAWN, folder, root, during, live)
    }

    /// A `notebooklm` during whose first call of `during` the project's settings become `left`. It
    /// lists the sources `live`, answers every question, and keeps a line per source sent in
    /// `sent.txt` and per question in `asked.txt`.
    #[cfg(windows)]
    fn cli_leaving(
        left: &str,
        folder: &Path,
        root: &Path,
        during: &str,
        live: &[&str],
    ) -> Settings {
        let sources: Vec<_> = live
            .iter()
            .map(|id| json!({ "id": id, "title": "source" }))
            .collect();
        fs::write(
            folder.join("sources.json"),
            json!({ "sources": sources }).to_string(),
        )
        .unwrap();
        let batch = folder.join("notebooklm.bat");
        let settings = root.join(consent::CONSENT_FILE);
        fs::write(
            &batch,
            format!(
                "@echo off\r\n\
                 if not \"%1 %2\"==\"{during}\" goto answer\r\n\
                 if exist \"%~dp0withdrawn.txt\" goto answer\r\n\
                 echo {left}> \"{}\"\r\n\
                 echo withdrawn> \"%~dp0withdrawn.txt\"\r\n\
                 :answer\r\n\
                 if \"%1 %2\"==\"source list\" type \"%~dp0sources.json\"\r\n\
                 if \"%1 %2\"==\"source wait\" echo {{}}\r\n\
                 if \"%1\"==\"auth\" echo {{}}\r\n\
                 if \"%1\"==\"ask\" echo asked>> \"%~dp0asked.txt\"\r\n\
                 if \"%1\"==\"ask\" echo {{\"answer\": \"Yes.\"}}\r\n\
                 if not \"%1 %2\"==\"source add\" exit /b 0\r\n\
                 findstr \"^\" > nul\r\n\
                 echo sent>> \"%~dp0sent.txt\"\r\n\
                 echo {{\"source\": {{\"id\": \"s1\"}}}}\r\n",
                settings.display()
            ),
        )
        .unwrap();
        Settings {
            mode: Mode::Normal,
            notebooklm_path: Some(batch.display().to_string()),
            ..Settings::default()
        }
    }

    #[cfg(windows)]
    fn lines_of(folder: &Path, name: &str) -> usize {
        fs::read_to_string(folder.join(name)).map_or(0, |text| text.lines().count())
    }

    #[cfg(windows)]
    #[test]
    fn consent_withdrawn_mid_sync_lets_the_window_send_no_other_package() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_of_three_packages();
        let state = synced_project_without_cli(data.path(), &root);
        state
            .set_settings(cli_withdrawing_during(cli.path(), &root, "source add", &[]))
            .unwrap();

        let ended = state.sync(&root);

        assert_eq!(lines_of(cli.path(), "sent.txt"), 1);
        let error = ended.unwrap_err();
        assert_eq!(error.kind, ErrorKind::NoConsent, "{}", error.message);
        assert_eq!(error.message, NO_CONSENT_SHOWN);
    }

    #[cfg(windows)]
    #[test]
    fn consent_withdrawn_mid_sync_lets_the_hook_send_no_other_package() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_of_three_packages();
        let state = synced_project_without_cli(data.path(), &root);
        state
            .set_settings(cli_withdrawing_during(cli.path(), &root, "source add", &[]))
            .unwrap();

        let run = state.sync_in_background(&root, Reach::Notebook);

        assert_eq!(lines_of(cli.path(), "sent.txt"), 1);
        assert_eq!(run.exit, HeadlessExit::NotSynced);
        assert_eq!(run.report, NO_CONSENT_SHOWN);
        let recorded = state.last_background_sync(&root).unwrap().outcome;
        assert_eq!(
            serde_json::to_value(recorded).unwrap()["error"]["kind"],
            "no_consent"
        );
    }

    #[cfg(windows)]
    #[test]
    fn consent_withdrawn_mid_sync_and_given_back_in_the_file_has_the_rest_sent_at_once() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_of_three_packages();
        let state = synced_project_without_cli(data.path(), &root);
        state
            .set_settings(cli_withdrawing_during(cli.path(), &root, "source add", &[]))
            .unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        assert_eq!(lines_of(cli.path(), "sent.txt"), 1);
        let status = status_json(&state, &root);
        assert_eq!(status["state"], "not_sent", "{status}");
        let answer = state
            .ask_in_discussion(&root, &first_chat(&state, &root), "Нужна ли оплата?")
            .unwrap();
        assert!(
            answer.knowledge_may_be_stale,
            "the notebook holds one new package of three"
        );

        consent::write(&root, true).unwrap();
        state.auto_sync_step(start + secs(1));

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "fresh", "{status}");
        assert_eq!(
            lines_of(cli.path(), "sent.txt"),
            4,
            "the one sent before, and all three to a notebook that lists none"
        );
    }

    #[test]
    fn consent_withdrawn_ends_what_asks_the_notebook_of_that_project_only() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other, elsewhere) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_consent(&root, true).unwrap();
        state.set_consent(&elsewhere, true).unwrap();
        let key = core_sync::project_key(&root).unwrap();
        let asking = [
            CreationKind::Summary,
            CreationKind::Draft,
            CreationKind::Analysis,
        ]
        .map(|kind| state.start_creation(key.clone(), kind));
        let media = state.start_creation(key, CreationKind::Media);
        let ended = || asking.each_ref().map(|mark| mark.cancel.is_cancelled());

        state.set_consent(&elsewhere, false).unwrap();
        state.set_consent(&root, true).unwrap();
        assert_eq!(ended(), [false; 3]);
        state.set_consent(&root, false).unwrap();

        assert_eq!(ended(), [true; 3], "they go on without consent");
        assert!(
            !media.cancel.is_cancelled(),
            "media send nothing of the project"
        );
    }

    #[test]
    fn consent_withdrawn_leaves_an_analysis_at_its_sync_to_end_the_package_under_way() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let key = core_sync::project_key(&root).unwrap();
        let creation = state.start_creation(key.clone(), CreationKind::Analysis);
        let mark = state.start_analysis(key);

        state.set_consent(&root, false).unwrap();
        assert!(!creation.cancel.is_cancelled(), "a package is cut short");

        mark.step(&AnalysisStep::Placing);
        state.set_consent(&root, false).unwrap();
        assert!(creation.cancel.is_cancelled());
    }

    /// How an analysis ends whose consent is withdrawn during the call `during` of its sync, with
    /// every source there already or none; what the window is told of it then; and how many
    /// sources and questions went out.
    #[cfg(windows)]
    fn analysis_withdrawn(
        during: &str,
        all_there: bool,
    ) -> (
        Result<SavedReport, CommandError>,
        serde_json::Value,
        usize,
        usize,
    ) {
        analysis_left_with(WITHDRAWN, during, all_there)
    }

    /// As `analysis_withdrawn`, the project's settings becoming `left`.
    #[cfg(windows)]
    fn analysis_left_with(
        left: &str,
        during: &str,
        all_there: bool,
    ) -> (
        Result<SavedReport, CommandError>,
        serde_json::Value,
        usize,
        usize,
    ) {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_of_three_packages();
        let state = synced_project_without_cli(data.path(), &root);
        let manifest = state
            .manifests_for(ProviderChoice::NotebookLm)
            .load(&core_sync::project_key(&root).unwrap())
            .unwrap();
        let live: Vec<&str> = manifest
            .packages
            .values()
            .map(|package| package.source_id.0.as_str())
            .filter(|_| all_there)
            .collect();
        state
            .set_settings(cli_leaving(left, cli.path(), &root, during, &live))
            .unwrap();

        let ended = state.analyze(&root);

        (
            ended,
            serde_json::to_value(state.analysis_state(&root)).unwrap(),
            lines_of(cli.path(), "sent.txt"),
            lines_of(cli.path(), "asked.txt"),
        )
    }

    #[cfg(windows)]
    #[test]
    fn consent_withdrawn_during_the_sync_of_an_analysis_lets_it_ask_nothing() {
        for (during, all_there, expected_sent) in
            [("source add", false, 1), ("source list", true, 0)]
        {
            let (ended, state, sent, asked) = analysis_withdrawn(during, all_there);

            assert_eq!((sent, asked), (expected_sent, 0), "{during}");
            let error = ended.unwrap_err();
            assert_eq!(
                error.kind,
                ErrorKind::Cancelled,
                "{during}: {}",
                error.message
            );
            assert_eq!(error.message, "Создание отменено", "{during}");
            assert_eq!(state, idle(), "{during}: told as a failure");
        }
    }

    #[cfg(windows)]
    #[test]
    fn settings_damaged_during_an_analysis_stop_it_and_are_named() {
        for (during, all_there) in [("source add", false), ("source list", true)] {
            let (ended, state, _, asked) = analysis_left_with(DAMAGED, during, all_there);

            assert_eq!(asked, 0, "{during}");
            let error = ended.unwrap_err();
            assert_eq!(error.kind, ErrorKind::NoConsent, "{during}");
            assert!(
                error.message.contains(".livingdocs.json не читается"),
                "{during}: {}",
                error.message
            );
            assert_eq!(state["state"], "failed", "{during}: {state}");
        }
    }

    /// Starts a background sync of an edited project while another process holds the sync lock,
    /// does `meanwhile` once the packages are built, and lets it go on. Tells how the sync ended
    /// and what it sent.
    #[cfg(windows)]
    fn background_sync_that_waited(
        meanwhile: impl FnOnce(&Path, &Path),
    ) -> (BackgroundRun, Option<String>) {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);
        state.set_settings(recording_cli(cli.path())).unwrap();
        fs::write(
            root.join("CONTEXT.md"),
            "# LivingDocs\n\nBuilt before the wait.\n",
        )
        .unwrap();
        let held = hold_sync_lock(data.path());

        let (finished, done) = mpsc::channel();
        let worker = {
            let root = root.clone();
            thread::spawn(move || {
                finished
                    .send(state.sync_in_background(&root, Reach::Changes))
                    .unwrap()
            })
        };
        assert!(done.recv_timeout(Duration::from_secs(4)).is_err());
        meanwhile(data.path(), &root);
        drop(held);
        let run = done.recv_timeout(Duration::from_secs(20)).unwrap();
        worker.join().unwrap();
        (run, fs::read_to_string(cli.path().join("sent.txt")).ok())
    }

    #[cfg(windows)]
    #[test]
    fn background_sync_that_waited_sends_the_project_as_it_is_after_the_wait() {
        let (run, sent) = background_sync_that_waited(|_, root| {
            fs::write(
                root.join("CONTEXT.md"),
                "# LivingDocs\n\nWritten during the wait.\n",
            )
            .unwrap();
        });

        assert_eq!(run.exit, HeadlessExit::Synced, "{}", run.report);
        let sent = sent.expect("nothing was sent");
        assert!(sent.contains("Written during the wait."), "{sent}");
        assert!(!sent.contains("Built before the wait."), "{sent}");
    }

    /// Sends the project as it is now, as the window of another process would.
    fn sync_of_another_process(data: &Path, root: &Path) {
        core_sync::sync_project(
            root,
            &FakeProvider::new(),
            &FileManifestStore::new(
                data.join(MANIFEST_DIR)
                    .join(ProviderChoice::NotebookLm.key()),
            ),
            chrono::Local::now().fixed_offset(),
        )
        .unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn background_sync_sends_nothing_when_another_sent_the_same_during_the_wait() {
        let (run, sent) = background_sync_that_waited(sync_of_another_process);

        assert_eq!(run.exit, HeadlessExit::Synced, "{}", run.report);
        assert_eq!(sent, None);
    }

    #[cfg(windows)]
    #[test]
    fn background_sync_sends_an_edit_saved_after_another_sent_the_text_before_it() {
        let (run, sent) = background_sync_that_waited(|data, root| {
            sync_of_another_process(data, root);
            fs::write(
                root.join("CONTEXT.md"),
                "# LivingDocs\n\nWritten during the wait.\n",
            )
            .unwrap();
        });

        assert_eq!(run.exit, HeadlessExit::Synced, "{}", run.report);
        let sent = sent.expect("nothing was sent");
        assert!(sent.contains("Written during the wait."), "{sent}");
    }

    #[test]
    fn background_sync_does_not_trust_packages_built_before_another_sync() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);
        fs::write(root.join("CONTEXT.md"), "# LivingDocs\n\nSent by both.\n").unwrap();
        let built = state.prepare_background(&root);
        sync_of_another_process(data.path(), &root);

        assert!(
            state
                .sync_what_was_built(&root, Reach::Changes, built)
                .is_none()
        );
    }

    /// Each time the hook gets the lock and lets it go to build anew, another process takes it.
    #[test]
    fn background_sync_kept_waiting_again_and_again_still_leaves_the_notebook_alone() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);
        let mut held = hold_sync_lock(data.path());

        let (finished, done) = mpsc::channel();
        let worker = {
            let root = root.clone();
            thread::spawn(move || {
                finished
                    .send(state.sync_in_background(&root, Reach::Changes))
                    .unwrap()
            })
        };
        for _ in 0..=REBUILDS {
            assert!(done.recv_timeout(Duration::from_secs(4)).is_err());
            drop(held);
            held = hold_sync_lock(data.path());
        }
        drop(held);
        let run = done.recv_timeout(Duration::from_secs(20)).unwrap();
        worker.join().unwrap();

        assert_eq!(run.exit, HeadlessExit::Synced, "{}", run.report);
    }

    #[cfg(windows)]
    #[test]
    fn background_sync_sends_nothing_once_the_mode_was_switched_during_the_wait() {
        let (run, sent) = background_sync_that_waited(|data, _| {
            SettingsStore::new(data.join(SETTINGS_FILE))
                .save(&Settings::default())
                .unwrap();
        });

        assert_eq!(run.exit, HeadlessExit::NotSynced);
        assert_eq!(run.report, FAKE_IN_BACKGROUND);
        assert_eq!(sent, None);
    }

    #[test]
    fn background_sync_refused_before_the_wait_takes_the_consent_given_during_it() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = synced_project_without_cli(data.path(), &root);
        state.set_consent(&root, false).unwrap();
        let state = Arc::new(state);
        let held = hold_sync_lock(data.path());

        let (finished, done) = mpsc::channel();
        let worker = {
            let (state, root) = (Arc::clone(&state), root.clone());
            thread::spawn(move || {
                finished
                    .send(state.sync_in_background(&root, Reach::Changes))
                    .unwrap()
            })
        };
        assert!(done.recv_timeout(Duration::from_secs(4)).is_err());
        state.set_consent(&root, true).unwrap();
        drop(held);
        let run = done.recv_timeout(Duration::from_secs(20)).unwrap();
        worker.join().unwrap();

        assert_eq!(run.exit, HeadlessExit::Synced, "{}", run.report);
    }

    #[test]
    fn fake_provider_supports_media() {
        let data = tempfile::tempdir().unwrap();

        assert!(
            AppState::new(data.path())
                .with_any_folder()
                .media_supported()
        );
    }

    #[test]
    fn media_not_generated_reaches_the_window_as_a_provider_error_without_unavailable() {
        let error = CommandError::from(SyncError::NotGenerated(
            livingdocs_core::provider::ProviderError::MediaTimedOut {
                kind: MediaKind::Podcast,
                minutes: 45,
            },
        ));

        assert_eq!(
            serde_json::to_value(error).unwrap(),
            json!({
                "kind": "provider",
                "message": "Gemini Notebook не успел сгенерировать подкаст за 45 минут. Попробуйте позже"
            })
        );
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

    #[test]
    fn drafting_with_the_real_provider_without_consent_refuses_before_looking_for_the_cli() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();

        let error = state
            .draft_document(&root, &first_chat(&state, &root), "docs/decision.md")
            .unwrap_err();

        assert_eq!(error.kind, ErrorKind::NoConsent);
        assert_eq!(error.message, NO_CONSENT_SHOWN);
    }

    #[test]
    fn a_finished_draft_is_kept_for_its_chat_until_written_or_forgotten() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let chat = first_chat(&state, &root);
        state
            .ask_in_discussion(&root, &chat, "Что такое пакет?")
            .unwrap();

        let draft = state
            .draft_document(&root, &chat, "docs/decision.md")
            .unwrap();
        assert_eq!(state.finished_draft(&root, &chat), Some(draft.clone()));
        assert_eq!(state.finished_draft(&root, "another-chat"), None);
        state.write_draft(&root, &chat, &draft).unwrap();
        assert_eq!(state.finished_draft(&root, &chat), None);

        state.draft_document(&root, &chat, "docs/other.md").unwrap();
        state.forget_draft(&root, &chat);
        assert_eq!(state.finished_draft(&root, &chat), None);

        state.draft_document(&root, &chat, "src/x.md").unwrap_err();
        assert_eq!(state.finished_draft(&root, &chat), None);
    }

    #[test]
    fn a_draft_with_the_fake_provider_needs_no_consent_and_is_written_with_a_mark() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        state
            .ask_in_discussion(&root, &first_chat(&state, &root), "Что такое пакет?")
            .unwrap();

        let draft = state
            .draft_document(&root, &first_chat(&state, &root), "docs/decision.md")
            .unwrap();

        let mut shown = serde_json::to_value(&draft).unwrap();
        let text = shown["text"].take();
        let diff = shown["diff"].take();
        assert_eq!(
            shown,
            json!({
                "path": "docs/decision.md",
                "text": null,
                "base_hash": null,
                "diff": null,
                "warnings": []
            })
        );
        assert_eq!(diff.as_array().map(Vec::len), Some(1), "{diff}");
        assert_eq!(diff[0]["kind"], "added");
        let text = text.as_str().unwrap();
        assert!(
            text.starts_with(
                "# Черновик фейкового блокнота\n\n## Итог обсуждения\n\n\
                 Фейковый блокнот: ответ найден в «Материалы обсуждения», «Глоссарий домена».\
                 \n\n## Источники\n\n- [1] "
            ),
            "{text}"
        );
        state
            .write_draft(&root, &first_chat(&state, &root), &draft)
            .unwrap();
        assert_eq!(
            fs::read_to_string(root.join("docs/decision.md")).unwrap(),
            draft.text
        );
        let remarks = discussion_json(&state, &root)["remarks"].clone();
        assert_eq!(
            remarks[2],
            json!({ "kind": "document", "text": "docs/decision.md", "citations": [], "at": null })
        );
    }

    #[test]
    fn the_draft_of_a_document_there_reaches_the_window_with_its_diff_and_hash() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/decision.md"), "# Решение\nСтарый текст.\n").unwrap();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();

        let draft = state
            .draft_document(&root, &first_chat(&state, &root), "docs/decision.md")
            .unwrap();

        let shown = serde_json::to_value(&draft).unwrap();
        let hash = shown["base_hash"].as_str().unwrap();
        assert!(
            hash.len() == 64 && hash.chars().all(|ch| ch.is_ascii_hexdigit()),
            "{hash}"
        );
        assert_eq!(
            shown["diff"][0],
            json!({ "kind": "removed", "old_start": 1, "new_start": 1, "lines": ["# Решение", "Старый текст."] })
        );
        assert_eq!(shown["diff"][1]["kind"], "added");
        state
            .write_draft(&root, &first_chat(&state, &root), &draft)
            .unwrap();
        assert_eq!(
            fs::read_to_string(root.join("docs/decision.md")).unwrap(),
            draft.text
        );
    }

    #[test]
    fn documents_to_rewrite_are_listed_without_consent() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/decision.md"), "# Решение\n").unwrap();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();

        assert_eq!(
            state.draftable_documents(&root).unwrap(),
            vec!["docs/decision.md".to_string()]
        );
    }

    #[test]
    fn writing_a_draft_sends_nothing_and_needs_no_consent() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        let draft = DocumentDraft {
            path: "docs/decision.md".into(),
            text: "# Решение\n".into(),
            base_hash: None,
            diff: Vec::new(),
            warnings: Vec::new(),
        };

        state
            .write_draft(&root, &first_chat(&state, &root), &draft)
            .unwrap();

        assert_eq!(
            fs::read_to_string(root.join("docs/decision.md")).unwrap(),
            "# Решение\n"
        );
    }

    #[test]
    fn refused_paths_and_writes_reach_the_window_as_refused() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/decision.md"), "# Чужая правка\n").unwrap();
        let draft = DocumentDraft {
            path: "docs/decision.md".into(),
            text: "# Решение\n".into(),
            base_hash: None,
            diff: Vec::new(),
            warnings: Vec::new(),
        };

        assert_eq!(
            serde_json::to_value(
                state
                    .draft_document(&root, &first_chat(&state, &root), "src/x.md")
                    .unwrap_err()
            )
            .unwrap(),
            json!({
                "kind": "refused",
                "message": "src/x.md: этот файл не попадёт в блокнот — выберите docs/*.md, \
                            docs/adr, docs/specs, docs/issues или docs/client"
            })
        );
        assert_eq!(
            serde_json::to_value(
                state
                    .write_draft(&root, &first_chat(&state, &root), &draft)
                    .unwrap_err()
            )
            .unwrap(),
            json!({
                "kind": "refused",
                "message": "docs/decision.md: файл изменился после оформления — оформите заново"
            })
        );
        assert_eq!(
            serde_json::to_value(CommandError::from(SyncError::DraftNotComposed(
                "Блокнот не составил план".into()
            )))
            .unwrap(),
            json!({ "kind": "refused", "message": "Блокнот не составил план" })
        );
    }

    #[test]
    fn a_document_edit_reads_the_file_whole_saves_it_and_tells_a_file_changed_since() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        fs::create_dir_all(root.join("docs")).unwrap();
        let secret = "API_KEY = \"abcd1234abcd1234abcd1234\"";
        fs::write(
            root.join("docs/decision.md"),
            format!("# Решение\n{secret}\n"),
        )
        .unwrap();
        let state = AppState::new(data.path()).with_any_folder();

        let source = state.document_source(&root, "docs/decision.md").unwrap();
        assert_eq!(source.text, format!("# Решение\n{secret}\n"));
        let changes = state
            .document_changes(&root, "docs/decision.md", "# Решение\nНовый текст.\n")
            .unwrap();
        assert!(
            changes
                .iter()
                .any(|block| block.lines == vec!["Новый текст.".to_string()])
        );
        let saved = state
            .save_document(
                &root,
                "docs/decision.md",
                "# Решение\nНовый текст.\n",
                &source.sha256,
            )
            .unwrap();
        let again = state
            .save_document(
                &root,
                "docs/decision.md",
                "# Решение\nЕщё.\n",
                &source.sha256,
            )
            .unwrap();

        assert_eq!(serde_json::to_value(&saved).unwrap()["state"], "saved");
        assert_eq!(serde_json::to_value(&again).unwrap()["state"], "changed");
        assert_eq!(
            fs::read_to_string(root.join("docs/decision.md")).unwrap(),
            "# Решение\nНовый текст.\n"
        );
    }

    #[test]
    fn the_test_mode_refuses_to_save_a_document_of_another_folder() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/decision.md"), "# Решение\n").unwrap();
        let state = AppState::new(data.path());
        let base = state
            .document_source(&root, "docs/decision.md")
            .unwrap()
            .sha256;

        assert!(
            state
                .save_document(&root, "docs/decision.md", "# Подмена\n", &base)
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(root.join("docs/decision.md")).unwrap(),
            "# Решение\n"
        );
    }

    #[test]
    fn a_typed_text_is_read_with_the_same_lines_cut_out_as_an_opened_file() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let text = "# LivingDocs\n\npassword: hunter2!\n\nСм. [план](plan.md)\n";
        fs::write(root.join("CONTEXT.md"), text).unwrap();
        let state = AppState::new(data.path()).with_any_folder();
        let source = state.document_source(&root, "CONTEXT.md").unwrap();
        assert_eq!(source.text, text);

        let readable = tauri::async_runtime::block_on(readable_text(source.text)).unwrap();

        assert_eq!(
            readable,
            "# LivingDocs\n\n[строка вырезана: похожа на секрет]\n\nСм. [план](plan.md)\n"
        );
        assert_eq!(
            readable,
            state.open_file(&root, "CONTEXT.md").unwrap().before
        );
    }

    #[test]
    fn the_test_mode_saves_code_of_the_test_project_alone_until_a_reset() {
        let data = tempfile::tempdir().unwrap();
        let (_project, other) = project_with_glossary();
        let state = AppState::new(data.path());
        let ours = state.open_test_project().unwrap();
        let code = "src/discount.ts";
        let given = fs::read_to_string(ours.join(code)).unwrap();
        fs::create_dir_all(other.join("src")).unwrap();
        fs::write(other.join(code), &given).unwrap();
        let save = |root: &Path| {
            let source = state.document_source(root, code).unwrap();
            let edited = source.text.replace("0.15", "0.10");
            assert_ne!(edited, source.text);
            state.save_document(root, code, &edited, &source.sha256)
        };

        let refused = save(&other).unwrap_err();
        let saved = save(&ours).unwrap();

        assert!(
            refused.message.contains("тестовом режиме"),
            "{}",
            refused.message
        );
        assert_eq!(fs::read_to_string(other.join(code)).unwrap(), given);
        assert_eq!(serde_json::to_value(&saved).unwrap()["state"], "saved");
        assert!(
            fs::read_to_string(ours.join(code))
                .unwrap()
                .contains("0.10")
        );
        state.reset_test_project().unwrap();
        assert_eq!(fs::read_to_string(ours.join(code)).unwrap(), given);
    }

    /// A version is brought back in the test project alone, and a reset takes the versions away.
    #[test]
    fn the_versions_of_an_original_stay_in_the_test_project_until_a_reset() {
        let data = tempfile::tempdir().unwrap();
        let (_project, other) = project_with_glossary();
        let state = AppState::new(data.path());
        let ours = state.open_test_project().unwrap();
        let letter = "docs/client/originals/brief.md";
        let versions = "docs/client/originals/.versions";
        let given = fs::read(ours.join(letter)).unwrap();
        fs::create_dir_all(other.join(versions).join("brief.md")).unwrap();
        fs::write(other.join(letter), "# Письмо\n").unwrap();
        fs::write(
            other.join(versions).join("brief.md/as-came.md"),
            "# Раньше\n",
        )
        .unwrap();
        let bring_back = |root: &Path| {
            let source = state.document_source(root, letter).unwrap();
            state.restore_version(root, letter, "as-came", &source.sha256)
        };

        let refused = bring_back(&other).unwrap_err();
        let source = state.document_source(&ours, letter).unwrap();
        let edited = format!("{}\nДобавьте чай.\n", source.text);
        state
            .save_document(&ours, letter, &edited, &source.sha256)
            .unwrap();
        assert_ne!(fs::read(ours.join(letter)).unwrap(), given);
        let kept = original_versions::original_versions(&ours, letter).unwrap();
        let restored = bring_back(&ours).unwrap();

        assert!(
            refused.message.contains("тестовом режиме"),
            "{}",
            refused.message
        );
        assert_eq!(
            fs::read_to_string(other.join(letter)).unwrap(),
            "# Письмо\n"
        );
        assert_eq!(kept.len(), 2, "{kept:?}");
        assert_eq!(serde_json::to_value(&restored).unwrap()["state"], "saved");
        assert_eq!(fs::read(ours.join(letter)).unwrap(), given);
        assert!(ours.join(versions).exists());
        state.reset_test_project().unwrap();
        assert_eq!(fs::read(ours.join(letter)).unwrap(), given);
        assert!(!ours.join(versions).exists());
    }

    #[test]
    fn a_summary_with_the_real_provider_without_consent_refuses_before_looking_for_the_cli() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();

        let error = state.summarize_project(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::NoConsent);
        assert_eq!(error.message, NO_CONSENT_SHOWN);
    }

    #[test]
    fn a_summary_with_the_fake_provider_needs_no_consent_and_leaves_the_chat_alone() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();

        let summary = state.summarize_project(&root).unwrap();

        let shown = serde_json::to_value(&summary).unwrap();
        assert_eq!(shown["warnings"], json!([]));
        let answer = shown["answer"]["answer"].as_str().unwrap();
        assert!(!answer.is_empty(), "{shown}");
        assert!(shown["answer"]["citations"].is_array(), "{shown}");
        assert!(root.join(shown["path"].as_str().unwrap()).is_file());
        assert_eq!(discussion_json(&state, &root)["remarks"], json!([]));
    }

    #[test]
    fn summary_step_is_told_for_its_project_while_it_runs_and_forgotten_after() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other_project, other) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let shown = |root: &Path| serde_json::to_value(state.discussion_step(root)).unwrap();
        assert_eq!(shown(&root), json!(null));

        let mark = state.mark_discussion_step(core_sync::project_key(&root).unwrap());
        mark.step(DiscussionStep::Materials);
        assert_eq!(shown(&root), json!("materials"));
        assert_eq!(shown(&other), json!(null));
        mark.step(DiscussionStep::Asking);
        assert_eq!(shown(&root), json!("asking"));
        mark.step(DiscussionStep::Planning);
        assert_eq!(shown(&root), json!("planning"));
        mark.step(DiscussionStep::Intro);
        assert_eq!(shown(&root), json!("intro"));
        mark.step(DiscussionStep::Section { number: 2, of: 5 });
        assert_eq!(shown(&root), json!({ "section": { "number": 2, "of": 5 } }));
        drop(mark);

        assert_eq!(shown(&root), json!(null));
    }

    #[test]
    fn a_summary_with_a_report_on_the_fake_provider_puts_it_into_the_materials() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        fs::create_dir_all(root.join("docs/mismatches")).unwrap();
        fs::write(
            root.join("docs/mismatches/2026-11-08-0346.json"),
            r#"{"started_at":"2026-11-08T03:46:00+02:00","commit":null,"pairs":[
                {"left":"client","right":"code","state":"no_mismatches"}]}"#,
        )
        .unwrap();

        state.summarize_project(&root).unwrap();

        let notebook = state.fake.notebooks()[0].id.clone();
        let titles: Vec<String> = state
            .fake
            .list_sources(&notebook)
            .unwrap()
            .into_iter()
            .map(|source| source.title)
            .collect();
        assert!(
            titles.contains(&"Материалы обсуждения".to_string()),
            "{titles:?}"
        );
        assert_eq!(state.discussion_step(&root), None);
    }

    #[test]
    fn a_draft_on_the_fake_provider_puts_the_discussion_into_the_materials() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        state
            .ask_in_discussion(&root, &first_chat(&state, &root), "Что такое пакет?")
            .unwrap();

        state
            .draft_document(&root, &first_chat(&state, &root), "docs/decision.md")
            .unwrap();

        let notebook = state.fake.notebooks()[0].id.clone();
        let titles: Vec<String> = state
            .fake
            .list_sources(&notebook)
            .unwrap()
            .into_iter()
            .map(|source| source.title)
            .collect();
        assert!(
            titles.contains(&"Материалы обсуждения".to_string()),
            "{titles:?}"
        );
        assert_eq!(state.discussion_step(&root), None);
    }

    #[test]
    fn a_summary_before_any_sync_reaches_the_window_as_not_synced() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let error = state.summarize_project(&root).unwrap_err();

        assert_eq!(error.kind, ErrorKind::NotSynced, "{}", error.message);
    }

    fn status_json(state: &AppState, root: &Path) -> serde_json::Value {
        serde_json::to_value(state.knowledge_status(root)).unwrap()
    }

    fn glossary_status(status: &serde_json::Value) -> serde_json::Value {
        status["summary"]["packages"]
            .as_array()
            .expect("a summary with packages")
            .iter()
            .find(|package| package["name"] == "Глоссарий домена")
            .expect("the glossary package")["status"]
            .clone()
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn opening_a_project_syncs_it_at_once_and_tells_knowledge_is_fresh() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let start = Instant::now();

        state.open_project(&root).unwrap();
        assert_eq!(status_json(&state, &root)["state"], "idle");
        state.auto_sync_step(start);

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "fresh");
        assert_eq!(status["summary"]["project"], "LivingDocs");
        assert_eq!(glossary_status(&status), "added");
        assert!(status["finished_at"].is_string(), "{status}");
        assert_eq!(status["error"], json!(null));
    }

    /// A layer model the test answers for: it tells when it is asked, then waits for the reply.
    struct AskedLayerModel {
        asked: Mutex<mpsc::Sender<()>>,
        reply: Mutex<mpsc::Receiver<Result<Vec<LayerRule>, ClaudeCodeError>>>,
    }

    impl LayerModel for AskedLayerModel {
        fn rules(&self, _: &Path, _: &str) -> Result<Vec<LayerRule>, ClaudeCodeError> {
            lock(&self.asked).send(()).unwrap();
            lock(&self.reply).recv_timeout(secs(10)).unwrap()
        }
    }

    type LayerReply = mpsc::Sender<Result<Vec<LayerRule>, ClaudeCodeError>>;

    fn asked_layer_model() -> (AskedLayerModel, mpsc::Receiver<()>, LayerReply) {
        let (asked, was_asked) = mpsc::channel();
        let (answer, reply) = mpsc::channel();
        let model = AskedLayerModel {
            asked: Mutex::new(asked),
            reply: Mutex::new(reply),
        };
        (model, was_asked, answer)
    }

    fn client_rules() -> Result<Vec<LayerRule>, ClaudeCodeError> {
        Ok(vec![
            LayerRule {
                path: "CONTEXT.md".into(),
                layer: FileLayer::Docs,
            },
            LayerRule {
                path: "notes".into(),
                layer: FileLayer::Client,
            },
        ])
    }

    /// The glossary and a letter of the client in a folder the app knows nothing of.
    fn project_with_letter() -> (tempfile::TempDir, PathBuf) {
        let (project, root) = project_with_glossary();
        fs::create_dir(root.join("notes")).unwrap();
        fs::write(root.join("notes/letter.md"), "# Письмо\n").unwrap();
        (project, root)
    }

    fn kept_layers(root: &Path) -> serde_json::Value {
        match fs::read_to_string(root.join(".livingdocs.json")) {
            Ok(text) => serde_json::from_str::<serde_json::Value>(&text).unwrap()["layers"].clone(),
            Err(_) => json!(null),
        }
    }

    fn client_package_status(status: &serde_json::Value) -> serde_json::Value {
        status["summary"]["packages"]
            .as_array()
            .expect("a summary with packages")
            .iter()
            .find(|package| package["name"] == "Документация заказчика")
            .expect("the client's package")["status"]
            .clone()
    }

    #[test]
    fn opening_a_project_marks_its_layers_once_and_syncs_by_them() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        let (model, asked, answer) = asked_layer_model();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_layer_model(model);
        answer.send(client_rules()).unwrap();
        let start = Instant::now();

        state.open_project(&root).unwrap();
        state.auto_sync_step(start);

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "fresh");
        assert_eq!(
            status["layers"],
            json!({ "state": "marked", "client": 1, "docs": 1, "code": 0 })
        );
        assert_eq!(client_package_status(&status), "added");
        assert_eq!(
            kept_layers(&root),
            json!({ "claude_code": { "client": ["notes/letter.md"], "docs": ["CONTEXT.md"] } })
        );

        state.open_project(&root).unwrap();
        state.auto_sync_step(start + secs(1));

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "fresh");
        assert_eq!(status["layers"], json!(null));
        assert_eq!(client_package_status(&status), "unchanged");
        assert_eq!(asked.try_iter().count(), 1, "the layers were marked twice");
    }

    #[test]
    fn layers_that_could_not_be_marked_follow_from_the_folders_and_are_not_tried_again() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        let (model, asked, answer) = asked_layer_model();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_layer_model(model);
        answer.send(Err(ClaudeCodeError::TimedOut)).unwrap();
        let start = Instant::now();

        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        state.project_changed(&root, start + secs(1));
        state.auto_sync_step(start + secs(40));

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "fresh");
        assert_eq!(
            status["layers"],
            json!({ "state": "not_marked", "reason": "Claude Code не ответил вовремя" })
        );
        assert_eq!(client_package_status(&status), "skipped");
        assert_eq!(glossary_status(&status), "unchanged");
        assert!(!root.join(".livingdocs.json").exists());
        assert_eq!(asked.try_iter().count(), 1, "a failed marking was repeated");
    }

    #[test]
    fn layers_that_could_not_be_marked_are_not_tried_again_by_a_resync() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        let (model, asked, answer) = asked_layer_model();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_layer_model(model);
        answer.send(Err(ClaudeCodeError::TimedOut)).unwrap();
        answer.send(client_rules()).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);

        state
            .set_settings(Settings {
                notebooklm_path: Some("elsewhere".into()),
                ..state.settings()
            })
            .unwrap();
        state.auto_sync_step(start + secs(1));
        assert_eq!(asked.try_iter().count(), 1, "a resync marked the layers");

        state.open_project(&root).unwrap();
        state.auto_sync_step(start + secs(2));
        assert_eq!(asked.try_iter().count(), 1, "a new opening did not");
        assert_eq!(status_json(&state, &root)["layers"]["state"], "marked");
    }

    #[test]
    fn layers_kept_in_a_shape_not_understood_are_told_and_left_alone() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        let (model, asked, _answer) = asked_layer_model();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_layer_model(model);
        let damaged = r#"{ "layers": { "person": "notes" } }"#;
        fs::write(root.join(".livingdocs.json"), damaged).unwrap();

        state.open_project(&root).unwrap();
        state.auto_sync_step(Instant::now());

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "fresh");
        assert_eq!(status["layers"]["state"], "not_marked");
        assert!(
            status["layers"]["reason"]
                .as_str()
                .unwrap()
                .contains(".livingdocs.json"),
            "{status}"
        );
        assert_eq!(
            fs::read_to_string(root.join(".livingdocs.json")).unwrap(),
            damaged
        );
        assert_eq!(asked.try_iter().count(), 0);
    }

    /// Opens the project, waits until its layers are being marked, does `meanwhile`, lets the
    /// model answer and tells what the step left.
    fn while_layers_are_marked(root: &Path, meanwhile: impl FnOnce(&AppState)) -> AppState {
        let data = tempfile::tempdir().unwrap();
        let (model, asked, answer) = asked_layer_model();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_layer_model(model);
        state.open_project(root).unwrap();
        thread::scope(|scope| {
            let step = scope.spawn(|| state.auto_sync_step(Instant::now()));
            asked.recv_timeout(secs(10)).unwrap();
            assert_eq!(status_json(&state, root)["state"], "marking");
            assert!(!state.sync_lock_busy(), "the marking holds the sync lock");
            assert_eq!(state.running_operation(), None);
            meanwhile(&state);
            answer.send(client_rules()).unwrap();
            step.join().unwrap();
        });
        state
    }

    #[test]
    fn opening_another_project_cancels_the_marking_of_layers_and_keeps_nothing() {
        let (_project, root) = project_with_letter();
        let (_other_dir, other) = project_with_glossary();

        let state = while_layers_are_marked(&root, |state| state.open_project(&other).unwrap());

        assert_eq!(kept_layers(&root), json!(null));
        assert_eq!(status_json(&state, &other)["state"], "idle");
    }

    #[test]
    fn opening_the_same_project_again_lets_the_marking_of_layers_go_on() {
        let (_project, root) = project_with_letter();

        while_layers_are_marked(&root, |state| state.open_project(&root).unwrap());

        assert_eq!(
            kept_layers(&root)["claude_code"]["client"],
            json!(["notes/letter.md"])
        );
    }

    #[test]
    fn a_switch_of_the_mode_cancels_the_marking_of_layers_and_keeps_nothing() {
        let (_project, root) = project_with_letter();

        let state = while_layers_are_marked(&root, |state| {
            state.set_settings(real_provider_without_cli()).unwrap()
        });

        assert_eq!(kept_layers(&root), json!(null));
        assert_eq!(status_json(&state, &root)["summary"], json!(null));
    }

    #[test]
    fn layers_wait_for_the_consent_while_the_sync_goes_by_folders() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_edit_model_program(CLAUDE_NOWHERE);
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();

        state.auto_sync_step(start);
        let unasked = status_json(&state, &root);
        state.set_edit_model_consent(&root, true).unwrap();
        state.auto_sync_step(start + secs(1));
        let asked = status_json(&state, &root);

        assert_eq!(unasked["layers"], json!({ "state": "needs_consent" }));
        assert!(unasked["finished_at"].is_string(), "no sync was tried");
        assert_eq!(asked["layers"]["state"], "not_marked");
        assert!(
            asked["layers"]["reason"]
                .as_str()
                .unwrap()
                .starts_with("Нужен Claude Code"),
            "{asked}"
        );
        assert_ne!(asked["finished_at"], unasked["finished_at"]);
        assert_eq!(kept_layers(&root), json!(null));
    }

    #[test]
    fn layers_are_not_marked_once_the_consent_is_refused() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_edit_model_program(CLAUDE_NOWHERE);
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();
        state.set_edit_model_consent(&root, false).unwrap();

        state.open_project(&root).unwrap();
        state.auto_sync_step(Instant::now());

        assert_eq!(
            status_json(&state, &root)["layers"],
            json!({ "state": "not_marked", "reason": NO_EDIT_MODEL_CONSENT_SHOWN })
        );
    }

    #[test]
    fn the_stop_hooks_sync_leaves_the_layers_unmarked() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_edit_model_program(CLAUDE_NOWHERE);
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();
        state.set_edit_model_consent(&root, true).unwrap();
        state.open_project(&root).unwrap();

        state.sync_in_background(&root, Reach::Changes);

        assert_eq!(status_json(&state, &root)["layers"], json!(null));
        assert_eq!(kept_layers(&root), json!(null));
    }

    /// A project marked on opening, with the letter the client's and the glossary technical; the
    /// model waits for the next replies.
    fn marked_project() -> (
        tempfile::TempDir,
        tempfile::TempDir,
        PathBuf,
        AppState,
        mpsc::Receiver<()>,
        LayerReply,
        Instant,
    ) {
        let data = tempfile::tempdir().unwrap();
        let (project, root) = project_with_letter();
        let (model, asked, answer) = asked_layer_model();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_layer_model(model);
        answer.send(client_rules()).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        assert_eq!(asked.try_iter().count(), 1);
        (data, project, root, state, asked, answer, start)
    }

    /// Writes the file and lets the quiet period pass, as the watcher would have it.
    fn sync_with_new_file(state: &AppState, root: &Path, path: &str, at: Instant) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, format!("# {path}\n")).unwrap();
        state.project_changed(root, at);
        state.auto_sync_step(at + secs(31));
    }

    #[test]
    fn layers_of_new_files_are_marked_before_the_sync_of_the_window() {
        let (_data, _project, root, state, asked, answer, start) = marked_project();
        answer.send(client_rules()).unwrap();

        sync_with_new_file(&state, &root, "notes/second.md", start + secs(1));

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "fresh");
        assert_eq!(
            status["layers"],
            json!({ "state": "marked", "client": 2, "docs": 1, "code": 0 })
        );
        assert_eq!(status["unmarked_files"], 0);
        assert_eq!(client_package_status(&status), "replaced");
        assert_eq!(
            kept_layers(&root)["claude_code"]["client"],
            json!(["notes/letter.md", "notes/second.md"])
        );
        assert_eq!(asked.try_iter().count(), 1);
    }

    #[test]
    fn layers_of_new_files_that_could_not_be_marked_leave_them_waiting_and_the_rest_synced() {
        let (_data, _project, root, state, asked, answer, start) = marked_project();
        answer.send(Err(ClaudeCodeError::TimedOut)).unwrap();

        sync_with_new_file(&state, &root, "notes/second.md", start + secs(1));

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "fresh");
        assert_eq!(status["unmarked_files"], 1);
        assert_eq!(
            status["layers"],
            json!({ "state": "not_marked", "reason": "Claude Code не ответил вовремя" })
        );
        assert_eq!(client_package_status(&status), "unchanged");
        assert_eq!(asked.try_iter().count(), 1);

        state.project_changed(&root, start + secs(40));
        state.auto_sync_step(start + secs(80));
        assert_eq!(asked.try_iter().count(), 0, "a failed marking was repeated");

        answer.send(client_rules()).unwrap();
        sync_with_new_file(&state, &root, "notes/third.md", start + secs(90));
        assert_eq!(
            asked.try_iter().count(),
            1,
            "another new file is worth a run"
        );
        let status = status_json(&state, &root);
        assert_eq!(status["unmarked_files"], 0);
        assert_eq!(status["layers"]["client"], 3);
    }

    #[test]
    fn layers_the_person_sets_by_hand_cost_no_run_and_end_the_waiting() {
        let (_data, _project, root, state, asked, answer, start) = marked_project();
        answer.send(Err(ClaudeCodeError::TimedOut)).unwrap();
        fs::write(root.join("notes/second.md"), "# Второе\n").unwrap();
        sync_with_new_file(&state, &root, "notes/third.md", start + secs(1));
        assert_eq!(status_json(&state, &root)["unmarked_files"], 2);
        asked.try_iter().count();

        state
            .set_files_layer(&root, &["notes/second.md"], FileLayer::Client)
            .unwrap();
        state.project_changed(&root, start + secs(40));
        state.auto_sync_step(start + secs(80));
        let one_left = status_json(&state, &root);
        state
            .set_files_layer(&root, &["notes/third.md"], FileLayer::None)
            .unwrap();
        state.project_changed(&root, start + secs(90));
        state.auto_sync_step(start + secs(130));
        let none_left = status_json(&state, &root);

        assert_eq!(one_left["unmarked_files"], 1);
        assert_eq!(one_left["layers"]["state"], "not_marked");
        assert_eq!(client_package_status(&one_left), "replaced");
        assert_eq!(none_left["unmarked_files"], 0);
        assert_eq!(
            none_left["layers"],
            json!({ "state": "marked", "client": 2, "docs": 1, "code": 0 })
        );
        assert_eq!(asked.try_iter().count(), 0);
    }

    #[test]
    fn layers_no_rule_covers_wait_for_the_person_and_are_not_asked_about_again() {
        let (_data, _project, root, state, asked, answer, start) = marked_project();
        answer.send(client_rules()).unwrap();
        fs::write(root.join("notes/second.md"), "# Второе\n").unwrap();

        sync_with_new_file(&state, &root, "drafts/idea.md", start + secs(1));
        state.project_changed(&root, start + secs(40));
        state.auto_sync_step(start + secs(80));

        let status = status_json(&state, &root);
        assert_eq!(status["unmarked_files"], 1);
        assert_eq!(status["layers"]["state"], "marked");
        assert_eq!(asked.try_iter().count(), 1);
        assert_eq!(
            serde_json::to_value(&state.project_layers(&root).unwrap()[0]).unwrap(),
            json!({ "path": "drafts/idea.md", "layer": null, "by": null })
        );
    }

    #[test]
    fn layers_are_tried_again_when_the_person_asks() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        let (model, asked, answer) = asked_layer_model();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_layer_model(model);
        answer.send(Err(ClaudeCodeError::TimedOut)).unwrap();
        answer.send(client_rules()).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        assert_eq!(status_json(&state, &root)["layers"]["state"], "not_marked");

        state.mark_layers_again(&root).unwrap();
        state.auto_sync_step(start + secs(1));

        assert_eq!(status_json(&state, &root)["layers"]["state"], "marked");
        assert_eq!(asked.try_iter().count(), 2);
    }

    #[test]
    fn a_folder_the_person_marks_is_kept_as_one_change() {
        let (_data, _project, root, state, _asked, _answer, _start) = marked_project();
        fs::write(root.join("notes/second.md"), "# Второе\n").unwrap();

        let files = state
            .set_files_layer(
                &root,
                &["notes/letter.md", "notes/second.md"],
                FileLayer::Docs,
            )
            .unwrap();

        assert_eq!(
            serde_json::to_value(&files).unwrap(),
            json!([
                { "path": "CONTEXT.md", "layer": "docs", "by": "claude_code" },
                { "path": "notes/letter.md", "layer": "docs", "by": "person" },
                { "path": "notes/second.md", "layer": "docs", "by": "person" }
            ])
        );
        assert_eq!(
            kept_layers(&root)["person"],
            json!({ "docs": ["notes/letter.md", "notes/second.md"] })
        );
    }

    #[test]
    fn a_layer_set_by_the_person_is_kept_at_once_and_synced_after_the_quiet_period() {
        let (_data, _project, root, state, asked, _answer, _start) = marked_project();

        let files = state
            .set_files_layer(&root, &["notes/letter.md"], FileLayer::None)
            .unwrap();

        assert_eq!(
            serde_json::to_value(&files).unwrap(),
            json!([
                { "path": "CONTEXT.md", "layer": "docs", "by": "claude_code" },
                { "path": "notes/letter.md", "layer": "none", "by": "person" }
            ])
        );
        assert_eq!(
            kept_layers(&root)["person"],
            json!({ "none": ["notes/letter.md"] })
        );
        state.auto_sync_step(Instant::now() + secs(31));
        let status = status_json(&state, &root);
        assert_ne!(client_package_status(&status), "unchanged");
        assert_eq!(status["layers"]["client"], 0);
        assert_eq!(asked.try_iter().count(), 0);
    }

    #[test]
    fn layers_of_new_files_wait_for_the_consent_in_a_project_marked_by_someone_else() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        layers::write_claude_code(&root, &[("CONTEXT.md".into(), FileLayer::Docs)].into()).unwrap();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_edit_model_program(CLAUDE_NOWHERE);
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();

        state.auto_sync_step(start);
        let unasked = status_json(&state, &root);
        state.set_edit_model_consent(&root, true).unwrap();
        state.auto_sync_step(start + secs(1));
        let asked = status_json(&state, &root);

        assert_eq!(unasked["layers"], json!({ "state": "needs_consent" }));
        assert_eq!(unasked["unmarked_files"], 1);
        assert_eq!(asked["layers"]["state"], "not_marked");
        assert_eq!(asked["unmarked_files"], 1);
    }

    /// A rename there and back, as a branch switch makes it: the mark of the first name went with
    /// the first rename, though no marking ever failed.
    #[test]
    fn layers_of_a_file_that_lost_its_mark_are_asked_about_again() {
        let (_data, _project, root, state, asked, answer, start) = marked_project();
        let (letter, renamed) = (root.join("notes/letter.md"), root.join("notes/b.md"));
        answer.send(client_rules()).unwrap();
        fs::rename(&letter, &renamed).unwrap();
        state.project_changed(&root, start + secs(1));
        state.auto_sync_step(start + secs(32));
        answer.send(client_rules()).unwrap();
        fs::rename(&renamed, &letter).unwrap();
        state.project_changed(&root, start + secs(40));
        state.auto_sync_step(start + secs(71));

        assert_eq!(asked.try_iter().count(), 2);
        assert_eq!(status_json(&state, &root)["unmarked_files"], 0);
        assert_eq!(
            kept_layers(&root)["claude_code"]["client"],
            json!(["notes/letter.md"])
        );
    }

    #[test]
    fn layers_refused_for_want_of_a_consent_are_marked_once_the_project_file_gives_it() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        layers::write_claude_code(&root, &[("CONTEXT.md".into(), FileLayer::Docs)].into()).unwrap();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_edit_model_program(CLAUDE_NOWHERE);
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();
        state.set_edit_model_consent(&root, false).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        let refused = status_json(&state, &root);

        consent::write_edit_model(&root, true).unwrap();
        state.project_changed(&root, start + secs(1));
        state.auto_sync_step(start + secs(32));
        let given = status_json(&state, &root);

        assert_eq!(refused["layers"]["reason"], NO_EDIT_MODEL_CONSENT_SHOWN);
        assert!(
            given["layers"]["reason"]
                .as_str()
                .unwrap()
                .starts_with("Нужен Claude Code"),
            "{given}"
        );
    }

    #[test]
    fn the_stop_hooks_report_names_the_files_whose_layers_wait_for_the_window() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_letter();
        layers::write_claude_code(&root, &[("CONTEXT.md".into(), FileLayer::Docs)].into()).unwrap();
        let state = AppState::new(data.path()).with_any_folder();

        let one = state.finish_background(&root, Ok(summary_of(vec![])));
        for number in 10..20 {
            fs::write(root.join(format!("notes/{number}.md")), "# Новое\n").unwrap();
        }
        let many = state.finish_background(&root, Ok(summary_of(vec![])));

        assert_eq!(one.exit.code(), 0);
        assert_eq!(
            one.report,
            "Проект LivingDocs: пакетов 0, с ошибкой 0\n\
             Не размечено файлов: 1 — в блокнот не отправлены, слои им определит окно LivingDocs: \
             notes/letter.md"
        );
        assert!(
            many.report.contains("Не размечено файлов: 11"),
            "{}",
            many.report
        );
        assert!(
            many.report.ends_with("notes/18.md, notes/19.md и ещё 1"),
            "{}",
            many.report
        );
    }

    #[test]
    fn the_test_project_is_marked_without_a_consent_and_its_packages_stay() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let root = state.open_test_project().unwrap();
        let names = |state: &AppState| -> Vec<String> {
            let mut files: Vec<String> = state
                .project_files(&root)
                .unwrap()
                .into_iter()
                .flat_map(|package| package.files)
                .collect();
            files.sort();
            files
        };
        let by_folders = names(&state);

        state.open_project(&root).unwrap();
        state.auto_sync_step(Instant::now());

        let status = status_json(&state, &root);
        assert_eq!(
            status["layers"],
            json!({ "state": "marked", "client": 7, "docs": 5, "code": 7 })
        );
        assert_eq!(names(&state), by_folders);
    }

    #[test]
    fn a_change_is_synced_after_thirty_quiet_seconds_and_not_before() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        fs::write(
            root.join("CONTEXT.md"),
            "# LivingDocs\n\nЛента — созданное.\n",
        )
        .unwrap();

        state.project_changed(&root, start + secs(5));
        state.auto_sync_step(start + secs(20));
        assert_eq!(glossary_status(&status_json(&state, &root)), "added");

        state.auto_sync_step(start + secs(35));
        assert_eq!(glossary_status(&status_json(&state, &root)), "replaced");
    }

    #[test]
    fn a_sync_another_process_runs_shows_as_updating_and_the_window_waits_for_its_end() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = Arc::new(AppState::new(data.path()).with_any_folder());
        let start = Instant::now();
        state.open_project(&root).unwrap();
        let held = hold_sync_lock(data.path());
        assert_eq!(status_json(&state, &root)["state"], "syncing");

        let (finished, done) = mpsc::channel();
        let worker = {
            let state = Arc::clone(&state);
            thread::spawn(move || {
                state.auto_sync_step(start);
                finished.send(()).unwrap()
            })
        };

        assert!(
            done.recv_timeout(SEEN_WAITING_FOR).is_err(),
            "the window synced while another process held the lock"
        );
        assert_eq!(status_json(&state, &root)["state"], "syncing");
        drop(held);
        done.recv_timeout(secs(10)).unwrap();
        worker.join().unwrap();
        assert_eq!(status_json(&state, &root)["state"], "fresh");
    }

    #[test]
    fn without_the_notebook_consent_nothing_is_sent_and_knowledge_is_not_sent() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        let start = Instant::now();

        state.open_project(&root).unwrap();
        state.auto_sync_step(start);

        assert_eq!(
            status_json(&state, &root),
            json!({ "state": "not_sent", "summary": null, "error": null, "finished_at": null, "login_needed": false, "unmarked_files": 0 })
        );
    }

    #[test]
    fn a_failed_sync_shows_as_failed_with_its_error() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();
        let start = Instant::now();

        state.open_project(&root).unwrap();
        state.auto_sync_step(start);

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "failed");
        assert_eq!(status["error"]["kind"], "provider");
        assert!(
            status["error"]["message"]
                .as_str()
                .unwrap()
                .contains("notebooklm-py[browser]==0.8.7"),
            "{status}"
        );
    }

    #[test]
    fn granting_the_consent_after_opening_syncs_at_once() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);

        state.set_consent(&root, true).unwrap();
        state.auto_sync_step(start + secs(1));

        assert_eq!(
            status_json(&state, &root)["state"],
            "failed",
            "no sync was tried once the consent came"
        );
    }

    #[test]
    fn withdrawing_the_consent_stops_auto_sync() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        let tried = status_json(&state, &root)["finished_at"].clone();
        assert!(tried.is_string());

        state.set_consent(&root, false).unwrap();
        state.project_changed(&root, start + secs(1));
        state.auto_sync_step(start + secs(40));

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "not_sent");
        assert_eq!(
            status["finished_at"], tried,
            "a sync ran after the withdrawal"
        );
    }

    #[test]
    fn another_project_knows_nothing_of_the_open_one() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let (_other_dir, other) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);

        assert_eq!(status_json(&state, &other)["state"], "idle");
    }

    #[test]
    fn changing_only_the_theme_starts_no_sync() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        let synced_at = status_json(&state, &root)["finished_at"].clone();

        state
            .set_settings(Settings {
                theme: crate::settings::Theme::Dark,
                ..state.settings()
            })
            .unwrap();
        state.auto_sync_step(start + secs(1));

        assert_eq!(status_json(&state, &root)["finished_at"], synced_at);
    }

    #[test]
    fn switching_the_provider_syncs_the_open_project_at_once() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.set_consent(&root, true).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);

        state.set_settings(real_provider_without_cli()).unwrap();
        state.auto_sync_step(start + secs(1));

        assert_eq!(status_json(&state, &root)["state"], "failed");
    }

    #[test]
    fn a_question_does_not_wait_for_an_analysis_of_this_window() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = Arc::new(AppState::new(data.path()).with_any_folder());
        state.sync(&root).unwrap();
        let _analysis = state.start_analysis(core_sync::project_key(&root).unwrap());
        let held = hold_sync_lock(data.path());

        let (finished, done) = mpsc::channel();
        let worker = {
            let state = Arc::clone(&state);
            let root = root.clone();
            thread::spawn(move || {
                finished
                    .send(
                        state
                            .ask_in_discussion(
                                &root,
                                &first_chat(&state, &root),
                                "Что такое пакет?",
                            )
                            .is_ok(),
                    )
                    .unwrap()
            })
        };

        let outcome = done.recv_timeout(ENDS_WITHIN);
        drop(held);
        worker.join().unwrap();
        assert_eq!(
            outcome,
            Ok(true),
            "the question waited for the analysis to end"
        );
    }

    #[test]
    fn a_momentary_hold_of_the_sync_lock_does_not_refuse_the_window() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let held = hold_sync_lock(data.path());
        let releaser = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            drop(held)
        });

        let synced = state.sync(&root);

        releaser.join().unwrap();
        assert!(synced.is_ok(), "{synced:?}");
    }

    #[test]
    fn an_older_opening_finishing_last_does_not_replace_the_newer_one() {
        let data = tempfile::tempdir().unwrap();
        let (_first_dir, first) = project_with_glossary();
        let (_second_dir, second) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let older = state.reserve_opening();
        let newer = state.reserve_opening();

        state.open_project_watched(&second, newer, None).unwrap();
        state.open_project_watched(&first, older, None).unwrap();
        state.auto_sync_step(Instant::now());

        assert_eq!(status_json(&state, &second)["state"], "fresh");
        assert_eq!(status_json(&state, &first)["state"], "idle");
    }

    #[test]
    fn a_failed_stop_hook_sync_after_the_windows_shows_as_failed_and_marks_answers() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        thread::sleep(Duration::from_millis(20));

        state.finish_background(&root, Err(CommandError::provider("Блокнот недоступен")));

        let status = status_json(&state, &root);
        assert_eq!(status["state"], "failed");
        assert_eq!(status["error"]["message"], "Блокнот недоступен");
        let answer = serde_json::to_value(
            state
                .ask_in_discussion(&root, &first_chat(&state, &root), "Что такое пакет?")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(answer["knowledge_may_be_stale"], true);
    }

    #[test]
    fn accounts_of_the_fake_provider_and_a_missing_claude_are_told_as_such() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_edit_model_program(data.path().join("nowhere").join("claude.exe"));

        assert_eq!(
            serde_json::to_value(state.accounts()).unwrap(),
            json!({
                "notebook": { "state": "not_supported" },
                "claude_code": { "state": "missing" }
            })
        );
    }

    #[test]
    fn notebook_account_without_its_cli_is_unknown() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path())
            .with_any_folder()
            .with_edit_model_program(data.path().join("nowhere").join("claude.exe"));
        state.set_settings(real_provider_without_cli()).unwrap();

        assert_eq!(
            serde_json::to_value(state.accounts()).unwrap()["notebook"],
            json!({ "state": "unknown" })
        );
    }

    /// A `notebooklm` whose login is expired for every call, a plain refresh included; the
    /// headless restore brings it back when `restore_works`. Every call's arguments go to
    /// `calls.txt` beside it.
    #[cfg(windows)]
    fn expiring_cli(folder: &Path, restore_works: bool) -> Settings {
        let restored = if restore_works {
            "echo {\"status\": \"ok\", \"storage_path\": \"storage_state.json\", \"verified\": true}\r\nexit /b 0\r\n"
        } else {
            "goto expired\r\n"
        };
        let batch = folder.join("notebooklm.bat");
        fs::write(
            &batch,
            format!(
                "@echo off\r\n\
                 echo %*>> \"%~dp0calls.txt\"\r\n\
                 echo %* | findstr /c:\"allow-headless\" >nul\r\n\
                 if not errorlevel 1 goto restore\r\n\
                 goto expired\r\n\
                 :restore\r\n\
                 {restored}\
                 :expired\r\n\
                 echo {{\"error\": true, \"code\": \"AUTH_ERROR\", \"message\": \"Authentication expired or invalid\"}}\r\n\
                 exit /b 1\r\n"
            ),
        )
        .unwrap();
        Settings {
            mode: Mode::Normal,
            notebooklm_path: Some(batch.display().to_string()),
            ..Settings::default()
        }
    }

    #[cfg(windows)]
    fn cli_calls(folder: &Path) -> Vec<String> {
        fs::read_to_string(folder.join("calls.txt"))
            .unwrap_or_default()
            .lines()
            .map(|line| line.trim().to_string())
            .collect()
    }

    #[cfg(windows)]
    fn count(calls: &[String], starting: &str) -> usize {
        calls
            .iter()
            .filter(|call| call.starts_with(starting))
            .count()
    }

    #[cfg(windows)]
    #[test]
    fn login_recovery_repairs_the_window_sync_and_repeats_it_once() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(expiring_cli(cli.path(), true)).unwrap();
        state.set_consent(&root, true).unwrap();

        let error = state.sync(&root).unwrap_err();

        let calls = cli_calls(cli.path());
        assert_eq!(
            serde_json::to_value(&error).unwrap()["kind"],
            "login_required"
        );
        assert_eq!(
            count(&calls, "-vv auth refresh --allow-headless"),
            1,
            "{calls:?}"
        );
        assert_eq!(count(&calls, "create"), 2, "{calls:?}");
        assert!(
            state.knowledge_status(&root).login_needed,
            "a repeat refused after a repair waits for a person"
        );
    }

    #[cfg(windows)]
    #[test]
    fn login_recovery_leaves_the_stop_hook_sync_alone() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(expiring_cli(cli.path(), true)).unwrap();
        state.set_consent(&root, true).unwrap();

        let run = state.sync_in_background(&root, Reach::Changes);

        let calls = cli_calls(cli.path());
        assert_eq!(run.exit.code(), 1);
        assert_eq!(count(&calls, "-vv auth refresh"), 0, "{calls:?}");
        assert_eq!(count(&calls, "create"), 1, "{calls:?}");
        let record = state.last_background_sync(&root).expect("a record");
        assert_eq!(
            serde_json::to_value(&record.outcome).unwrap()["error"]["kind"],
            "login_required"
        );
    }

    #[cfg(windows)]
    #[test]
    fn login_recovery_keepalive_restores_an_expired_login() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(expiring_cli(cli.path(), true)).unwrap();
        state.set_consent(&root, true).unwrap();
        state.open_project(&root).unwrap();

        state.keepalive_step(std::time::SystemTime::now());

        let calls = cli_calls(cli.path());
        assert_eq!(
            count(&calls, "auth refresh --verify --json"),
            1,
            "{calls:?}"
        );
        assert_eq!(
            count(&calls, "-vv auth refresh --allow-headless"),
            1,
            "{calls:?}"
        );
        assert!(!state.knowledge_status(&root).login_needed);
    }

    #[cfg(windows)]
    #[test]
    fn login_recovery_keepalive_that_cannot_restore_waits_for_a_person() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(expiring_cli(cli.path(), false)).unwrap();
        state.set_consent(&root, true).unwrap();
        state.open_project(&root).unwrap();
        let now = std::time::SystemTime::now();

        state.keepalive_step(now);
        let after_first = cli_calls(cli.path()).len();
        state.keepalive_step(now + Duration::from_secs(20 * 60));

        assert!(state.knowledge_status(&root).login_needed);
        assert_eq!(cli_calls(cli.path()).len(), after_first);
    }

    #[cfg(windows)]
    #[test]
    fn login_recovery_keepalive_renews_at_once_after_switching_back_to_the_notebook() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        let real = expiring_cli(cli.path(), true);
        state.set_settings(real.clone()).unwrap();
        state.set_consent(&root, true).unwrap();
        state.open_project(&root).unwrap();
        let now = std::time::SystemTime::now();

        state.keepalive_step(now);
        state.set_settings(Settings::default()).unwrap();
        state.keepalive_step(now + Duration::from_secs(60));
        state.set_settings(real).unwrap();
        state.keepalive_step(now + Duration::from_secs(120));

        let calls = cli_calls(cli.path());
        assert_eq!(
            count(&calls, "auth refresh --verify --json"),
            2,
            "{calls:?}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn login_recovery_keepalive_runs_nothing_for_the_fake_provider() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state
            .set_settings(Settings {
                mode: Mode::Test,
                ..expiring_cli(cli.path(), true)
            })
            .unwrap();
        state.open_project(&root).unwrap();

        state.keepalive_step(std::time::SystemTime::now());

        assert_eq!(cli_calls(cli.path()), Vec::<String>::new());
    }

    #[cfg(windows)]
    #[test]
    fn login_recovery_keepalive_runs_nothing_without_a_consented_project() {
        let data = tempfile::tempdir().unwrap();
        let cli = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path());
        state.set_settings(expiring_cli(cli.path(), true)).unwrap();
        state.open_project(&root).unwrap();

        state.keepalive_step(std::time::SystemTime::now());

        assert_eq!(cli_calls(cli.path()), Vec::<String>::new());
    }

    fn notebook_settings(path: &str) -> Settings {
        Settings {
            mode: Mode::Normal,
            notebooklm_path: Some(path.to_string()),
            ..Settings::default()
        }
    }

    #[test]
    fn login_gate_needs_no_login_with_the_fake_provider() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.open_project(&root).unwrap();

        state.login.await_person();

        assert!(!state.knowledge_status(&root).login_needed);
    }

    #[test]
    fn login_gate_starts_over_with_another_provider() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        state.set_settings(notebook_settings("notebooklm")).unwrap();
        state.login.await_person();

        state.set_settings(Settings::default()).unwrap();

        assert!(!state.login.awaits_person());
    }

    #[test]
    fn login_gate_starts_over_with_another_notebooklm_path() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        state.set_settings(notebook_settings("notebooklm")).unwrap();
        state.login.await_person();

        state
            .set_settings(notebook_settings("C:\\tools\\notebooklm.exe"))
            .unwrap();

        assert!(!state.login.awaits_person());
    }

    #[test]
    fn login_gate_keeps_waiting_when_other_settings_change() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let settings = notebook_settings("notebooklm");
        state.set_settings(settings.clone()).unwrap();
        state.login.await_person();

        state
            .set_settings(Settings {
                theme: crate::settings::Theme::Dark,
                ..settings
            })
            .unwrap();

        assert!(state.login.awaits_person());
    }

    #[test]
    fn the_fake_provider_needs_no_login() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        let not_needed = json!({ "state": "not_needed" });

        assert_eq!(
            serde_json::to_value(state.check_login()).unwrap(),
            not_needed
        );
        assert_eq!(
            serde_json::to_value(state.restore_login()).unwrap(),
            not_needed
        );
        assert_eq!(
            serde_json::to_value(state.log_in_notebook()).unwrap(),
            not_needed
        );
    }

    #[test]
    fn a_login_check_without_its_cli_fails_with_the_install_hint() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path());
        state.set_settings(real_provider_without_cli()).unwrap();

        let checked = serde_json::to_value(state.check_login()).unwrap();

        assert_eq!(checked["state"], "not_installed");
        let reason = checked["reason"].as_str().unwrap();
        assert!(
            reason.starts_with(r"программа notebooklm не найдена (Z:\nowhere\notebooklm.exe)"),
            "{reason}"
        );
    }

    #[test]
    fn opening_a_missing_folder_is_not_found() {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::new(data.path()).with_any_folder();

        let error = state
            .open_project(&data.path().join("nowhere"))
            .unwrap_err();

        assert_eq!(error.kind, ErrorKind::RootNotFound);
    }

    #[test]
    fn a_question_asked_during_a_sync_waits_for_its_end() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = Arc::new(AppState::new(data.path()).with_any_folder());
        state.sync(&root).unwrap();
        let held = hold_sync_lock(data.path());

        let (finished, done) = mpsc::channel();
        let worker = {
            let state = Arc::clone(&state);
            let root = root.clone();
            thread::spawn(move || {
                finished
                    .send(
                        state
                            .ask_in_discussion(
                                &root,
                                &first_chat(&state, &root),
                                "Что такое пакет?",
                            )
                            .is_ok(),
                    )
                    .unwrap()
            })
        };

        assert!(
            done.recv_timeout(SEEN_WAITING_FOR).is_err(),
            "the question went out while a sync held the lock"
        );
        drop(held);
        assert_eq!(done.recv_timeout(secs(10)), Ok(true));
        worker.join().unwrap();
    }

    #[test]
    fn an_answer_after_a_failed_auto_sync_is_marked_as_maybe_stale() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let fresh = serde_json::to_value(
            state
                .ask_in_discussion(&root, &first_chat(&state, &root), "Что такое пакет?")
                .unwrap(),
        )
        .unwrap();
        assert_eq!(fresh["knowledge_may_be_stale"], false);
        state.set_settings(real_provider_without_cli()).unwrap();
        state.set_consent(&root, true).unwrap();
        let start = Instant::now();
        state.open_project(&root).unwrap();
        state.auto_sync_step(start);
        state.set_settings(Settings::default()).unwrap();

        let answer = serde_json::to_value(
            state
                .ask_in_discussion(&root, &first_chat(&state, &root), "А лента?")
                .unwrap(),
        )
        .unwrap();

        assert_eq!(answer["knowledge_may_be_stale"], true);
        assert!(answer["answer"].is_string(), "{answer}");
    }

    #[test]
    fn two_videos_are_both_kept_in_the_feed() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();

        let first = state.video(&root).unwrap();
        let second = state.video(&root).unwrap();

        assert_ne!(first.path, second.path);
        let feed = state.project_feed(&root).unwrap();
        let videos: Vec<&str> = feed
            .iter()
            .filter(|item| item.kind == FeedKind::Video)
            .map(|item| item.path.as_str())
            .collect();
        assert_eq!(videos.len(), 2, "{feed:?}");
        assert!(videos.contains(&first.path.as_str()), "{feed:?}");
        assert!(videos.contains(&second.path.as_str()), "{feed:?}");
        assert!(Path::new(&first.path).is_file());
    }

    #[test]
    fn a_summary_in_the_feed_is_of_no_chat_and_is_deleted_with_its_file() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let path = state.summarize_project(&root).unwrap().path;

        let feed = serde_json::to_value(state.project_feed(&root).unwrap()).unwrap();
        let size = fs::metadata(root.join(&path)).unwrap().len();
        assert_eq!(
            feed[0],
            json!({ "kind": "summary", "path": path, "at": feed[0]["at"], "chat": null, "deletable": true, "size": size })
        );
        state
            .delete_feed_item(&root, FeedKind::Summary, &path)
            .unwrap();

        assert!(!root.join(&path).exists());
        assert!(
            state
                .project_feed(&root)
                .unwrap()
                .iter()
                .all(|item| item.kind != FeedKind::Summary)
        );
    }

    #[test]
    fn a_document_the_feed_does_not_hold_is_refused_by_the_delete_command() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();

        let error = state
            .delete_feed_item(&root, FeedKind::Document, "CONTEXT.md")
            .unwrap_err();

        assert_eq!(error.kind, ErrorKind::Refused);
        assert!(root.join("CONTEXT.md").is_file());
    }

    #[test]
    fn rename_feed_item_renames_media_of_the_current_provider_and_tells_its_new_path() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let video = state.video(&root).unwrap();

        let renamed = state
            .rename_feed_item(&root, FeedKind::Video, &video.path, "Демо")
            .unwrap();

        assert_eq!(
            Path::new(&renamed).file_name().unwrap().to_string_lossy(),
            "Демо.mp4"
        );
        assert!(!Path::new(&video.path).exists());
        assert!(
            state
                .project_feed(&root)
                .unwrap()
                .iter()
                .any(|item| item.kind == FeedKind::Video && item.path == renamed)
        );
        let error = state
            .rename_feed_item(&root, FeedKind::Video, &renamed, "  ")
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Refused);
        assert_eq!(error.message, "Введите название");
    }

    #[test]
    fn the_folder_of_a_summary_in_the_feed_is_listed_with_sizes() {
        let data = tempfile::tempdir().unwrap();
        let (_project, root) = project_with_glossary();
        let state = AppState::new(data.path()).with_any_folder();
        state.sync(&root).unwrap();
        let path = state.summarize_project(&root).unwrap().path;

        let folder = state.feed_folder(&root, FeedKind::Summary, &path).unwrap();

        let name = Path::new(&path).file_name().unwrap().to_str().unwrap();
        let size = fs::metadata(root.join(&path)).unwrap().len();
        let listed = folder.files.iter().find(|file| file.name == name);
        assert_eq!(listed.map(|file| file.size), Some(Some(size)), "{folder:?}");
        let error = state
            .feed_folder(&root, FeedKind::Summary, "CONTEXT.md")
            .unwrap_err();
        assert_eq!(error.kind, ErrorKind::Refused);
    }
}
