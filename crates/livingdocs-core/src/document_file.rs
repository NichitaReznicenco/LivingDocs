//! A Markdown file of the project as the app reads, compares and writes it: a draft of the
//! discussion now, edits later. The rules of where such a file may lie stay in `draft_path`.

use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use similar::{ChangeTag, TextDiff};

use crate::draft_path;
use crate::package::hex_sha256;
use crate::store_file::write_new;
use crate::sync::SyncError;

/// Consecutive lines, without their endings, that a new text keeps, drops or brings. `old_start`
/// and `new_start` are the numbers, from 1, of the block's first line in the text before and
/// after; a block one text has no lines of names the line of that text it stands before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffBlock {
    pub kind: DiffKind,
    pub old_start: usize,
    pub new_start: usize,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Unchanged,
    Removed,
    Added,
}

/// Lines are compared without their endings, so a file checked out with CRLF and a notebook
/// answering with LF differ only where the words do.
pub(crate) fn line_diff(before: &str, after: &str) -> Vec<DiffBlock> {
    let before: Vec<&str> = before.lines().collect();
    let after: Vec<&str> = after.lines().collect();
    let mut blocks: Vec<DiffBlock> = Vec::new();
    let (mut old_line, mut new_line) = (1, 1);
    for change in TextDiff::from_slices(&before, &after).iter_all_changes() {
        let kind = match change.tag() {
            ChangeTag::Equal => DiffKind::Unchanged,
            ChangeTag::Delete => DiffKind::Removed,
            ChangeTag::Insert => DiffKind::Added,
        };
        let line = change.value().to_string();
        match blocks.last_mut() {
            Some(last) if last.kind == kind => last.lines.push(line),
            _ => blocks.push(DiffBlock {
                kind,
                old_start: old_line,
                new_start: new_line,
                lines: vec![line],
            }),
        }
        if kind != DiffKind::Added {
            old_line += 1;
        }
        if kind != DiffKind::Removed {
            new_line += 1;
        }
    }
    blocks
}

/// The document as it lies on disk, with the SHA-256 of its bytes; `text` is without the byte
/// order mark, which `byte_order_mark` tells of.
pub(crate) struct DocumentFile {
    pub(crate) text: String,
    pub(crate) hash: String,
    pub(crate) byte_order_mark: bool,
}

impl DocumentFile {
    /// The text as it lies, its byte order mark included.
    pub(crate) fn whole(&self) -> String {
        let mark = if self.byte_order_mark { "\u{FEFF}" } else { "" };
        format!("{mark}{}", self.text)
    }
}

/// `None` when nothing lies at `target`. The path is checked already, so it is no link and no
/// folder on the way is one; a folder or a file not in UTF-8 is refused.
pub(crate) fn read(target: &Path, typed: &str) -> Result<Option<DocumentFile>, SyncError> {
    let unreadable =
        |error: io::Error| draft_path::refusal(typed, &format!("файл не читается: {error}"));
    match fs::symlink_metadata(target) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(error)),
        Ok(metadata) if !metadata.is_file() => {
            return Err(draft_path::refusal(typed, "это не файл"));
        }
        Ok(_) => {}
    }
    same_name_on_disk(target, typed)?;
    let bytes = fs::read(target).map_err(unreadable)?;
    let hash = hex_sha256(&bytes);
    let text = String::from_utf8(bytes)
        .map_err(|_| draft_path::refusal(typed, "файл не в кодировке UTF-8"))?;
    let (text, byte_order_mark) = match text.strip_prefix(BYTE_ORDER_MARK) {
        Some(rest) => (rest.to_string(), true),
        None => (text, false),
    };
    Ok(Some(DocumentFile {
        text,
        hash,
        byte_order_mark,
    }))
}

pub(crate) const BYTE_ORDER_MARK: char = '\u{FEFF}';

/// `text` with every line ended in LF, as a text field in the window works with it.
pub(crate) fn with_lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

const CRLF: &str = "\r\n";
const LF: &str = "\n";

/// `text` with the line ends of `before`, the text it was edited from: a line kept ends as it did, and
/// one that took the place of another as that one, so a file of mixed line ends changes only where
/// it was edited. A new line ends as the line above it, or below when it is the first; a last line
/// without a break stays without one.
pub(crate) fn with_line_ends_of(before: &str, text: &str) -> String {
    let text = with_lf(text);
    if !before.contains(CRLF) {
        return text;
    }
    let old: Vec<&str> = before.split_inclusive(LF).collect();
    let new: Vec<&str> = text.split_inclusive(LF).collect();
    let old_lines: Vec<&str> = old.iter().map(|line| line_of(line)).collect();
    let new_lines: Vec<&str> = new.iter().map(|line| line_of(line)).collect();
    let mut ends: Vec<Option<&str>> = vec![None; new.len()];
    for op in TextDiff::from_slices(&old_lines, &new_lines).ops() {
        for (was, is) in op.old_range().zip(op.new_range()) {
            ends[is] = end_of(old[was]);
        }
    }
    let first = ends.iter().flatten().next().copied();
    let mut end = first.or_else(|| end_of(old[0])).unwrap_or(LF);
    let mut kept = String::with_capacity(text.len() + new.len());
    for (line, own) in new.iter().zip(ends) {
        end = own.unwrap_or(end);
        kept.push_str(line_of(line));
        if line.ends_with(LF) {
            kept.push_str(end);
        }
    }
    kept
}

/// A line without its break.
fn line_of(line: &str) -> &str {
    let broken = line.strip_suffix(CRLF).or_else(|| line.strip_suffix(LF));
    broken.unwrap_or(line)
}

/// How a line of a file breaks; `None` for the last one without a break.
fn end_of(line: &str) -> Option<&'static str> {
    if line.ends_with(CRLF) {
        Some(CRLF)
    } else {
        line.ends_with(LF).then_some(LF)
    }
}

/// A file system that ignores case finds `store.md` for `Store.md`, and writing the draft would
/// rename the file: the name must be typed as it lies.
fn same_name_on_disk(target: &Path, typed: &str) -> Result<(), SyncError> {
    let (Some(dir), Some(name)) = (target.parent(), target.file_name()) else {
        return Ok(());
    };
    let wanted = name.to_string_lossy().to_lowercase();
    let on_disk = fs::read_dir(dir)
        .map_err(|error| draft_path::refusal(typed, &format!("папка не читается: {error}")))?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .find(|entry| entry.to_string_lossy().to_lowercase() == wanted);
    match on_disk {
        Some(real) if real != name => Err(draft_path::refusal(
            typed,
            &format!(
                "на диске файл называется `{}` — введите имя так же",
                real.to_string_lossy()
            ),
        )),
        _ => Ok(()),
    }
}

/// Writes the document through `.<name>.livingdocs.tmp` beside it: a dot name the composer
/// skips, and one no file of the project is expected to have. A new document is linked into
/// place, which fails with `AlreadyExists` rather than replace a file that appeared since the
/// check; a file system without hard links falls back to a rename.
pub(crate) fn write(target: &Path, bytes: &[u8], new: bool) -> io::Result<()> {
    let dir = target.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let temp = dir.join(format!(".{name}.livingdocs.tmp"));
    write_new(&temp, bytes)?;
    let placed = if new {
        match fs::hard_link(&temp, target) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => fs::rename(&temp, target),
            linked => linked.and_then(|()| fs::remove_file(&temp)),
        }
    } else {
        fs::rename(&temp, target)
    };
    placed.inspect_err(|_| {
        let _ = fs::remove_file(&temp);
    })
}
