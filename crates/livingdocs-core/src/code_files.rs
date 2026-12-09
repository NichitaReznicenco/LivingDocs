//! Code files of a repository, grouped into modules for code packages.
//!
//! The walk honours `.gitignore` without running git, never follows links, and keeps only
//! source files from an extension allowlist; lock files, test fixtures and the top-level
//! `docs` folder stay out. A link to a file, named like a source file, is listed unread, so
//! its package can name it as left out; its target is never touched, not even to be classified.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use ignore::WalkBuilder;

pub(crate) const CODE_EXTENSIONS: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "py", "cs", "java", "go", "kt", "vue", "svelte", "css", "toml",
    "json",
];

/// Generated or vendored even when no `.gitignore` says so.
pub(crate) const SKIPPED_DIRS: &[&str] = &[".git", "target", "node_modules", "dist", "fixtures"];

/// The repository's documentation folder: its files go to documentation packages, never to code.
const DOCS_DIR: &str = "docs";
const TOP_LEVEL: usize = 1;

/// Folders that hold several modules side by side, each one a module of its own.
const MODULE_CONTAINERS: &[&str] = &["crates", "packages", "apps", "libs", "modules", "services"];

/// Name of the module made of the files directly in the repository root.
pub const ROOT_MODULE: &str = "корень";

/// Module name → its code files relative to `repo` (with `/`), modules and files sorted.
pub fn code_modules(repo: &Path) -> BTreeMap<String, Vec<String>> {
    let mut modules: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for relative in code_files(repo) {
        modules
            .entry(module_of(&relative))
            .or_default()
            .push(relative);
    }
    for files in modules.values_mut() {
        files.sort();
    }
    modules
}

/// A folder typed by mistake (a drive root, a home folder) must not stall the sync: the walk
/// gives up on whatever lies beyond these bounds.
const MAX_WALKED_ENTRIES: usize = 20_000;
const MAX_DEPTH: usize = 16;

fn code_files(repo: &Path) -> Vec<String> {
    let walker = WalkBuilder::new(repo)
        .hidden(false)
        .parents(false)
        .git_global(false)
        .require_git(false)
        .follow_links(false)
        .max_depth(Some(MAX_DEPTH))
        .filter_entry(|entry| {
            if entry.depth() == 0 || !entry.file_type().is_some_and(|kind| kind.is_dir()) {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            let documentation = entry.depth() == TOP_LEVEL && name == DOCS_DIR;
            !documentation && !SKIPPED_DIRS.contains(&name.as_ref())
        })
        .build();
    walker
        .take(MAX_WALKED_ENTRIES)
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_type()
                .is_some_and(|kind| kind.is_file() || is_file_link(&kind))
        })
        .filter_map(|entry| {
            let relative = entry.path().strip_prefix(repo).ok()?;
            let relative = relative
                .components()
                .map(|part| part.as_os_str().to_str())
                .collect::<Option<Vec<_>>>()?
                .join("/");
            is_code(&relative).then_some(relative)
        })
        .collect()
}

/// A link to a file, told by the link's own kind and never by its target: a target on another
/// machine would be contacted, with the user's Windows credentials, just to be classified.
#[cfg(windows)]
fn is_file_link(kind: &fs::FileType) -> bool {
    use std::os::windows::fs::FileTypeExt;
    kind.is_symlink_file()
}

/// Elsewhere a link does not tell its kind without its target, so every link counts.
#[cfg(not(windows))]
fn is_file_link(kind: &fs::FileType) -> bool {
    kind.is_symlink()
}

fn is_code(relative: &str) -> bool {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    if name.starts_with('.') || is_lock_file(name) {
        return false;
    }
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| CODE_EXTENSIONS.contains(&extension))
}

fn is_lock_file(name: &str) -> bool {
    name.ends_with(".lock") || name.ends_with("-lock.json") || name.ends_with(".lock.json")
}

fn module_of(relative: &str) -> String {
    let parts: Vec<&str> = relative.split('/').collect();
    match parts.as_slice() {
        [_file] => ROOT_MODULE.to_string(),
        [container, module, _, ..] if MODULE_CONTAINERS.contains(container) => {
            format!("{container}/{module}")
        }
        [top, ..] => (*top).to_string(),
        [] => ROOT_MODULE.to_string(),
    }
}
