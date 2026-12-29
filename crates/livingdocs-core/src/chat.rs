//! Chat: asks the project's notebook and ties every citation to the package build it came from.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::citing;
use crate::document::{self, Catalog};
use crate::manifest::{FileManifestStore, Manifest};
use crate::mismatches::{CitedLines, Decided, standing_on};
use crate::package::{PackageKind, may_hold_pdfs};
use crate::provider::{NotebookProvider, Reference, SourceId};
use crate::report_files;
use crate::sync::{SyncError, lost_notebook, project_key, synced_notebook};

/// `sources` are the answer's footnotes grouped by the file they lead to, numbered as the
/// footnotes of `answer` and of `citations` now are; `mismatches` are those of the latest report
/// with a place among the lines the answer stands on; both empty for a summary. `not_kept` tells
/// why the chat could not be written with the answer, which the person then sees here only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ChatAnswer {
    pub answer: String,
    pub citations: Vec<Citation>,
    pub sources: Vec<AnswerSource>,
    pub mismatches: Vec<Decided>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_kept: Option<String>,
}

/// One file an answer stands on, numbered 1…n in order of first appearance: `path` and `lines`
/// where the quotes were found in the project, `path` `None` for footnotes that lead to no file,
/// grouped then by their package. `footnotes` are the notebook's own numbers it gathers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnswerSource {
    pub number: u32,
    pub path: Option<String>,
    pub package: Option<String>,
    pub kind: Option<PackageKind>,
    pub lines: Vec<CitedLineSpan>,
    pub footnotes: Vec<u32>,
}

/// `package`, `kind`, `commit` and `built_at` are `None` for a source the manifest does not know;
/// `page` is set only when the quote is found on a page of a client PDF; `report` only for a
/// summary's citation of the discussion materials, and is left out of the JSON otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Citation {
    pub number: u32,
    pub package: Option<String>,
    pub kind: Option<PackageKind>,
    pub commit: Option<String>,
    pub built_at: Option<String>,
    pub cited_text: String,
    pub page: Option<CitedPage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<CitedReport>,
}

/// The PDF and its 1-based page a citation quotes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitedPage {
    pub path: String,
    pub page: u32,
}

/// The mismatch report's Markdown file a citation of the discussion materials quotes, relative to
/// the project, with the lines of the quote; `lines` is `None` when the file does not hold it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitedReport {
    pub path: String,
    pub lines: Option<CitedLineSpan>,
}

/// First and last line, 1-based and inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitedLineSpan {
    pub from: usize,
    pub to: usize,
}

/// The source of the discussion materials holding the latest mismatch report, and that report's
/// Markdown file, relative to the project.
pub(crate) struct ReportMaterials {
    pub source: SourceId,
    pub path: String,
}

/// Asked by the sources of the project's packages alone: neither the discussion materials nor
/// sources a person added in the web version. Commit and date come from the manifest, not from
/// `cited_text`: the package header is quoted only when a citation happens to start at the top
/// of the source.
pub fn ask_project(
    root: &Path,
    question: &str,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
) -> Result<ChatAnswer, SyncError> {
    ask_project_with(root, question, None, provider, store)
}

/// As `ask_project`, with the discussion materials holding the report among the sources when
/// given. A citation of them leads to the report's file, read once for all of them; a file that
/// cannot be read leaves them without lines, never the answer without citations.
pub(crate) fn ask_project_with(
    root: &Path,
    question: &str,
    report: Option<ReportMaterials>,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
) -> Result<ChatAnswer, SyncError> {
    let manifest = store.load(&project_key(root)?)?;
    let notebook = synced_notebook(&manifest)?;
    let mut sources = package_sources(&manifest);
    sources.extend(report.as_ref().map(|report| report.source.clone()));
    let answer = provider
        .ask(notebook, question, &sources)
        .map_err(|error| lost_notebook(error, &manifest, provider))?;
    let on_report = |reference: &Reference| {
        report
            .as_ref()
            .filter(|report| report.source == reference.source_id)
    };
    let report_text = answer
        .references
        .iter()
        .find_map(on_report)
        .and_then(|report| report_files::report_markdown(root, &report.path).ok());
    let citations = answer
        .references
        .iter()
        .map(|reference| match on_report(reference) {
            Some(report) => cite_report(report, report_text.as_deref(), reference),
            None => cite(&manifest, reference),
        })
        .collect();
    Ok(ChatAnswer {
        citations: with_pdf_pages(root, citations, &answer.text),
        answer: answer.text,
        sources: Vec::new(),
        mismatches: Vec::new(),
        not_kept: None,
    })
}

/// The answer with its footnotes grouped by the file they lead to (ADR 0005's matching of a quote
/// with its package): the files numbered 1…n in order of their first footnote in the text, then of
/// the citations the text does not mark; the text's footnotes and the citations renumbered so. A
/// footnote whose quote leads to no file joins the others of its package, or stands alone for a
/// source outside the project. Footnotes are found once, as the answer comes, and never again, and
/// so are the mismatches on the lines they lead to.
pub(crate) fn with_sources(root: &Path, mut answer: ChatAnswer) -> ChatAnswer {
    if answer.citations.is_empty() {
        return answer;
    }
    let catalog = answer
        .citations
        .iter()
        .any(|citation| citation.package.is_some())
        .then(|| Catalog::load(root).ok())
        .flatten();
    let last = answer
        .citations
        .iter()
        .map(|citation| citation.number)
        .max()
        .unwrap_or(0);
    let mut order = citing::prose_footnotes(&answer.answer, last);
    for citation in &answer.citations {
        if !order.contains(&citation.number) {
            order.push(citation.number);
        }
    }
    let mut sources: Vec<AnswerSource> = Vec::new();
    let mut renumber: BTreeMap<u32, u32> = BTreeMap::new();
    let mut cited: Vec<CitedLines> = Vec::new();
    for footnote in order {
        let Some(citation) = answer.citations.iter().find(|c| c.number == footnote) else {
            continue;
        };
        let found = match (&catalog, citation.package.as_deref()) {
            (Some(catalog), Some(package)) => {
                let about = citing::lines_with(&answer.answer, footnote, last);
                catalog
                    .find_about(package, &citation.cited_text, &about)
                    .ok()
                    .flatten()
            }
            _ => None,
        };
        let path = found.as_ref().map(|found| found.path.clone());
        let same = |source: &AnswerSource| match &path {
            Some(path) => source.path.as_ref() == Some(path),
            None => {
                source.path.is_none()
                    && citation.package.is_some()
                    && source.package == citation.package
            }
        };
        let index = match sources.iter().position(same) {
            Some(index) => index,
            None => {
                sources.push(AnswerSource {
                    number: sources.len() as u32 + 1,
                    path,
                    package: citation.package.clone(),
                    kind: citation.kind,
                    lines: Vec::new(),
                    footnotes: Vec::new(),
                });
                sources.len() - 1
            }
        };
        let source = &mut sources[index];
        source.footnotes.push(footnote);
        if let Some(found) = found {
            let (from, to) = found.lines();
            let span = CitedLineSpan { from, to };
            if !source.lines.contains(&span) {
                source.lines.push(span);
            }
            cited.push(CitedLines {
                path: found.path,
                page: found.page,
                from,
                to,
            });
        }
        renumber.insert(footnote, source.number);
    }
    answer.answer = citing::renumbered(&answer.answer, last, |number| {
        renumber.get(&number).copied()
    });
    for citation in &mut answer.citations {
        citation.number = renumber[&citation.number];
    }
    answer.sources = sources;
    if let Some(catalog) = catalog.filter(|_| !cited.is_empty()) {
        answer.mismatches = standing_on(root, &catalog, &cited);
    }
    answer
}

/// The sources of the project's packages, as the manifest has them: a question narrowed to them
/// leaves out the discussion materials and sources a person added in the web version.
pub(crate) fn package_sources(manifest: &Manifest) -> Vec<SourceId> {
    manifest
        .packages
        .values()
        .map(|entry| entry.source_id.clone())
        .collect()
}

/// Composes the catalog only when the answer cites a package that may hold PDFs; a quote that
/// cannot be found leaves the citation without a page, never the answer without citations.
/// The page is of the file the footnote's line in `answer` speaks of, as its source is.
fn with_pdf_pages(root: &Path, mut citations: Vec<Citation>, answer: &str) -> Vec<Citation> {
    let maybe_of_pdf = |citation: &Citation| citation.package.as_deref().is_some_and(may_hold_pdfs);
    if !citations.iter().any(maybe_of_pdf) {
        return citations;
    }
    let Ok(catalog) = Catalog::load(root) else {
        return citations;
    };
    let last = citations.iter().map(|c| c.number).max().unwrap_or(0);
    for citation in citations
        .iter_mut()
        .filter(|citation| maybe_of_pdf(citation))
    {
        let Some(package) = citation.package.as_deref() else {
            continue;
        };
        let about = citing::lines_with(answer, citation.number, last);
        let found = catalog
            .find_about(package, &citation.cited_text, &about)
            .ok()
            .flatten();
        citation.page = found.and_then(|found| {
            Some(CitedPage {
                page: found.page?,
                path: found.path,
            })
        });
    }
    citations
}

fn cite(manifest: &Manifest, reference: &Reference) -> Citation {
    let package = manifest
        .packages
        .iter()
        .find(|(_, entry)| entry.source_id == reference.source_id);
    Citation {
        number: reference.number,
        package: package.map(|(name, _)| name.clone()),
        kind: package.map(|(name, _)| PackageKind::of(name)),
        commit: package.and_then(|(_, entry)| entry.commit.clone()),
        built_at: package.and_then(|(_, entry)| entry.built_at.clone()),
        cited_text: reference.cited_text.clone(),
        page: None,
        report: None,
    }
}

/// A citation of the materials, led to the report's file and to the lines of `text`, the file's
/// text, that hold the quote; without lines when they hold it nowhere.
fn cite_report(report: &ReportMaterials, text: Option<&str>, reference: &Reference) -> Citation {
    let lines = text
        .and_then(|text| document::quoted_lines_in_markdown(text, &reference.cited_text))
        .map(|(from, to)| CitedLineSpan { from, to });
    Citation {
        number: reference.number,
        package: None,
        kind: None,
        commit: None,
        built_at: None,
        cited_text: reference.cited_text.clone(),
        page: None,
        report: Some(CitedReport {
            path: report.path.clone(),
            lines,
        }),
    }
}
