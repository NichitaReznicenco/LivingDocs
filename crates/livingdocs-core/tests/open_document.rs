use std::fs;
use std::path::{Path, PathBuf};

use livingdocs_core::document::{open_citation, open_file};
use livingdocs_core::package::PackageKind;
use livingdocs_core::sync::SyncError;

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(
        &root,
        "CONTEXT.md",
        "# LivingDocs\n\n**Манифест**:\nЗапись о последней синхронизации проекта.\n_Избегать_: индекс\n",
    );
    write(
        &root,
        "src/app.ts",
        "export function sync() {\n  return 1;\n}\nconst API_KEY = \"abcd1234abcd1234abcd1234\";\n",
    );
    write(&root, ".env", "TOKEN=1\n");
    write(&root, "docs/issues/020-tree.md", "# 020\n\nДерево слева.\n");
    (dir, root)
}

#[test]
fn citation_is_found_despite_stripped_markdown_and_joined_lines() {
    let (_dir, root) = project();

    let view = open_citation(
        &root,
        "Глоссарий домена",
        "Манифест — Запись о последней синхронизации проекта.",
    )
    .unwrap();

    assert_eq!(view.path, "CONTEXT.md");
    assert_eq!(view.kind, PackageKind::Docs);
    assert_eq!(view.before, "# LivingDocs\n\n**");
    assert_eq!(
        view.marked.as_deref(),
        Some("Манифест**:\nЗапись о последней синхронизации проекта")
    );
    assert_eq!(view.after, ".\n_Избегать_: индекс\n");
}

#[test]
fn citation_of_code_opens_the_code_file() {
    let (_dir, root) = project();

    let view = open_citation(&root, "Код: src", "return 1;").unwrap();

    assert_eq!(view.path, "src/app.ts");
    assert_eq!(view.kind, PackageKind::Code);
    assert_eq!(view.marked.as_deref(), Some("return 1"));
}

#[test]
fn citation_of_a_ticket_opens_it_from_the_repository() {
    let (_dir, root) = project();
    write(
        &root,
        "docs/issues/021-flow.md",
        "# 021\n\nЖурнал лежит в репозитории.\n",
    );

    let view = open_citation(&root, "Спеки и тикеты", "Журнал лежит в репозитории").unwrap();

    assert_eq!(view.path, "docs/issues/021-flow.md");
    assert_eq!(view.kind, PackageKind::Docs);
    assert_eq!(view.marked.as_deref(), Some("Журнал лежит в репозитории"));
}

#[test]
fn citation_of_a_client_document_opens_it_with_the_requirement_marked() {
    let (_dir, root) = project();
    write(&root, "docs/client/README.md", "# Как читать заявки\n");
    write(
        &root,
        "docs/client/project.md",
        "# Общие требования\n\n- **NFR-003** Документы уходят в блокнот только с разрешения.\n- **NFR-004** PDF читаются.\n",
    );
    write(&root, "docs/client/project.pdf", "%PDF-1.7");

    let view = open_citation(
        &root,
        "Документация заказчика",
        "NFR-003 Документы уходят в блокнот только с разрешения.",
    )
    .unwrap();

    assert_eq!(view.path, "docs/client/project.md");
    assert_eq!(view.kind, PackageKind::Client);
    assert_eq!(view.before, "# Общие требования\n\n- **");
    assert_eq!(
        view.marked.as_deref(),
        Some("NFR-003** Документы уходят в блокнот только с разрешения")
    );
    assert_eq!(view.after, ".\n- **NFR-004** PDF читаются.\n");
}

#[test]
fn client_and_description_files_open_by_path_and_the_pdf_does_not() {
    let (_dir, root) = project();
    write(&root, "docs/client/features/F-001.md", "# F-001\n");
    write(&root, "docs/client/features/F-001.pdf", "%PDF-1.7");
    write(&root, "docs/architecture.md", "# Архитектура\n");

    let client = open_file(&root, "docs/client/features/F-001.md").unwrap();
    let description = open_file(&root, "docs/architecture.md").unwrap();
    let pdf = open_file(&root, "docs/client/features/F-001.pdf");

    assert_eq!(client.kind, PackageKind::Client);
    assert_eq!(client.before, "# F-001\n");
    assert_eq!(description.kind, PackageKind::Docs);
    assert_eq!(description.before, "# Архитектура\n");
    assert!(matches!(pdf, Err(SyncError::NotInNotebook(_))), "{pdf:?}");
}

#[test]
fn citation_no_longer_in_the_file_opens_it_unmarked() {
    let (_dir, root) = project();

    let view = open_citation(&root, "Глоссарий домена", "Этого текста в файле больше нет").unwrap();

    assert_eq!(view.path, "CONTEXT.md");
    assert_eq!(view.marked, None);
    assert!(view.before.starts_with("# LivingDocs"), "{}", view.before);
}

#[test]
fn file_opens_with_secrets_cut_out() {
    let (_dir, root) = project();

    let view = open_file(&root, "src/app.ts").unwrap();

    assert_eq!(view.kind, PackageKind::Code);
    assert_eq!(view.marked, None);
    assert!(!view.before.contains("abcd1234abcd1234"), "{}", view.before);
    assert!(
        view.before.contains("export function sync()"),
        "{}",
        view.before
    );
}

#[test]
fn file_outside_the_notebook_is_refused() {
    let (_dir, root) = project();

    for path in [".env", "../secret.md", "src/missing.ts"] {
        let result = open_file(&root, path);
        assert!(
            matches!(result, Err(SyncError::NotInNotebook(_))),
            "{path}: {result:?}"
        );
    }
}
