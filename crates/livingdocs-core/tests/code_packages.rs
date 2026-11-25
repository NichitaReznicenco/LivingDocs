mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::built_at;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::provider::NotebookProvider;
use livingdocs_core::sync::sync_project;

const SECRET_LINE: &str = "const API_KEY = \"abcd1234abcd1234abcd1234\";";

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A project outside git with a glossary, a UI module, one crate, root manifests and things
/// that must never reach the notebook.
fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(
        &root,
        "CONTEXT.md",
        "# LivingDocs\n\nПакет — единица компоновки.\n",
    );
    write(
        &root,
        "src/app.ts",
        &format!("export function sync() {{\n  return 1;\n}}\n{SECRET_LINE}\n"),
    );
    write(&root, "src/app.css", ".app { display: grid; }\n");
    write(&root, "src/logo.png", "not really a picture\n");
    write(&root, "crates/foo/src/lib.rs", "pub fn compose() {}\n");
    write(
        &root,
        "crates/foo/tests/t.rs",
        "#[test]\nfn composes() {}\n",
    );
    write(
        &root,
        "crates/foo/tests/fixtures/f.json",
        "{\"fixture\": true}\n",
    );
    write(
        &root,
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/foo\"]\n",
    );
    write(&root, "Cargo.lock", "# generated\n");
    write(&root, "package-lock.json", "{}\n");
    write(&root, ".gitignore", "gen/\n");
    write(&root, "gen/x.ts", "export const generated = true;\n");
    (dir, root)
}

/// Title → content of every source in the project's only notebook.
fn sources(provider: &FakeProvider) -> Vec<(String, String)> {
    let notebook = provider.notebooks().remove(0).id;
    provider
        .list_sources(&notebook)
        .unwrap()
        .into_iter()
        .map(|source| {
            let content = provider.source_content(&notebook, &source.id).unwrap();
            (source.title, content)
        })
        .collect()
}

fn source<'a>(sources: &'a [(String, String)], title: &str) -> &'a str {
    sources
        .iter()
        .find(|(name, _)| name == title)
        .map(|(_, content)| content.as_str())
        .unwrap_or_else(|| {
            let titles: Vec<&String> = sources.iter().map(|(name, _)| name).collect();
            panic!("no source {title} among {titles:?}")
        })
}

fn sync(root: &Path) -> Vec<(String, String)> {
    let store_dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(store_dir.path().join("manifests"));
    let provider = FakeProvider::new();
    sync_project(root, &provider, &store, built_at()).unwrap();
    sources(&provider)
}

#[test]
fn each_module_becomes_one_code_package_with_its_tests() {
    let (_dir, root) = project();

    let sources = sync(&root);

    let ui = source(&sources, "Код: src");
    assert!(ui.contains("=== файл: src/app.ts ==="), "{ui}");
    assert!(ui.contains("export function sync()"), "{ui}");
    assert!(ui.contains("=== файл: src/app.css ==="), "{ui}");
    let crate_foo = source(&sources, "Код: crates/foo");
    assert!(
        crate_foo.contains("=== файл: crates/foo/src/lib.rs ==="),
        "{crate_foo}"
    );
    assert!(
        crate_foo.contains("=== файл: crates/foo/tests/t.rs ==="),
        "{crate_foo}"
    );
    let top = source(&sources, "Код: корень");
    assert!(top.contains("=== файл: Cargo.toml ==="), "{top}");
}

#[test]
fn ignored_generated_locked_fixture_and_binary_files_stay_out() {
    let (_dir, root) = project();

    let sources = sync(&root);

    let all_code: String = sources
        .iter()
        .filter(|(title, _)| title.starts_with("Код: "))
        .map(|(_, content)| content.as_str())
        .collect();
    for absent in [
        "gen/x.ts",
        "Cargo.lock",
        "package-lock.json",
        "fixtures/f.json",
        "logo.png",
        ".gitignore",
    ] {
        assert!(
            !all_code.contains(absent),
            "{absent} leaked into {all_code}"
        );
    }
    assert!(
        !sources.iter().any(|(title, _)| title == "Код: gen"),
        "ignored folder became a package"
    );
}

#[test]
fn the_documentation_folder_is_not_code() {
    let (_dir, root) = project();
    write(
        &root,
        "docs/journal/2026-11-08/day.json",
        "{\"session\": \"day\"}\n",
    );
    write(
        &root,
        "docs/client/_template/client.css",
        ".page { margin: 0; }\n",
    );

    let sources = sync(&root);

    let mut code: Vec<&str> = sources
        .iter()
        .map(|(title, _)| title.as_str())
        .filter(|title| title.starts_with("Код: "))
        .collect();
    code.sort_unstable();
    assert_eq!(code, vec!["Код: crates/foo", "Код: src", "Код: корень"]);
}

#[test]
fn secrets_are_cut_out_of_code() {
    let (_dir, root) = project();

    let sources = sync(&root);

    let ui = source(&sources, "Код: src");
    assert!(!ui.contains("abcd1234abcd1234abcd1234"), "{ui}");
    assert!(ui.contains("[строка вырезана: похожа на секрет]"), "{ui}");
}

#[test]
fn code_file_not_in_utf8_is_named_by_a_warning_in_the_sync_summary() {
    let (_dir, root) = project();
    fs::write(
        root.join("src/legacy.ts"),
        [0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2],
    )
    .unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(store_dir.path().join("manifests"));
    let provider = FakeProvider::new();

    let summary = sync_project(&root, &provider, &store, built_at()).unwrap();

    let ui = summary
        .packages
        .iter()
        .find(|package| package.name == "Код: src")
        .unwrap_or_else(|| panic!("no Код: src in {summary:?}"));
    assert_eq!(
        ui.warnings,
        vec!["src/legacy.ts — не в кодировке UTF-8, файл пропущен".to_string()]
    );
    let sources = sources(&provider);
    assert!(source(&sources, "Код: src").contains("=== файл: src/app.ts ==="));
}

#[test]
fn a_project_without_code_gets_no_code_packages() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Docs");
    write(&root, "CONTEXT.md", "# Docs\n");

    let sources = sync(&root);

    assert!(
        !sources.iter().any(|(title, _)| title.starts_with("Код: ")),
        "{sources:?}"
    );
}
