//! Git facts for package headers, read through the `git` CLI.
//!
//! The project folder is user-chosen and may be untrusted, so only plumbing that reads refs and
//! objects is used: nothing here refreshes the index, which is where repo-configured fsmonitor
//! hooks and clean filters would run. Working files are compared with HEAD in Rust instead.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{MAIN_SEPARATOR_STR, Path, PathBuf};
use std::process::Command;

use ignore::WalkBuilder;
use sha2::Digest;

pub const OUTSIDE_GIT: &str = "вне git";
pub const NO_COMMITS: &str = "нет коммитов";
pub const UNCOMMITTED_SUFFIX: &str = " + незакоммиченные правки";

/// The commit labels of the packages of one project. HEAD and its files are read once: starting
/// `git` is slow on Windows, and a project has hundreds of files.
pub struct CommitLabels<'a> {
    root: &'a Path,
    head: Head,
}

enum Head {
    OutsideGit,
    NoCommits,
    Commit {
        short_sha: String,
        blobs: BTreeMap<String, Blob>,
    },
}

impl<'a> CommitLabels<'a> {
    pub fn read(root: &'a Path) -> Self {
        let head = match run_git(root, &["rev-parse", "--short", "HEAD"]) {
            Some(short_sha) => Head::Commit {
                short_sha,
                blobs: head_blobs(root),
            },
            None => match run_git(root, &["rev-parse", "--git-dir"]) {
                Some(_) => Head::NoCommits,
                None => Head::OutsideGit,
            },
        };
        Self { root, head }
    }

    /// Short HEAD sha, marked when any of `files` (relative to the root) cannot be confirmed
    /// identical to its HEAD version.
    pub fn of(&self, files: &[String]) -> String {
        let (short_sha, blobs) = match &self.head {
            Head::OutsideGit => return OUTSIDE_GIT.into(),
            Head::NoCommits => return NO_COMMITS.into(),
            Head::Commit { short_sha, blobs } => (short_sha, blobs),
        };
        let is_committed = |file: &String| {
            blobs.get(file).is_some_and(|blob| {
                same_blob(self.root, &self.root.join(file), blob) || matches_head(self.root, file)
            })
        };
        if files.iter().all(is_committed) {
            short_sha.clone()
        } else {
            format!("{short_sha}{UNCOMMITTED_SUFFIX}")
        }
    }
}

/// Whether `label`, as `CommitLabels` gave it, marks files that differ from HEAD.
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

/// The files of `root` that differ from HEAD, relative to it and in order: changed, added and
/// deleted, the ignored left out; none outside git. As `commit_label`, it never lets git look at
/// the working files: HEAD's blobs are listed by plumbing and each working file is hashed as a
/// blob here, so no hook or filter of the repository runs. A checkout differing from HEAD only in
/// CRLF line endings counts as unchanged, and so does a file kept as a Git LFS pointer while it
/// holds what the pointer names; a link is compared by where it points. Submodules and other
/// repositories inside the project are left out whole. Other filters (`ident`,
/// `working-tree-encoding`) are not undone, so their files show as changed.
pub fn uncommitted_files(root: &Path) -> Vec<String> {
    if run_git(root, &["rev-parse", "--git-dir"]).is_none() {
        return Vec::new();
    }
    let mut committed = head_blobs(root);
    let mut changed = BTreeSet::new();
    let top = root.to_path_buf();
    let walk = WalkBuilder::new(root)
        .hidden(false)
        .git_global(false)
        .require_git(false)
        .filter_entry(move |entry| {
            let nested_repository = entry.path() != top
                && entry.file_type().is_some_and(|kind| kind.is_dir())
                && entry.path().join(".git").exists();
            entry.file_name() != ".git" && !nested_repository
        })
        .build();
    for entry in walk.filter_map(Result::ok) {
        if !entry
            .file_type()
            .is_some_and(|kind| kind.is_file() || kind.is_symlink())
        {
            continue;
        }
        let Some(path) = relative(root, entry.path()) else {
            continue;
        };
        match committed.remove(&path) {
            Some(blob) if same_blob(root, entry.path(), &blob) => {}
            _ => {
                changed.insert(path);
            }
        }
    }
    for (path, blob) in committed {
        if !same_blob(root, &root.join(&path), &blob) {
            changed.insert(path);
        }
    }
    changed.into_iter().collect()
}

/// A file of HEAD: its blob id and size.
struct Blob {
    object: String,
    size: u64,
}

/// HEAD's files under `root` with their blobs, relative to it; none before the first commit.
/// Submodules are not blobs and stay out.
fn head_blobs(root: &Path) -> BTreeMap<String, Blob> {
    let Some(listing) = git_output(root, &["ls-tree", "-r", "-l", "-z", "HEAD"]) else {
        return BTreeMap::new();
    };
    String::from_utf8_lossy(&listing)
        .split('\0')
        .filter_map(|line| {
            let (meta, path) = line.split_once('\t')?;
            let mut fields = meta.split_whitespace();
            let (_mode, kind, object, size) = (
                fields.next()?,
                fields.next()?,
                fields.next()?,
                fields.next()?,
            );
            (kind == "blob").then(|| {
                let blob = Blob {
                    object: object.to_string(),
                    size: size.parse().unwrap_or(u64::MAX),
                };
                (path.to_string(), blob)
            })
        })
        .collect()
}

/// The size past which a blob is never a Git LFS pointer.
const MAX_LFS_POINTER: u64 = 1024;

const LFS_POINTER: &str = "version https://git-lfs.github.com/spec/v1\n";

/// Whether the file at `file` is the HEAD blob: as it lies, with CRLF read as LF, or, for a small
/// blob that is a Git LFS pointer, as the content the pointer names. A link is its target's path,
/// as git keeps it; a file that is not there is no blob.
fn same_blob(root: &Path, file: &Path, blob: &Blob) -> bool {
    let Ok(meta) = fs::symlink_metadata(file) else {
        return false;
    };
    let bytes = if meta.file_type().is_symlink() {
        match fs::read_link(file) {
            Ok(target) => target.to_string_lossy().replace('\\', "/").into_bytes(),
            Err(_) => return false,
        }
    } else {
        match fs::read(file) {
            Ok(bytes) => bytes,
            Err(_) => return false,
        }
    };
    let id_len = blob.object.len();
    blob_id(&bytes, id_len) == blob.object
        || (bytes.contains(&b'\r')
            && blob_id(&without_carriage_returns(&bytes), id_len) == blob.object)
        || (blob.size <= MAX_LFS_POINTER && holds_lfs_object(root, blob, &bytes))
}

/// Whether the blob is a Git LFS pointer naming `bytes`: their SHA-256 and size. Read by plumbing
/// that applies no filter.
fn holds_lfs_object(root: &Path, blob: &Blob, bytes: &[u8]) -> bool {
    let Some(pointer) = git_output(root, &["cat-file", "blob", &blob.object]) else {
        return false;
    };
    let pointer = String::from_utf8_lossy(&pointer);
    let Some(fields) = pointer.strip_prefix(LFS_POINTER) else {
        return false;
    };
    let field = |name: &str| {
        fields
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .map(str::trim)
    };
    let oid: String = sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    field("oid sha256:") == Some(oid.as_str()) && field("size ") == Some(&bytes.len().to_string())
}

/// `path` under `root`, its parts joined by `/` as git names them.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let parts: Vec<String> = path
        .strip_prefix(root)
        .ok()?
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect();
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The git object id of `bytes` as a blob: SHA-1, or SHA-256 in a repository of 64-digit ids.
fn blob_id(bytes: &[u8], id_len: usize) -> String {
    let header = format!("blob {}\0", bytes.len());
    let digest: Vec<u8> = if id_len == 64 {
        sha2::Sha256::new()
            .chain_update(header)
            .chain_update(bytes)
            .finalize()
            .to_vec()
    } else {
        sha1::Sha1::new()
            .chain_update(header)
            .chain_update(bytes)
            .finalize()
            .to_vec()
    };
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn toplevel(dir: &Path) -> Option<PathBuf> {
    run_git(dir, &["rev-parse", "--show-toplevel"])
        .map(|path| PathBuf::from(path.replace('/', MAIN_SEPARATOR_STR)))
}

/// Compares ignoring CRLF/LF differences on either side, a file committed with CRLF among them,
/// which its blob id alone does not tell. Starts `git`, so only for a file that seems changed.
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

/// Makes `dir` a repository with all its files in one commit by `author`, whatever the global git
/// configuration says: line endings are kept as written, and no hook or signing runs. False when
/// git is missing or a step fails.
pub(crate) fn commit_everything(dir: &Path, author: &str, email: &str, message: &str) -> bool {
    let name = format!("user.name={author}");
    let email = format!("user.email={email}");
    let steps: [&[&str]; 4] = [
        &["init", "--quiet"],
        &["config", "core.autocrlf", "false"],
        &["add", "--all"],
        &[
            "-c",
            &name,
            "-c",
            &email,
            "commit",
            "--quiet",
            "--no-verify",
            "--no-gpg-sign",
            "-m",
            message,
        ],
    ];
    steps.iter().all(|args| git_output(dir, args).is_some())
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
