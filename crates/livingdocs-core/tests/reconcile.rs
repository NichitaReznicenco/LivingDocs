mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use common::denying::Denying;
use common::signed_in::SignedIn;
use livingdocs_core::composer::PackageOutcome;
use livingdocs_core::fake_provider::{FakeProvider, WriteOp};
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::package::{Package, content_hash};
use livingdocs_core::provider::{
    Account, Answer, NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo,
};
use livingdocs_core::sync::{PackageStatus, SyncError, SyncSummary, SyncTarget, sync_packages};

const PROJECT_KEY: &str = "D:\\LivingDocs";
const VANISHED: &str = "пакета больше нет";

struct Bench {
    _dir: tempfile::TempDir,
    manifests: PathBuf,
}

impl Bench {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let manifests = dir.path().join("manifests");
        Self {
            _dir: dir,
            manifests,
        }
    }

    fn store(&self) -> FileManifestStore {
        FileManifestStore::new(&self.manifests)
    }

    fn sync(
        &self,
        provider: &dyn NotebookProvider,
        outcomes: Vec<PackageOutcome>,
    ) -> Result<SyncSummary, SyncError> {
        self.sync_at("f27ae44", provider, outcomes)
    }

    fn sync_at(
        &self,
        head: &str,
        provider: &dyn NotebookProvider,
        outcomes: Vec<PackageOutcome>,
    ) -> Result<SyncSummary, SyncError> {
        let target = SyncTarget {
            key: Path::new(PROJECT_KEY),
            project: "LivingDocs",
            head_commit: Some(head.into()),
        };
        sync_packages(&target, outcomes, provider, &self.store())
    }

    /// (commit, build date) the manifest keeps for `name`.
    fn build_stamp(&self, name: &str) -> (Option<String>, Option<String>) {
        let manifest = self.store().load(Path::new(PROJECT_KEY)).unwrap();
        let entry = &manifest.packages[name];
        (entry.commit.clone(), entry.built_at.clone())
    }

    /// Rewrites the only manifest file the way the app wrote it before build stamps existed.
    fn strip_build_stamps(&self) {
        let files: Vec<PathBuf> = fs::read_dir(&self.manifests)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(files.len(), 1, "{files:?}");
        let mut json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&files[0]).unwrap()).unwrap();
        for entry in json["packages"].as_object_mut().unwrap().values_mut() {
            let entry = entry.as_object_mut().unwrap();
            entry.remove("commit");
            entry.remove("built_at");
        }
        fs::write(&files[0], json.to_string()).unwrap();
    }

    fn last_synced_commit(&self) -> Option<Option<String>> {
        self.store()
            .load(Path::new(PROJECT_KEY))
            .unwrap()
            .last_sync
            .map(|last| last.commit)
    }
}

fn ready(name: &str, body: &str) -> PackageOutcome {
    built(name, body, "f27ae44", "2026-11-08 03:46 +02:00")
}

fn built(name: &str, body: &str, commit: &str, built_at: &str) -> PackageOutcome {
    PackageOutcome::Ready(Package {
        name: name.into(),
        document_files: vec![],
        text: format!("[{name}]\n{body}"),
        content_hash: content_hash(body),
        commit: commit.into(),
        built_at: built_at.into(),
        warnings: vec![],
        left_out: vec![],
    })
}

fn skipped(name: &str, reason: &str) -> PackageOutcome {
    PackageOutcome::Skipped {
        name: name.into(),
        reason: reason.into(),
        files: Vec::new(),
    }
}

fn failed(name: &str, reason: &str) -> PackageOutcome {
    PackageOutcome::Failed {
        name: name.into(),
        reason: reason.into(),
        files: Vec::new(),
    }
}

fn abc() -> Vec<PackageOutcome> {
    vec![ready("A", "a1"), ready("B", "b1"), ready("C", "c1")]
}

fn only_notebook(provider: &FakeProvider) -> NotebookId {
    let notebooks = provider.notebooks();
    assert_eq!(notebooks.len(), 1, "{notebooks:?}");
    notebooks[0].id.clone()
}

fn sources(provider: &FakeProvider) -> Vec<SourceInfo> {
    provider.list_sources(&only_notebook(provider)).unwrap()
}

fn sorted_titles(provider: &FakeProvider) -> Vec<String> {
    let mut titles: Vec<String> = sources(provider).into_iter().map(|s| s.title).collect();
    titles.sort();
    titles
}

fn source_of(provider: &FakeProvider, title: &str) -> SourceId {
    let matching: Vec<SourceId> = sources(provider)
        .into_iter()
        .filter(|s| s.title == title)
        .map(|s| s.id)
        .collect();
    assert_eq!(matching.len(), 1, "{title}: {matching:?}");
    matching[0].clone()
}

fn statuses(summary: &SyncSummary) -> Vec<(String, PackageStatus)> {
    summary
        .packages
        .iter()
        .map(|p| (p.name.clone(), p.status.clone()))
        .collect()
}

fn writes_after(provider: &FakeProvider, before: usize) -> Vec<WriteOp> {
    provider.writes()[before..].to_vec()
}

#[test]
fn first_sync_adds_every_package_to_one_new_notebook() {
    let bench = Bench::new();
    let provider = FakeProvider::new();

    let summary = bench.sync(&provider, abc()).unwrap();

    assert_eq!(sorted_titles(&provider), vec!["A", "B", "C"]);
    let expected: Vec<(String, PackageStatus)> = ["A", "B", "C"]
        .iter()
        .map(|name| {
            (
                name.to_string(),
                PackageStatus::Added {
                    source_id: source_of(&provider, name),
                },
            )
        })
        .collect();
    assert_eq!(statuses(&summary), expected);
    assert_eq!(summary.project, "LivingDocs");
}

#[test]
fn unchanged_resync_makes_no_writes() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();
    let before = provider.writes().len();

    let summary = bench.sync(&provider, abc()).unwrap();

    assert_eq!(writes_after(&provider, before), vec![]);
    let expected: Vec<(String, PackageStatus)> = ["A", "B", "C"]
        .iter()
        .map(|name| {
            (
                name.to_string(),
                PackageStatus::Unchanged {
                    source_id: source_of(&provider, name),
                },
            )
        })
        .collect();
    assert_eq!(statuses(&summary), expected);
}

#[test]
fn changed_package_is_replaced_once_and_others_are_untouched() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();
    let notebook = only_notebook(&provider);
    let old_b = source_of(&provider, "B");
    let before = provider.writes().len();

    let summary = bench
        .sync(
            &provider,
            vec![ready("A", "a1"), ready("B", "b2"), ready("C", "c1")],
        )
        .unwrap();

    let new_b = source_of(&provider, "B");
    assert_eq!(
        writes_after(&provider, before),
        vec![
            WriteOp::AddSource {
                notebook: notebook.clone(),
                title: "B".into()
            },
            WriteOp::DeleteSource {
                notebook: notebook.clone(),
                source: old_b
            },
        ]
    );
    let statuses = statuses(&summary);
    assert_eq!(
        statuses[1],
        (
            "B".to_string(),
            PackageStatus::Replaced {
                source_id: new_b.clone()
            }
        )
    );
    assert!(matches!(statuses[0].1, PackageStatus::Unchanged { .. }));
    assert!(matches!(statuses[2].1, PackageStatus::Unchanged { .. }));
    assert_eq!(
        provider.source_content(&notebook, &new_b).as_deref(),
        Some("[B]\nb2")
    );
}

#[test]
fn vanished_package_is_removed_from_notebook_and_manifest() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();

    let summary = bench
        .sync(&provider, vec![ready("A", "a1"), ready("B", "b1")])
        .unwrap();

    assert_eq!(sorted_titles(&provider), vec!["A", "B"]);
    assert_eq!(
        statuses(&summary)[2],
        (
            "C".to_string(),
            PackageStatus::Removed {
                reason: VANISHED.into()
            }
        )
    );
    let manifest = bench.store().load(Path::new(PROJECT_KEY)).unwrap();
    assert!(!manifest.packages.contains_key("C"), "{manifest:?}");

    let before = provider.writes().len();
    let again = bench
        .sync(&provider, vec![ready("A", "a1"), ready("B", "b1")])
        .unwrap();
    assert_eq!(writes_after(&provider, before), vec![]);
    assert_eq!(again.packages.len(), 2);
}

#[test]
fn skipped_package_that_was_synced_is_removed_with_its_reason() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();

    let summary = bench
        .sync(
            &provider,
            vec![
                ready("A", "a1"),
                skipped("B", "нет CONTEXT.md"),
                ready("C", "c1"),
            ],
        )
        .unwrap();

    assert_eq!(sorted_titles(&provider), vec!["A", "C"]);
    assert_eq!(
        statuses(&summary)[1],
        (
            "B".to_string(),
            PackageStatus::Removed {
                reason: "нет CONTEXT.md".into()
            }
        )
    );
}

#[test]
fn skipped_package_never_synced_creates_no_notebook() {
    let bench = Bench::new();
    let provider = FakeProvider::new();

    let summary = bench
        .sync(&provider, vec![skipped("A", "нет CONTEXT.md")])
        .unwrap();

    assert!(provider.notebooks().is_empty());
    assert_eq!(
        statuses(&summary),
        vec![(
            "A".to_string(),
            PackageStatus::Skipped {
                reason: "нет CONTEXT.md".into()
            }
        )]
    );
}

#[test]
fn failed_package_keeps_its_previous_source() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();
    let old_b = source_of(&provider, "B");
    let before = provider.writes().len();

    let summary = bench
        .sync(
            &provider,
            vec![
                ready("A", "a1"),
                failed("B", "B не в кодировке UTF-8"),
                ready("C", "c1"),
            ],
        )
        .unwrap();

    assert_eq!(writes_after(&provider, before), vec![]);
    assert_eq!(source_of(&provider, "B"), old_b);
    assert_eq!(
        statuses(&summary)[1],
        (
            "B".to_string(),
            PackageStatus::Failed {
                reason: "B не в кодировке UTF-8".into()
            }
        )
    );
    let recovered = bench.sync(&provider, abc()).unwrap();
    assert_eq!(
        statuses(&recovered)[1].1,
        PackageStatus::Unchanged { source_id: old_b }
    );
}

#[test]
fn failed_package_keeps_the_previous_synced_commit() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync_at("f27ae44", &provider, abc()).unwrap();

    bench
        .sync_at(
            "a783ebc",
            &provider,
            vec![
                ready("A", "a2"),
                failed("B", "B не в кодировке UTF-8"),
                ready("C", "c1"),
            ],
        )
        .unwrap();
    assert_eq!(bench.last_synced_commit(), Some(Some("f27ae44".into())));

    bench.sync_at("a783ebc", &provider, abc()).unwrap();
    assert_eq!(bench.last_synced_commit(), Some(Some("a783ebc".into())));
}

#[test]
fn added_package_records_the_commit_and_build_date_of_its_source() {
    let bench = Bench::new();

    bench
        .sync(
            &FakeProvider::new(),
            vec![built("A", "a1", "9c1e5d2", "2026-11-09 10:00 +02:00")],
        )
        .unwrap();

    assert_eq!(
        bench.build_stamp("A"),
        (
            Some("9c1e5d2".into()),
            Some("2026-11-09 10:00 +02:00".into())
        )
    );
}

#[test]
fn unchanged_package_keeps_the_build_its_source_was_made_from() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench
        .sync(
            &provider,
            vec![built("A", "a1", "9c1e5d2", "2026-11-09 10:00 +02:00")],
        )
        .unwrap();

    let summary = bench
        .sync(
            &provider,
            vec![built("A", "a1", "4b7f0a8", "2026-11-10 12:30 +02:00")],
        )
        .unwrap();

    assert!(
        matches!(summary.packages[0].status, PackageStatus::Unchanged { .. }),
        "{summary:?}"
    );
    assert_eq!(
        bench.build_stamp("A"),
        (
            Some("9c1e5d2".into()),
            Some("2026-11-09 10:00 +02:00".into())
        )
    );
}

#[test]
fn package_synced_before_build_stamps_existed_is_uploaded_once_more() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();
    bench.strip_build_stamps();

    let summary = bench.sync(&provider, abc()).unwrap();

    assert!(
        summary
            .packages
            .iter()
            .all(|p| matches!(p.status, PackageStatus::Replaced { .. })),
        "{summary:?}"
    );
    assert_eq!(
        bench.build_stamp("B"),
        (
            Some("f27ae44".into()),
            Some("2026-11-08 03:46 +02:00".into())
        )
    );
}

#[test]
fn manifest_survives_an_app_restart() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();
    let before = provider.writes().len();

    let restarted_store = FileManifestStore::new(&bench.manifests);
    let target = SyncTarget {
        key: Path::new(PROJECT_KEY),
        project: "LivingDocs",
        head_commit: Some("f27ae44".into()),
    };
    sync_packages(&target, abc(), &provider, &restarted_store).unwrap();

    assert_eq!(writes_after(&provider, before), vec![]);
}

#[test]
fn lost_notebook_is_recreated_with_every_package() {
    let bench = Bench::new();
    bench.sync(&FakeProvider::new(), abc()).unwrap();
    let forgetful = FakeProvider::new();

    let summary = bench.sync(&forgetful, abc()).unwrap();

    assert_eq!(sorted_titles(&forgetful), vec!["A", "B", "C"]);
    assert!(
        summary
            .packages
            .iter()
            .all(|p| matches!(p.status, PackageStatus::Added { .. })),
        "{summary:?}"
    );
}

#[test]
fn lost_notebook_also_forgets_the_last_sync_even_if_the_resync_is_cut_short() {
    let bench = Bench::new();
    bench.sync(&FakeProvider::new(), abc()).unwrap();
    let forgetful = FakeProvider::new();
    let offline_after_listing = FlakyProvider {
        inner: &forgetful,
        fail_at: 1,
        writes: AtomicUsize::new(0),
    };

    bench.sync(&offline_after_listing, abc()).unwrap_err();

    assert_eq!(bench.last_synced_commit(), None);
}

#[test]
fn source_deleted_by_hand_is_added_again() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();
    let notebook = only_notebook(&provider);
    provider
        .delete_source(&notebook, &source_of(&provider, "B"))
        .unwrap();
    let before = provider.writes().len();

    let summary = bench.sync(&provider, abc()).unwrap();

    assert_eq!(
        writes_after(&provider, before),
        vec![WriteOp::AddSource {
            notebook,
            title: "B".into()
        }]
    );
    assert_eq!(
        statuses(&summary)[1],
        (
            "B".to_string(),
            PackageStatus::Added {
                source_id: source_of(&provider, "B")
            }
        )
    );
}

#[test]
fn foreign_sources_are_left_alone() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();
    let notebook = only_notebook(&provider);
    provider
        .add_source(&notebook, "Мои заметки", "личное")
        .unwrap();

    bench
        .sync(&provider, vec![ready("A", "a2"), ready("B", "b1")])
        .unwrap();

    assert_eq!(sorted_titles(&provider), vec!["A", "B", "Мои заметки"]);
}

/// Delegates to a fake provider but fails the `fail_at`-th write (1-based) and every later one.
struct FlakyProvider<'a> {
    inner: &'a FakeProvider,
    fail_at: usize,
    writes: AtomicUsize,
}

impl FlakyProvider<'_> {
    fn write<T>(&self, op: impl FnOnce() -> Result<T, ProviderError>) -> Result<T, ProviderError> {
        let attempt = self.writes.fetch_add(1, Ordering::SeqCst) + 1;
        if attempt >= self.fail_at {
            return Err(ProviderError::Failed("связь оборвалась".into()));
        }
        op()
    }
}

impl NotebookProvider for FlakyProvider<'_> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.write(|| self.inner.create_notebook(title))
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        self.write(|| self.inner.add_source(notebook, title, content))
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.inner.list_sources(notebook)
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.write(|| self.inner.delete_source(notebook, source))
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

fn changed_set() -> Vec<PackageOutcome> {
    vec![ready("A", "a1"), ready("B", "b2"), ready("D", "d1")]
}

#[test]
fn interrupted_sync_is_completed_by_the_next_one() {
    let healthy_writes = {
        let bench = Bench::new();
        let provider = FakeProvider::new();
        bench.sync(&provider, abc()).unwrap();
        let before = provider.writes().len();
        bench.sync(&provider, changed_set()).unwrap();
        provider.writes().len() - before
    };
    assert_eq!(
        healthy_writes, 4,
        "replace B (2) + add D (1) + remove C (1)"
    );

    for fail_at in 1..=healthy_writes {
        let bench = Bench::new();
        let provider = FakeProvider::new();
        bench.sync(&provider, abc()).unwrap();
        let flaky = FlakyProvider {
            inner: &provider,
            fail_at,
            writes: AtomicUsize::new(0),
        };

        let error = bench.sync(&flaky, changed_set()).unwrap_err();
        assert!(matches!(error, SyncError::Provider(_)), "{error:?}");
        bench.sync(&provider, changed_set()).unwrap();

        let notebook = only_notebook(&provider);
        assert_eq!(
            sorted_titles(&provider),
            vec!["A", "B", "D"],
            "fail_at={fail_at}"
        );
        let manifest = bench.store().load(Path::new(PROJECT_KEY)).unwrap();
        for (name, body) in [("A", "a1"), ("B", "b2"), ("D", "d1")] {
            let source = source_of(&provider, name);
            assert_eq!(
                manifest.packages[name].source_id, source,
                "fail_at={fail_at}"
            );
            assert_eq!(
                provider.source_content(&notebook, &source),
                Some(format!("[{name}]\n{body}")),
                "fail_at={fail_at}"
            );
        }
        let before = provider.writes().len();
        bench.sync(&provider, changed_set()).unwrap();
        assert_eq!(writes_after(&provider, before), vec![], "fail_at={fail_at}");
    }
}

const OWNER: &str = "owner@example.com";
const COLLEAGUE: &str = "colleague@example.com";

impl Bench {
    fn recorded_account(&self) -> Option<String> {
        self.store().load(Path::new(PROJECT_KEY)).unwrap().account
    }

    fn manifest_bytes(&self) -> Vec<u8> {
        let files: Vec<PathBuf> = fs::read_dir(&self.manifests)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|kind| kind == "json"))
            .collect();
        assert_eq!(files.len(), 1, "{files:?}");
        fs::read(&files[0]).unwrap()
    }

    /// A first sync by the owner, whose notebook the next provider no longer finds.
    fn synced_by_owner(&self) {
        self.sync(&SignedIn::as_email(OWNER, &FakeProvider::new()), abc())
            .unwrap();
    }
}

fn all_added(summary: &SyncSummary) -> bool {
    summary
        .packages
        .iter()
        .all(|p| matches!(p.status, PackageStatus::Added { .. }))
}

#[test]
fn sync_records_the_account_it_works_under_asking_for_it_once() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    let owner = SignedIn::as_email(OWNER, &provider);

    bench.sync(&owner, abc()).unwrap();

    assert_eq!(bench.recorded_account().as_deref(), Some(OWNER));
    assert_eq!(owner.account_checks(), 1);
}

#[test]
fn lost_notebook_under_another_account_stops_the_sync_naming_both() {
    let bench = Bench::new();
    bench.synced_by_owner();
    let manifest_before = bench.manifest_bytes();
    let other_account = FakeProvider::new();

    let error = bench
        .sync(&SignedIn::as_email(COLLEAGUE, &other_account), abc())
        .unwrap_err();

    assert!(
        matches!(&error, SyncError::OtherAccount { recorded, current }
            if recorded == OWNER && current == COLLEAGUE),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "Блокнот проекта создан под аккаунтом owner@example.com, а вход в Gemini Notebook \
         выполнен под colleague@example.com. Войдите под owner@example.com: \
         `notebooklm login --browser chrome`"
    );
    assert_eq!(other_account.writes(), vec![]);
    assert_eq!(bench.manifest_bytes(), manifest_before);
}

#[test]
fn lost_notebook_under_the_same_account_is_recreated_whatever_the_case_and_spaces() {
    let bench = Bench::new();
    bench.synced_by_owner();
    let forgetful = FakeProvider::new();

    let summary = bench
        .sync(
            &SignedIn::as_email(" Owner@Example.COM ", &forgetful),
            abc(),
        )
        .unwrap();

    assert!(all_added(&summary), "{summary:?}");
    assert_eq!(sorted_titles(&forgetful), vec!["A", "B", "C"]);
}

#[test]
fn manifest_written_without_an_account_syncs_as_before_and_gets_one() {
    let bench = Bench::new();
    bench.sync(&FakeProvider::new(), abc()).unwrap();
    assert_eq!(bench.recorded_account(), None);
    let forgetful = FakeProvider::new();

    let summary = bench
        .sync(&SignedIn::as_email(COLLEAGUE, &forgetful), abc())
        .unwrap();

    assert!(all_added(&summary), "{summary:?}");
    assert_eq!(bench.recorded_account().as_deref(), Some(COLLEAGUE));
}

#[test]
fn lost_notebook_with_the_account_unknown_stops_the_sync() {
    let bench = Bench::new();
    bench.synced_by_owner();
    let manifest_before = bench.manifest_bytes();
    let forgetful = FakeProvider::new();

    let error = bench
        .sync(&SignedIn::with(Account::Unknown, &forgetful), abc())
        .unwrap_err();

    assert!(matches!(error, SyncError::AccountUnknown), "{error:?}");
    assert_eq!(
        error.to_string(),
        "Блокнот проекта не найден, а аккаунт Gemini Notebook определить не удалось — \
         проверьте вход: `notebooklm login --browser chrome`"
    );
    assert_eq!(forgetful.writes(), vec![]);
    assert_eq!(bench.manifest_bytes(), manifest_before);
}

#[test]
fn unknown_account_without_one_recorded_recreates_the_lost_notebook() {
    let bench = Bench::new();
    bench.sync(&FakeProvider::new(), abc()).unwrap();
    let forgetful = FakeProvider::new();

    let summary = bench
        .sync(&SignedIn::with(Account::Unknown, &forgetful), abc())
        .unwrap();

    assert!(all_added(&summary), "{summary:?}");
    assert_eq!(bench.recorded_account(), None);
}

#[test]
fn provider_without_accounts_recreates_the_lost_notebook_and_keeps_the_recorded_one() {
    let bench = Bench::new();
    bench.synced_by_owner();
    let forgetful = FakeProvider::new();

    let summary = bench.sync(&forgetful, abc()).unwrap();

    assert!(all_added(&summary), "{summary:?}");
    assert_eq!(bench.recorded_account().as_deref(), Some(OWNER));
}

/// A refused notebook still exists: the sync must stop before it forgets it or makes another.
fn sync_refused_with_nothing_changed(
    bench: &Bench,
    provider: &dyn NotebookProvider,
    behind: &FakeProvider,
) -> SyncError {
    let manifest_before = bench.manifest_bytes();

    let error = bench.sync(provider, abc()).unwrap_err();

    assert_eq!(behind.writes(), vec![]);
    assert_eq!(bench.manifest_bytes(), manifest_before);
    error
}

#[test]
fn denied_notebook_under_another_account_stops_the_sync_naming_both() {
    let bench = Bench::new();
    bench.synced_by_owner();
    let behind = FakeProvider::new();
    let denying = Denying::new(&behind);

    let error = sync_refused_with_nothing_changed(
        &bench,
        &SignedIn::as_email(COLLEAGUE, &denying),
        &behind,
    );

    assert!(
        matches!(&error, SyncError::OtherAccount { recorded, current }
            if recorded == OWNER && current == COLLEAGUE),
        "{error:?}"
    );
}

#[test]
fn denied_notebook_with_the_account_unknown_stops_the_sync() {
    let bench = Bench::new();
    bench.synced_by_owner();
    let behind = FakeProvider::new();
    let denying = Denying::new(&behind);

    let error = sync_refused_with_nothing_changed(
        &bench,
        &SignedIn::with(Account::Unknown, &denying),
        &behind,
    );

    assert!(matches!(error, SyncError::AccountUnknown), "{error:?}");
}

#[test]
fn denied_notebook_under_the_same_account_is_never_recreated() {
    let bench = Bench::new();
    bench.synced_by_owner();
    let behind = FakeProvider::new();
    let denying = Denying::new(&behind);
    let owner = SignedIn::as_email(" Owner@Example.COM ", &denying);

    let error = sync_refused_with_nothing_changed(&bench, &owner, &behind);

    assert!(
        matches!(error, SyncError::NotebookAccessDenied),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "Нет доступа к блокноту проекта под текущим аккаунтом Gemini Notebook: доступ мог быть \
         отозван, или блокнот принадлежит другому аккаунту. Проверьте доступ к блокноту на \
         notebooklm.google.com"
    );
    assert_eq!(owner.account_checks(), 1);
}

#[test]
fn denied_notebook_without_a_recorded_account_is_never_recreated() {
    let bench = Bench::new();
    bench.sync(&FakeProvider::new(), abc()).unwrap();
    let behind = FakeProvider::new();
    let denying = Denying::new(&behind);

    let error = sync_refused_with_nothing_changed(
        &bench,
        &SignedIn::as_email(COLLEAGUE, &denying),
        &behind,
    );

    assert!(
        matches!(error, SyncError::NotebookAccessDenied),
        "{error:?}"
    );
}

#[test]
fn denied_notebook_of_a_provider_without_accounts_is_never_recreated() {
    let bench = Bench::new();
    bench.synced_by_owner();
    let behind = FakeProvider::new();

    let error = sync_refused_with_nothing_changed(&bench, &Denying::new(&behind), &behind);

    assert!(
        matches!(error, SyncError::NotebookAccessDenied),
        "{error:?}"
    );
}

/// The owner's notebook, then a sync with a changed package by `account` through a provider
/// that lists the notebook but refuses to write to it.
fn write_refused_to(account: &str) -> SyncError {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench
        .sync(&SignedIn::as_email(OWNER, &provider), abc())
        .unwrap();
    let before = provider.writes().len();
    let viewer = Denying::read_only(&provider);

    let error = bench
        .sync(&SignedIn::as_email(account, &viewer), changed_set())
        .unwrap_err();

    assert_eq!(writes_after(&provider, before), vec![]);
    only_notebook(&provider);
    error
}

#[test]
fn notebook_shared_for_viewing_with_another_account_names_both_on_the_first_write() {
    let error = write_refused_to(COLLEAGUE);

    assert!(
        matches!(&error, SyncError::OtherAccount { recorded, current }
            if recorded == OWNER && current == COLLEAGUE),
        "{error:?}"
    );
}

#[test]
fn write_refused_under_the_same_account_says_access_is_denied() {
    let error = write_refused_to(OWNER);

    assert!(
        matches!(error, SyncError::NotebookAccessDenied),
        "{error:?}"
    );
}

#[test]
fn notebook_another_account_can_still_see_keeps_its_owner_recorded() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench
        .sync(&SignedIn::as_email(OWNER, &provider), abc())
        .unwrap();

    bench
        .sync(&SignedIn::as_email(COLLEAGUE, &provider), abc())
        .unwrap();

    assert_eq!(bench.recorded_account().as_deref(), Some(OWNER));
}

#[test]
fn sync_of_a_found_notebook_with_its_account_recorded_never_asks_for_the_account() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench
        .sync(&SignedIn::as_email(OWNER, &provider), abc())
        .unwrap();
    let owner = SignedIn::as_email(OWNER, &provider);

    bench.sync(&owner, changed_set()).unwrap();

    assert_eq!(owner.account_checks(), 0);
}

#[test]
fn account_learned_for_an_old_manifest_is_kept_even_if_the_sync_fails_before_any_write() {
    let bench = Bench::new();
    let provider = FakeProvider::new();
    bench.sync(&provider, abc()).unwrap();
    let offline = FlakyProvider {
        inner: &provider,
        fail_at: 1,
        writes: AtomicUsize::new(0),
    };

    bench
        .sync(&SignedIn::as_email(OWNER, &offline), changed_set())
        .unwrap_err();

    assert_eq!(bench.recorded_account().as_deref(), Some(OWNER));
}
