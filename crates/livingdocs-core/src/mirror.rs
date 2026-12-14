//! The mirror: a temporary copy of the project's files without secrets, the only thing Claude
//! Code is let to read. Removed when dropped.

use std::fs;
use std::io;
use std::path::Path;

use tempfile::TempDir;

const MIRROR_PREFIX: &str = "livingdocs-mirror-";

pub(crate) struct Mirror(TempDir);

impl Mirror {
    pub(crate) fn empty() -> io::Result<Self> {
        tempfile::Builder::new()
            .prefix(MIRROR_PREFIX)
            .tempdir()
            .map(Self)
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.path()
    }

    /// Writes `text`, its secrets already cut out, as `file`, a path relative to the mirror.
    pub(crate) fn put(&self, file: &str, text: &str) -> io::Result<()> {
        let target = self.path().join(file);
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(target, text)
    }
}

/// Every file under `mirror`, by its path relative to it with `/`, sorted.
pub(crate) fn files_under(mirror: &Path) -> Vec<String> {
    let mut files = Vec::new();
    collect(mirror, mirror, &mut files);
    files.sort();
    files
}

fn collect(base: &Path, dir: &Path, files: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect(base, &path, files);
        } else if let Some(relative) = path.strip_prefix(base).ok().and_then(Path::to_str) {
            files.push(relative.replace('\\', "/"));
        }
    }
}
