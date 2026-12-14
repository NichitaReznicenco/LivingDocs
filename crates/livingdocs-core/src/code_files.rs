//! Code files of a repository, grouped into modules for code packages, and the walk that finds
//! the files a layer may be given to.
//!
//! The walk honours `.gitignore` without running git, never follows links, and keeps only
//! source files from an extension allowlist; lock files, test fixtures and the top-level
//! `docs` folder stay out. A link to a file, named like a source file, is listed unread, so
//! its package can name it as left out; its target is never touched, not even to be classified.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use ignore::{DirEntry, WalkBuilder};

use crate::composer::{is_markdown_file, is_pdf};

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
    by_module(code_files(repo))
}

pub(crate) fn by_module(files: Vec<String>) -> BTreeMap<String, Vec<String>> {
    let mut modules: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for relative in files {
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
    let outside_docs =
        |entry: &DirEntry| entry.depth() != TOP_LEVEL || entry.file_name() != DOCS_DIR;
    walked(repo, outside_docs)
        .filter(|(kind, relative)| {
            (kind.is_file() || is_file_link(kind)) && is_code(file_name(relative))
        })
        .map(|(_, relative)| relative)
        .collect()
}

/// Every Markdown file, PDF and code file of the repository, `docs` included; nothing hidden
/// and no link.
pub(crate) fn files_of_any_layer(repo: &Path) -> Vec<String> {
    let visible = |entry: &DirEntry| !is_hidden_name(&entry.file_name().to_string_lossy());
    walked(repo, visible)
        .filter(|(kind, relative)| kind.is_file() && is_of_any_layer(file_name(relative)))
        .map(|(_, relative)| relative)
        .collect()
}

/// Whether a file of this name may be given a layer, wherever it lies.
pub(crate) fn is_of_any_layer(name: &str) -> bool {
    !is_hidden_name(name) && (is_markdown_file(name) || is_pdf(name) || is_code(name))
}

pub(crate) fn is_hidden_name(name: &str) -> bool {
    name.starts_with('.')
}

/// The entries of the repository with their paths relative to it, skipping what git ignores,
/// generated folders and the folders `enter` refuses.
fn walked(
    repo: &Path,
    enter: impl Fn(&DirEntry) -> bool + Send + Sync + 'static,
) -> impl Iterator<Item = (fs::FileType, String)> {
    let root = repo.to_path_buf();
    WalkBuilder::new(repo)
        .hidden(false)
        .parents(false)
        .git_global(false)
        .require_git(false)
        .follow_links(false)
        .max_depth(Some(MAX_DEPTH))
        .filter_entry(move |entry| {
            if entry.depth() == 0 || !entry.file_type().is_some_and(|kind| kind.is_dir()) {
                return true;
            }
            let name = entry.file_name().to_string_lossy();
            !SKIPPED_DIRS.contains(&name.as_ref()) && enter(entry)
        })
        .build()
        .take(MAX_WALKED_ENTRIES)
        .filter_map(Result::ok)
        .filter_map(move |entry| {
            let relative = entry
                .path()
                .strip_prefix(&root)
                .ok()?
                .components()
                .map(|part| part.as_os_str().to_str())
                .collect::<Option<Vec<_>>>()?
                .join("/");
            Some((entry.file_type()?, relative))
        })
}

fn file_name(relative: &str) -> &str {
    relative.rsplit('/').next().unwrap_or(relative)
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

pub(crate) fn is_code(name: &str) -> bool {
    if is_hidden_name(name) || is_lock_file(name) {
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
