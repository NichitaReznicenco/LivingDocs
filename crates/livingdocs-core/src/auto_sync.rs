//! Auto-sync: when an open project's knowledge goes to the notebook, and which file changes
//! count. Pure decisions, so the app's watcher and loop stay thin and the timing is testable
//! with any clock.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use ignore::gitignore::{Gitignore, GitignoreBuilder};

use crate::code_files::{CODE_EXTENSIONS, SKIPPED_DIRS, is_hidden_name, is_of_any_layer};
use crate::layers::{FileLayer, may_be_marked};
use crate::project_settings::SETTINGS_FILE;

/// Files stay unchanged this long before a sync: an editor or Claude Code saving file after
/// file brings one sync, not one per file.
pub const QUIET_PERIOD: Duration = Duration::from_secs(30);

/// What the decision needs of an open project. `allowed` is the notebook consent (always true
/// for the fake provider); `syncing` covers the window's own sync only, since the `Stop` hook's
/// is waited for under the shared lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProjectWatch {
    pub just_opened: bool,
    pub last_change: Option<Instant>,
    pub last_sync_started: Option<Instant>,
    pub syncing: bool,
    pub allowed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    SyncNow,
    /// A change waits for the quiet period to pass; ask again after this long.
    WaitFor(Duration),
    Idle,
}

/// Opening syncs at once; a change syncs once the quiet period has passed since it, unless a
/// sync started after it already took it. Never a second sync while one runs, never one without
/// consent: an opening stays pending until the consent comes.
pub fn decide(watch: &ProjectWatch, now: Instant) -> Decision {
    if !watch.allowed || watch.syncing {
        return Decision::Idle;
    }
    if watch.just_opened {
        return Decision::SyncNow;
    }
    let Some(change) = watch.last_change else {
        return Decision::Idle;
    };
    if watch
        .last_sync_started
        .is_some_and(|started| started > change)
    {
        return Decision::Idle;
    }
    let due = change + QUIET_PERIOD;
    match due.checked_duration_since(now) {
        Some(left) if !left.is_zero() => Decision::WaitFor(left),
        _ => Decision::SyncNow,
    }
}

const ROOT_DOCUMENTS: &[&str] = &["README.md", "CONTEXT.md"];
const DOCS_DIR: &str = "docs";
/// Folders of `docs` whose Markdown goes to packages one level deep.
const FLAT_DOC_DIRS: &[&str] = &["adr", "specs", "issues"];
const JOURNAL_DIR: &str = "journal";
const CLIENT_DIR: &str = "client";

/// Which changed paths may change a package: the composer's catalog, code files, the files a
/// layer may be given to and the project's settings with the marks, minus what the root
/// `.gitignore` ignores. Generated folders (`target`, `node_modules` …) never count.
/// Nested `.gitignore` files are not read: a change they would hide costs one cheap sync, since
/// unchanged packages are not uploaded again.
pub struct WatchScope {
    root: PathBuf,
    ignored: Gitignore,
}

impl WatchScope {
    pub fn new(root: &Path) -> Self {
        let mut builder = GitignoreBuilder::new(root);
        let _ = builder.add(root.join(".gitignore"));
        Self {
            root: root.to_path_buf(),
            ignored: builder.build().unwrap_or_else(|_| Gitignore::empty()),
        }
    }

    pub fn is_watched(&self, path: &Path) -> bool {
        let Ok(relative) = path.strip_prefix(&self.root) else {
            return false;
        };
        let Some(parts) = normal_parts(relative) else {
            return false;
        };
        if is_git_ref(&parts) || parts == [SETTINGS_FILE] {
            return true;
        }
        self.kept(relative, &parts)
            && (is_document(&parts) || is_code(&parts) || is_layer_candidate(&parts))
    }

    /// A removed or renamed folder is reported once, not file by file: any folder the packages
    /// may read from counts, so deleting `docs/adr` still brings a sync.
    pub fn may_hold_watched(&self, path: &Path) -> bool {
        let Ok(relative) = path.strip_prefix(&self.root) else {
            return false;
        };
        normal_parts(relative).is_some_and(|parts| self.kept(relative, &parts))
    }

    fn kept(&self, relative: &Path, parts: &[&str]) -> bool {
        !parts.is_empty()
            && !parts.iter().any(|part| SKIPPED_DIRS.contains(part))
            && !self
                .ignored
                .matched_path_or_any_parents(relative, false)
                .is_ignore()
    }
}

/// A commit or a branch switch moves HEAD, and the packages carry the commit they were built
/// from: the knowledge is behind until the next sync.
fn is_git_ref(parts: &[&str]) -> bool {
    matches!(
        parts,
        [".git", "HEAD"] | [".git", "packed-refs"] | [".git", "refs", "heads", ..]
    )
}

fn normal_parts(relative: &Path) -> Option<Vec<&str>> {
    relative
        .components()
        .map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect()
}

fn is_document(parts: &[&str]) -> bool {
    if parts.iter().any(|part| is_hidden_name(part)) {
        return false;
    }
    let name = parts[parts.len() - 1];
    let markdown = name.ends_with(".md");
    match parts {
        [single] => ROOT_DOCUMENTS.contains(single),
        [DOCS_DIR, _] => markdown,
        [DOCS_DIR, dir, _] if FLAT_DOC_DIRS.contains(dir) => markdown,
        [DOCS_DIR, JOURNAL_DIR, _, _] => markdown,
        [DOCS_DIR, CLIENT_DIR, ..] => markdown || name.ends_with(".pdf"),
        _ => false,
    }
}

/// What the app writes itself (reports, summaries) is no candidate, so it starts no sync.
fn is_layer_candidate(parts: &[&str]) -> bool {
    !parts.iter().any(|part| is_hidden_name(part))
        && is_of_any_layer(parts[parts.len() - 1])
        && may_be_marked(&parts.join("/"))
}

fn is_code(parts: &[&str]) -> bool {
    if parts[0] == DOCS_DIR {
        return false;
    }
    let name = parts[parts.len() - 1];
    name.rsplit_once('.')
        .is_some_and(|(_, extension)| CODE_EXTENSIONS.contains(&extension))
}

/// The layer of a file by its folder, as the composer packages a project without marks. `path` is
/// relative to the project, with `/`.
pub(crate) fn folder_layer(path: &str) -> FileLayer {
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        [DOCS_DIR, CLIENT_DIR, _, ..] if is_document(&parts) => FileLayer::Client,
        _ if is_document(&parts) => FileLayer::Docs,
        _ if is_code(&parts) => FileLayer::Code,
        _ => FileLayer::None,
    }
}
