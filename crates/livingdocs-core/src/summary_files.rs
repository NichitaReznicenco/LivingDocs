//! Summaries kept in the project: `docs/summaries/<YYYY-MM-DD-HHMM>.md`, named as mismatch reports
//! are and, like them, outside the catalog the packages are built from.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use chrono::{DateTime, FixedOffset, Local};

use crate::citing;
use crate::composer::stays_inside;
use crate::report_files::{
    MINUTE_NAME, free_stem, local_minute, minute_order, plain_file, saved_stem,
};
use crate::store_file::write_new;

pub const SUMMARIES_DIR: &str = "docs/summaries";

const TITLE: &str = "# Сводка проекта";
const ASKED_FORMAT: &str = "%Y-%m-%d %H:%M %:z";
const ASKED_PREFIX: &str = "- Составлена: ";

/// Writes the summary under a name no summary has yet and returns its path, relative to the root.
/// The name is claimed by creating its file exclusively, so two summaries of one minute never
/// share it; the text goes to a temp file and replaces the claimed one only once written, so a
/// failure leaves no file.
pub(crate) fn save(root: &Path, answer: &str, at: DateTime<FixedOffset>) -> io::Result<String> {
    if !stays_inside(root, SUMMARIES_DIR) {
        return Err(io::Error::other(format!(
            "{SUMMARIES_DIR} ведёт по ссылке за пределы проекта"
        )));
    }
    let dir = root.join(SUMMARIES_DIR);
    fs::create_dir_all(&dir)?;
    let name = claim_name(&dir, &at.format(MINUTE_NAME).to_string())?;
    let (path, temp) = (
        dir.join(format!("{name}.md")),
        dir.join(format!("{name}.md.tmp")),
    );
    write_new(&temp, markdown(answer, at).as_bytes())
        .and_then(|()| fs::rename(&temp, &path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&temp);
            let _ = fs::remove_file(&path);
        })?;
    Ok(format!("{SUMMARIES_DIR}/{name}.md"))
}

/// A free name of the minute, its `.md` file created empty so no other save can take it.
fn claim_name(dir: &Path, base: &str) -> io::Result<String> {
    loop {
        let name = free_stem(dir, base, &["md"]);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(format!("{name}.md")))
        {
            Ok(_) => return Ok(name),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

/// The summary as people read it without the app: when it was asked, then the notebook's text
/// without its footnotes, which lead to quotes kept only in the chat.
fn markdown(answer: &str, at: DateTime<FixedOffset>) -> String {
    let mut out = format!("{TITLE}\n\n");
    let _ = writeln!(out, "{ASKED_PREFIX}{}", at.format(ASKED_FORMAT));
    out.push('\n');
    out.push_str(citing::without_footnotes(answer).trim());
    out.push('\n');
    out
}

/// Whether `path`, relative to the project, is a summary: a Markdown file right in
/// `SUMMARIES_DIR`, named by its minute or renamed in the feed.
pub(crate) fn is_summary(path: &str) -> bool {
    saved_stem(path, SUMMARIES_DIR).is_some()
}

/// When the summary at `path` was asked: by the minute of its name, else by the line it was
/// saved with, else by the time its file was last written.
pub(crate) fn asked_at(path: &Path) -> Option<DateTime<FixedOffset>> {
    let stem = path.file_stem()?.to_str()?;
    if let Some((minute, _)) = minute_order(stem) {
        return local_minute(minute);
    }
    if !plain_file(path) {
        return None;
    }
    let written = fs::read_to_string(path).ok().and_then(|text| {
        text.lines().find_map(|line| {
            let asked = line.trim().strip_prefix(ASKED_PREFIX)?;
            DateTime::parse_from_str(asked.trim(), ASKED_FORMAT).ok()
        })
    });
    written.or_else(|| {
        let modified = fs::symlink_metadata(path).ok()?.modified().ok()?;
        Some(DateTime::<Local>::from(modified).fixed_offset())
    })
}
