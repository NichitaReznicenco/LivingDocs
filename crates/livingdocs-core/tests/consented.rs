use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use livingdocs_core::composer::PackageOutcome;
use livingdocs_core::consented::Consented;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::package::{Package, content_hash};
use livingdocs_core::provider::{
    Answer, NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo,
};
use livingdocs_core::recovering::{LoginGate, Recovering, Restorer};
use livingdocs_core::sync::{SyncError, SyncSummary, SyncTarget, sync_packages};

const PROJECT_KEY: &str = "D:\\LivingDocs";
const REFUSAL: &str = "отправка не разрешена";

fn ready(name: &str, body: &str) -> PackageOutcome {
    PackageOutcome::Ready(Package {
        name: name.into(),
        document_files: vec![],
        text: format!("[{name}]\n{body}"),
        content_hash: content_hash(body),
        commit: "f27ae44".into(),
        built_at: "2026-12-29 10:30 +02:00".into(),
        warnings: vec![],
        left_out: vec![],
    })
}

fn sync(
    manifests: &Path,
    provider: &dyn NotebookProvider,
    outcomes: Vec<PackageOutcome>,
) -> Result<SyncSummary, SyncError> {
    let target = SyncTarget {
        key: Path::new(PROJECT_KEY),
        project: "LivingDocs",
        head_commit: Some("f27ae44".into()),
    };
    sync_packages(
        &target,
        outcomes,
        provider,
        &FileManifestStore::new(manifests),
    )
}

/// Every source of the only notebook, as title and text, in the order of the titles.
fn kept(provider: &FakeProvider) -> Vec<(String, String)> {
    let notebooks = provider.notebooks();
    assert_eq!(notebooks.len(), 1, "{notebooks:?}");
    let notebook = &notebooks[0].id;
    let mut kept: Vec<_> = provider
        .list_sources(notebook)
        .unwrap()
        .into_iter()
        .map(|source| {
            let text = provider.source_content(notebook, &source.id).unwrap();
            (source.title, text)
        })
        .collect();
    kept.sort();
    kept
}

fn texts(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(name, body)| (name.to_string(), format!("[{name}]\n{body}")))
        .collect()
}

/// A notebook whose person withdraws the consent while the first source is on its way.
struct WithdrawnMeanwhile<'a> {
    inner: &'a FakeProvider,
    allowed: &'a AtomicBool,
}

impl NotebookProvider for WithdrawnMeanwhile<'_> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.inner.create_notebook(title)
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        self.allowed.store(false, Ordering::SeqCst);
        self.inner.add_source(notebook, title, content)
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.inner.list_sources(notebook)
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.inner.delete_source(notebook, source)
    }

    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        self.inner.ask(notebook, question, sources)
    }
}

fn consent_of(allowed: &AtomicBool) -> impl Fn() -> Result<(), String> + Sync + '_ {
    || match allowed.load(Ordering::SeqCst) {
        true => Ok(()),
        false => Err(REFUSAL.to_string()),
    }
}

#[test]
fn consent_withdrawn_mid_sync_ends_it_after_the_package_under_way_and_the_next_sync_sends_the_rest()
{
    let manifests = tempfile::tempdir().unwrap();
    let notebook = FakeProvider::new();
    let before = vec![ready("A", "a1"), ready("B", "b1"), ready("C", "c1")];
    let edited = || vec![ready("A", "a2"), ready("B", "b2"), ready("C", "c2")];
    sync(manifests.path(), &notebook, before).unwrap();
    let allowed = AtomicBool::new(true);
    let consent = consent_of(&allowed);
    let withdrawn = WithdrawnMeanwhile {
        inner: &notebook,
        allowed: &allowed,
    };

    let stopped = sync(
        manifests.path(),
        &Consented::new(&withdrawn, &consent),
        edited(),
    );

    assert_eq!(
        kept(&notebook),
        texts(&[("A", "a2"), ("B", "b1"), ("C", "c1")]),
        "the package under way is replaced whole and no other is sent"
    );
    assert!(
        matches!(
            &stopped,
            Err(SyncError::Provider(ProviderError::NotAllowed(reason))) if reason == REFUSAL
        ),
        "{stopped:?}"
    );

    allowed.store(true, Ordering::SeqCst);
    sync(
        manifests.path(),
        &Consented::new(&notebook, &consent),
        edited(),
    )
    .unwrap();

    assert_eq!(
        kept(&notebook),
        texts(&[("A", "a2"), ("B", "b2"), ("C", "c2")])
    );
}

#[test]
fn without_the_consent_no_empty_notebook_is_made() {
    let manifests = tempfile::tempdir().unwrap();
    let notebook = FakeProvider::new();
    let allowed = AtomicBool::new(false);
    let consent = consent_of(&allowed);

    let refused = sync(
        manifests.path(),
        &Consented::new(&notebook, &consent),
        vec![ready("A", "a1")],
    );

    assert!(
        matches!(
            refused,
            Err(SyncError::Provider(ProviderError::NotAllowed(_)))
        ),
        "{refused:?}"
    );
    assert_eq!(notebook.notebooks().len(), 0);
}

/// A notebook whose login is expired for its first call; what reaches it is counted.
struct ExpiredOnce {
    sent: AtomicUsize,
}

impl NotebookProvider for ExpiredOnce {
    fn create_notebook(&self, _title: &str) -> Result<NotebookId, ProviderError> {
        unreachable!("no notebook is made here")
    }

    fn add_source(
        &self,
        _notebook: &NotebookId,
        _title: &str,
        _content: &str,
    ) -> Result<SourceId, ProviderError> {
        match self.sent.fetch_add(1, Ordering::SeqCst) {
            0 => Err(ProviderError::AuthRequired),
            _ => Ok(SourceId("src-1".into())),
        }
    }

    fn list_sources(&self, _notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        unreachable!("nothing is listed here")
    }

    fn delete_source(
        &self,
        _notebook: &NotebookId,
        _source: &SourceId,
    ) -> Result<(), ProviderError> {
        unreachable!("nothing is deleted here")
    }

    fn ask(
        &self,
        _notebook: &NotebookId,
        _question: &str,
        _sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        unreachable!("nothing is asked here")
    }
}

/// Restores the login, while the person withdraws the consent.
struct WithdrawnDuringRepair<'a>(&'a AtomicBool);

impl Restorer for WithdrawnDuringRepair<'_> {
    fn restore(&self) -> bool {
        self.0.store(false, Ordering::SeqCst);
        true
    }
}

#[test]
fn consent_withdrawn_while_the_login_is_repaired_keeps_the_source_from_going_again() {
    let notebook = ExpiredOnce {
        sent: AtomicUsize::new(0),
    };
    let allowed = AtomicBool::new(true);
    let consent = consent_of(&allowed);
    let consented = Consented::new(&notebook, &consent);
    let gate = LoginGate::new();
    let restorer = WithdrawnDuringRepair(&allowed);
    let provider = Recovering::new(&consented, &gate, &restorer);

    let refused = provider.add_source(&NotebookId("nb-1".into()), "A", "a1");

    assert_eq!(refused, Err(ProviderError::NotAllowed(REFUSAL.into())));
    assert_eq!(notebook.sent.load(Ordering::SeqCst), 1);
}
