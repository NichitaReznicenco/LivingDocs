//! Git facts for package headers, read through the `git` CLI.
//!
//! The project folder is user-chosen and may be untrusted, so only plumbing that reads refs and
//! objects is used: nothing here refreshes the index, which is where repo-configured fsmonitor
//! hooks and clean filters would run. Working files are compared with HEAD in Rust instead.

use std::fs;
use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf};
use std::process::Command;

pub const OUTSIDE_GIT: &str = "вне git";
pub const NO_COMMITS: &str = "нет коммитов";
pub const UNCOMMITTED_SUFFIX: &str = " + незакоммиченные правки";

/// Short HEAD sha, marked when any of `files` (relative to `root`) cannot be confirmed
/// identical to its HEAD version.
pub fn commit_label(root: &Path, files: &[String]) -> String {
    let Some(sha) = run_git(root, &["rev-parse", "--short", "HEAD"]) else {
        return match run_git(root, &["rev-parse", "--git-dir"]) {
            Some(_) => NO_COMMITS.into(),
            None => OUTSIDE_GIT.into(),
        };
    };
    if files.iter().all(|file| matches_head(root, file)) {
        sha
    } else {
        format!("{sha}{UNCOMMITTED_SUFFIX}")
    }
}

/// Whether `label`, as `commit_label` gave it, marks files that differ from HEAD.
pub fn is_uncommitted(label: &str) -> bool {
    label.ends_with(UNCOMMITTED_SUFFIX)
}

/// Full HEAD sha; `None` outside git or before the first commit.
pub fn head_sha(root: &Path) -> Option<String> {
    run_git(root, &["rev-parse", "--verify", "--quiet", "HEAD"])
}

/// How many commits HEAD has that `commit` lacks; `None` outside git, for a sha that is not
/// one, or for a commit the repository no longer holds.
pub(crate) fn commits_since(root: &Path, commit: &str) -> Option<u32> {
    if commit.is_empty() || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    run_git(root, &["rev-list", "--count", &format!("{commit}..HEAD")])?
        .parse()
        .ok()
}

pub fn toplevel(dir: &Path) -> Option<PathBuf> {
    run_git(dir, &["rev-parse", "--show-toplevel"])
        .map(|path| PathBuf::from(path.replace('/', MAIN_SEPARATOR_STR)))
}

/// Compares ignoring CRLF/LF differences, so an `autocrlf` checkout is not reported as edited.
fn matches_head(root: &Path, file: &str) -> bool {
    let head_object = format!("HEAD:./{file}");
    let Some(committed) = git_output(root, &["cat-file", "blob", &head_object]) else {
        return false;
    };
    let Ok(working) = fs::read(root.join(file)) else {
        return false;
    };
    without_carriage_returns(&committed) == without_carriage_returns(&working)
}

fn without_carriage_returns(bytes: &[u8]) -> Vec<u8> {
    let mut normalized = Vec::with_capacity(bytes.len());
    for (index, &byte) in bytes.iter().enumerate() {
        let precedes_newline = bytes.get(index + 1) == Some(&b'\n');
        if !(byte == b'\r' && precedes_newline) {
            normalized.push(byte);
        }
    }
    normalized
}

fn run_git(dir: &Path, args: &[&str]) -> Option<String> {
    git_output(dir, args).map(|stdout| String::from_utf8_lossy(&stdout).trim().to_string())
}

fn git_output(dir: &Path, args: &[&str]) -> Option<Vec<u8>> {
    let mut command = Command::new("git");
    command
        .args(["-c", "core.fsmonitor=false"])
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_TERMINAL_PROMPT", "0");
    hide_console_window(&mut command);
    let output = command.output().ok()?;
    output.status.success().then_some(output.stdout)
}

#[cfg(windows)]
fn hide_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console_window(_command: &mut Command) {}
