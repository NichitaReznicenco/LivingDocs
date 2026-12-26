//! How many `git` processes building the packages takes: starting one is slow on Windows, so the
//! number must not grow with the files. Counted by git's own trace, which only a child process can
//! be given without touching the environment of the other tests.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use common::{built_at, commit_all, init_repo, write};
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::sync::prepare_sync;

const TEST: &str = "building_packages_starts_git_as_often_for_many_files_as_for_few";
const PROJECT: &str = "LIVINGDOCS_TEST_PROJECT";

#[test]
fn building_packages_starts_git_as_often_for_many_files_as_for_few() {
    if let Some(root) = std::env::var_os(PROJECT) {
        let manifests = tempfile::tempdir().unwrap();
        let store = FileManifestStore::new(manifests.path());
        prepare_sync(Path::new(&root), &store, built_at()).unwrap();
        return;
    }

    let few = git_processes_for(3);

    assert!(few > 0, "git was not traced");
    assert_eq!(git_processes_for(30), few);
}

/// Git processes started while the packages of a committed project of `files` files are built.
fn git_processes_for(files: usize) -> usize {
    let project = tempfile::tempdir().unwrap();
    let root = project.path().join("LivingDocs");
    fs::create_dir(&root).unwrap();
    init_repo(&root);
    for number in 0..files {
        write(&root, &format!("src/part{number}.rs"), "fn part() {}\n");
    }
    commit_all(&root, "init");
    let trace = project.path().join("trace.json");

    let run = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", TEST])
        .env(PROJECT, &root)
        .env("GIT_TRACE2_EVENT", &trace)
        .output()
        .unwrap();

    assert!(run.status.success(), "{run:?}");
    fs::read_to_string(&trace)
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains(r#""event":"start""#))
        .count()
}
