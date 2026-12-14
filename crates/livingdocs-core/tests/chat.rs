mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use common::denying::Denying;
use common::scripted_cli::{ScriptedRunner, ok};
use common::signed_in::SignedIn;
use common::{built_at, commit_all, git, init_repo, pdf_fixture};
use livingdocs_core::chat::{ChatAnswer, Citation, CitedPage, ask_project};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::{FileManifestStore, LastSync, Manifest, PackageEntry};
use livingdocs_core::notebooklm_provider::NotebookLmProvider;
use livingdocs_core::package::PackageKind;
use livingdocs_core::provider::{Account, NotebookId, NotebookProvider, SourceId};
use livingdocs_core::sync::{SyncError, sync_project};

const GLOSSARY_SOURCE: &str = "2737cbdc-8fdc-465a-8f01-b5b63585e7a9";
const DECISIONS_SOURCE: &str = "ecf1f2ab-07be-4162-a939-646210cf0296";
const NOT_SYNCED: &str =
    "Проект ещё не синхронизирован — дождитесь «Знания актуальны» в шапке чата";

fn project_root() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    fs::create_dir(&root).unwrap();
    (dir, root)
}

fn app_store() -> (tempfile::TempDir, FileManifestStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(dir.path().join("manifests"));
    (dir, store)
}

/// Files the manifest under the key a sync of `root` would use.
fn save_manifest(store: &FileManifestStore, root: &Path, manifest: &Manifest) {
    store
        .save(&fs::canonicalize(root).unwrap(), manifest)
        .unwrap();
}

fn entry(source: &str, commit: &str, built_at: &str) -> PackageEntry {
    PackageEntry {
        content_hash: "hash".into(),
        source_id: SourceId(source.into()),
        commit: Some(commit.into()),
        built_at: Some(built_at.into()),
    }
}

/// (number, package, commit, build date) of every citation.
type CitationRow = (u32, Option<String>, Option<String>, Option<String>);

fn rows(answer: &ChatAnswer) -> Vec<CitationRow> {
    answer
        .citations
        .iter()
        .map(|c: &Citation| {
            (
                c.number,
                c.package.clone(),
                c.commit.clone(),
                c.built_at.clone(),
            )
        })
        .collect()
}

fn row(number: u32, package: &str, commit: &str, built_at: &str) -> CitationRow {
    (
        number,
        Some(package.into()),
        Some(commit.into()),
        Some(built_at.into()),
    )
}

#[test]
fn citations_of_a_sample_answer_name_the_package_commit_and_build_date() {
    let (_project, root) = project_root();
    let (_app, store) = app_store();
    save_manifest(
        &store,
        &root,
        &Manifest {
            notebook: Some(NotebookId("25a31d2e-134e-4403-a2df-b511450d4ee7".into())),
            account: None,
            packages: BTreeMap::from([
                (
                    "Глоссарий домена".to_string(),
                    entry(GLOSSARY_SOURCE, "9c1e5d2", "2026-11-09 10:00 +02:00"),
                ),
                (
                    "Архитектурные решения".to_string(),
                    entry(DECISIONS_SOURCE, "4b7f0a8", "2026-11-08 03:46 +02:00"),
                ),
            ]),
            last_sync: Some(LastSync {
                commit: Some("9c1e5d2".into()),
            }),
            materials: None,
        },
    );
    let runner = ScriptedRunner::replying([ok("10-ask-citations")]);

    let answer = ask_project(
        &root,
        "Что такое манифест и почему ядро написано на Rust?",
        &NotebookLmProvider::new(&runner),
        &store,
    )
    .unwrap();

    assert_eq!(
        rows(&answer),
        vec![
            row(1, "Глоссарий домена", "9c1e5d2", "2026-11-09 10:00 +02:00"),
            row(
                2,
                "Архитектурные решения",
                "4b7f0a8",
                "2026-11-08 03:46 +02:00"
            ),
            row(
                3,
                "Архитектурные решения",
                "4b7f0a8",
                "2026-11-08 03:46 +02:00"
            ),
        ]
    );
    assert!(
        answer.answer.starts_with("**Манифест**"),
        "{}",
        answer.answer
    );
    assert!(
        answer.citations[0]
            .cited_text
            .starts_with("Манифест — запись о последней синхронизации"),
        "{}",
        answer.citations[0].cited_text
    );
}

#[test]
fn project_never_synced_asks_to_sync_first_without_calling_the_notebook() {
    let (_project, root) = project_root();
    let (_app, store) = app_store();
    let runner = ScriptedRunner::replying([]);

    let error = ask_project(
        &root,
        "Почему ядро на Rust?",
        &NotebookLmProvider::new(&runner),
        &store,
    )
    .unwrap_err();

    assert!(matches!(error, SyncError::NotSynced), "{error:?}");
    assert_eq!(error.to_string(), NOT_SYNCED);
    assert_eq!(runner.calls(), vec![]);
}

#[test]
fn notebook_the_provider_no_longer_has_asks_to_sync_again() {
    let (_project, root) = project_root();
    let (_app, store) = app_store();
    save_manifest(
        &store,
        &root,
        &Manifest {
            notebook: Some(NotebookId("fake-notebook-1".into())),
            account: None,
            packages: BTreeMap::from([(
                "Глоссарий домена".to_string(),
                entry("fake-source-2", "9c1e5d2", "2026-11-09 10:00 +02:00"),
            )]),
            last_sync: None,
            materials: None,
        },
    );
    let restarted_fake = FakeProvider::new();

    let error = ask_project(&root, "Почему ядро на Rust?", &restarted_fake, &store).unwrap_err();

    assert!(matches!(error, SyncError::NotSynced), "{error:?}");
}

/// A committed project with a glossary and one ADR, synced to `provider`.
fn synced_project_with_decision(
    provider: &FakeProvider,
) -> (
    tempfile::TempDir,
    PathBuf,
    tempfile::TempDir,
    FileManifestStore,
    String,
) {
    let (project, root) = project_root();
    fs::write(
        root.join("CONTEXT.md"),
        "# LivingDocs\n\nПакет — единица компоновки.\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("docs/adr")).unwrap();
    fs::write(
        root.join("docs/adr/0001-rust-core.md"),
        "# ADR-0001\n\nЯдро на Rust, блокнот через notebooklm-py.\n",
    )
    .unwrap();
    init_repo(&root);
    commit_all(&root, "ADR-0001");
    let commit = git(&root, &["rev-parse", "--short", "HEAD"]);
    let (app, store) = app_store();
    sync_project(&root, provider, &store, built_at()).unwrap();
    (project, root, app, store, commit)
}

#[test]
fn question_about_the_rust_core_cites_the_decision_and_its_commit() {
    let provider = FakeProvider::new();
    let (_project, root, _app, store, commit) = synced_project_with_decision(&provider);

    let answer = ask_project(&root, "Почему ядро на Rust?", &provider, &store).unwrap();

    assert_eq!(
        rows(&answer),
        vec![row(
            1,
            "Архитектурные решения",
            &commit,
            "2026-11-08 03:46 +02:00"
        )]
    );
    assert_eq!(
        answer.citations[0].cited_text,
        "Ядро на Rust, блокнот через notebooklm-py."
    );
    assert!(
        answer.answer.contains("«Архитектурные решения» [1]"),
        "{}",
        answer.answer
    );
}

#[test]
fn a_source_added_outside_sync_is_left_out_of_the_question() {
    let provider = FakeProvider::new();
    let (_project, root, _app, store, commit) = synced_project_with_decision(&provider);
    let notebook = provider.notebooks()[0].id.clone();
    provider
        .add_source(
            &notebook,
            "Заметки пользователя",
            "Ядро на Rust выбрано автором.",
        )
        .unwrap();

    let answer = ask_project(&root, "Почему ядро на Rust?", &provider, &store).unwrap();

    assert_eq!(
        rows(&answer),
        vec![row(
            1,
            "Архитектурные решения",
            &commit,
            "2026-11-08 03:46 +02:00"
        )]
    );
    let kinds: Vec<Option<PackageKind>> = answer.citations.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, vec![Some(PackageKind::Docs)]);
}

#[test]
fn citation_of_a_client_document_is_of_the_client_kind() {
    let provider = FakeProvider::new();
    let (_project, root) = project_root();
    fs::create_dir_all(root.join("docs/client")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(
        root.join("docs/client/project.md"),
        "# Требования\n\nNFR-003: конфиденциальность — отправка только с разрешения.\n",
    )
    .unwrap();
    fs::write(
        root.join("src/consent.ts"),
        "export const uploadAllowed = false;\n",
    )
    .unwrap();
    let (_app, store) = app_store();
    sync_project(&root, &provider, &store, built_at()).unwrap();

    let about_client = ask_project(
        &root,
        "Что заказчик требует о конфиденциальности?",
        &provider,
        &store,
    )
    .unwrap();
    let about_code = ask_project(&root, "Где uploadAllowed?", &provider, &store).unwrap();

    let cited: Vec<(Option<&str>, Option<PackageKind>)> = about_client
        .citations
        .iter()
        .map(|c| (c.package.as_deref(), c.kind))
        .collect();
    assert_eq!(
        cited,
        vec![(Some("Документация заказчика"), Some(PackageKind::Client))]
    );
    let cited: Vec<(Option<&str>, Option<PackageKind>)> = about_code
        .citations
        .iter()
        .map(|c| (c.package.as_deref(), c.kind))
        .collect();
    assert_eq!(cited, vec![(Some("Код: src"), Some(PackageKind::Code))]);
}

#[test]
fn citation_of_a_pdf_marked_as_technical_documentation_names_its_file_and_page() {
    let provider = FakeProvider::new();
    let (_project, root) = project_root();
    fs::create_dir_all(root.join("manuals")).unwrap();
    fs::write(
        root.join("manuals/reports.pdf"),
        pdf_fixture("cyrillic-two-pages.pdf"),
    )
    .unwrap();
    fs::write(
        root.join(".livingdocs.json"),
        r#"{ "layers": { "claude_code": { "docs": ["manuals/reports.pdf"] } } }"#,
    )
    .unwrap();
    let (_app, store) = app_store();
    sync_project(&root, &provider, &store, built_at()).unwrap();

    let answer = ask_project(
        &root,
        "На каком языке пишется отчёт о несоответствиях?",
        &provider,
        &store,
    )
    .unwrap();

    let pages: Vec<_> = answer.citations.iter().map(|c| c.page.clone()).collect();
    assert_eq!(
        pages,
        [Some(CitedPage {
            path: "manuals/reports.pdf".into(),
            page: 2,
        })]
    );
}

#[test]
fn citation_of_a_client_pdf_names_its_file_and_page_and_one_of_markdown_none() {
    let provider = FakeProvider::new();
    let (_project, root) = project_root();
    fs::create_dir_all(root.join("docs/client/originals")).unwrap();
    fs::write(
        root.join("docs/client/project.md"),
        "# Требования\n\nNFR-003: конфиденциальность — отправка только с разрешения.\n",
    )
    .unwrap();
    fs::write(
        root.join("docs/client/originals/brief.pdf"),
        pdf_fixture("cyrillic-two-pages.pdf"),
    )
    .unwrap();
    let (_app, store) = app_store();
    sync_project(&root, &provider, &store, built_at()).unwrap();

    let about_pdf = ask_project(
        &root,
        "На каком языке пишется отчёт о несоответствиях?",
        &provider,
        &store,
    )
    .unwrap();
    let about_markdown = ask_project(
        &root,
        "Что заказчик требует о конфиденциальности?",
        &provider,
        &store,
    )
    .unwrap();

    let cited: Vec<(&str, Option<&CitedPage>)> = about_pdf
        .citations
        .iter()
        .map(|c| (c.cited_text.as_str(), c.page.as_ref()))
        .collect();
    assert_eq!(
        cited,
        vec![(
            "Отчёт о несоответствиях пишется на",
            Some(&CitedPage {
                path: "docs/client/originals/brief.pdf".into(),
                page: 2,
            })
        )]
    );
    let pages: Vec<Option<&CitedPage>> = about_markdown
        .citations
        .iter()
        .map(|c| c.page.as_ref())
        .collect();
    assert_eq!(pages, vec![None]);
}

#[test]
fn citation_of_a_part_of_the_client_documentation_is_of_the_client_kind() {
    let provider = FakeProvider::new();
    let (_project, root) = project_root();
    let (_app, store) = app_store();
    let notebook = provider.create_notebook("LivingDocs").unwrap();
    let source = provider
        .add_source(
            &notebook,
            "Документация заказчика (часть 2 из 3)",
            "NFR-003: отправка только с разрешения.",
        )
        .unwrap();
    save_manifest(
        &store,
        &root,
        &Manifest {
            notebook: Some(notebook),
            account: None,
            packages: BTreeMap::from([(
                "Документация заказчика (часть 2 из 3)".to_string(),
                entry(&source.0, "9c1e5d2", "2026-11-16 10:00 +02:00"),
            )]),
            last_sync: Some(LastSync { commit: None }),
            materials: None,
        },
    );

    let answer = ask_project(&root, "Отправка только с разрешения?", &provider, &store).unwrap();

    let kinds: Vec<Option<PackageKind>> = answer.citations.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, vec![Some(PackageKind::Client)]);
}

const OWNER: &str = "owner@example.com";
const COLLEAGUE: &str = "colleague@example.com";

/// A project synced under `account` into a notebook the provider asked next no longer finds.
fn synced_under(
    account: Option<&str>,
) -> (
    tempfile::TempDir,
    PathBuf,
    tempfile::TempDir,
    FileManifestStore,
) {
    let (project, root) = project_root();
    let (app, store) = app_store();
    save_manifest(
        &store,
        &root,
        &Manifest {
            notebook: Some(NotebookId("fake-notebook-1".into())),
            account: account.map(str::to_string),
            packages: BTreeMap::from([(
                "Глоссарий домена".to_string(),
                entry("fake-source-2", "9c1e5d2", "2026-11-09 10:00 +02:00"),
            )]),
            last_sync: None,
            materials: None,
        },
    );
    (project, root, app, store)
}

#[test]
fn notebook_lost_under_another_account_names_both_instead_of_asking_to_sync() {
    let (_project, root, _app, store) = synced_under(Some(OWNER));
    let restarted = FakeProvider::new();
    let colleague = SignedIn::as_email(COLLEAGUE, &restarted);

    let error = ask_project(&root, "Почему ядро на Rust?", &colleague, &store).unwrap_err();

    assert!(
        matches!(&error, SyncError::OtherAccount { recorded, current }
            if recorded == OWNER && current == COLLEAGUE),
        "{error:?}"
    );
}

#[test]
fn notebook_lost_under_the_same_account_asks_to_sync_again() {
    let (_project, root, _app, store) = synced_under(Some(OWNER));
    let restarted = FakeProvider::new();
    let owner = SignedIn::as_email(OWNER, &restarted);

    let error = ask_project(&root, "Почему ядро на Rust?", &owner, &store).unwrap_err();

    assert!(matches!(error, SyncError::NotSynced), "{error:?}");
}

#[test]
fn notebook_lost_with_the_account_unknown_asks_to_check_the_login() {
    let (_project, root, _app, store) = synced_under(Some(OWNER));
    let restarted = FakeProvider::new();
    let unknown = SignedIn::with(Account::Unknown, &restarted);

    let error = ask_project(&root, "Почему ядро на Rust?", &unknown, &store).unwrap_err();

    assert!(matches!(error, SyncError::AccountUnknown), "{error:?}");
}

#[test]
fn notebook_denied_under_another_account_names_both() {
    let (_project, root, _app, store) = synced_under(Some(OWNER));
    let behind = FakeProvider::new();
    let denying = Denying::new(&behind);
    let colleague = SignedIn::as_email(COLLEAGUE, &denying);

    let error = ask_project(&root, "Почему ядро на Rust?", &colleague, &store).unwrap_err();

    assert!(
        matches!(&error, SyncError::OtherAccount { recorded, current }
            if recorded == OWNER && current == COLLEAGUE),
        "{error:?}"
    );
}

#[test]
fn notebook_denied_under_the_same_account_says_so_instead_of_asking_to_sync() {
    let (_project, root, _app, store) = synced_under(Some(OWNER));
    let behind = FakeProvider::new();
    let denying = Denying::new(&behind);
    let owner = SignedIn::as_email(OWNER, &denying);

    let error = ask_project(&root, "Почему ядро на Rust?", &owner, &store).unwrap_err();

    assert!(
        matches!(error, SyncError::NotebookAccessDenied),
        "{error:?}"
    );
}

#[test]
fn answered_question_never_asks_for_the_account() {
    let provider = FakeProvider::new();
    let (_project, root, _app, store, _commit) = synced_project_with_decision(&provider);
    let owner = SignedIn::as_email(OWNER, &provider);

    ask_project(&root, "Почему ядро на Rust?", &owner, &store).unwrap();

    assert_eq!(owner.account_checks(), 0);
}
