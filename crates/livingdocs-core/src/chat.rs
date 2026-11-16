//! Chat: asks the project's notebook and ties every citation to the package build it came from.

use std::path::Path;

use serde::Serialize;

use crate::manifest::{FileManifestStore, Manifest};
use crate::package::PackageKind;
use crate::provider::{NotebookProvider, Reference};
use crate::sync::{SyncError, lost_notebook_is_not_synced, project_key, synced_notebook};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ChatAnswer {
    pub answer: String,
    pub citations: Vec<Citation>,
}

/// `package`, `kind`, `commit` and `built_at` are `None` for a source the manifest does not know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Citation {
    pub number: u32,
    pub package: Option<String>,
    pub kind: Option<PackageKind>,
    pub commit: Option<String>,
    pub built_at: Option<String>,
    pub cited_text: String,
}

/// Commit and date come from the manifest, not from `cited_text`: the package header is
/// quoted only when a citation happens to start at the top of the source.
pub fn ask_project(
    root: &Path,
    question: &str,
    provider: &dyn NotebookProvider,
    store: &FileManifestStore,
) -> Result<ChatAnswer, SyncError> {
    let manifest = store.load(&project_key(root)?)?;
    let notebook = synced_notebook(&manifest)?;
    let answer = provider
        .ask(notebook, question, &[])
        .map_err(lost_notebook_is_not_synced)?;
    Ok(ChatAnswer {
        answer: answer.text,
        citations: answer
            .references
            .into_iter()
            .map(|reference| cite(&manifest, reference))
            .collect(),
    })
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
    }
}
