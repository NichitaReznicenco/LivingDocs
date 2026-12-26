//! Summaries kept in the project: `docs/summaries/<YYYY-MM-DD-HHMM>.md`, named as mismatch reports
//! are and, like them, outside the catalog the packages are built from.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::Path;

use chrono::{DateTime, FixedOffset, Local};

use crate::analysis::{LIST_OR_QUOTE, NESTED_INDENT};
use crate::citing;
use crate::composer::stays_inside;
use crate::report_files::{
    MINUTE_NAME, free_stem, local_minute, minute_order, plain_file, saved_stem,
};
use crate::store_file::write_new;

pub const SUMMARIES_DIR: &str = "docs/summaries";

const TITLE: &str = "# Сводка проекта";
const NEXT_HEADING: &str = "## Что дальше";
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
/// without its footnotes, whose quotes are kept nowhere, and without its closing words.
fn markdown(answer: &str, at: DateTime<FixedOffset>) -> String {
    let mut out = format!("{TITLE}\n\n");
    let _ = writeln!(out, "{ASKED_PREFIX}{}", at.format(ASKED_FORMAT));
    out.push('\n');
    let text = citing::without_footnotes(answer);
    out.push_str(without_closing_words(&text).trim());
    out.push('\n');
    out
}

/// The text without what the notebook adds after the last step of «Что дальше», an offer to go on
/// as a rule: nobody answers it in a file. Told by its place, not its words. A section without
/// numbered steps is left whole.
fn without_closing_words(text: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let Some(heading) = lines.iter().position(|line| line.trim() == NEXT_HEADING) else {
        return text.to_string();
    };
    let start = heading + 1;
    let end = lines[start..]
        .iter()
        .position(|line| line.starts_with("# ") || line.starts_with("## "))
        .map_or(lines.len(), |at| start + at);
    let Some(tail) = closing_words(&lines[start..end]) else {
        return text.to_string();
    };
    [&lines[..start + tail], &lines[end..]].concat().concat()
}

/// Where the words after the last step begin: the first line past a blank one that is neither
/// indented as the step's own text nor a bullet or a quote. The notebook may put a space before
/// them, so any indent does not do.
fn closing_words(section: &[&str]) -> Option<usize> {
    let number_at = section.iter().find_map(|line| step_indent(line))?;
    let own_text = number_at + NESTED_INDENT;
    let last_step = section
        .iter()
        .rposition(|line| step_indent(line).is_some_and(|indent| indent < own_text))?;
    (last_step + 1..section.len()).find(|&at| {
        let line = section[at];
        let body = line.trim_start();
        section[at - 1].trim().is_empty()
            && !body.is_empty()
            && line.len() - body.len() < own_text
            && !LIST_OR_QUOTE.iter().any(|start| body.starts_with(start))
    })
}

/// The indent of a line that starts a numbered step: `1.` or `1)` and a space.
fn step_indent(line: &str) -> Option<usize> {
    let body = line.trim_start();
    let rest = body.trim_start_matches(|ch: char| ch.is_ascii_digit());
    let numbered = rest.len() < body.len() && (rest.starts_with(". ") || rest.starts_with(") "));
    numbered.then(|| line.len() - body.len())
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
