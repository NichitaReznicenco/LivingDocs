use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use livingdocs_core::auto_sync::{Decision, ProjectWatch, WatchScope, decide};

fn secs(seconds: u64) -> Duration {
    Duration::from_secs(seconds)
}

/// An open project that synced long ago and is allowed to sync, with nothing changed since.
fn settled(start: Instant) -> ProjectWatch {
    ProjectWatch {
        just_opened: false,
        last_change: None,
        last_sync_started: Some(start),
        syncing: false,
        allowed: true,
    }
}

#[test]
fn opening_the_project_syncs_at_once() {
    let start = Instant::now();
    let watch = ProjectWatch {
        just_opened: true,
        last_sync_started: None,
        ..settled(start)
    };

    assert_eq!(decide(&watch, start), Decision::SyncNow);
}

#[test]
fn nothing_changed_means_nothing_to_do() {
    let start = Instant::now();

    assert_eq!(decide(&settled(start), start + secs(600)), Decision::Idle);
}

#[test]
fn a_change_waits_for_thirty_quiet_seconds() {
    let start = Instant::now();
    let watch = ProjectWatch {
        last_change: Some(start + secs(10)),
        ..settled(start)
    };

    assert_eq!(
        decide(&watch, start + secs(15)),
        Decision::WaitFor(secs(25))
    );
    assert_eq!(decide(&watch, start + secs(39)), Decision::WaitFor(secs(1)));
}

#[test]
fn thirty_quiet_seconds_after_a_change_sync() {
    let start = Instant::now();
    let watch = ProjectWatch {
        last_change: Some(start + secs(10)),
        ..settled(start)
    };

    assert_eq!(decide(&watch, start + secs(40)), Decision::SyncNow);
    assert_eq!(decide(&watch, start + secs(90)), Decision::SyncNow);
}

#[test]
fn a_running_sync_never_starts_a_second_one() {
    let start = Instant::now();
    let opened = ProjectWatch {
        just_opened: true,
        syncing: true,
        ..settled(start)
    };
    let changed = ProjectWatch {
        last_change: Some(start + secs(1)),
        syncing: true,
        ..settled(start)
    };

    assert_eq!(decide(&opened, start), Decision::Idle);
    assert_eq!(decide(&changed, start + secs(120)), Decision::Idle);
}

#[test]
fn a_change_during_a_sync_brings_another_one_after_the_pause() {
    let start = Instant::now();
    let watch = ProjectWatch {
        last_sync_started: Some(start),
        last_change: Some(start + secs(5)),
        ..settled(start)
    };

    assert_eq!(
        decide(&watch, start + secs(20)),
        Decision::WaitFor(secs(15))
    );
    assert_eq!(decide(&watch, start + secs(35)), Decision::SyncNow);
}

#[test]
fn a_change_the_last_sync_already_took_is_not_synced_again() {
    let start = Instant::now();
    let watch = ProjectWatch {
        last_change: Some(start),
        last_sync_started: Some(start + secs(31)),
        ..settled(start)
    };

    assert_eq!(decide(&watch, start + secs(120)), Decision::Idle);
}

#[test]
fn without_permission_nothing_syncs() {
    let start = Instant::now();
    let opened = ProjectWatch {
        just_opened: true,
        allowed: false,
        ..settled(start)
    };
    let changed = ProjectWatch {
        last_change: Some(start),
        allowed: false,
        ..settled(start)
    };

    assert_eq!(decide(&opened, start), Decision::Idle);
    assert_eq!(decide(&changed, start + secs(60)), Decision::Idle);
}

fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    fs::create_dir_all(&root).unwrap();
    (dir, root)
}

fn watched(root: &Path, relative: &str) -> bool {
    WatchScope::new(root).is_watched(&root.join(relative))
}

#[test]
fn documents_and_code_of_the_packages_are_watched() {
    let (_dir, root) = project();

    for relative in [
        "README.md",
        "CONTEXT.md",
        "docs/architecture.md",
        "docs/adr/0001-x.md",
        "docs/specs/new-interface.md",
        "docs/issues/NNN-x.md",
        "docs/journal/2026-12-09/session.md",
        "docs/client/brief.md",
        "docs/client/originals/brief.pdf",
        "src/App.tsx",
        "crates/livingdocs-core/src/sync.rs",
        "Cargo.toml",
    ] {
        assert!(watched(&root, relative), "{relative} is not watched");
    }
}

#[test]
fn files_a_layer_may_be_given_to_and_the_marks_themselves_are_watched() {
    let (_dir, root) = project();

    for relative in [
        "docs/tz/brief.md",
        "docs/examples/client.ts",
        "notes/letter.md",
        "letters/2026/Scan.PDF",
        "CLAUDE.md",
        ".livingdocs.json",
    ] {
        assert!(watched(&root, relative), "{relative} is not watched");
    }
    for relative in [
        ".claude/skills/x.md",
        ".notes.md",
        ".livingdocs.json.tmp",
        "docs/mismatches/2026-12-09.md",
        "docs/summaries/2026-12-09.md",
        "node_modules/react/README.md",
    ] {
        assert!(!watched(&root, relative), "{relative} is watched");
    }
}

#[test]
fn build_output_reports_and_files_git_ignores_are_not_watched() {
    let (_dir, root) = project();
    fs::write(root.join(".gitignore"), "/scratch/\n*.log\n").unwrap();

    for relative in [
        "target/debug/livingdocs.exe",
        "target/debug/build/x.rs",
        "node_modules/react/index.js",
        "dist/index.js",
        ".git/index",
        ".git/objects/ab/cdef",
        "docs/mismatches/2026-12-09.md",
        "docs/summaries/2026-12-09.md",
        "docs/client/originals/mockup.png",
        "scratch/notes.rs",
        "app.log",
        "notes.txt",
    ] {
        assert!(!watched(&root, relative), "{relative} is watched");
    }
}

#[test]
fn a_commit_or_a_branch_switch_is_watched() {
    let (_dir, root) = project();

    for relative in [".git/HEAD", ".git/refs/heads/main", ".git/packed-refs"] {
        assert!(watched(&root, relative), "{relative} is not watched");
    }
    assert!(!watched(&root, ".git/objects/ab/cdef"));
    assert!(!watched(&root, ".git/index"));
}

#[test]
fn a_removed_folder_may_have_held_watched_files() {
    let (_dir, root) = project();
    fs::write(root.join(".gitignore"), "/scratch/\n").unwrap();
    let scope = WatchScope::new(&root);

    for relative in ["docs/adr", "src/old", "crates/livingdocs-core"] {
        assert!(
            scope.may_hold_watched(&root.join(relative)),
            "{relative} is not counted"
        );
    }
    for relative in [
        "target/debug",
        "node_modules/react",
        "scratch/x",
        ".git/objects",
    ] {
        assert!(
            !scope.may_hold_watched(&root.join(relative)),
            "{relative} is counted"
        );
    }
}

#[test]
fn a_path_outside_the_project_is_not_watched() {
    let (dir, root) = project();

    assert!(!WatchScope::new(&root).is_watched(&dir.path().join("README.md")));
}
