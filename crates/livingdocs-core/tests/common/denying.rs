use std::path::Path;

use livingdocs_core::provider::{
    Answer, CreationStage, MediaGenerator, MediaKind, NotebookId, NotebookProvider, ProviderError,
    SourceId, SourceInfo,
};

/// A notebook that exists but is closed to whoever is signed in, as the server answers for a
/// notebook of another account: every call on it is refused, and anything the sync wrongly
/// creates or deletes lands in the inner provider, where `writes()` shows it.
pub struct Denying<'a> {
    inner: &'a dyn NotebookProvider,
    lists: bool,
}

impl<'a> Denying<'a> {
    pub fn new(inner: &'a dyn NotebookProvider) -> Self {
        Self {
            inner,
            lists: false,
        }
    }

    /// A notebook shared for viewing: its sources are listed, every write to it is refused.
    pub fn read_only(inner: &'a dyn NotebookProvider) -> Self {
        Self { inner, lists: true }
    }
}

fn denied(notebook: &NotebookId) -> ProviderError {
    ProviderError::NotebookAccessDenied(notebook.clone())
}

impl NotebookProvider for Denying<'_> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.inner.create_notebook(title)
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        _title: &str,
        _content: &str,
    ) -> Result<SourceId, ProviderError> {
        Err(denied(notebook))
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        if self.lists {
            self.inner.list_sources(notebook)
        } else {
            Err(denied(notebook))
        }
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.inner.delete_source(notebook, source)
    }

    fn ask(
        &self,
        notebook: &NotebookId,
        _question: &str,
        _sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        Err(denied(notebook))
    }

    fn media(&self) -> Option<&dyn MediaGenerator> {
        Some(self)
    }
}

impl MediaGenerator for Denying<'_> {
    fn generate(
        &self,
        _kind: MediaKind,
        notebook: &NotebookId,
        _destination: &Path,
        _on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        Err(denied(notebook))
    }
}
