mod common;

use std::fs;
use std::path::PathBuf;

use common::built_at;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::package::PackageKind;
use livingdocs_core::project_files::{PackageFiles, PackageStanding, project_files};
use livingdocs_core::sync::{SyncError, sync_project};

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
            "Спеки и тикеты",
            "Описание проекта",
            "Документация заказчика",
        ]
    );
    let glossary = package(&listed, "Глоссарий домена");
    assert_eq!(glossary.files, vec!["CONTEXT.md"]);
    assert_eq!(glossary.state, PackageStanding::NotInNotebook);
    assert_eq!(
        package(&listed, "Архитектурные решения").files,
        vec!["docs/adr/0001-rust-core.md"]
    );
    assert_eq!(
        package(&listed, "Обзор проекта").state,
        PackageStanding::Skipped {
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
        PackageStanding::InNotebook
    );
    assert_eq!(
        package(&listed, "Глоссарий домена").state,
        PackageStanding::Changed
    );
}

#[test]
fn client_documents_and_project_description_are_listed_with_their_kind() {
    let (_project, root) = project();
    let (_store, store) = store();
    fs::create_dir_all(root.join("docs/client/features")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("docs/client/project.md"), "# Требования\n").unwrap();
    fs::write(root.join("docs/client/features/F-001.md"), "# F-001\n").unwrap();
    fs::write(root.join("docs/client/project.pdf"), "%PDF-1.7").unwrap();
    fs::write(root.join("docs/architecture.md"), "# Архитектура\n").unwrap();
    fs::write(root.join("src/app.ts"), "export const one = 1;\n").unwrap();

    let listed = project_files(&root, &store).unwrap();

    let client = package(&listed, "Документация заказчика");
    assert_eq!(client.kind, PackageKind::Client);
    assert_eq!(
        client.files,
        vec!["docs/client/features/F-001.md", "docs/client/project.md"]
    );
    assert_eq!(client.state, PackageStanding::NotInNotebook);
    let description = package(&listed, "Описание проекта");
    assert_eq!(description.kind, PackageKind::Docs);
    assert_eq!(description.files, vec!["docs/architecture.md"]);
    assert_eq!(package(&listed, "Код: src").kind, PackageKind::Code);
    assert_eq!(package(&listed, "Глоссарий домена").kind, PackageKind::Docs);
}

#[test]
fn refused_client_pdf_beside_a_readable_document_is_listed_left_out() {
    let (_project, root) = project();
    let (_store, store) = store();
    fs::create_dir_all(root.join("docs/client")).unwrap();
    fs::write(root.join("docs/client/project.md"), "# Требования\n").unwrap();
    fs::write(root.join("docs/client/scan.pdf"), "%PDF-1.7 не PDF").unwrap();

    let listed = project_files(&root, &store).unwrap();

    let client = package(&listed, "Документация заказчика");
    assert_eq!(client.files, vec!["docs/client/project.md"]);
    assert_eq!(client.left_out, vec!["docs/client/scan.pdf"]);
    assert_eq!(client.state, PackageStanding::NotInNotebook);
    let json = serde_json::to_value(client).unwrap();
    assert_eq!(
        json["left_out"],
        serde_json::json!(["docs/client/scan.pdf"])
    );
    let glossary = serde_json::to_value(package(&listed, "Глоссарий домена")).unwrap();
    assert!(glossary.get("left_out").is_none(), "{glossary}");
}

#[test]
fn missing_client_folder_is_listed_skipped_with_the_client_kind() {
    let (_project, root) = project();
    let (_store, store) = store();

    let listed = project_files(&root, &store).unwrap();

    let client = package(&listed, "Документация заказчика");
    assert_eq!(client.kind, PackageKind::Client);
    assert_eq!(
        client.state,
        PackageStanding::Skipped {
            reason: "нет docs/client".into()
        }
    );
}

#[test]
fn package_that_fails_on_a_file_is_listed_with_its_files() {
    let (_project, root) = project();
    let (_store, store) = store();
    fs::write(root.join("CONTEXT.md"), [0xCF, 0xE0, 0xEA, 0xE5, 0xF2]).unwrap();

    let listed = project_files(&root, &store).unwrap();

    let glossary = package(&listed, "Глоссарий домена");
    assert_eq!(glossary.files, vec!["CONTEXT.md"]);
    assert_eq!(
        glossary.state,
        PackageStanding::Failed {
            reason: "CONTEXT.md не в кодировке UTF-8".into()
        }
    );
    assert!(
        package(&listed, "Обзор проекта").files.is_empty(),
        "nothing to list when README.md is missing"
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
