//! The project open in the window and its auto-sync: when its files changed, whether a sync of
//! the window runs, and how the last one ended. The decision itself is the core's `decide`; the
//! sync runs in `AppState`, under the lock the `Stop` hook also takes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use livingdocs_core::auto_sync::ProjectWatch;
use livingdocs_core::layers::LayerCounts;
use livingdocs_core::sync::SyncSummary;
use serde::Serialize;

use crate::commands::CommandError;

/// How often a project with nothing pending is looked at again: a consent given or withdrawn in
/// the project file is noticed within it.
pub const IDLE_CHECK: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KnowledgeState {
    Idle,
    /// Claude Code marks the layers; the sync comes after.
    Marking,
    Syncing,
    Fresh,
    NotSent,
    Failed,
}

/// What came of marking the layers of the open project, or of the files that appeared in it, since
/// it was opened. Unless `Marked`, the layers follow from the folders in a project never marked,
/// and the new files wait in a marked one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LayersMarking {
    /// The person has not been asked yet whether Claude Code may read the project.
    NeedsConsent,
    Marked(LayerCounts),
    NotMarked {
        reason: String,
    },
}

/// What the window shows of the open project's knowledge; `summary` and `finished_at` are of the
/// last sync that finished, `error` of a failed last one.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KnowledgeStatus {
    pub state: KnowledgeState,
    pub summary: Option<SyncSummary>,
    pub error: Option<CommandError>,
    pub finished_at: Option<String>,
    /// The login could not be repaired without a person: the window shows the login over itself.
    pub login_needed: bool,
    /// Absent when nothing was to be marked since the project was opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layers: Option<LayersMarking>,
    /// Files that go to no package until their layer is marked, as of the last sync.
    pub unmarked_files: usize,
}

impl KnowledgeStatus {
    pub fn idle() -> Self {
        Self {
            state: KnowledgeState::Idle,
            summary: None,
            error: None,
            finished_at: None,
            login_needed: false,
            layers: None,
            unmarked_files: 0,
        }
    }
}

/// Keeps the file watcher alive as long as its project stays open.
pub type Watcher = Box<dyn Send>;

/// Watches the project folder and calls `on_change` for a change to a file the packages are
/// built from. Reads (the sync's own among them) and metadata changes are no changes. `None`
/// when the OS refuses to watch: the project then syncs on opening only.
pub fn watch_files(root: &Path, on_change: impl Fn() + Send + 'static) -> Option<Watcher> {
    use livingdocs_core::auto_sync::WatchScope;
    use notify::event::{EventKind, ModifyKind};
    use notify::{RecursiveMode, Watcher as _};

    let scope = WatchScope::new(root);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let Ok(event) = event else { return };
        let removes = matches!(
            event.kind,
            EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
        );
        let counts = removes
            || matches!(
                event.kind,
                EventKind::Create(_)
                    | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Any | ModifyKind::Other)
                    | EventKind::Any
            );
        let relevant = |path: &PathBuf| {
            scope.is_watched(path) || (removes && !path.is_file() && scope.may_hold_watched(path))
        };
        if counts && event.paths.iter().any(relevant) {
            on_change();
        }
    })
    .ok()?;
    watcher.watch(root, RecursiveMode::Recursive).ok()?;
    Some(Box::new(watcher))
}

struct OpenProject {
    opening: u64,
    root: PathBuf,
    key: PathBuf,
    just_opened: bool,
    last_change: Option<Instant>,
    last_sync_started: Option<Instant>,
    syncing: bool,
    last_summary: Option<SyncSummary>,
    last_error: Option<CommandError>,
    finished_at: Option<String>,
    layers: Option<LayersMarking>,
    /// The files Claude Code was asked about since the opening and that are without a mark yet.
    layers_asked_of: BTreeSet<String>,
    unmarked_files: usize,
    _watcher: Option<Watcher>,
}

/// What the status of the open project is made of, as of now.
pub struct Snapshot {
    pub syncing: bool,
    pub summary: Option<SyncSummary>,
    pub error: Option<CommandError>,
    pub finished_at: Option<String>,
    pub layers: Option<LayersMarking>,
    pub unmarked_files: usize,
}

#[derive(Default)]
pub struct AutoSync {
    open: Mutex<Option<OpenProject>>,
    wake: Condvar,
    openings: AtomicU64,
}

impl AutoSync {
    /// Numbers an opening as the window asks for it, before its watcher (slow on a large
    /// folder) is set up, so openings that finish out of order keep the one asked for last.
    pub fn reserve_opening(&self) -> u64 {
        self.openings.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Replaces the project open before, whose watcher stops with it, unless that one was asked
    /// for later.
    pub fn open(&self, root: &Path, key: PathBuf, opening: u64, watcher: Option<Watcher>) {
        let mut open = self.lock();
        if open
            .as_ref()
            .is_some_and(|current| current.opening > opening)
        {
            return;
        }
        *open = Some(OpenProject {
            opening,
            root: root.to_path_buf(),
            key,
            just_opened: true,
            last_change: None,
            last_sync_started: None,
            syncing: false,
            last_summary: None,
            last_error: None,
            finished_at: None,
            layers: None,
            layers_asked_of: BTreeSet::new(),
            unmarked_files: 0,
            _watcher: watcher,
        });
        drop(open);
        self.wake.notify_all();
    }

    pub fn changed(&self, key: &Path, at: Instant) {
        if let Some(open) = self.lock().as_mut().filter(|open| open.key == key) {
            open.last_change = Some(at);
        }
        self.wake.notify_all();
    }

    /// A provider switch reaches the notebook at once, as opening the project does.
    pub fn resync(&self) {
        if let Some(open) = self.lock().as_mut() {
            open.just_opened = true;
        }
        self.wake.notify_all();
    }

    /// Closes the project if it is the open one: what was told of its knowledge no longer holds.
    pub fn forget(&self, key: &Path) {
        let mut open = self.lock();
        if open.as_ref().is_some_and(|current| current.key == key) {
            *open = None;
        }
        drop(open);
        self.wake.notify_all();
    }

    /// The open project and what `decide` needs of it, but the consent, read by the caller.
    pub fn watch(&self) -> Option<(PathBuf, PathBuf, ProjectWatch)> {
        self.lock().as_ref().map(|open| {
            (
                open.root.clone(),
                open.key.clone(),
                ProjectWatch {
                    just_opened: open.just_opened,
                    last_change: open.last_change,
                    last_sync_started: open.last_sync_started,
                    syncing: open.syncing,
                    allowed: false,
                },
            )
        })
    }

    /// False when another project was opened meanwhile: its turn comes with the next step.
    pub fn begin(&self, key: &Path, at: Instant) -> bool {
        match self.lock().as_mut().filter(|open| open.key == key) {
            Some(open) => {
                open.syncing = true;
                open.just_opened = false;
                open.last_sync_started = Some(at);
                true
            }
            None => false,
        }
    }

    pub fn finish(&self, key: &Path, result: Result<SyncSummary, CommandError>, at: String) {
        if let Some(open) = self.lock().as_mut().filter(|open| open.key == key) {
            open.syncing = false;
            open.finished_at = Some(at);
            match result {
                Ok(summary) => {
                    open.last_summary = Some(summary);
                    open.last_error = None;
                }
                Err(error) => open.last_error = Some(error),
            }
        }
        self.wake.notify_all();
    }

    /// Ends what `begin` started without a sync: the opening is still to be done, should the
    /// project be open yet.
    pub fn abandon(&self, key: &Path) {
        if let Some(open) = self.lock().as_mut().filter(|open| open.key == key) {
            open.syncing = false;
            open.just_opened = true;
        }
        self.wake.notify_all();
    }

    /// How the layers stand before a sync: what is told of them and which files wait for a mark.
    /// A file that no longer waits may be asked about again, should it lose its mark.
    pub fn layers_settled(
        &self,
        key: &Path,
        layers: Option<LayersMarking>,
        waiting: &BTreeSet<String>,
    ) {
        if let Some(open) = self.lock().as_mut().filter(|open| open.key == key) {
            open.layers = layers;
            open.unmarked_files = waiting.len();
            open.layers_asked_of.retain(|file| waiting.contains(file));
        }
    }

    pub fn layers(&self, key: &Path) -> Option<LayersMarking> {
        let open = self.lock();
        open.as_ref()
            .filter(|open| open.key == key)
            .and_then(|open| open.layers.clone())
    }

    pub fn layers_were_asked_of(&self, key: &Path, files: BTreeSet<String>) {
        if let Some(open) = self.lock().as_mut().filter(|open| open.key == key) {
            open.layers_asked_of.extend(files);
        }
    }

    /// Whether any of `files` appeared since the layers were last asked about: only then is
    /// another run worth the subscription. A file the person has marked is no reason for one.
    pub fn any_not_asked_of(&self, key: &Path, files: &BTreeSet<String>) -> bool {
        self.lock()
            .as_ref()
            .is_some_and(|open| open.key == key && !files.is_subset(&open.layers_asked_of))
    }

    /// Whether this opening has already tried to mark the layers: a sync asked for again must not
    /// spend the subscription on another try.
    pub fn layers_tried(&self, key: &Path) -> bool {
        self.lock().as_ref().is_some_and(|open| {
            open.key == key && matches!(open.layers, Some(LayersMarking::NotMarked { .. }))
        })
    }

    /// Syncs the open project anew and lets its layers be tried again: the person asked for it,
    /// the consent was given, or another mode marks them now.
    pub fn start_over(&self) {
        if let Some(open) = self.lock().as_mut() {
            open.layers = None;
            open.layers_asked_of.clear();
        }
        self.resync();
    }

    pub fn is_open(&self, key: &Path) -> bool {
        self.lock().as_ref().is_some_and(|open| open.key == key)
    }

    pub fn snapshot(&self, key: &Path) -> Option<Snapshot> {
        self.lock()
            .as_ref()
            .filter(|open| open.key == key)
            .map(|open| Snapshot {
                syncing: open.syncing,
                summary: open.last_summary.clone(),
                error: open.last_error.clone(),
                finished_at: open.finished_at.clone(),
                layers: open.layers.clone(),
                unmarked_files: open.unmarked_files,
            })
    }

    /// Sleeps until `timeout` passes or something changes for the open project.
    pub fn sleep(&self, timeout: Duration) {
        let guard = self.lock();
        let _ = self.wake.wait_timeout(guard, timeout);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<OpenProject>> {
        self.open
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
