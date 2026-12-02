//! Chat: asks the project's notebook and ties every citation to the package build it came from.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::document::Catalog;
use crate::manifest::{FileManifestStore, Manifest};
use crate::package::PackageKind;
use crate::provider::{NotebookProvider, Reference, SourceId};
use crate::sync::{SyncError, lost_notebook, project_key, synced_notebook};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ChatAnswer {
    pub answer: String,
    pub citations: Vec<Citation>,
}

/// `package`, `kind`, `commit` and `built_at` are `None` for a source the manifest does not know;
/// `page` is set only when the quote is found on a page of a client PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Citation {
    pub number: u32,
    pub package: Option<String>,
    pub kind: Option<PackageKind>,
    pub commit: Option<String>,
    pub built_at: Option<String>,
    pub cited_text: String,
    pub page: Option<CitedPage>,
}

/// The PDF and its 1-based page a citation quotes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CitedPage {
    pub path: String,
    pub page: u32,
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

/// As `ask_project`, with the discussion materials' source among the sources when given.
pub(crate) fn ask_project_with(
    root: &Path,
    question: &str,
    materials: Option<SourceId>,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
) -> Result<ChatAnswer, SyncError> {
    let manifest = store.load(&project_key(root)?)?;
    let notebook = synced_notebook(&manifest)?;
    let mut sources = package_sources(&manifest);
    sources.extend(materials);
    let answer = provider
        .ask(notebook, question, &sources)
        .map_err(|error| lost_notebook(error, &manifest, provider))?;
    let citations = answer
        .references
        .into_iter()
        .map(|reference| cite(&manifest, reference))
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

fn cite(manifest: &Manifest, reference: Reference) -> Citation {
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
        cited_text: reference.cited_text,
        page: None,
    }
}
