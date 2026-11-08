mod common;

use std::fs;
use std::path::PathBuf;

use common::built_at;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::provider::{
    NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo,
};
use livingdocs_core::sync::{
    NotebookRegistry, PackageStatus, PackageSummary, SyncError, SyncSummary, sync_project,
};

/// A project folder literally named `LivingDocs`, outside any git repository.
fn project(with_context: bool) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    fs::create_dir(&root).unwrap();
    if with_context {
        fs::write(
            root.join("CONTEXT.md"),
            "# LivingDocs\n\nПакет — единица компоновки.\n",
        )
        .unwrap();
    }
    (dir, root)
}

fn notebook_titles(provider: &FakeProvider) -> Vec<String> {
    provider.notebooks().into_iter().map(|n| n.title).collect()
}

#[test]
fn glossary_reaches_the_provider_and_is_reported_synced() {
    let (_tmp, root) = project(true);
    let provider = FakeProvider::new();
    let mut registry = NotebookRegistry::default();

    let summary = sync_project(&root, &provider, &mut registry, built_at()).unwrap();

    let notebooks = provider.notebooks();
    assert_eq!(notebook_titles(&provider), vec!["LivingDocs"]);
    let sources = provider.list_sources(&notebooks[0].id).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].title, "Глоссарий домена");
    assert_eq!(
        summary,
        SyncSummary {
            project: "LivingDocs".into(),
            packages: vec![PackageSummary {
                name: "Глоссарий домена".into(),
                status: PackageStatus::Synced {
                    source_id: sources[0].id.clone()
                },
            }],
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
fn missing_context_is_reported_skipped_and_creates_no_notebook() {
    let (_tmp, root) = project(false);
    let provider = FakeProvider::new();
    let mut registry = NotebookRegistry::default();

    let summary = sync_project(&root, &provider, &mut registry, built_at()).unwrap();

    assert_eq!(
        summary.packages,
        vec![PackageSummary {
            name: "Глоссарий домена".into(),
            status: PackageStatus::Skipped {
                reason: "нет CONTEXT.md".into()
            },
        }]
    );
    assert!(provider.notebooks().is_empty());
}

#[test]
fn missing_root_is_an_error_with_readable_message() {
    let (tmp, _) = project(false);
    let typo = tmp.path().join("LivingDox");
    let provider = FakeProvider::new();
    let mut registry = NotebookRegistry::default();

    let error = sync_project(&typo, &provider, &mut registry, built_at()).unwrap_err();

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
    let provider = FakeProvider::new();
    let mut registry = NotebookRegistry::default();

    sync_project(&root_a, &provider, &mut registry, built_at()).unwrap();
    sync_project(&root_a, &provider, &mut registry, built_at()).unwrap();
    sync_project(&root_b, &provider, &mut registry, built_at()).unwrap();

    assert_eq!(notebook_titles(&provider), vec!["LivingDocs", "LivingDocs"]);
}

#[test]
fn repeated_sync_duplicates_the_source_until_the_manifest_exists() {
    let (_tmp, root) = project(true);
    let provider = FakeProvider::new();
    let mut registry = NotebookRegistry::default();

    sync_project(&root, &provider, &mut registry, built_at()).unwrap();
    sync_project(&root, &provider, &mut registry, built_at()).unwrap();

    let notebook = &provider.notebooks()[0];
    assert_eq!(provider.list_sources(&notebook.id).unwrap().len(), 2);
}

#[cfg(windows)]
#[test]
fn drive_root_is_named_as_typed() {
    let tmp = tempfile::tempdir().unwrap();
    let drive = tmp.path().ancestors().last().unwrap().to_path_buf();
    let provider = FakeProvider::new();
    let mut registry = NotebookRegistry::default();

    let summary = sync_project(&drive, &provider, &mut registry, built_at()).unwrap();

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
        unreachable!("sync does not list sources")
    }
}

#[test]
fn provider_failure_fails_the_whole_sync() {
    let (_tmp, root) = project(true);
    let mut registry = NotebookRegistry::default();

    let error = sync_project(&root, &UnreachableProvider, &mut registry, built_at()).unwrap_err();

    assert!(matches!(error, SyncError::Provider(_)), "{error:?}");
    assert_eq!(
        error.to_string(),
        "Блокнот недоступен: блокнот offline не найден"
    );
}
