//! Discussion materials: one source of the project's notebook holding the long text a summary or
//! a draft stands on, so the question itself stays within what the notebook accepts. Syncs leave
//! it be: its title is no package's.

use std::path::Path;

use crate::manifest::{FileManifestStore, MaterialsEntry};
use crate::package::content_hash;
use crate::provider::{NotebookProvider, ProviderError, SourceId};
use crate::sync::{SyncError, lost_notebook, synced_notebook};

pub(crate) const MATERIALS_TITLE: &str = "Материалы обсуждения";

/// The source holding `content`: the one already there when the manifest records it with the
/// same hash and the notebook still lists it. Otherwise a new one, recorded in the manifest read
/// anew, so a sync that saved it meanwhile keeps its packages. Either way every other source with
/// the materials' title goes: the old one, and any a cut-short run, a failed delete or a racing
/// sync left behind. `on_upload` hears of the upload before it starts.
pub(crate) fn ensure(
    key: &Path,
    content: &str,
    provider: &dyn NotebookProvider,
    manifests: &FileManifestStore,
    on_upload: &mut dyn FnMut(),
) -> Result<SourceId, SyncError> {
    let manifest = manifests.load(key)?;
    let notebook = synced_notebook(&manifest)?;
    let lost = |error: ProviderError| lost_notebook(error, &manifest, provider);
    let live = provider.list_sources(notebook).map_err(lost)?;
    let hash = content_hash(content);
    let kept = match &manifest.materials {
        Some(entry)
            if entry.content_hash == hash
                && live.iter().any(|source| source.id == entry.source_id) =>
        {
            entry.source_id.clone()
        }
        _ => {
            on_upload();
            let source_id = provider
                .add_source(notebook, MATERIALS_TITLE, content)
                .map_err(lost)?;
            let mut recorded = manifests.load(key)?;
            recorded.materials = Some(MaterialsEntry {
                source_id: source_id.clone(),
                content_hash: hash,
            });
            manifests.save(key, &recorded)?;
            source_id
        }
    };
    let stale = live
        .iter()
        .filter(|source| source.title == MATERIALS_TITLE && source.id != kept);
    for source in stale {
        match provider.delete_source(notebook, &source.id) {
            Ok(()) | Err(ProviderError::SourceNotFound { .. }) => {}
            Err(error) => return Err(lost(error)),
        }
    }
    Ok(kept)
}
