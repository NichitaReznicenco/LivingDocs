//! Chat: asks the project's notebook and ties every citation to the package build it came from.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::document::{self, Catalog};
use crate::manifest::{FileManifestStore, Manifest};
use crate::package::PackageKind;
use crate::provider::{NotebookProvider, Reference, SourceId};
use crate::report_files;
use crate::sync::{SyncError, lost_notebook, project_key, synced_notebook};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ChatAnswer {
    pub answer: String,
    pub citations: Vec<Citation>,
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
        answer: answer.text,
        citations: with_pdf_pages(root, citations),
    })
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

/// Composes the catalog only when the answer cites the client's documentation, the one package
/// with PDFs; a quote that cannot be found leaves the citation without a page, never the answer
/// without citations.
fn with_pdf_pages(root: &Path, mut citations: Vec<Citation>) -> Vec<Citation> {
    let of_client = |citation: &Citation| citation.kind == Some(PackageKind::Client);
    if !citations.iter().any(of_client) {
        return citations;
    }
    let Ok(catalog) = Catalog::load(root) else {
        return citations;
    };
    for citation in citations.iter_mut().filter(|citation| of_client(citation)) {
        let Some(package) = citation.package.as_deref() else {
            continue;
        };
        let found = catalog.find(package, &citation.cited_text).ok().flatten();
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
