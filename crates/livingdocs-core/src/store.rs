//! Where a project's artifact store lives: `<home>/.claude-workspace/<encoded project path>`.
//!
//! The encoding matches the one Claude Code sessions use for this folder: every character of
//! the absolute project path outside `[A-Za-z0-9-]` becomes `-`, so `D:\LivingDocs` maps to
//! `D--LivingDocs`.

use std::fs;
use std::path::{Path, PathBuf};

const WORKSPACE_DIR: &str = ".claude-workspace";
const VERBATIM_PREFIX: &str = r"\\?\";
const VERBATIM_UNC_PREFIX: &str = r"\\?\UNC\";
const UNC_PREFIX: &str = r"\\";

pub fn artifact_store(home: &Path, repo: &Path) -> PathBuf {
    home.join(WORKSPACE_DIR).join(encode(&project_path(repo)))
}

/// The true-case absolute path when the folder exists, otherwise the path as typed;
/// without the Windows verbatim prefix and without a trailing separator.
fn project_path(repo: &Path) -> String {
    let path = fs::canonicalize(repo)
        .unwrap_or_else(|_| repo.to_path_buf())
        .display()
        .to_string();
    let path = if let Some(rest) = path.strip_prefix(VERBATIM_UNC_PREFIX) {
        format!("{UNC_PREFIX}{rest}")
    } else if let Some(rest) = path.strip_prefix(VERBATIM_PREFIX) {
        rest.to_string()
    } else {
        path
    };
    let trimmed = path.trim_end_matches(['\\', '/']);
    if trimmed.ends_with(':') || trimmed.is_empty() {
        path
    } else {
        trimmed.to_string()
    }
}

fn encode(path: &str) -> String {
    path.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}
