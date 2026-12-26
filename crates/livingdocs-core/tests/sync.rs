mod common;

use std::fs;
use std::path::PathBuf;

use common::{built_at, commit_all, init_repo, pdf_fixture, write};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::package::PackageKind;
use livingdocs_core::provider::{
    Answer, NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo,
};
use livingdocs_core::sync::{
    Freshness, PackageStatus, PackageSummary, SyncError, SyncSummary, notebook_freshness,
    prepare_sync, project_key, sync_project,
};

const GLOSSARY: &str = "# LivingDocs\n\nПакет — единица компоновки.\n";

/// A project folder literally named `LivingDocs`, outside any git repository.
fn project(with_context: bool) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    fs::create_dir(&root).unwrap();
    if with_context {
        fs::write(root.join("CONTEXT.md"), GLOSSARY).unwrap();
    }
    (dir, root)
}

/// The same project, made a git repository with one commit.
fn committed_project() -> (tempfile::TempDir, PathBuf) {
    let (dir, root) = project(true);
    init_repo(&root);
    commit_all(&root, "init");
    (dir, root)
}

/// Manifests live with the app, apart from any project folder.
fn app_store() -> (tempfile::TempDir, FileManifestStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(dir.path().join("manifests"));
    (dir, store)
}

fn glossary_summary(summary: &SyncSummary) -> &PackageSummary {
    summary
        .packages
        .iter()
        .find(|package| package.name == "Глоссарий домена")
        .unwrap_or_else(|| panic!("no glossary in {summary:?}"))
}

fn notebook_titles(provider: &FakeProvider) -> Vec<String> {
    provider.notebooks().into_iter().map(|n| n.title).collect()
}

#[test]
fn glossary_reaches_the_provider_and_is_reported_added() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();
    let provider = FakeProvider::new();

    let summary = sync_project(&root, &provider, &store, built_at()).unwrap();

    let notebooks = provider.notebooks();
    assert_eq!(notebook_titles(&provider), vec!["LivingDocs"]);
    let sources = provider.list_sources(&notebooks[0].id).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].title, "Глоссарий домена");
    assert_eq!(summary.project, "LivingDocs");
    assert_eq!(
        glossary_summary(&summary),
        &PackageSummary {
            name: "Глоссарий домена".into(),
            kind: PackageKind::Docs,
            warnings: vec![],
            status: PackageStatus::Added {
                source_id: sources[0].id.clone()
            },
        }
    );
    assert_eq!(
        provider
            .source_content(&notebooks[0].id, &sources[0].id)
            .unwrap(),
        "---\n\
         проект: LivingDocs\n\
         содержимое: глоссарий предметной области (CONTEXT.md)\n\
         коммит: вне git\n\
         дата сборки: 2026-11-08 03:46 +02:00\n\
         ---\n\
         \n\
         # LivingDocs\n\nПакет — единица компоновки.\n"
    );
}

#[test]
fn repeated_sync_keeps_one_source_and_reports_it_unchanged() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    sync_project(&root, &provider, &store, built_at()).unwrap();
    let later = chrono::DateTime::parse_from_rfc3339("2026-11-09T10:00:00+02:00").unwrap();

    let summary = sync_project(&root, &provider, &store, later).unwrap();

    let notebook = &provider.notebooks()[0];
    let sources = provider.list_sources(&notebook.id).unwrap();
    assert_eq!(sources.len(), 1, "{sources:?}");
    assert_eq!(
        glossary_summary(&summary).status,
        PackageStatus::Unchanged {
            source_id: sources[0].id.clone()
        }
    );
}

#[test]
fn edited_glossary_is_replaced() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    sync_project(&root, &provider, &store, built_at()).unwrap();
    fs::write(root.join("CONTEXT.md"), "# LivingDocs\n\nНовый термин.\n").unwrap();

    let summary = sync_project(&root, &provider, &store, built_at()).unwrap();

    let notebook = &provider.notebooks()[0];
    let sources = provider.list_sources(&notebook.id).unwrap();
    assert_eq!(sources.len(), 1, "{sources:?}");
    assert_eq!(
        glossary_summary(&summary).status,
        PackageStatus::Replaced {
            source_id: sources[0].id.clone()
        }
    );
    assert!(
        provider
            .source_content(&notebook.id, &sources[0].id)
            .unwrap()
            .ends_with("Новый термин.\n")
    );
}

/// What the sync of `root` would report without asking the notebook, after `change` was made to a
/// committed project already synced.
fn nothing_to_send_after(change: impl FnOnce(&PathBuf, &FileManifestStore)) -> Option<SyncSummary> {
    let (_dir, root) = committed_project();
    let (_app, store) = app_store();
    sync_project(&root, &FakeProvider::new(), &store, built_at()).unwrap();
    change(&root, &store);
    prepare_sync(&root, &store, built_at())
        .unwrap()
        .nothing_to_send(&store)
        .unwrap()
}

#[test]
fn an_unchanged_project_has_nothing_to_send_and_says_what_a_sync_would() {
    let (_dir, root) = committed_project();
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    sync_project(&root, &provider, &store, built_at()).unwrap();

    let told = prepare_sync(&root, &store, built_at())
        .unwrap()
        .nothing_to_send(&store)
        .unwrap();

    let synced = sync_project(&root, &provider, &store, built_at()).unwrap();
    assert!(matches!(
        glossary_summary(&synced).status,
        PackageStatus::Unchanged { .. }
    ));
    assert_eq!(told, Some(synced));
}

#[test]
fn a_changed_package_is_something_to_send() {
    let edited = nothing_to_send_after(|root, _| {
        fs::write(root.join("CONTEXT.md"), "# LivingDocs\n\nДругой текст.\n").unwrap();
    });
    let appeared = nothing_to_send_after(|root, _| {
        fs::write(root.join("README.md"), "# LivingDocs\n").unwrap();
    });
    let gone = nothing_to_send_after(|root, _| {
        fs::remove_file(root.join("CONTEXT.md")).unwrap();
    });
    let unreadable = nothing_to_send_after(|root, _| {
        fs::write(root.join("CONTEXT.md"), b"\xff\xfe\xff").unwrap();
    });

    assert_eq!(
        [edited, appeared, gone, unreadable],
        [None, None, None, None]
    );
}

#[test]
fn a_new_commit_is_sent_even_with_the_same_packages() {
    let told = nothing_to_send_after(|root, _| {
        write(root, "notes.txt", "Не входит в пакеты.\n");
        commit_all(root, "notes");
    });

    assert_eq!(told, None);
}

#[test]
fn a_manifest_that_does_not_vouch_for_the_notebook_leaves_everything_to_send() {
    let (_dir, never_synced) = committed_project();
    let (_app, empty) = app_store();
    let never = prepare_sync(&never_synced, &empty, built_at())
        .unwrap()
        .nothing_to_send(&empty)
        .unwrap();
    let changed_manifest = |change: fn(&mut livingdocs_core::manifest::Manifest)| {
        nothing_to_send_after(|root, store| {
            let key = project_key(root).unwrap();
            let mut manifest = store.load(&key).unwrap();
            change(&mut manifest);
            store.save(&key, &manifest).unwrap();
        })
    };
    let without_stamp = changed_manifest(|manifest| {
        for entry in manifest.packages.values_mut() {
            entry.built_at = None;
        }
    });
    let without_notebook = changed_manifest(|manifest| manifest.notebook = None);
    let with_a_vanished_package = changed_manifest(|manifest| {
        let entry = manifest.packages["Глоссарий домена"].clone();
        manifest.packages.insert("Код: прежний".into(), entry);
    });

    assert_eq!(
        [
            never,
            without_stamp,
            without_notebook,
            with_a_vanished_package
        ],
        [None, None, None, None]
    );
}

/// The window's sync may fail with the packages unchanged: the next one is to ask the notebook.
#[test]
fn after_a_failed_sync_there_is_something_to_send_until_one_succeeds() {
    let (_dir, root) = committed_project();
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    let nothing = || {
        prepare_sync(&root, &store, built_at())
            .unwrap()
            .nothing_to_send(&store)
            .unwrap()
    };
    sync_project(&root, &provider, &store, built_at()).unwrap();

    sync_project(&root, &UnreachableProvider, &store, built_at()).unwrap_err();
    assert_eq!(nothing(), None);

    sync_project(&root, &provider, &store, built_at()).unwrap();
    assert!(nothing().is_some());
}

/// A package that failed once and is readable again with the same text is still told as failed.
#[test]
fn after_a_sync_with_a_failed_package_there_is_something_to_send() {
    let (_dir, root) = committed_project();
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    sync_project(&root, &provider, &store, built_at()).unwrap();
    fs::write(root.join("CONTEXT.md"), b"\xff\xfe\xff").unwrap();
    sync_project(&root, &provider, &store, built_at()).unwrap();
    fs::write(root.join("CONTEXT.md"), GLOSSARY).unwrap();

    let told = prepare_sync(&root, &store, built_at())
        .unwrap()
        .nothing_to_send(&store)
        .unwrap();

    assert_eq!(told, None);
}

/// The files went to another version and back while the window sent that other one.
#[test]
fn what_another_sync_sent_during_the_build_counts() {
    let (_dir, root) = committed_project();
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    sync_project(&root, &provider, &store, built_at()).unwrap();
    let prepared = prepare_sync(&root, &store, built_at()).unwrap();
    fs::write(root.join("CONTEXT.md"), "# LivingDocs\n\nДругой текст.\n").unwrap();
    sync_project(&root, &provider, &store, built_at()).unwrap();

    assert_eq!(prepared.nothing_to_send(&store).unwrap(), None);
}

#[test]
fn a_prepared_sync_is_current_until_another_one_writes_the_manifest() {
    let (_dir, root) = committed_project();
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    sync_project(&root, &provider, &store, built_at()).unwrap();
    let prepared = prepare_sync(&root, &store, built_at()).unwrap();
    assert!(prepared.is_current(&store).unwrap());

    fs::write(root.join("CONTEXT.md"), "# LivingDocs\n\nДругой текст.\n").unwrap();
    sync_project(&root, &provider, &store, built_at()).unwrap();

    assert!(!prepared.is_current(&store).unwrap());
}

#[test]
fn missing_context_is_reported_skipped_and_creates_no_notebook() {
    let (_tmp, root) = project(false);
    let (_app, store) = app_store();
    let provider = FakeProvider::new();

    let summary = sync_project(&root, &provider, &store, built_at()).unwrap();

    assert_eq!(
        glossary_summary(&summary),
        &PackageSummary {
            name: "Глоссарий домена".into(),
            kind: PackageKind::Docs,
            warnings: vec![],
            status: PackageStatus::Skipped {
                reason: "нет CONTEXT.md".into()
            },
        }
    );
    assert!(
        summary
            .packages
            .iter()
            .all(|package| matches!(package.status, PackageStatus::Skipped { .. })),
        "{summary:?}"
    );
    assert!(provider.notebooks().is_empty());
}

#[test]
fn missing_root_is_an_error_with_readable_message() {
    let (tmp, _) = project(false);
    let (_app, store) = app_store();
    let typo = tmp.path().join("LivingDox");
    let provider = FakeProvider::new();

    let error = sync_project(&typo, &provider, &store, built_at()).unwrap_err();

    assert!(matches!(error, SyncError::RootNotFound(_)), "{error:?}");
    assert_eq!(
        error.to_string(),
        format!("Папка проекта не найдена: {}", typo.display())
    );
}

#[test]
fn one_notebook_per_project_across_syncs() {
    let (_tmp_a, root_a) = project(true);
    let (_tmp_b, root_b) = project(true);
    let (_app, store) = app_store();
    let provider = FakeProvider::new();

    sync_project(&root_a, &provider, &store, built_at()).unwrap();
    sync_project(&root_a, &provider, &store, built_at()).unwrap();
    sync_project(&root_b, &provider, &store, built_at()).unwrap();

    assert_eq!(notebook_titles(&provider), vec!["LivingDocs", "LivingDocs"]);
}

#[cfg(windows)]
#[test]
fn drive_root_is_named_as_typed() {
    let tmp = tempfile::tempdir().unwrap();
    let drive = tmp.path().ancestors().last().unwrap().to_path_buf();
    let (_app, store) = app_store();
    let provider = FakeProvider::new();

    let summary = sync_project(&drive, &provider, &store, built_at()).unwrap();

    assert_eq!(summary.project, drive.display().to_string());
}

struct UnreachableProvider;

impl NotebookProvider for UnreachableProvider {
    fn create_notebook(&self, _title: &str) -> Result<NotebookId, ProviderError> {
        Err(ProviderError::NotebookNotFound(NotebookId(
            "offline".into(),
        )))
    }

    fn add_source(&self, _: &NotebookId, _: &str, _: &str) -> Result<SourceId, ProviderError> {
        unreachable!("no notebook was created")
    }

    fn list_sources(&self, _: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        Err(ProviderError::Network("offline".into()))
    }

    fn delete_source(&self, _: &NotebookId, _: &SourceId) -> Result<(), ProviderError> {
        unreachable!("no notebook was created")
    }

    fn ask(&self, _: &NotebookId, _: &str, _: &[SourceId]) -> Result<Answer, ProviderError> {
        unreachable!("sync never asks")
    }
}

#[test]
fn provider_failure_fails_the_whole_sync() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();

    let error = sync_project(&root, &UnreachableProvider, &store, built_at()).unwrap_err();

    assert!(matches!(error, SyncError::Provider(_)), "{error:?}");
    assert_eq!(
        error.to_string(),
        "Блокнот недоступен: блокнот offline не найден"
    );
}

#[test]
fn project_outside_git_has_no_freshness_to_report() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();
    sync_project(&root, &FakeProvider::new(), &store, built_at()).unwrap();

    assert_eq!(
        notebook_freshness(&root, &store).unwrap(),
        Freshness::Untracked
    );
}

#[test]
fn committed_project_never_synced() {
    let (_tmp, root) = committed_project();
    let (_app, store) = app_store();

    assert_eq!(
        notebook_freshness(&root, &store).unwrap(),
        Freshness::NeverSynced
    );
}

#[test]
fn notebook_is_up_to_date_right_after_sync() {
    let (_tmp, root) = committed_project();
    let (_app, store) = app_store();
    sync_project(&root, &FakeProvider::new(), &store, built_at()).unwrap();

    assert_eq!(
        notebook_freshness(&root, &store).unwrap(),
        Freshness::UpToDate
    );
}

#[test]
fn new_commit_makes_the_notebook_stale_until_the_next_sync() {
    let (_tmp, root) = committed_project();
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    sync_project(&root, &provider, &store, built_at()).unwrap();
    fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
    commit_all(&root, "code only");

    assert_eq!(notebook_freshness(&root, &store).unwrap(), Freshness::Stale);

    sync_project(&root, &provider, &store, built_at()).unwrap();
    assert_eq!(
        notebook_freshness(&root, &store).unwrap(),
        Freshness::UpToDate
    );
}

#[test]
fn freshness_of_missing_root_is_an_error() {
    let (tmp, _) = project(false);
    let (_app, store) = app_store();

    let error = notebook_freshness(&tmp.path().join("LivingDox"), &store).unwrap_err();

    assert!(matches!(error, SyncError::RootNotFound(_)), "{error:?}");
}

#[test]
fn every_ready_package_reaches_the_notebook_in_catalog_order() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();
    fs::create_dir_all(root.join("docs/journal/2026-11-08")).unwrap();
    fs::write(root.join("docs/journal/2026-11-08/day.md"), "# День\n").unwrap();
    fs::create_dir_all(root.join("docs/issues")).unwrap();
    fs::write(root.join("docs/issues/001-first.md"), "# 001\n").unwrap();
    let provider = FakeProvider::new();

    let summary = sync_project(&root, &provider, &store, built_at()).unwrap();

    let notebook = &provider.notebooks()[0];
    let titles: Vec<String> = provider
        .list_sources(&notebook.id)
        .unwrap()
        .into_iter()
        .map(|source| source.title)
        .collect();
    assert_eq!(
        titles,
        vec![
            "Глоссарий домена",
            "История разработки 2026-11",
            "Спеки и тикеты"
        ]
    );
    let statuses: Vec<(&str, &str)> = summary
        .packages
        .iter()
        .map(|package| {
            let status = match package.status {
                PackageStatus::Added { .. } => "added",
                PackageStatus::Skipped { .. } => "skipped",
                _ => "other",
            };
            (package.name.as_str(), status)
        })
        .collect();
    assert_eq!(
        statuses,
        vec![
            ("Обзор проекта", "skipped"),
            ("Глоссарий домена", "added"),
            ("Архитектурные решения", "skipped"),
            ("История разработки 2026-11", "added"),
            ("Спеки и тикеты", "added"),
            ("Описание проекта", "skipped"),
            ("Документация заказчика", "skipped"),
        ]
    );
}

#[test]
fn every_package_is_reported_with_its_kind() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();
    write(&root, "docs/architecture.md", "# Архитектура\n");
    write(&root, "docs/client/project.md", "# Требования\n");
    write(&root, "src/app.ts", "export const one = 1;\n");

    let summary = sync_project(&root, &FakeProvider::new(), &store, built_at()).unwrap();

    let kinds: Vec<(&str, PackageKind)> = summary
        .packages
        .iter()
        .map(|package| (package.name.as_str(), package.kind))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("Обзор проекта", PackageKind::Docs),
            ("Глоссарий домена", PackageKind::Docs),
            ("Архитектурные решения", PackageKind::Docs),
            ("История разработки", PackageKind::Docs),
            ("Спеки и тикеты", PackageKind::Docs),
            ("Описание проекта", PackageKind::Docs),
            ("Документация заказчика", PackageKind::Client),
            ("Код: src", PackageKind::Code),
        ]
    );
}

#[test]
fn project_without_client_documents_syncs_and_reports_the_package_skipped() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();
    let provider = FakeProvider::new();

    let summary = sync_project(&root, &provider, &store, built_at()).unwrap();

    let client = summary
        .packages
        .iter()
        .find(|package| package.name == "Документация заказчика")
        .unwrap_or_else(|| panic!("no client package in {summary:?}"));
    assert_eq!(
        client,
        &PackageSummary {
            name: "Документация заказчика".into(),
            kind: PackageKind::Client,
            warnings: vec![],
            status: PackageStatus::Skipped {
                reason: "нет docs/client".into()
            },
        }
    );
    assert!(matches!(
        glossary_summary(&summary).status,
        PackageStatus::Added { .. }
    ));
}

#[test]
fn client_pdf_without_text_is_named_by_a_warning_in_the_summary_every_sync() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    write(&root, "docs/client/project.md", "# Требования\n");
    let scan = root.join("docs/client/originals/scan.pdf");
    fs::create_dir_all(scan.parent().unwrap()).unwrap();
    fs::write(&scan, pdf_fixture("no-text-layer.pdf")).unwrap();

    let first = sync_project(&root, &provider, &store, built_at()).unwrap();
    let second = sync_project(&root, &provider, &store, built_at()).unwrap();

    let warning = "docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен";
    for summary in [&first, &second] {
        let client = summary
            .packages
            .iter()
            .find(|package| package.name == "Документация заказчика")
            .unwrap_or_else(|| panic!("no client package in {summary:?}"));
        assert_eq!(client.warnings, vec![warning.to_string()], "{summary:?}");
    }
    assert!(matches!(
        &second
            .packages
            .iter()
            .find(|p| p.kind == PackageKind::Client)
            .unwrap()
            .status,
        PackageStatus::Unchanged { .. }
    ));
    let json = serde_json::to_value(&first).unwrap();
    let client_json = json["packages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|package| package["kind"] == "client")
        .unwrap();
    assert_eq!(client_json["warnings"], serde_json::json!([warning]));
}

#[test]
fn summary_goes_to_the_window_with_kinds_and_one_saved_without_them_still_reads() {
    let summary = SyncSummary {
        project: "LivingDocs".into(),
        packages: vec![PackageSummary::new(
            "Документация заказчика".into(),
            PackageStatus::Skipped {
                reason: "нет docs/client".into(),
            },
        )],
    };

    assert_eq!(
        serde_json::to_value(&summary).unwrap(),
        serde_json::json!({
            "project": "LivingDocs",
            "packages": [{
                "name": "Документация заказчика",
                "kind": "client",
                "status": "skipped",
                "reason": "нет docs/client"
            }]
        })
    );
    let saved_before_kinds = serde_json::json!({
        "project": "LivingDocs",
        "packages": [{ "name": "Глоссарий домена", "status": "unchanged", "source_id": "s-1" }]
    });
    let read: SyncSummary = serde_json::from_value(saved_before_kinds).unwrap();
    assert_eq!(read.packages[0].kind, PackageKind::Docs);
    assert_eq!(read.packages[0].name, "Глоссарий домена");
}

#[test]
fn removed_client_documentation_keeps_its_kind_in_the_summary() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();
    let provider = FakeProvider::new();
    write(&root, "docs/client/project.md", "# Требования\n");
    sync_project(&root, &provider, &store, built_at()).unwrap();

    fs::remove_dir_all(root.join("docs/client")).unwrap();
    let summary = sync_project(&root, &provider, &store, built_at()).unwrap();

    let client = summary
        .packages
        .iter()
        .find(|package| package.name == "Документация заказчика")
        .unwrap_or_else(|| panic!("no client package in {summary:?}"));
    assert_eq!(client.kind, PackageKind::Client);
    assert_eq!(
        client.status,
        PackageStatus::Removed {
            reason: "нет docs/client".into()
        }
    );
}
