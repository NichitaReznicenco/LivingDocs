use std::fs;
use std::path::Path;
use std::process::Command;

use livingdocs_core::git::{commit_label, toplevel};

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn init_repo(dir: &Path) {
    git(dir, &["init", "-q"]);
    git(dir, &["config", "user.email", "test@example.invalid"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
}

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
fn toplevel_outside_git_is_none() {
    let dir = tempfile::tempdir().unwrap();

    assert_eq!(toplevel(dir.path()), None);
}
