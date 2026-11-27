#![allow(dead_code)]

pub mod denying;
pub mod hostile_pdf;
pub mod scripted_cli;
pub mod scripted_notebook;
pub mod signed_in;

use std::path::Path;
use std::process::Command;

use chrono::{DateTime, FixedOffset};

pub fn built_at() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-11-08T03:46:00+02:00").unwrap()
}

pub fn git(dir: &Path, args: &[&str]) -> String {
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

pub fn init_repo(dir: &Path) {
    git(dir, &["init", "-q"]);
    git(dir, &["config", "user.email", "test@example.invalid"]);
    git(dir, &["config", "user.name", "Test"]);
    git(dir, &["config", "commit.gpgsign", "false"]);
}

pub fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "--allow-empty", "-m", message]);
}

/// A PDF of `tests/fixtures/pdf`, printed by Edge from the HTML file of the same name.
pub fn pdf_fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/pdf")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Writes `relative` under `root`, creating its folders.
pub fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}
