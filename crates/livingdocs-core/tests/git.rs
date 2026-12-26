use std::fs;
use std::path::Path;

mod common;

use common::{commit_all, git, init_repo, write};
use livingdocs_core::git::{CommitLabels, head_sha, toplevel, uncommitted_files};

fn committed_repo() -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    init_repo(dir.path());
    fs::write(dir.path().join("CONTEXT.md"), "# Глоссарий\n").unwrap();
    fs::write(dir.path().join("README.md"), "readme\n").unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-q", "-m", "init"]);
    let short_sha = git(dir.path(), &["log", "-1", "--format=%h"]);
    (dir, short_sha)
}

fn commit_label(root: &Path, files: &[String]) -> String {
    CommitLabels::read(root).of(files)
}

fn context_files() -> Vec<String> {
    vec!["CONTEXT.md".into()]
}

#[test]
fn clean_package_files_give_short_head_sha() {
    let (dir, sha) = committed_repo();

    assert_eq!(commit_label(dir.path(), &context_files()), sha);
}

#[test]
fn modified_package_file_is_marked_as_uncommitted() {
    let (dir, sha) = committed_repo();
    fs::write(dir.path().join("CONTEXT.md"), "# Глоссарий\n\nновое\n").unwrap();

    assert_eq!(
        commit_label(dir.path(), &context_files()),
        format!("{sha} + незакоммиченные правки")
    );
}

#[test]
fn changes_outside_package_files_do_not_mark_it() {
    let (dir, sha) = committed_repo();
    fs::write(dir.path().join("README.md"), "changed\n").unwrap();

    assert_eq!(commit_label(dir.path(), &context_files()), sha);
}

#[test]
fn repository_config_cannot_run_fsmonitor_hook() {
    let (dir, sha) = committed_repo();
    git(
        dir.path(),
        &[
            "config",
            "core.fsmonitor",
            "echo ran > fsmonitor-ran; false",
        ],
    );

    let label = commit_label(dir.path(), &context_files());

    assert!(
        !dir.path().join("fsmonitor-ran").exists(),
        "fsmonitor hook from repo config was executed"
    );
    assert_eq!(label, sha);
}

#[test]
fn repository_config_cannot_run_clean_filter() {
    let (dir, sha) = committed_repo();
    fs::write(
        dir.path().join(".gitattributes"),
        "CONTEXT.md filter=evil\n",
    )
    .unwrap();
    git(
        dir.path(),
        &["config", "filter.evil.clean", "echo ran > filter-ran; cat"],
    );
    fs::write(dir.path().join("CONTEXT.md"), "# Глоссарий\n").unwrap();

    let label = commit_label(dir.path(), &context_files());

    assert!(
        !dir.path().join("filter-ran").exists(),
        "clean filter from repo config was executed"
    );
    assert_eq!(label, sha);
}

#[test]
fn crlf_checkout_of_committed_file_is_clean() {
    let (dir, sha) = committed_repo();
    fs::write(dir.path().join("CONTEXT.md"), "# Глоссарий\r\n").unwrap();

    assert_eq!(commit_label(dir.path(), &context_files()), sha);
}

#[test]
fn lf_checkout_of_a_file_committed_with_crlf_is_clean() {
    let dir = tempfile::tempdir().unwrap();
    init_repo(dir.path());
    git(dir.path(), &["config", "core.autocrlf", "false"]);
    fs::write(dir.path().join("CONTEXT.md"), "# Глоссарий\r\n").unwrap();
    commit_all(dir.path(), "init");
    let sha = git(dir.path(), &["log", "-1", "--format=%h"]);
    fs::write(dir.path().join("CONTEXT.md"), "# Глоссарий\n").unwrap();

    assert_eq!(commit_label(dir.path(), &context_files()), sha);
}

#[test]
fn package_file_absent_from_head_is_marked_as_uncommitted() {
    let (dir, sha) = committed_repo();
    let files = vec!["docs/new.md".to_string()];
    fs::create_dir(dir.path().join("docs")).unwrap();
    fs::write(dir.path().join("docs").join("new.md"), "new\n").unwrap();

    assert_eq!(
        commit_label(dir.path(), &files),
        format!("{sha} + незакоммиченные правки")
    );
}

#[test]
fn package_files_are_resolved_relative_to_a_nested_root() {
    let (dir, sha) = committed_repo();
    let nested = dir.path().join("app");
    fs::create_dir(&nested).unwrap();
    fs::write(nested.join("CONTEXT.md"), "# Вложенный\n").unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-q", "-m", "nested"]);
    let head = git(dir.path(), &["log", "-1", "--format=%h"]);

    assert_ne!(head, sha);
    assert_eq!(commit_label(&nested, &context_files()), head);
}

#[test]
fn repository_without_commits() {
    let dir = tempfile::tempdir().unwrap();
    init_repo(dir.path());
    fs::write(dir.path().join("CONTEXT.md"), "# Глоссарий\n").unwrap();

    assert_eq!(commit_label(dir.path(), &context_files()), "нет коммитов");
}

#[test]
fn folder_outside_git() {
    let dir = tempfile::tempdir().unwrap();

    assert_eq!(commit_label(dir.path(), &context_files()), "вне git");
}

#[test]
fn toplevel_of_nested_folder_is_repository_root() {
    let (dir, _) = committed_repo();
    let nested = dir.path().join("src-tauri");
    fs::create_dir(&nested).unwrap();

    let found = toplevel(&nested).expect("toplevel inside a repository");

    assert_eq!(
        fs::canonicalize(found).unwrap(),
        fs::canonicalize(dir.path()).unwrap()
    );
}

#[test]
fn head_sha_is_the_full_commit_sha() {
    let (dir, short_sha) = committed_repo();

    let head = head_sha(dir.path()).expect("head inside a repository");

    assert_eq!(head, git(dir.path(), &["rev-parse", "HEAD"]));
    assert_eq!(head.len(), 40, "{head}");
    assert!(head.starts_with(&short_sha), "{head} vs {short_sha}");
}

#[test]
fn head_sha_is_none_without_commits_or_outside_git() {
    let empty_repo = tempfile::tempdir().unwrap();
    init_repo(empty_repo.path());
    let plain_folder = tempfile::tempdir().unwrap();

    assert_eq!(head_sha(empty_repo.path()), None);
    assert_eq!(head_sha(plain_folder.path()), None);
}

#[test]
fn toplevel_outside_git_is_none() {
    let dir = tempfile::tempdir().unwrap();

    assert_eq!(toplevel(dir.path()), None);
}

/// A committed project of three files and an ignored folder, its repository set to run hooks
/// and filters that must never run.
fn project_with_history() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    init_repo(root);
    write(root, ".gitignore", "target/\n");
    write(root, "CONTEXT.md", "# Глоссарий\n\nПакет.\n");
    write(root, "docs/adr/0001-core.md", "# Ядро на Rust\n");
    write(root, "src/lib.rs", "pub fn core() {}\n");
    write(root, ".gitattributes", "*.md filter=evil\n");
    commit_all(root, "init");
    git(
        root,
        &[
            "config",
            "core.fsmonitor",
            "echo ran > fsmonitor-ran; false",
        ],
    );
    git(
        root,
        &["config", "filter.evil.clean", "echo ran > filter-ran; cat"],
    );
    dir
}

#[test]
fn uncommitted_files_are_the_changed_added_and_deleted_ones_without_the_ignored() {
    let dir = project_with_history();
    let root = dir.path();
    write(
        root,
        "CONTEXT.md",
        "# Глоссарий\n\nПакет — единица компоновки.\n",
    );
    write(root, "docs/new.md", "# Новое\n");
    fs::remove_file(root.join("src/lib.rs")).unwrap();
    write(root, "target/debug/out.txt", "build\n");

    let changed = uncommitted_files(root);

    assert_eq!(
        changed,
        vec![
            "CONTEXT.md".to_string(),
            "docs/new.md".to_string(),
            "src/lib.rs".to_string(),
        ]
    );
    assert!(!root.join("fsmonitor-ran").exists(), "fsmonitor hook ran");
    assert!(!root.join("filter-ran").exists(), "clean filter ran");
}

#[test]
fn a_clean_checkout_has_no_uncommitted_files_even_with_crlf_endings() {
    let dir = project_with_history();
    let root = dir.path();
    write(root, "CONTEXT.md", "# Глоссарий\r\n\r\nПакет.\r\n");

    assert_eq!(uncommitted_files(root), Vec::<String>::new());
}

#[test]
fn uncommitted_files_of_a_project_in_a_subfolder_are_named_from_the_project() {
    let dir = project_with_history();
    let root = dir.path().join("docs");
    write(
        dir.path(),
        "docs/adr/0001-core.md",
        "# Ядро на Rust и React\n",
    );
    write(dir.path(), "src/lib.rs", "pub fn changed() {}\n");

    assert_eq!(
        uncommitted_files(&root),
        vec!["adr/0001-core.md".to_string()]
    );
}

#[test]
fn files_of_a_nested_repository_are_never_uncommitted_files_of_the_project() {
    let dir = project_with_history();
    let root = dir.path();
    let nested = root.join("vendor").join("lib");
    write(&nested, "lib.rs", "pub fn vendored() {}\n");
    init_repo(&nested);
    commit_all(&nested, "vendored");
    git(root, &["add", "vendor/lib"]);
    git(
        root,
        &["-c", "core.fsmonitor=false", "commit", "-q", "-m", "vendor"],
    );
    let _ = fs::remove_file(root.join("fsmonitor-ran"));
    let _ = fs::remove_file(root.join("filter-ran"));

    assert_eq!(uncommitted_files(root), Vec::<String>::new());
}

#[test]
fn a_file_kept_as_a_git_lfs_pointer_counts_as_unchanged_while_it_holds_what_the_pointer_names() {
    use sha2::{Digest, Sha256};
    let dir = project_with_history();
    let root = dir.path();
    let picture: &[u8] = b"\x89PNG picture bytes";
    let oid: String = Sha256::digest(picture)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let pointer = format!(
        "version https://git-lfs.github.com/spec/v1\noid sha256:{oid}\nsize {}\n",
        picture.len()
    );
    write(root, "docs/diagram.png", &pointer);
    git(root, &["add", "docs/diagram.png"]);
    git(
        root,
        &["-c", "core.fsmonitor=false", "commit", "-q", "-m", "lfs"],
    );
    let _ = fs::remove_file(root.join("fsmonitor-ran"));
    let _ = fs::remove_file(root.join("filter-ran"));
    fs::write(root.join("docs/diagram.png"), picture).unwrap();

    assert_eq!(uncommitted_files(root), Vec::<String>::new());

    fs::write(root.join("docs/diagram.png"), b"another picture").unwrap();
    assert_eq!(
        uncommitted_files(root),
        vec!["docs/diagram.png".to_string()]
    );
}

#[test]
fn a_folder_outside_git_has_no_uncommitted_files() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "notes.md", "# Заметки\n");

    assert_eq!(uncommitted_files(dir.path()), Vec::<String>::new());
}
