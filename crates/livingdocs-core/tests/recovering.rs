use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use livingdocs_core::provider::{
    Answer, CreationStage, MediaGenerator, MediaKind, NotebookId, NotebookProvider, ProviderError,
    SourceId, SourceInfo,
};
use livingdocs_core::recovering::{LoginGate, Recovering, Restorer};

/// A notebook whose login is expired for its first `expired_calls` calls; every call is counted.
struct Expiring {
    expired_calls: usize,
    calls: AtomicUsize,
    other_error: Option<ProviderError>,
    /// Holds the first calls until all of them started, so they fail together.
    together: Option<Arc<Barrier>>,
}

impl Expiring {
    fn expired_for(calls: usize) -> Self {
        Self {
            expired_calls: calls,
            calls: AtomicUsize::new(0),
            other_error: None,
            together: None,
        }
    }

    fn failing_with(error: ProviderError) -> Self {
        Self {
            other_error: Some(error),
            ..Self::expired_for(0)
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    fn answer<T>(&self, value: T) -> Result<T, ProviderError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(error) = &self.other_error {
            return Err(error.clone());
        }
        if call < self.expired_calls {
            if let Some(together) = &self.together {
                together.wait();
            }
            return Err(ProviderError::AuthRequired);
        }
        Ok(value)
    }
}

impl NotebookProvider for Expiring {
    fn create_notebook(&self, _title: &str) -> Result<NotebookId, ProviderError> {
        self.answer(NotebookId("nb-1".into()))
    }

    fn add_source(
        &self,
        _notebook: &NotebookId,
        _title: &str,
        _content: &str,
    ) -> Result<SourceId, ProviderError> {
        self.answer(SourceId("src-1".into()))
    }

    fn list_sources(&self, _notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.answer(Vec::new())
    }

    fn delete_source(
        &self,
        _notebook: &NotebookId,
        _source: &SourceId,
    ) -> Result<(), ProviderError> {
        self.answer(())
    }

    fn ask(
        &self,
        _notebook: &NotebookId,
        question: &str,
        _sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        self.answer(Answer {
            text: format!("ответ на «{question}»"),
            references: Vec::new(),
        })
    }

    fn media(&self) -> Option<&dyn MediaGenerator> {
        Some(self)
    }
}

impl MediaGenerator for Expiring {
    fn generate(
        &self,
        _kind: MediaKind,
        _notebook: &NotebookId,
        _destination: &Path,
        on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        on_stage(CreationStage::Sending);
        self.answer(())
    }
}

/// Counts restores and answers each with `works`.
struct Counting {
    works: bool,
    restores: Mutex<usize>,
}

impl Counting {
    fn working() -> Self {
        Self {
            works: true,
            restores: Mutex::new(0),
        }
    }

    fn broken() -> Self {
        Self {
            works: false,
            ..Self::working()
        }
    }

    fn restores(&self) -> usize {
        *self.restores.lock().unwrap()
    }
}

impl Restorer for Counting {
    fn restore(&self) -> bool {
        *self.restores.lock().unwrap() += 1;
        self.works
    }
}

fn notebook() -> NotebookId {
    NotebookId("nb-1".into())
}

#[test]
fn a_login_expired_mid_call_is_restored_and_the_call_repeated() {
    let provider = Expiring::expired_for(1);
    let restorer = Counting::working();
    let gate = LoginGate::new();

    let answer =
        Recovering::new(&provider, &gate, &restorer).ask(&notebook(), "Что такое пакет?", &[]);

    assert_eq!(answer.unwrap().text, "ответ на «Что такое пакет?»");
    assert_eq!((restorer.restores(), provider.calls()), (1, 2));
}

#[test]
fn a_repeat_that_fails_again_gives_up_after_one_restore() {
    let provider = Expiring::expired_for(2);
    let restorer = Counting::working();
    let gate = LoginGate::new();

    let created = Recovering::new(&provider, &gate, &restorer).create_notebook("LivingDocs");

    assert_eq!(created, Err(ProviderError::AuthRequired));
    assert_eq!((restorer.restores(), provider.calls()), (1, 2));
    assert!(
        gate.awaits_person(),
        "a repeat refused after a repair needs a person"
    );
}

/// A restore held until the test lets it go, telling when it started.
struct Held {
    started: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl Restorer for Held {
    fn restore(&self) -> bool {
        self.started.lock().unwrap().send(()).unwrap();
        self.release.lock().unwrap().recv().unwrap();
        true
    }
}

fn held() -> (Arc<Held>, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let restorer = Arc::new(Held {
        started: Mutex::new(started_tx),
        release: Mutex::new(release_rx),
    });
    (restorer, started_rx, release_tx)
}

/// For what must end while a restore is held: waiting for it would take for ever, so a short limit
/// would only judge the speed of the machine.
const ENDS_WITHIN: Duration = Duration::from_secs(30);
/// For what must wait for the restore: how long it is watched to be still waiting.
const SEEN_WAITING_FOR: Duration = Duration::from_secs(1);

#[test]
fn reading_the_login_does_not_wait_for_a_running_restore() {
    let gate = Arc::new(LoginGate::new());
    let (restorer, started, release) = held();
    let repairing = {
        let (gate, restorer) = (Arc::clone(&gate), Arc::clone(&restorer));
        thread::spawn(move || gate.repair(0, restorer.as_ref()))
    };
    started.recv().unwrap();

    let (read_tx, read_rx) = mpsc::channel();
    let reader = {
        let gate = Arc::clone(&gate);
        thread::spawn(move || {
            read_tx
                .send((gate.awaits_person(), gate.generation()))
                .unwrap()
        })
    };
    let read = read_rx.recv_timeout(ENDS_WITHIN);
    release.send(()).unwrap();
    repairing.join().unwrap();
    reader.join().unwrap();

    assert_eq!(read, Ok((false, 0)));
}

#[test]
fn a_renewal_waits_for_a_running_restore() {
    let gate = Arc::new(LoginGate::new());
    let (restorer, started, release) = held();
    let repairing = {
        let (gate, restorer) = (Arc::clone(&gate), Arc::clone(&restorer));
        thread::spawn(move || gate.repair(0, restorer.as_ref()))
    };
    started.recv().unwrap();

    let (renewed_tx, renewed_rx) = mpsc::channel();
    let renewing = {
        let (gate, restorer) = (Arc::clone(&gate), Arc::clone(&restorer));
        thread::spawn(move || {
            gate.renew(
                || {
                    renewed_tx.send(()).unwrap();
                    false
                },
                restorer.as_ref(),
            )
        })
    };
    let during_restore = renewed_rx.recv_timeout(SEEN_WAITING_FOR);
    release.send(()).unwrap();
    repairing.join().unwrap();
    renewing.join().unwrap();

    assert!(
        during_restore.is_err(),
        "the renewal ran while a restore did"
    );
    assert_eq!(renewed_rx.recv_timeout(ENDS_WITHIN), Ok(()));
}

#[test]
fn a_renewal_finding_the_login_expired_restores_it_once() {
    let restorer = Counting::working();
    let gate = LoginGate::new();

    gate.renew(|| true, &restorer);

    assert_eq!(restorer.restores(), 1);
    assert!(!gate.awaits_person());
}

#[test]
fn two_calls_failing_together_restore_once() {
    let together = Arc::new(Barrier::new(2));
    let provider = Expiring {
        together: Some(Arc::clone(&together)),
        ..Expiring::expired_for(2)
    };
    let restorer = Counting::working();
    let gate = LoginGate::new();

    let answers = thread::scope(|scope| {
        let asking = [
            scope.spawn(|| {
                Recovering::new(&provider, &gate, &restorer).ask(&notebook(), "первый", &[])
            }),
            scope.spawn(|| {
                Recovering::new(&provider, &gate, &restorer).ask(&notebook(), "второй", &[])
            }),
        ];
        asking.map(|handle| handle.join().unwrap())
    });

    assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    assert_eq!(restorer.restores(), 1);
}

#[test]
fn a_login_awaiting_a_person_fails_at_once() {
    let provider = Expiring::expired_for(0);
    let restorer = Counting::working();
    let gate = LoginGate::new();
    gate.await_person();

    let listed = Recovering::new(&provider, &gate, &restorer).list_sources(&notebook());

    assert_eq!(listed, Err(ProviderError::AuthRequired));
    assert_eq!((restorer.restores(), provider.calls()), (0, 0));
}

#[test]
fn a_failed_restore_leaves_the_login_awaiting_a_person() {
    let provider = Expiring::expired_for(1);
    let restorer = Counting::broken();
    let gate = LoginGate::new();

    let created = Recovering::new(&provider, &gate, &restorer).create_notebook("LivingDocs");

    assert_eq!(created, Err(ProviderError::AuthRequired));
    assert!(gate.awaits_person());
    assert_eq!((restorer.restores(), provider.calls()), (1, 1));
}

#[test]
fn a_login_made_by_a_person_is_live_again() {
    let gate = LoginGate::new();
    gate.await_person();

    gate.set_live();

    assert!(!gate.awaits_person());
}

#[test]
fn other_provider_errors_pass_without_a_restore() {
    let provider = Expiring::failing_with(ProviderError::Network("connection reset".into()));
    let restorer = Counting::working();
    let gate = LoginGate::new();

    let asked =
        Recovering::new(&provider, &gate, &restorer).ask(&notebook(), "Что такое пакет?", &[]);

    assert_eq!(
        asked,
        Err(ProviderError::Network("connection reset".into()))
    );
    assert_eq!(restorer.restores(), 0);
}

#[test]
fn media_generation_is_repeated_after_a_restore_too() {
    let provider = Expiring::expired_for(1);
    let restorer = Counting::working();
    let gate = LoginGate::new();
    let recovering = Recovering::new(&provider, &gate, &restorer);

    let generated = recovering
        .media()
        .expect("the notebook generates media")
        .generate(
            MediaKind::Infographic,
            &notebook(),
            Path::new("info.png"),
            &mut |_| {},
        );

    assert_eq!(generated, Ok(()));
    assert_eq!((restorer.restores(), provider.calls()), (1, 2));
}

#[test]
fn media_generation_tells_its_stages_through_the_repair_again() {
    let provider = Expiring::expired_for(1);
    let restorer = Counting::working();
    let gate = LoginGate::new();
    let recovering = Recovering::new(&provider, &gate, &restorer);
    let mut stages = Vec::new();

    recovering
        .media()
        .expect("the notebook generates media")
        .generate(
            MediaKind::Infographic,
            &notebook(),
            Path::new("info.png"),
            &mut |stage| stages.push(stage),
        )
        .unwrap();

    assert_eq!(
        stages,
        vec![CreationStage::Sending, CreationStage::Sending],
        "the repeated generation starts over"
    );
}

#[test]
fn a_tick_finding_the_login_expired_restores_it_once() {
    let restorer = Counting::working();
    let gate = LoginGate::new();
    let seen = gate.generation();

    assert!(gate.repair(seen, &restorer));
    assert!(gate.repair(seen, &restorer));
    assert_eq!(restorer.restores(), 1);
}
