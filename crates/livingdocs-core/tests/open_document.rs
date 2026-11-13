use std::fs;
use std::path::{Path, PathBuf};

use livingdocs_core::document::{DocumentKind, open_citation, open_file};
use livingdocs_core::sync::SyncError;

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn project() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    let artifacts = dir.path().join("store");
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
    (dir, root, artifacts)
}

#[test]
fn citation_is_found_despite_stripped_markdown_and_joined_lines() {
    let (_dir, root, artifacts) = project();

    let view = open_citation(
        &root,
        Some(&artifacts),
        "Глоссарий домена",
        "Манифест — Запись о последней синхронизации проекта.",
    )
    .unwrap();

    assert_eq!(view.path, "CONTEXT.md");
    assert_eq!(view.kind, DocumentKind::Docs);
    assert_eq!(view.before, "# LivingDocs\n\n**");
    assert_eq!(
        view.marked.as_deref(),
        Some("Манифест**:\nЗапись о последней синхронизации проекта")
    );
    assert_eq!(view.after, ".\n_Избегать_: индекс\n");
}

#[test]
fn citation_of_code_opens_the_code_file() {
    let (_dir, root, artifacts) = project();

    let view = open_citation(&root, Some(&artifacts), "Код: src", "return 1;").unwrap();

    assert_eq!(view.path, "src/app.ts");
    assert_eq!(view.kind, DocumentKind::Code);
    assert_eq!(view.marked.as_deref(), Some("return 1"));
}

#[test]
fn citation_of_a_ticket_opens_it_from_the_repository() {
    let (_dir, root, artifacts) = project();
    write(
        &root,
        "docs/issues/021-flow.md",
        "# 021\n\nЖурнал лежит в репозитории.\n",
    );

    let view = open_citation(
        &root,
        Some(&artifacts),
        "Спеки и тикеты",
        "Журнал лежит в репозитории",
    )
    .unwrap();

    assert_eq!(view.path, "docs/issues/021-flow.md");
    assert_eq!(view.kind, DocumentKind::Docs);
    assert_eq!(view.marked.as_deref(), Some("Журнал лежит в репозитории"));
}

#[test]
fn citation_no_longer_in_the_file_opens_it_unmarked() {
    let (_dir, root, artifacts) = project();

    let view = open_citation(
        &root,
        Some(&artifacts),
        "Глоссарий домена",
        "Этого текста в файле больше нет",
    )
    .unwrap();

    assert_eq!(view.path, "CONTEXT.md");
    assert_eq!(view.marked, None);
    assert!(view.before.starts_with("# LivingDocs"), "{}", view.before);
}

#[test]
fn file_opens_with_secrets_cut_out() {
    let (_dir, root, artifacts) = project();

    let view = open_file(&root, Some(&artifacts), "src/app.ts").unwrap();

    assert_eq!(view.kind, DocumentKind::Code);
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
    let (_dir, root, artifacts) = project();

    for path in [".env", "../secret.md", "src/missing.ts"] {
        let result = open_file(&root, Some(&artifacts), path);
        assert!(
            matches!(result, Err(SyncError::NotInNotebook(_))),
            "{path}: {result:?}"
        );
    }
}
