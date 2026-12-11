//! The test project: a made-up coffee shop with the client's documents, the technical
//! documentation and the code, mismatched on purpose, built into the app for the test mode. Its
//! files lie in `fixtures/`, a folder LivingDocs' own composer skips, so they never mix into the
//! packages of LivingDocs itself.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::git;

macro_rules! built_in {
    ($($path:literal),* $(,)?) => {
        &[$(($path, include_str!(concat!("../fixtures/test-project/", $path)))),*]
    };
}

/// Every file of the test project: its path in the project and its text.
pub const FILES: &[(&str, &str)] = built_in![
    "README.md",
    "CONTEXT.md",
    "package.json",
    "docs/architecture.md",
    "docs/adr/0001-orders-in-memory.md",
    "docs/specs/orders.md",
    "docs/client/README.md",
    "docs/client/project.md",
    "docs/client/features/F-001-order-at-counter.md",
    "docs/client/features/F-002-regular-guest-discount.md",
    "docs/client/features/F-003-payment.md",
    "docs/client/originals/brief.md",
    "docs/client/meetings/2026-11-10-kickoff.md",
    "src/menu.ts",
    "src/orders.ts",
    "src/discount.ts",
    "src/payment.ts",
    "src/delivery.ts",
    "src/tips.ts",
];

const AUTHOR: &str = "LivingDocs";
const AUTHOR_EMAIL: &str = "test-project@livingdocs.local";
const FIRST_COMMIT: &str = "Тестовый проект LivingDocs";

/// Writes the test project into `root`, which must not exist yet; with git on the machine it
/// becomes a repository with one commit, so edits show as changes. Without git it stays a plain
/// folder. It is written beside `root` and renamed into place, so `root` is whole or absent: an
/// unpacking cut off midway never passes for the project.
pub fn unpack(root: &Path) -> io::Result<()> {
    let staging = sibling(root, "unpacking");
    remove_if_there(&staging)?;
    for (path, text) in FILES {
        let target = staging.join(path);
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(target, text)?;
    }
    git::commit_everything(&staging, AUTHOR, AUTHOR_EMAIL, FIRST_COMMIT);
    fs::rename(&staging, root)
}

/// Brings `root` back as built in, reports and summaries made there gone with the rest. The old
/// folder is moved aside first, so a reset cut off midway leaves no half-removed project behind.
pub fn reset(root: &Path) -> io::Result<()> {
    let removed = sibling(root, "removed");
    remove_if_there(&removed)?;
    match fs::rename(root, &removed) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    unpack(root)?;
    let _ = fs::remove_dir_all(&removed);
    Ok(())
}

fn sibling(root: &Path, suffix: &str) -> PathBuf {
    let mut name = root.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{suffix}"));
    root.with_file_name(name)
}

fn remove_if_there(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
