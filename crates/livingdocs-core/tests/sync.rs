mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{built_at, commit_all, init_repo};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::provider::{
    NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo,
};
use livingdocs_core::sync::{
    Freshness, PackageStatus, PackageSummary, SyncError, SyncSummary, notebook_freshness,
    sync_project,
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

/// An artifact store path next to the project that nothing creates.
fn no_artifacts(root: &Path) -> PathBuf {
    root.parent().unwrap_or(root).join("no-artifacts")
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

    let summary = sync_project(&root, &no_artifacts(&root), &provider, &store, built_at()).unwrap();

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
    sync_project(&root, &no_artifacts(&root), &provider, &store, built_at()).unwrap();
    let later = chrono::DateTime::parse_from_rfc3339("2026-11-09T10:00:00+02:00").unwrap();

    let summary = sync_project(&root, &no_artifacts(&root), &provider, &store, later).unwrap();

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
    sync_project(&root, &no_artifacts(&root), &provider, &store, built_at()).unwrap();
    fs::write(root.join("CONTEXT.md"), "# LivingDocs\n\nНовый термин.\n").unwrap();

    let summary = sync_project(&root, &no_artifacts(&root), &provider, &store, built_at()).unwrap();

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

#[test]
fn missing_context_is_reported_skipped_and_creates_no_notebook() {
    let (_tmp, root) = project(false);
    let (_app, store) = app_store();
    let provider = FakeProvider::new();

    let summary = sync_project(&root, &no_artifacts(&root), &provider, &store, built_at()).unwrap();

    assert_eq!(
        glossary_summary(&summary),
        &PackageSummary {
            name: "Глоссарий домена".into(),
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

    let error =
        sync_project(&typo, &no_artifacts(&typo), &provider, &store, built_at()).unwrap_err();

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

    sync_project(
        &root_a,
        &no_artifacts(&root_a),
        &provider,
        &store,
        built_at(),
    )
    .unwrap();
    sync_project(
        &root_a,
        &no_artifacts(&root_a),
        &provider,
        &store,
        built_at(),
    )
    .unwrap();
    sync_project(
        &root_b,
        &no_artifacts(&root_b),
        &provider,
        &store,
        built_at(),
    )
    .unwrap();

    assert_eq!(notebook_titles(&provider), vec!["LivingDocs", "LivingDocs"]);
}

#[cfg(windows)]
#[test]
fn drive_root_is_named_as_typed() {
    let tmp = tempfile::tempdir().unwrap();
    let drive = tmp.path().ancestors().last().unwrap().to_path_buf();
    let (_app, store) = app_store();
    let provider = FakeProvider::new();

    let summary =
        sync_project(&drive, &no_artifacts(&drive), &provider, &store, built_at()).unwrap();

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
        unreachable!("no notebook was created")
    }

    fn delete_source(&self, _: &NotebookId, _: &SourceId) -> Result<(), ProviderError> {
        unreachable!("no notebook was created")
    }
}

#[test]
fn provider_failure_fails_the_whole_sync() {
    let (_tmp, root) = project(true);
    let (_app, store) = app_store();

    let error = sync_project(
        &root,
        &no_artifacts(&root),
        &UnreachableProvider,
        &store,
        built_at(),
    )
    .unwrap_err();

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
    sync_project(
        &root,
        &no_artifacts(&root),
        &FakeProvider::new(),
        &store,
        built_at(),
    )
    .unwrap();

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
    sync_project(
        &root,
        &no_artifacts(&root),
        &FakeProvider::new(),
        &store,
        built_at(),
    )
    .unwrap();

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
    sync_project(&root, &no_artifacts(&root), &provider, &store, built_at()).unwrap();
    fs::write(root.join("main.rs"), "fn main() {}\n").unwrap();
    commit_all(&root, "code only");

    assert_eq!(notebook_freshness(&root, &store).unwrap(), Freshness::Stale);

    sync_project(&root, &no_artifacts(&root), &provider, &store, built_at()).unwrap();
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
fn every_ready_package_from_both_roots_reaches_the_notebook_in_catalog_order() {
    let (tmp, root) = project(true);
    let (_app, store) = app_store();
    let artifacts = tmp.path().join("artifacts");
    fs::create_dir_all(artifacts.join("journal/2026-11-08")).unwrap();
    fs::write(artifacts.join("journal/2026-11-08/day.md"), "# День\n").unwrap();
    fs::create_dir_all(artifacts.join("issues")).unwrap();
    fs::write(artifacts.join("issues/001-first.md"), "# 001\n").unwrap();
    let provider = FakeProvider::new();

    let summary = sync_project(&root, &artifacts, &provider, &store, built_at()).unwrap();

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
        ]
    );
}
