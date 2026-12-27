//! Opening a project file for the window, as the notebook got it, with a cited fragment marked.
//!
//! Only files the composer puts into the notebook can be opened, read through the same
//! redaction. A citation is found by letters and digits alone: the notebook quotes its own
//! rendering of the source, without Markdown and with lines joined, so neither its text nor its
//! character offsets match the file byte for byte. A Markdown link keeps only its text in that
//! rendering, so in a Markdown file the link's address is not compared.

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Instant;

use chrono::DateTime;
use regex::Regex;
use serde::Serialize;

use crate::analysis::Place;
use crate::composer::{
    BuildContext, DEFAULT_MAX_PACKAGE_BYTES, DEFAULT_MAX_PDF_READING, PackageOutcome,
    SEPARATOR_CLOSE, SEPARATOR_OPEN, SEPARATOR_PAGE, compose_with_pdf_pages, is_markdown, is_pdf,
    packaged_files, read_document, read_pdf_once,
};
use crate::layers;
use crate::package::{PackageKind, TECH_DOCS_PACKAGE_NAME};
use crate::pdf::Page;
use crate::secrets::{Redacted, redact_keeping_lines};
use crate::sync::{SyncError, project_key};

/// A quote longer than this is anchored by its start and end, so an edit in its middle still
/// leaves it found.
const ANCHOR_CHARS: usize = 40;

/// The file's text split around the marked fragment; `marked` is `None` when nothing is marked.
/// `page` is the PDF page shown alone; a whole PDF is shown page by page with `page` `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentView {
    pub path: String,
    pub kind: ViewKind,
    pub page: Option<u32>,
    pub before: String,
    pub marked: Option<String>,
    pub after: String,
}

/// Whose word an opened file is: a package's kind, or the mismatch report a summary cited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewKind {
    Docs,
    Client,
    Code,
    Report,
}

impl From<PackageKind> for ViewKind {
    fn from(kind: PackageKind) -> Self {
        match kind {
            PackageKind::Docs => Self::Docs,
            PackageKind::Client => Self::Client,
            PackageKind::Code => Self::Code,
        }
    }
}

/// A catalog file with the package it goes to the notebook in.
#[derive(Clone)]
struct CatalogFile {
    package: String,
    path: String,
}

/// A file of `package` read as the notebook got it, with the byte range of a cited fragment; for
/// a PDF, `file_text` is the text of `page` alone.
pub(crate) struct Found {
    pub path: String,
    pub page: Option<u32>,
    pub file_text: String,
    pub start: usize,
    pub end: usize,
}

impl Found {
    /// First and last line of the fragment, 1-based; `end` is exclusive and never a line break,
    /// since a fragment ends on a letter, a digit or a link's closing parenthesis.
    pub(crate) fn lines(&self) -> (usize, usize) {
        line_span(&self.file_text, self.start, self.end)
    }
}

fn line_span(text: &str, start: usize, end: usize) -> (usize, usize) {
    let line_at = |at: usize| text[..at].matches('\n').count() + 1;
    (line_at(start), line_at(end))
}

/// First and last line, 1-based, of the fragment of a Markdown `text` outside the catalog, such as
/// a mismatch report, that holds `cited`, found as in a package's Markdown file.
pub(crate) fn quoted_lines_in_markdown(text: &str, cited: &str) -> Option<(usize, usize)> {
    let (start, end) = locate(text, true, cited)?;
    Some(line_span(text, start, end))
}

/// Every file of every ready package, the way a sync would compose them now; composed once and
/// searched for as many citations as needed. The PDFs' pages are kept from composing: reading a
/// PDF takes a child process each time.
pub(crate) struct Catalog<'a> {
    root: &'a Path,
    files: Vec<CatalogFile>,
    pdf_pages: BTreeMap<String, Vec<Page>>,
    typed: Option<Typed<'a>>,
}

/// The text of a file as it is typed in the window, read instead of what lies on disk.
struct Typed<'a> {
    path: &'a str,
    text: &'a str,
    redacted: OnceCell<Rc<Redacted>>,
}

/// The package named for the files of `Catalog::listed`: which one sends a file is told only by
/// composing them.
const NOT_COMPOSED: &str = "";

impl<'a> Catalog<'a> {
    /// The project's files by their places and marks alone. Composing reads every one of them, too
    /// long to wait for while a text is typed; here a file is read only when it is looked into, and
    /// of the PDFs `pdfs` alone.
    pub(crate) fn listed(root: &'a Path, pdfs: &[&str]) -> Result<Self, SyncError> {
        project_key(root)?;
        let files = packaged_files(root)
            .into_iter()
            .map(|path| CatalogFile {
                package: NOT_COMPOSED.to_string(),
                path,
            })
            .collect();
        let deadline = Instant::now() + DEFAULT_MAX_PDF_READING;
        let pdf_pages = pdfs
            .iter()
            .filter_map(|pdf| Some((pdf.to_string(), read_pdf_once(root, pdf, deadline).ok()?)))
            .collect();
        Ok(Self {
            root,
            files,
            pdf_pages,
            typed: None,
        })
    }

    pub(crate) fn with_typed(self, path: &'a str, text: &'a str) -> Self {
        let redacted = OnceCell::new();
        Self {
            typed: Some(Typed {
                path,
                text,
                redacted,
            }),
            ..self
        }
    }

    /// Whether the window opens the file at `path`, once it can be read.
    pub(crate) fn holds(&self, path: &str) -> bool {
        self.file(path).is_ok()
    }

    pub(crate) fn load(root: &'a Path) -> Result<Self, SyncError> {
        project_key(root)?;
        let no_commit = |_: &[String]| String::new();
        let (outcomes, pdf_pages) = compose_with_pdf_pages(&BuildContext {
            repo: root,
            project: "",
            built_at: DateTime::UNIX_EPOCH.fixed_offset(),
            max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
            max_pdf_reading: DEFAULT_MAX_PDF_READING,
            commit_label: &no_commit,
        });
        let files = outcomes
            .into_iter()
            .filter_map(|outcome| match outcome {
                PackageOutcome::Ready(package) => Some(package),
                _ => None,
            })
            .flat_map(|package| {
                let name = package.name;
                package
                    .document_files
                    .into_iter()
                    .map(move |path| CatalogFile {
                        package: name.clone(),
                        path,
                    })
            })
            .collect();
        Ok(Self {
            root,
            files,
            pdf_pages,
            typed: None,
        })
    }

    /// The file of `package` that holds `cited_text`; a PDF is searched page by page, as the
    /// notebook got it. The notebook quotes a package as composed, file separators included, so
    /// a quote found nowhere whole is cut at them: the text after a separator is looked for in
    /// the file (and page) it names, the text before the first one in every file, longest part
    /// first; a part too short to tell one file from another is not looked for.
    pub(crate) fn find(&self, package: &str, cited_text: &str) -> Result<Option<Found>, SyncError> {
        self.find_within(package, None, cited_text, &Hint::default())
    }

    /// As `find`, told what the text with the footnote says, `about`: a quote of several files
    /// leads to the one that text quotes or names.
    pub(crate) fn find_about(
        &self,
        package: &str,
        cited_text: &str,
        about: &str,
    ) -> Result<Option<Found>, SyncError> {
        let hint = Hint { about, page: None };
        self.find_within(package, None, cited_text, &hint)
    }

    /// As `find`, within the file of `package` at `path` alone, on its `page` first.
    pub(crate) fn find_in_file(
        &self,
        package: &str,
        path: &str,
        page: Option<u32>,
        cited_text: &str,
    ) -> Result<Option<Found>, SyncError> {
        self.find_within(package, Some(path), cited_text, &Hint { about: "", page })
    }

    /// The package that sends the file at `path` to the notebook now, whatever part of it the
    /// file went in before.
    pub(crate) fn package_of(&self, path: &str) -> Option<&str> {
        self.files
            .iter()
            .find(|file| file.path == path)
            .map(|file| file.package.as_str())
    }

    /// Where the place stands now, in whatever package sends its file; `None` when it cannot be
    /// told.
    pub(crate) fn place_now(&self, place: &Place) -> Option<Found> {
        let package = self.package_of(&place.path)?;
        self.find_place(package, place).ok().flatten()
    }

    /// Where the place of a mismatch report stands now, in the file of `package` it names: on its own
    /// page of a PDF if the quote is still there, and of several occurrences the one nearest to its
    /// saved line. `None` when the file holds the quote no longer.
    pub(crate) fn find_place(
        &self,
        package: &str,
        place: &Place,
    ) -> Result<Option<Found>, SyncError> {
        let Some(file) = self.files_of(package).find(|file| file.path == place.path) else {
            return Ok(None);
        };
        let mut pieces = self.read(file)?;
        pieces.sort_by_key(|piece| piece.page != place.page);
        for piece in pieces {
            let spans = occurrences(piece.searched(), piece.markdown, &place.cited_text);
            let nearest = spans.into_iter().min_by_key(|&(start, end)| {
                line_span(piece.searched(), start, end)
                    .0
                    .abs_diff(place.line_from)
            });
            if let Some((start, end)) = nearest {
                return Ok(Some(piece.found(&file.path, start..end)));
            }
        }
        self.find_in_file(package, &place.path, place.page, &place.cited_text)
    }

    /// The file at `path` as the window shows it, whole or its PDF page `page` alone.
    pub(crate) fn shown(&self, path: &str, page: Option<u32>) -> Result<Shown, SyncError> {
        let file = self.file(path)?;
        if let Some(typed) = self.typed.as_ref().filter(|typed| typed.path == path) {
            return Ok(Shown {
                pieces: vec![(None, 0..typed.text.len())],
                text: typed.text.to_string(),
            });
        }
        let mut pieces = self.read(&file)?;
        if page.is_none() {
            return Ok(joined(pieces));
        }
        pieces.retain(|piece| piece.page == page);
        let piece = pieces
            .pop()
            .ok_or_else(|| SyncError::NotInNotebook(path.to_string()))?;
        Ok(Shown {
            pieces: vec![(piece.page, 0..piece.text.len())],
            text: piece.text,
        })
    }

    /// The file at `path` that a package sends, or a Markdown document that waits for its layer.
    fn file(&self, path: &str) -> Result<CatalogFile, SyncError> {
        if let Some(file) = self.files.iter().find(|file| file.path == path) {
            return Ok(file.clone());
        }
        if is_markdown(path) && layers::waits_for_mark(self.root, path) {
            return Ok(CatalogFile {
                package: TECH_DOCS_PACKAGE_NAME.to_string(),
                path: path.to_string(),
            });
        }
        Err(SyncError::NotInNotebook(path.to_string()))
    }

    fn find_within(
        &self,
        package: &str,
        only: Option<&str>,
        cited_text: &str,
        hint: &Hint,
    ) -> Result<Option<Found>, SyncError> {
        let whole = QuotedPart {
            path: None,
            page: None,
            text: cited_text,
        };
        if let Some(found) = self.find_part(package, only, &whole)? {
            return Ok(Some(found));
        }
        let mut best: Option<((bool, usize, usize), Found)> = None;
        for part in quoted_parts(cited_text) {
            let weight = letters_and_digits(part.text).0.len();
            if weight < MIN_PART_CHARS {
                continue;
            }
            let Some(found) = self.find_part(package, only, &part)? else {
                continue;
            };
            let on_page = hint.page.is_some() && found.page == hint.page;
            let rank = (on_page, hint.telling(part.text, &found.path), weight);
            if best.as_ref().is_none_or(|(most, _)| rank > *most) {
                best = Some((rank, found));
            }
        }
        Ok(best.map(|(_, found)| found))
    }

    /// The first file of `package`, in catalog order, that holds `part` as it is, else with the
    /// numbers of its lists left out, within the file and page
    /// its separator names, if any, and the file at `only`, if given; paths named by a separator
    /// compare by letters and digits, as quotes do.
    fn find_part(
        &self,
        package: &str,
        only: Option<&str>,
        part: &QuotedPart,
    ) -> Result<Option<Found>, SyncError> {
        let wanted = part.path.map(|path| letters_and_digits(path).0);
        let named = |file: &&CatalogFile| {
            only.is_none_or(|only| file.path == only)
                && wanted
                    .as_ref()
                    .is_none_or(|wanted| letters_and_digits(&file.path).0 == *wanted)
        };
        let mut pieces: Vec<(&CatalogFile, Piece)> = Vec::new();
        for file in self.files_of(package).filter(named) {
            for piece in self.read(file)? {
                if part.page.is_some_and(|page| piece.page != Some(page)) {
                    continue;
                }
                if let Some((start, end)) =
                    locate_as_is(piece.searched(), piece.markdown, part.text)
                {
                    return Ok(Some(piece.found(&file.path, start..end)));
                }
                pieces.push((file, piece));
            }
        }
        for (file, piece) in pieces.into_iter().filter(|(_, piece)| piece.markdown) {
            if let Some((start, end)) = locate_in_lists(piece.searched(), part.text) {
                return Ok(Some(piece.found(&file.path, start..end)));
            }
        }
        Ok(None)
    }

    fn files_of<'s>(&'s self, package: &'s str) -> impl Iterator<Item = &'s CatalogFile> {
        self.files
            .iter()
            .filter(move |file| file.package == package)
    }

    /// The file's text as one unnumbered piece, or a PDF's pages, as composed, with their numbers.
    fn read(&self, file: &CatalogFile) -> Result<Vec<Piece>, SyncError> {
        let not_in_notebook = || SyncError::NotInNotebook(file.path.clone());
        if is_pdf(&file.path) {
            let pages = self.pdf_pages.get(&file.path).ok_or_else(not_in_notebook)?;
            return Ok(pages
                .iter()
                .map(|page| Piece {
                    page: Some(page.number),
                    text: page.text.clone(),
                    markdown: false,
                    redacted: None,
                })
                .collect());
        }
        let (text, redacted) = match &self.typed {
            Some(typed) if typed.path == file.path => {
                let redact = || Rc::new(redact_keeping_lines(typed.text));
                let redacted = typed.redacted.get_or_init(redact);
                (typed.text.to_string(), Some(Rc::clone(redacted)))
            }
            _ => {
                let read = read_document(self.root, &file.path);
                (read.map_err(|_| not_in_notebook())?, None)
            }
        };
        Ok(vec![Piece {
            page: None,
            text,
            markdown: is_markdown(&file.path),
            redacted,
        }])
    }
}

/// A file's text as the window shows it, and the byte range of each piece in it: the whole of a
/// text file, or each shown page of a PDF by its number.
pub(crate) struct Shown {
    pub text: String,
    pieces: Vec<(Option<u32>, Range<usize>)>,
}

impl Shown {
    /// Byte range of the found fragment in the shown text; `None` when it stands on a page not
    /// shown, or the file has changed since it was read for `text`.
    pub(crate) fn range_of(&self, found: &Found) -> Option<Range<usize>> {
        let (_, piece) = self.pieces.iter().find(|(page, piece)| {
            *page == found.page && self.text[piece.clone()] == found.file_text
        })?;
        Some(piece.start + found.start..piece.start + found.end)
    }
}

/// Text searched for a citation as one unit: a whole text file, or one page of a PDF. A text typed
/// in the window is shown with its secrets and searched without them, as the notebook quotes it.
struct Piece {
    page: Option<u32>,
    text: String,
    markdown: bool,
    redacted: Option<Rc<Redacted>>,
}

impl Piece {
    fn searched(&self) -> &str {
        match &self.redacted {
            Some(redacted) => &redacted.text,
            None => &self.text,
        }
    }

    /// The fragment at `range` of the searched text, placed in the text as shown.
    fn found(self, path: &str, range: Range<usize>) -> Found {
        let Range { start, end } = match &self.redacted {
            Some(redacted) => redacted.origin_of(range),
            None => range,
        };
        Found {
            path: path.to_string(),
            page: self.page,
            file_text: self.text,
            start,
            end,
        }
    }
}

/// An inline link or image of a Markdown text on one line: a badge, `[![caption](image)](address)`,
/// tried first so that its outer link is not cut after the image, then `[text](address)` or
/// `![caption](address)`.
static MARKDOWN_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[!\[[^\]\n]*\](\([^)\n]*\))\](\([^)\n]*\))|!?\[[^\]\n]*\](\([^)\n]*\))")
        .expect("valid link pattern")
});

/// Byte ranges of a Markdown link in its text: the whole link, and its addresses in parentheses,
/// in order; a badge has two.
struct Link {
    whole: Range<usize>,
    addresses: Vec<Range<usize>>,
}

fn markdown_links(text: &str) -> Vec<Link> {
    MARKDOWN_LINK
        .captures_iter(text)
        .map(|link| Link {
            whole: link.get(0).expect("a match has its whole").range(),
            addresses: link
                .iter()
                .skip(1)
                .flatten()
                .map(|address| address.range())
                .collect(),
        })
        .collect()
}

/// A stretch of a quote between the composer's file separators, with the file and PDF page the
/// separator before it names; the stretch before the first separator names none.
struct QuotedPart<'q> {
    path: Option<&'q str>,
    page: Option<u32>,
    text: &'q str,
}

/// What tells which file a quote of several speaks of: the text with its footnote, and the PDF
/// page it was led to before.
#[derive(Default)]
struct Hint<'h> {
    about: &'h str,
    page: Option<u32>,
}

impl Hint<'_> {
    /// How many characters of `about` speak of the part `quoted` of the file at `path`: its words
    /// quoted there and the file's name, a longer piece of its path telling more.
    fn telling(&self, quoted: &str, path: &str) -> usize {
        let (quoted, _) = letters_and_digits(quoted);
        let words = EXCERPT
            .captures_iter(self.about)
            .filter_map(|excerpt| excerpt.iter().skip(1).flatten().next())
            .map(|excerpt| letters_and_digits(excerpt.as_str()).0)
            .filter(|excerpt| {
                excerpt.len() >= MIN_EXCERPT_CHARS && find(&quoted, excerpt, 0).is_some()
            })
            .map(|excerpt| excerpt.len());
        let names = self
            .about
            .split(|ch: char| !(ch.is_alphanumeric() || "._-/\\".contains(ch)))
            .map(|name| name.trim_matches('.').replace('\\', "/"))
            .filter(|name| {
                name.contains('.') && (path == name || path.ends_with(&format!("/{name}")))
            })
            .map(|name| name.chars().count());
        words.chain(names).sum()
    }
}

/// What a text quotes word for word: inline code and words in quotes.
static EXCERPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"`([^`\n]+)`|«([^»\n]+)»|“([^”\n]+)”").expect("valid excerpt pattern")
});

/// An excerpt with fewer letters and digits than this, such as `0.15`, may stand in any file.
const MIN_EXCERPT_CHARS: usize = 8;

/// Whether the quote runs over the start of a file, so one fragment of the notebook may lead to
/// different files.
pub(crate) fn names_a_file(cited_text: &str) -> bool {
    FILE_SEPARATOR.is_match(cited_text)
}

/// The composer's file separator, with the path and, before a PDF page, its number.
static FILE_SEPARATOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"{}(.+?)(?:{}(\d{{1,9}}))?{}",
        regex::escape(SEPARATOR_OPEN),
        regex::escape(SEPARATOR_PAGE),
        regex::escape(SEPARATOR_CLOSE),
    ))
    .expect("valid separator pattern")
});

/// A part of a quote with fewer letters and digits than this, such as the closing brace of the
/// file before a separator, could be found in almost any file and names none.
const MIN_PART_CHARS: usize = ANCHOR_CHARS / 2;

/// The end of the header a package opens with, which stands in no file: in a package of one file
/// no separator parts them.
static PACKAGE_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)\A.{0,300}?дата сборки:\s*\d{4}-\d\d-\d\d \d\d:\d\d [+-]\d\d:\d\d")
        .expect("valid header pattern")
});

fn quoted_parts(cited_text: &str) -> Vec<QuotedPart<'_>> {
    let mut parts = Vec::new();
    let mut named: (Option<&str>, Option<u32>) = (None, None);
    let mut from = PACKAGE_HEADER
        .find(cited_text)
        .map_or(0, |header| header.end());
    for separator in FILE_SEPARATOR.captures_iter(cited_text) {
        let whole = separator.get(0).expect("a match has its whole");
        if whole.start() < from {
            continue;
        }
        parts.push(QuotedPart {
            path: named.0,
            page: named.1,
            text: &cited_text[from..whole.start()],
        });
        named = (
            separator.get(1).map(|path| path.as_str()),
            separator.get(2).and_then(|page| page.as_str().parse().ok()),
        );
        from = whole.end();
    }
    parts.push(QuotedPart {
        path: named.0,
        page: named.1,
        text: &cited_text[from..],
    });
    parts
}

/// Opens a file of the packages, or a Markdown document that waits for its layer, such as one just
/// drafted: it goes to no package yet, but it is the project's.
pub fn open_file(root: &Path, path: &str) -> Result<DocumentView, SyncError> {
    let catalog = Catalog::load(root)?;
    let file = catalog.file(path)?;
    Ok(unmarked(&file, catalog.read(&file)?))
}

/// Opens the file of `package` that holds `cited_text`, marked; when none does any longer, the
/// package's first file unmarked.
pub fn open_citation(
    root: &Path,
    package: &str,
    cited_text: &str,
) -> Result<DocumentView, SyncError> {
    citation_view(&Catalog::load(root)?, package, cited_text)
}

fn citation_view(
    catalog: &Catalog,
    package: &str,
    cited_text: &str,
) -> Result<DocumentView, SyncError> {
    if let Some(found) = catalog.find(package, cited_text)? {
        return Ok(marked(package, found));
    }
    let file = catalog
        .files_of(package)
        .next()
        .ok_or_else(|| SyncError::NotInNotebook(package.to_string()))?;
    Ok(unmarked(file, catalog.read(file)?))
}

/// As `open_citation`, in the file at `path`, on `page` of a PDF, the footnote was led to when its
/// answer came; when it holds the quote no longer, wherever the package does.
pub fn open_citation_at(
    root: &Path,
    package: &str,
    path: &str,
    page: Option<u32>,
    cited_text: &str,
) -> Result<DocumentView, SyncError> {
    let catalog = Catalog::load(root)?;
    match catalog.find_in_file(package, path, page, cited_text)? {
        Some(found) => Ok(marked(package, found)),
        None => citation_view(&catalog, package, cited_text),
    }
}

/// Opens the file the place of a mismatch names, its quote marked where it stands now, in whatever
/// package sends the file; the same file unmarked when it holds the quote no longer.
pub fn open_place(root: &Path, place: &Place) -> Result<DocumentView, SyncError> {
    let catalog = Catalog::load(root)?;
    let file = catalog.file(&place.path)?;
    if let Some(found) = catalog.place_now(place) {
        return Ok(marked(&file.package, found));
    }
    Ok(unmarked(&file, catalog.read(&file)?))
}

fn marked(package: &str, found: Found) -> DocumentView {
    DocumentView {
        path: found.path,
        kind: PackageKind::of(package).into(),
        page: found.page,
        before: found.file_text[..found.start].to_string(),
        marked: Some(found.file_text[found.start..found.end].to_string()),
        after: found.file_text[found.end..].to_string(),
    }
}

/// The mismatch report at `path` holding `text`, with the fragment that holds `cited` marked, found
/// as in a package's Markdown file; the whole text unmarked when it holds it nowhere.
pub(crate) fn report_view(path: &str, text: String, cited: &str) -> DocumentView {
    let (before, marked, after) = match locate(&text, true, cited) {
        Some((start, end)) => (
            text[..start].to_string(),
            Some(text[start..end].to_string()),
            text[end..].to_string(),
        ),
        None => (text, None, String::new()),
    };
    DocumentView {
        path: path.to_string(),
        kind: ViewKind::Report,
        page: None,
        before,
        marked,
        after,
    }
}

/// The pieces of a file as one text; a PDF page by page, each page under its number.
fn joined(pieces: Vec<Piece>) -> Shown {
    let mut text = String::new();
    let mut ranges = Vec::new();
    for piece in pieces {
        if !ranges.is_empty() {
            text.push('\n');
        }
        if let Some(number) = piece.page {
            text.push_str(&format!("=== стр. {number} ===\n\n"));
        }
        let start = text.len();
        text.push_str(&piece.text);
        ranges.push((piece.page, start..text.len()));
        if piece.page.is_some() {
            text.push('\n');
        }
    }
    Shown {
        text,
        pieces: ranges,
    }
}

/// The whole file, nothing marked.
fn unmarked(file: &CatalogFile, pieces: Vec<Piece>) -> DocumentView {
    DocumentView {
        kind: PackageKind::of(&file.package).into(),
        page: None,
        path: file.path.clone(),
        before: joined(pieces).text,
        marked: None,
        after: String::new(),
    }
}

/// A phrase that repeats more often is no quote worth telling apart.
const MOST_OCCURRENCES: usize = 100;

/// Every fragment of `text` that `locate` finds, from the first on, none overlapping another.
fn occurrences(text: &str, markdown: bool, cited: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some((start, end)) = locate(&text[from..], markdown, cited) {
        found.push((from + start, from + end));
        from += end;
        if found.len() == MOST_OCCURRENCES {
            break;
        }
    }
    found
}

/// Byte range in `text` of the fragment whose letters and digits are those of `cited`, as it is or
/// with the numbers of its lists left out.
fn locate(text: &str, markdown: bool, cited: &str) -> Option<(usize, usize)> {
    locate_as_is(text, markdown, cited)
        .or_else(|| markdown.then(|| locate_in_lists(text, cited)).flatten())
}

/// Markdown not found by its letters and digits is searched again with link addresses skipped,
/// since the notebook quotes a link by its text; a link the fragment cuts is taken whole.
fn locate_as_is(text: &str, markdown: bool, cited: &str) -> Option<(usize, usize)> {
    let (haystack, spans) = letters_and_digits(text);
    let found = matched(&haystack, &spans, cited);
    if !markdown {
        return found;
    }
    let links = markdown_links(text);
    let (start, end) = found.or_else(|| matched_outside(text, &addresses(&links), cited))?;
    Some(widened(start, end, &links))
}

/// In Markdown with link addresses and the numbers of its lists skipped: the notebook leaves both
/// out of a quote.
fn locate_in_lists(text: &str, cited: &str) -> Option<(usize, usize)> {
    let links = markdown_links(text);
    let mut skipped = addresses(&links);
    let addressed = skipped.len();
    skipped.extend(list_numbers(text));
    if skipped.len() == addressed {
        return None;
    }
    skipped.sort_by_key(|range| range.start);
    let (start, end) = matched_outside(text, &skipped, cited)?;
    Some(widened(start, end, &links))
}

fn addresses(links: &[Link]) -> Vec<Range<usize>> {
    links
        .iter()
        .flat_map(|link| link.addresses.iter().cloned())
        .collect()
}

fn matched_outside(text: &str, skipped: &[Range<usize>], cited: &str) -> Option<(usize, usize)> {
    let (haystack, spans) = letters_and_digits_outside(text, skipped);
    matched(&haystack, &spans, cited)
}

/// The number a Markdown list item starts with, `1.` or `1)`.
static LIST_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[ \t>]*(\d{1,9})[.)][ \t]").expect("valid list number pattern")
});

fn list_numbers(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    LIST_NUMBER
        .captures_iter(text)
        .map(|item| item.get(1).expect("a match has its number").range())
}

/// The fragment's start widened back to the link it starts in, and its end on to the end of
/// the link it ends in.
fn widened(mut start: usize, mut end: usize, links: &[Link]) -> (usize, usize) {
    for link in links {
        if link.whole.contains(&start) {
            start = link.whole.start;
        }
        if link.whole.start < end && end < link.whole.end {
            end = link.whole.end;
        }
    }
    (start, end)
}

/// Byte range of `cited` in the text projected to `haystack`, whole or by its start and end.
fn matched(haystack: &[char], spans: &[(usize, usize)], cited: &str) -> Option<(usize, usize)> {
    let (needle, _) = letters_and_digits(cited);
    if needle.is_empty() {
        return None;
    }
    if let Some(at) = find(haystack, &needle, 0) {
        return Some((spans[at].0, spans[at + needle.len() - 1].1));
    }
    if needle.len() <= ANCHOR_CHARS * 2 {
        return None;
    }
    let head = &needle[..ANCHOR_CHARS];
    let tail = &needle[needle.len() - ANCHOR_CHARS..];
    let start = find(haystack, head, 0)?;
    let tail_at = find(haystack, tail, start + ANCHOR_CHARS)?;
    Some((spans[start].0, spans[tail_at + ANCHOR_CHARS - 1].1))
}

/// Lowercased letters and digits of `text`, each with its byte span in `text`.
fn letters_and_digits(text: &str) -> (Vec<char>, Vec<(usize, usize)>) {
    letters_and_digits_outside(text, &[])
}

/// Letters and digits of `text` as `letters_and_digits`, leaving out those inside `skipped`,
/// byte ranges in order.
fn letters_and_digits_outside(
    text: &str,
    skipped: &[Range<usize>],
) -> (Vec<char>, Vec<(usize, usize)>) {
    let mut skipped = skipped.iter().peekable();
    let mut letters = Vec::new();
    let mut spans = Vec::new();
    for (at, ch) in text.char_indices() {
        while skipped.next_if(|range| range.end <= at).is_some() {}
        let is_skipped = skipped.peek().is_some_and(|range| range.contains(&at));
        if ch.is_alphanumeric() && !is_skipped {
            letters.push(ch.to_lowercase().next().unwrap_or(ch));
            spans.push((at, at + ch.len_utf8()));
        }
    }
    (letters, spans)
}

fn find(haystack: &[char], needle: &[char], from: usize) -> Option<usize> {
    if from >= haystack.len() || needle.len() > haystack.len() - from {
        return None;
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| at + from)
}
