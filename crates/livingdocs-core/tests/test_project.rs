mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use common::built_at;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::git;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::package::PackageKind;
use livingdocs_core::sync::sync_project;
use livingdocs_core::test_project;

fn unpacked() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("test-project");
    test_project::unpack(&root).unwrap();
    (dir, root)
}

fn files_under(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path.strip_prefix(root).unwrap();
                found.insert(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found
}

#[test]
fn the_unpacked_project_syncs_all_three_layers() {
    let (_dir, root) = unpacked();
    let store_dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(store_dir.path());

    let summary = sync_project(&root, &FakeProvider::new(), &store, built_at()).unwrap();

    let kinds: Vec<_> = summary
        .packages
        .iter()
        .map(|package| package.kind)
        .collect();
    assert!(kinds.contains(&PackageKind::Client), "{summary:?}");
    assert!(kinds.contains(&PackageKind::Docs), "{summary:?}");
    assert!(kinds.contains(&PackageKind::Code), "{summary:?}");
    assert!(
        summary
            .packages
            .iter()
            .all(|package| package.warnings.is_empty()),
        "{summary:?}"
    );
}

#[test]
fn every_file_of_the_fixture_folder_is_built_in() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/test-project");
    let built_in: BTreeSet<String> = test_project::FILES
        .iter()
        .map(|(path, _)| path.to_string())
        .collect();

    assert_eq!(built_in, files_under(&fixture));
}

#[test]
fn unpacking_writes_the_built_in_files_as_they_are() {
    let (_dir, root) = unpacked();

    for (path, text) in test_project::FILES {
        assert_eq!(
            fs::read_to_string(root.join(path)).unwrap(),
            *text,
            "{path}"
        );
    }
}

#[test]
fn the_unpacked_project_is_committed_when_git_is_there() {
    let (_dir, root) = unpacked();

    assert!(git::head_sha(&root).is_some());
    assert!(git::uncommitted_files(&root).is_empty());
}

#[test]
fn unpacking_lands_whole_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("test-project");
    let leftover = dir.path().join("test-project.unpacking");
    fs::create_dir_all(&leftover).unwrap();
    fs::write(leftover.join("половина.md"), "прерванная распаковка").unwrap();

    test_project::unpack(&root).unwrap();

    assert!(!root.join("половина.md").exists());
    assert!(!leftover.exists());
    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["test-project"]);
}

#[test]
fn a_reset_brings_back_the_original_files_only() {
    let (_dir, root) = unpacked();
    let (first, original) = test_project::FILES[0];
    fs::write(root.join(first), "испорчено").unwrap();
    fs::write(root.join("лишний.md"), "лишний файл").unwrap();
    fs::remove_file(root.join(test_project::FILES[1].0)).unwrap();

    test_project::reset(&root).unwrap();

    assert_eq!(fs::read_to_string(root.join(first)).unwrap(), original);
    assert!(!root.join("лишний.md").exists());
    let expected: BTreeSet<String> = test_project::FILES
        .iter()
        .map(|(path, _)| path.to_string())
        .collect();
    assert_eq!(files_under(&root), expected);
}
