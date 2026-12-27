//! Citing: the footnotes in the notebook's text and the exact lines of the project a reference
//! leads to, shared by the mismatch analysis and the document drafted from a discussion.

use std::ops::{Range, RangeInclusive};
use std::sync::LazyLock;

use regex::Regex;

use crate::analysis::Layer;
use crate::document::Catalog;
use crate::manifest::Manifest;
use crate::provider::Reference;

/// Exact lines of a project file a reference quotes, 1-based and inclusive; in a PDF, `page` is
/// its page and the lines are counted within that page.
pub(crate) struct CitedLines {
    pub layer: Layer,
    pub package: String,
    pub path: String,
    pub line_from: usize,
    pub line_to: usize,
    pub page: Option<u32>,
}

static FOOTNOTES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[(\d+(?:\s*[,–-]\s*\d+)*)\]").expect("footnote pattern is valid")
});

impl CitedLines {
    pub fn label(&self) -> String {
        lines_label(&self.path, self.line_from, self.line_to, self.page)
    }
}

/// `path:from-to`, or `path, стр. N` in a PDF, where lines within a page mean little to people.
pub(crate) fn lines_label(path: &str, from: usize, to: usize, page: Option<u32>) -> String {
    match page {
        Some(page) => format!("{path}, стр. {page}"),
        None => format!("{path}:{from}-{to}"),
    }
}

/// A footnote with the spaces before it, so that "приложение [1]." loses it whole.
static FOOTNOTE_MARKS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[ \t]*\[(\d+(?:\s*[,–-]\s*\d+)*)\]").expect("footnote mark pattern is valid")
});

/// A footnote of a Markdown text: its byte range with the spaces before it, and its numbers as
/// written, "2, 3".
struct Mark<'t> {
    range: Range<usize>,
    numbers: &'t str,
}

/// The footnotes of a Markdown text's prose, in order: none inside a fenced code block or inline
/// code, and neither the label of a reference link `[text][2]` nor of a definition `[2]: url`.
fn prose_marks(text: &str) -> Vec<Mark<'_>> {
    let mut marks = Vec::new();
    let mut in_fence = false;
    let mut line_start = 0;
    for line in text.split_inclusive('\n') {
        let at = line_start;
        line_start += line.len();
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let code = inline_code(line);
        for found in FOOTNOTE_MARKS.captures_iter(line) {
            let whole = found.get(0).expect("a match has its whole");
            let bracket = whole.start() + whole.as_str().find('[').unwrap_or(0);
            let in_code = code.iter().any(|span| span.contains(&bracket));
            let link_label = line[..bracket].ends_with(']');
            let definition = line[whole.end()..].starts_with(':');
            if in_code || link_label || definition {
                continue;
            }
            let numbers = found.get(1).expect("numbers are captured");
            marks.push(Mark {
                range: at + whole.start()..at + whole.end(),
                numbers: &text[at + numbers.start()..at + numbers.end()],
            });
        }
    }
    marks
}

/// Byte ranges of the line's inline code, backticks included; an unclosed backtick opens none.
fn inline_code(line: &str) -> Vec<Range<usize>> {
    let ticks: Vec<usize> = line.match_indices('`').map(|(at, _)| at).collect();
    ticks
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[open, close]| *open..*close + 1)
        .collect()
}

/// `text` with the footnotes of its prose cut out: they point at references kept elsewhere, if
/// at all. Code and link labels keep their brackets.
pub(crate) fn without_footnotes(text: &str) -> String {
    without_marks(text, prose_marks(text))
}

/// `text` without the footnotes of its prose that name a reference of the answer, 1 to `last`.
/// Other bracketed numbers stay: in a document the notebook rewrote, they are the document's own.
pub(crate) fn without_footnotes_to(text: &str, last: u32) -> String {
    let cited = prose_marks(text).into_iter().filter(|mark| {
        numbers_of(std::iter::once(mark.numbers), last)
            .iter()
            .any(|&number| number >= 1)
    });
    without_marks(text, cited.collect())
}

fn without_marks(text: &str, marks: Vec<Mark<'_>>) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut from = 0;
    for mark in marks {
        kept.push_str(&text[from..mark.range.start]);
        from = mark.range.end;
    }
    kept.push_str(&text[from..]);
    kept
}

/// `text` with the numbers of the footnotes of its prose, 1 to `last`, written as `renumber`
/// tells, each new number once and in order: `[2, 3]` whose two lead to one file reads `[1]`.
/// A number `renumber` has none for leaves the footnote, and a footnote left without numbers
/// leaves the text with the spaces before it, so it can never pass for another. Bracketed numbers
/// past `last`, code and link labels stay as they are.
pub(crate) fn renumbered(text: &str, last: u32, renumber: impl Fn(u32) -> Option<u32>) -> String {
    let mut written = String::with_capacity(text.len());
    let mut from = 0;
    for mark in prose_marks(text) {
        let cited = numbers_of(std::iter::once(mark.numbers), last);
        if cited.is_empty() {
            continue;
        }
        let mut numbers: Vec<u32> = Vec::new();
        for number in cited.into_iter().filter_map(&renumber) {
            if !numbers.contains(&number) {
                numbers.push(number);
            }
        }
        written.push_str(&text[from..mark.range.start]);
        from = mark.range.end;
        if numbers.is_empty() {
            continue;
        }
        let whole = &text[mark.range.clone()];
        let spaces = &whole[..whole.find('[').unwrap_or(0)];
        let listed: Vec<String> = numbers.iter().map(u32::to_string).collect();
        written.push_str(&format!("{spaces}[{}]", listed.join(", ")));
    }
    written.push_str(&text[from..]);
    written
}

/// The numbers of the footnotes of a Markdown text's prose, as `footnotes` counts them.
pub(crate) fn prose_footnotes(text: &str, last: u32) -> Vec<u32> {
    numbers_of(prose_marks(text).iter().map(|mark| mark.numbers), last)
}

/// The lines of a Markdown text whose prose has the footnote `number`, 1 to `last`.
pub(crate) fn lines_with(text: &str, number: u32, last: u32) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut taken = 0;
    for mark in prose_marks(text) {
        let marked = numbers_of(std::iter::once(mark.numbers), last).contains(&number);
        if !marked || mark.range.end <= taken {
            continue;
        }
        let from = text[..mark.range.end].rfind('\n').map_or(0, |at| at + 1);
        taken = text[mark.range.end..]
            .find('\n')
            .map_or(text.len(), |at| mark.range.end + at);
        lines.push(&text[from..taken]);
    }
    lines.join("\n")
}

/// `[1]`, `[2, 3]` and `[4-6]` in `text`, in order of appearance, each number once and none
/// past `last`: the answer is the notebook's text, so a range in it is cut to the references
/// it really has.
pub(crate) fn footnotes(text: &str, last: u32) -> Vec<u32> {
    numbers_of(
        FOOTNOTES
            .captures_iter(text)
            .map(|group| group.get(1).expect("numbers are captured").as_str()),
        last,
    )
}

fn numbers_of<'t>(groups: impl Iterator<Item = &'t str>, last: u32) -> Vec<u32> {
    let mut numbers = Vec::new();
    for group in groups {
        let ranges = group
            .split(',')
            .filter_map(|part| footnote_range(part, last));
        for number in ranges.flatten() {
            if !numbers.contains(&number) {
                numbers.push(number);
            }
        }
    }
    numbers
}

/// "3" → 3..=3, "4-6" → 4..=6, cut at `last`; a range running backwards counts as its start
/// alone, one starting past `last` as nothing.
fn footnote_range(part: &str, last: u32) -> Option<RangeInclusive<u32>> {
    let mut bounds = part.split(['–', '-']).map(|n| n.trim().parse::<u32>());
    let from = bounds.next()?.ok().filter(|&from| from <= last)?;
    let to = match bounds.next() {
        Some(Ok(to)) if to >= from => to.min(last),
        _ => from,
    };
    Some(from..=to)
}

/// The package of the manifest the reference's source is; `None` for a source outside the
/// project.
pub(crate) fn cited_package<'m>(reference: &Reference, manifest: &'m Manifest) -> Option<&'m str> {
    manifest
        .packages
        .iter()
        .find(|(_, entry)| entry.source_id == reference.source_id)
        .map(|(name, _)| name.as_str())
}

/// The lines of a project file still holding the reference's quote; none for the journal, a
/// source outside the project or a file changed since. `about` is the text with the footnote,
/// which tells the file of a quote of several.
pub(crate) fn cited_lines(
    reference: &Reference,
    manifest: &Manifest,
    catalog: &Catalog,
    about: &str,
) -> Option<CitedLines> {
    let package = cited_package(reference, manifest)?;
    let layer = Layer::of(package)?;
    let found = catalog
        .find_about(package, &reference.cited_text, about)
        .ok()??;
    let (line_from, line_to) = found.lines();
    Some(CitedLines {
        layer,
        package: package.to_string(),
        line_from,
        line_to,
        page: found.page,
        path: found.path,
    })
}
