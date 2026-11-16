mod common;

use std::fs;
use std::path::PathBuf;

use common::built_at;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::sync::{FilesState, PackageFiles, SyncError, project_files, sync_project};

const GLOSSARY: &str = "# LivingDocs\n\nПакет — единица компоновки.\n";

/// A project with a glossary and one ADR, outside git.
fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    fs::create_dir_all(root.join("docs/adr")).unwrap();
    fs::write(root.join("CONTEXT.md"), GLOSSARY).unwrap();
    fs::write(
        root.join("docs/adr/0001-rust-core.md"),
        "# Ядро на Rust\n\nПочему.\n",
    )
    .unwrap();
    (dir, root)
}

fn store() -> (tempfile::TempDir, FileManifestStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(dir.path().join("manifests"));
    (dir, store)
}

fn package<'a>(listed: &'a [PackageFiles], name: &str) -> &'a PackageFiles {
    listed
        .iter()
        .find(|package| package.name == name)
        .unwrap_or_else(|| panic!("no package {name} in {listed:?}"))
}

#[test]
fn before_any_sync_every_package_is_listed_with_its_files_and_not_in_the_notebook() {
    let (_project, root) = project();
    let (_store, store) = store();

    let listed = project_files(&root, &store).unwrap();

    let names: Vec<&str> = listed.iter().map(|package| package.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "Обзор проекта",
            "Глоссарий домена",
            "Архитектурные решения",
            "История разработки",
            "Спеки и тикеты"
        ]
    );
    let glossary = package(&listed, "Глоссарий домена");
    assert_eq!(glossary.files, vec!["CONTEXT.md"]);
    assert_eq!(glossary.state, FilesState::NotInNotebook);
    assert_eq!(
        package(&listed, "Архитектурные решения").files,
        vec!["docs/adr/0001-rust-core.md"]
    );
    assert_eq!(
        package(&listed, "Обзор проекта").state,
        FilesState::Skipped {
            reason: "нет README.md".into()
        }
    );
}

#[test]
fn synced_packages_are_in_the_notebook_and_an_edited_one_is_changed() {
    let (_project, root) = project();
    let (_store, store) = store();
    sync_project(&root, &FakeProvider::new(), &store, built_at()).unwrap();

    fs::write(
        root.join("CONTEXT.md"),
        format!("{GLOSSARY}\nМанифест — память.\n"),
    )
    .unwrap();
    let listed = project_files(&root, &store).unwrap();

    assert_eq!(
        package(&listed, "Архитектурные решения").state,
        FilesState::InNotebook
    );
    assert_eq!(
        package(&listed, "Глоссарий домена").state,
        FilesState::Changed
    );
}

#[test]
fn missing_folder_is_not_found() {
    let (project, _root) = project();
    let (_store, store) = store();

    let result = project_files(&project.path().join("gone"), &store);

    assert!(
        matches!(result, Err(SyncError::RootNotFound(_))),
        "{result:?}"
    );
}

#[test]
fn upload_consent_file_is_in_no_package() {
    let (_project, root) = project();
    let (_store, store) = store();
    fs::write(
        root.join(".livingdocs.json"),
        r#"{ "notebook_upload": true }"#,
    )
    .unwrap();
    fs::write(root.join("package.json"), r#"{ "name": "livingdocs" }"#).unwrap();

    let listed = project_files(&root, &store).unwrap();

    let files: Vec<&str> = listed
        .iter()
        .flat_map(|package| package.files.iter().map(String::as_str))
        .collect();
    assert!(files.contains(&"package.json"), "{files:?}");
    assert!(!files.contains(&".livingdocs.json"), "{files:?}");
}
