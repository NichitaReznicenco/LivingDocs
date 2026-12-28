//! Summaries kept in the project: `docs/summaries/<YYYY-MM-DD-HHMM>.md`, named as mismatch reports
//! are and, like them, outside the catalog the packages are built from.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::ops::Range;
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
/// The summary's sections are headed `##`; anything deeper is a part of one.
const SECTION_LEVEL: usize = 2;
const FENCES: [&str; 2] = ["```", "~~~"];
const QUOTED: &str = ">";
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
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    let outline = outline(&lines);
    let Some(heading) = outline.iter().position(|line| line.trim() == NEXT_HEADING) else {
        return text.to_string();
    };
    let start = heading + 1;
    let end = outline[start..]
        .iter()
        .position(|line| {
            indent(line) < NESTED_INDENT
                && heading_level(line).is_some_and(|level| level <= SECTION_LEVEL)
        })
        .map_or(lines.len(), |at| start + at);
    for words in closing_words(&outline[start..end]).into_iter().rev() {
        lines.drain(start + words.start..start + words.end);
    }
    lines.concat()
}

/// The lines by which the parts of the text are told. A line of a fenced code block stands here
/// as a quote, which belongs to the item above it, whatever the code says.
fn outline<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let mut open = None;
    lines
        .iter()
        .map(|&line| {
            let body = line.trim_start();
            let fence = FENCES.into_iter().find(|fence| body.starts_with(fence));
            if open.is_none() && fence.is_none() {
                return line;
            }
            if open.is_none() {
                open = fence;
            } else if open == fence {
                open = None;
            }
            QUOTED
        })
        .collect()
}

/// The lines of the section that are the notebook's closing words: what stands after the last
/// step, up to a subsection if one follows, and after the last bullet of the last subsection. A
/// subsection without bullets is left whole, since there an offer to go on stands as one more
/// paragraph of it.
fn closing_words(section: &[&str]) -> Vec<Range<usize>> {
    let Some(number_at) = section.iter().find_map(|line| step_indent(line)) else {
        return Vec::new();
    };
    let own_text = number_at + NESTED_INDENT;
    let Some(last_step) = section
        .iter()
        .rposition(|line| step_indent(line).is_some_and(|indent| indent < own_text))
    else {
        return Vec::new();
    };
    let subsections: Vec<usize> = (last_step + 1..section.len())
        .filter(|&at| indent(section[at]) < own_text && heading_level(section[at]).is_some())
        .collect();
    let steps_end = subsections.first().copied().unwrap_or(section.len());
    let after_steps = words_after(section, last_step, steps_end, own_text);
    let after_bullets = subsections.last().and_then(|&heading| {
        let mut bullets = (heading..section.len()).filter(|&at| is_bullet(section[at]));
        let first = bullets.next()?;
        let last = bullets.next_back().unwrap_or(first);
        let own_text = indent(section[first]) + NESTED_INDENT;
        words_after(section, last, section.len(), own_text)
    });
    after_steps.into_iter().chain(after_bullets).collect()
}

/// The words between the list item at `item` and `end`: from the first line past a blank one that
/// is neither indented as the item's own text nor a bullet or a quote. The notebook may put a
/// space before them, so any indent does not do.
fn words_after(section: &[&str], item: usize, end: usize, own_text: usize) -> Option<Range<usize>> {
    (item + 1..end)
        .find(|&at| {
            let line = section[at];
            let body = line.trim_start();
            section[at - 1].trim().is_empty()
                && !body.is_empty()
                && indent(line) < own_text
                && !LIST_OR_QUOTE.iter().any(|start| body.starts_with(start))
        })
        .map(|start| start..end)
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The indent of a line that starts a numbered step: `1.` or `1)` and a space.
fn step_indent(line: &str) -> Option<usize> {
    let body = line.trim_start();
    let rest = body.trim_start_matches(|ch: char| ch.is_ascii_digit());
    let numbered = rest.len() < body.len() && (rest.starts_with(". ") || rest.starts_with(") "));
    numbered.then(|| indent(line))
}

fn is_bullet(line: &str) -> bool {
    let body = line.trim_start();
    !body.starts_with('>') && LIST_OR_QUOTE.iter().any(|start| body.starts_with(start))
}

/// The level of a heading, `#` to `######` and a space, wherever it is indented.
fn heading_level(line: &str) -> Option<usize> {
    let body = line.trim_start();
    let rest = body.trim_start_matches('#');
    let level = body.len() - rest.len();
    ((1..=6).contains(&level) && rest.starts_with(' ')).then_some(level)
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
