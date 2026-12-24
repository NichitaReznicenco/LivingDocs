//! Problems of one project file, placed in its text as the window shows it: the places the latest
//! mismatch report names in it, its syntax errors and its links to files that are not there.

use std::fs;
use std::ops::Range;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::analysis::{Item, Layer, MismatchKind, MismatchReport, PairState, Place};
use crate::citing::without_footnotes;
use crate::composer::{is_markdown, is_pdf, read_source, stays_inside};
use crate::document::{Catalog, Found, Shown};
use crate::draft_path::plain_relative;
use crate::report_files::latest_report;
use crate::secrets::redact_keeping_lines;
use crate::sync::SyncError;
use crate::syntax::{self, SyntaxError};

const UNKNOWN_KIND: &str = "Несоответствие";
const PLACE_CHANGED: &str = "Место изменилось после сверки";
const SYNTAX_ERROR: &str = "Ошибка синтаксиса";
const DEAD_LINK: &str = "Ссылка ведёт в никуда";

/// Past this the window does not highlight a file either, so its syntax is not checked.
const MOST_CHARACTERS: usize = 300_000;
const MOST_LINES: usize = 5_000;

/// `text` is the text the spots are counted in: the window draws them only over the same text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileProblems {
    pub text: String,
    pub problems: Vec<Problem>,
    pub notes: Vec<Note>,
}

/// `spots` are all its places in the file, from top to bottom; none when the text a mismatch quoted
/// is no longer there. `sides` are the places of a mismatch, this file's own first; `missing` is the
/// symbol the parser expected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub source: ProblemSource,
    pub severity: Severity,
    pub title: String,
    pub text: String,
    pub spots: Vec<Spot>,
    pub sides: Vec<Side>,
    pub missing: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemSource {
    Analysis,
    Syntax,
    Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

/// `from`–`to` in UTF-16 units of the shown text, as the window counts them; `line` is 1-based,
/// in a PDF within `page`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Spot {
    pub page: Option<u32>,
    pub line: usize,
    pub from: usize,
    pub to: usize,
}

/// One side of a mismatch, with its line as the file reads now, or as the report saved it when
/// the quote is found there no longer and `found` is false.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Side {
    pub layer: Layer,
    pub path: String,
    pub page: Option<u32>,
    pub line: usize,
    pub quote: String,
    pub found: bool,
}

/// Why the problems shown may not be all of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Note {
    TooLarge,
    ScriptOnly,
    ReportUnreadable { reason: String },
}

/// A link of a Markdown file as the window parsed it: its address, and its span in UTF-16 units.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FileLink {
    pub address: String,
    pub from: usize,
    pub to: usize,
}

/// The problems of the file at `path`, whole or its PDF page `page` alone, as the window shows it,
/// from top to bottom, those without a spot last; with `typed`, of the text file as it is typed in
/// the window, whatever lies on disk. A report that cannot be read is noted, and the other problems
/// are still found.
pub fn file_problems(
    root: &Path,
    path: &str,
    page: Option<u32>,
    typed: Option<&str>,
    links: &[FileLink],
) -> Result<FileProblems, SyncError> {
    let latest = latest_report(root);
    let catalog = match typed {
        None => Catalog::load(root)?,
        Some(text) => {
            let pdfs = match &latest {
                Ok(Some(saved)) => pdfs_against(&saved.report, path),
                _ => Vec::new(),
            };
            Catalog::listed(root, &pdfs)?.with_typed(path, text)
        }
    };
    let shown = catalog.shown(path, page)?;
    let mut problems = Vec::new();
    let mut notes = Vec::new();
    match latest {
        Ok(Some(saved)) => problems.extend(mismatches(&catalog, &shown, path, page, &saved.report)),
        Ok(None) => {}
        Err(error) => notes.push(Note::ReportUnreadable {
            reason: error.to_string(),
        }),
    }
    if is_markdown(path) {
        problems.extend(dead_links(root, path, &shown.text, links));
    } else {
        problems.extend(syntax_errors(root, path, typed, &shown.text, &mut notes));
    }
    problems.sort_by_key(|problem| {
        let spot = problem.spots.first();
        (spot.is_none(), spot.map(|spot| (spot.from, spot.to)))
    });
    Ok(FileProblems {
        text: shown.text,
        problems,
        notes,
    })
}

/// The mismatches of the report, pair by pair.
fn items(report: &MismatchReport) -> impl Iterator<Item = &Item> {
    report.pairs.iter().flat_map(|pair| match &pair.state {
        PairState::Checked { items } => items.as_slice(),
        _ => &[],
    })
}

/// The PDFs the mismatches of the file at `path` have a side in, each once.
fn pdfs_against<'r>(report: &'r MismatchReport, path: &str) -> Vec<&'r str> {
    let mut pdfs: Vec<&str> = items(report)
        .filter(|item| item.places.iter().any(|place| place.path == path))
        .flat_map(|item| &item.places)
        .map(|place| place.path.as_str())
        .filter(|place| is_pdf(place))
        .collect();
    pdfs.sort_unstable();
    pdfs.dedup();
    pdfs
}

/// One problem for each mismatch of the report with places in the file at `path`, holding them all,
/// and one more for each of its places rewritten since; on a page shown alone, for the places of
/// that page.
fn mismatches(
    catalog: &Catalog,
    shown: &Shown,
    path: &str,
    page: Option<u32>,
    report: &MismatchReport,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    for item in items(report) {
        let mut spots = Vec::new();
        for place in item.places.iter().filter(|place| place.path == path) {
            match catalog.place_now(place) {
                Some(found) => spots.extend(spot_in(shown, &found)),
                None if page.is_none() || place.page == page => problems.push(changed(place)),
                None => {}
            }
        }
        if !spots.is_empty() {
            problems.push(mismatch(catalog, path, item, spots));
        }
    }
    problems
}

/// Where `found` is in the shown text, or `None` when it is on another page than the one shown.
fn spot_in(shown: &Shown, found: &Found) -> Option<Spot> {
    let range = shown.range_of(found)?;
    Some(Spot {
        page: found.page,
        line: found.lines().0,
        from: utf16(&shown.text, range.start),
        to: utf16(&shown.text, range.end),
    })
}

/// The mismatch `item` with its places `spots` in the file at `path`.
fn mismatch(catalog: &Catalog, path: &str, item: &Item, mut spots: Vec<Spot>) -> Problem {
    spots.sort_by_key(|spot| (spot.from, spot.to));
    spots.dedup();
    let (own, others): (Vec<_>, Vec<_>) = item.places.iter().partition(|place| place.path == path);
    let text = without_footnotes(&item.text);
    Problem {
        source: ProblemSource::Analysis,
        severity: Severity::Error,
        title: item
            .kind
            .map_or(UNKNOWN_KIND, MismatchKind::label)
            .to_string(),
        text: item
            .kind
            .map_or_else(|| text.clone(), |kind| kind.without_label(&text)),
        spots,
        sides: own
            .into_iter()
            .chain(others)
            .map(|place| side(catalog, place))
            .collect(),
        missing: None,
    }
}

fn changed(place: &Place) -> Problem {
    Problem {
        source: ProblemSource::Analysis,
        severity: Severity::Warning,
        title: PLACE_CHANGED.to_string(),
        text: format!(
            "Было: «{}». Запустите сверку заново.",
            place.cited_text.trim()
        ),
        spots: Vec::new(),
        sides: Vec::new(),
        missing: None,
    }
}

fn side(catalog: &Catalog, place: &Place) -> Side {
    let found = catalog.place_now(place);
    let (page, line) = match &found {
        Some(found) => (found.page, found.lines().0),
        None => (place.page, place.line_from),
    };
    Side {
        layer: place.layer,
        path: place.path.clone(),
        page,
        line,
        quote: place.cited_text.trim().to_string(),
        found: found.is_some(),
    }
}

/// The syntax errors of the code file at `path`, placed in `shown`: of the text typed in the window,
/// or of the file as it lies, shown with secrets cut out. An error on a line cut out is dropped,
/// since that line is not shown.
fn syntax_errors(
    root: &Path,
    path: &str,
    typed: Option<&str>,
    shown: &str,
    notes: &mut Vec<Note>,
) -> Vec<Problem> {
    if !syntax::is_checked(path) {
        return Vec::new();
    }
    if shown.encode_utf16().count() > MOST_CHARACTERS || shown.split('\n').count() > MOST_LINES {
        notes.push(Note::TooLarge);
        return Vec::new();
    }
    if syntax::is_script_only(path) {
        notes.push(Note::ScriptOnly);
    }
    if let Some(text) = typed {
        return syntax::errors_of(path, text)
            .into_iter()
            .map(|error| syntax_error(shown, error.range.clone(), error))
            .collect();
    }
    let Ok(source) = read_source(root, path) else {
        return Vec::new();
    };
    let redacted = redact_keeping_lines(&source);
    if redacted.text != shown {
        return Vec::new();
    }
    syntax::errors_of(path, &source)
        .into_iter()
        .filter_map(|error| {
            let range = redacted.place_of(&error.range)?;
            Some(syntax_error(shown, range, error))
        })
        .collect()
}

/// An error only when the parser named what is missing: otherwise it may as well not know the code.
fn syntax_error(shown: &str, range: Range<usize>, error: SyntaxError) -> Problem {
    let (severity, title, text) = match &error.missing {
        Some(symbol) => (
            Severity::Error,
            format!("Ожидалось «{symbol}»"),
            "Этот символ нужен сразу после подчёркнутого.".to_string(),
        ),
        None => (
            Severity::Warning,
            SYNTAX_ERROR.to_string(),
            "Эту часть не удалось разобрать: здесь ошибка или запись, которой проверка не знает."
                .to_string(),
        ),
    };
    Problem {
        source: ProblemSource::Syntax,
        severity,
        title,
        text,
        spots: vec![spot_of(shown, range)],
        sides: Vec::new(),
        missing: error.missing,
    }
}

/// The links of the Markdown file at `path` to files of the project that are not there.
fn dead_links(root: &Path, path: &str, shown: &str, links: &[FileLink]) -> Vec<Problem> {
    let dead = |link: &FileLink| {
        let (from, to) = (byte_at(shown, link.from)?, byte_at(shown, link.to)?);
        let target = link_target(path, &link.address)?;
        let there = !stays_inside(root, &target) || fs::metadata(root.join(&target)).is_ok();
        if there || from >= to {
            return None;
        }
        Some(Problem {
            source: ProblemSource::Link,
            severity: Severity::Warning,
            title: DEAD_LINK.to_string(),
            text: format!("Файла «{}» нет в проекте.", without_anchor(&link.address)),
            spots: vec![spot_of(shown, from..to)],
            sides: Vec::new(),
            missing: None,
        })
    };
    links.iter().filter_map(dead).collect()
}

/// The file or folder of the project, relative to its root, that a link of the file at `path` leads
/// to; `None` for a site, a place in the same file, a path out of the project and a name that is
/// no plain one.
fn link_target(path: &str, address: &str) -> Option<String> {
    let address = percent_decoded(without_anchor(address))?;
    let scheme = address
        .split_once(':')
        .is_some_and(|(scheme, _)| !scheme.contains('/'));
    if address.is_empty() || scheme || address.starts_with("//") {
        return None;
    }
    let mut parts: Vec<&str> = match address.strip_prefix('/') {
        Some(_) => Vec::new(),
        None => path.split('/').rev().skip(1).collect(),
    };
    if !address.starts_with('/') {
        parts.reverse();
    }
    for part in address.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            name => parts.push(name),
        }
    }
    plain_relative(&parts.join("/")).ok()
}

fn without_anchor(address: &str) -> &str {
    address.split(['#', '?']).next().unwrap_or(address)
}

/// `text` with each `%XX` read as a byte; `None` when the bytes are no UTF-8.
fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let code = bytes
            .get(at + 1..at + 3)
            .filter(|_| bytes[at] == b'%')
            .and_then(|hex| std::str::from_utf8(hex).ok())
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        decoded.push(code.unwrap_or(bytes[at]));
        at += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(decoded).ok()
}

/// The spot of a byte range in a text that is no PDF.
fn spot_of(text: &str, range: Range<usize>) -> Spot {
    Spot {
        page: None,
        line: text[..range.start].matches('\n').count() + 1,
        from: utf16(text, range.start),
        to: utf16(text, range.end),
    }
}

/// The byte offset of the UTF-16 offset `at` of `text`; `None` past its end or inside a letter.
fn byte_at(text: &str, at: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units >= at {
            return (units == at).then_some(byte);
        }
        units += ch.len_utf16();
    }
    (units == at).then_some(text.len())
}

/// The byte offset `at` of `text` in UTF-16 units.
fn utf16(text: &str, at: usize) -> usize {
    text[..at].encode_utf16().count()
}
