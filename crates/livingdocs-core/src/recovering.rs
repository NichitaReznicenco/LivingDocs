//! A notebook provider that repairs an expired login and repeats the call once. One repair at a
//! time for the whole app: a call that failed while another one repaired just repeats.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use crate::provider::{
    Account, Answer, CreationStage, MediaGenerator, MediaKind, NotebookId, NotebookProvider,
    ProviderError, SourceId, SourceInfo,
};

/// Restores the login without a person; `true` when it worked.
pub trait Restorer: Sync {
    fn restore(&self) -> bool;
}

/// The app's login: live, or awaiting a person after a repair failed. `generation` grows with
/// every repair, so a call can tell that the login changed since it started.
///
/// Whatever rewrites the saved login — a repair, a keepalive renewal — runs one at a time under
/// `work`; the state is atomic, so reading it never waits for a restore that takes up to a minute.
#[derive(Default)]
pub struct LoginGate {
    work: Mutex<()>,
    generation: AtomicU64,
    awaits_person: AtomicBool,
}

impl LoginGate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn awaits_person(&self) -> bool {
        self.awaits_person.load(Ordering::SeqCst)
    }

    pub fn await_person(&self) {
        self.awaits_person.store(true, Ordering::SeqCst);
    }

    /// A login made or confirmed elsewhere (the browser login, a check): calls may repair again.
    pub fn set_live(&self) {
        self.awaits_person.store(false, Ordering::SeqCst);
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    /// Runs a keepalive renewal with no repair under way; `renew` tells whether it found the login
    /// expired, which repairs it at once, still in turn.
    pub fn renew(&self, renew: impl FnOnce() -> bool, restorer: &dyn Restorer) {
        let _work = self.in_turn();
        let seen = self.generation();
        if renew() {
            self.repair_in_turn(seen, restorer);
        }
    }

    /// Repairs a login a call found expired after seeing `seen`; `true` when the call may repeat.
    /// Repairs run one at a time, so a second failed call waits for the first repair and then
    /// repeats on its result instead of restoring again.
    pub fn repair(&self, seen: u64, restorer: &dyn Restorer) -> bool {
        let _work = self.in_turn();
        self.repair_in_turn(seen, restorer)
    }

    fn repair_in_turn(&self, seen: u64, restorer: &dyn Restorer) -> bool {
        if self.awaits_person() {
            return false;
        }
        if self.generation() != seen {
            return true;
        }
        if restorer.restore() {
            self.generation.fetch_add(1, Ordering::SeqCst);
            true
        } else {
            self.await_person();
            false
        }
    }

    fn in_turn(&self) -> MutexGuard<'_, ()> {
        self.work
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

pub struct Recovering<'a> {
    inner: &'a dyn NotebookProvider,
    gate: &'a LoginGate,
    restorer: &'a dyn Restorer,
}

impl<'a> Recovering<'a> {
    pub fn new(
        inner: &'a dyn NotebookProvider,
        gate: &'a LoginGate,
        restorer: &'a dyn Restorer,
    ) -> Self {
        Self {
            inner,
            gate,
            restorer,
        }
    }

    /// Fails at once while the login awaits a person; repeats once after a repair. A repeat the
    /// server still refuses means only a person can log in.
    fn call<T>(
        &self,
        mut run: impl FnMut() -> Result<T, ProviderError>,
    ) -> Result<T, ProviderError> {
        if self.gate.awaits_person() {
            return Err(ProviderError::AuthRequired);
        }
        let seen = self.gate.generation();
        match run() {
            Err(ProviderError::AuthRequired) if self.gate.repair(seen, self.restorer) => {
                let repeated = run();
                if matches!(repeated, Err(ProviderError::AuthRequired)) {
                    self.gate.await_person();
                }
                repeated
            }
            other => other,
        }
    }
}

impl NotebookProvider for Recovering<'_> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.call(|| self.inner.create_notebook(title))
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        self.call(|| self.inner.add_source(notebook, title, content))
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.call(|| self.inner.list_sources(notebook))
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.call(|| self.inner.delete_source(notebook, source))
    }

    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        self.call(|| self.inner.ask(notebook, question, sources))
    }

    fn media(&self) -> Option<&dyn MediaGenerator> {
        self.inner.media().map(|_| self as &dyn MediaGenerator)
    }

    /// Read from the saved login without a network call, so there is nothing to repair.
    fn account(&self) -> Account {
        self.inner.account()
    }
}

impl MediaGenerator for Recovering<'_> {
    fn generate(
        &self,
        kind: MediaKind,
        notebook: &NotebookId,
        destination: &Path,
        on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        let media = self.inner.media().ok_or(ProviderError::MediaUnsupported)?;
        self.call(|| media.generate(kind, notebook, destination, on_stage))
    }

    fn discard(&self, notebook: &NotebookId, artifact: &str) -> Result<(), ProviderError> {
        let media = self.inner.media().ok_or(ProviderError::MediaUnsupported)?;
        self.call(|| media.discard(notebook, artifact))
    }
}
