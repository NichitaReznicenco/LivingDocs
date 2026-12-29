//! A notebook provider that sends nothing of the project once its consent is gone. The consent is
//! asked for anew before every source, so one withdrawn while a sync runs ends it, whichever
//! process it runs in. A source already on its way is let through, and so are the deletions: the
//! package under way is replaced whole and the notebook never keeps two versions of it.

use crate::provider::{
    Account, Answer, MediaGenerator, NotebookId, NotebookProvider, ProviderError, SourceId,
    SourceInfo,
};

/// Whether the project may go to the notebook now, or why not.
pub type Consent<'a> = dyn Fn() -> Result<(), String> + Sync + 'a;

pub struct Consented<'a> {
    inner: &'a dyn NotebookProvider,
    consent: &'a Consent<'a>,
}

impl<'a> Consented<'a> {
    pub fn new(inner: &'a dyn NotebookProvider, consent: &'a Consent<'a>) -> Self {
        Self { inner, consent }
    }

    fn require(&self) -> Result<(), ProviderError> {
        (self.consent)().map_err(ProviderError::NotAllowed)
    }
}

impl NotebookProvider for Consented<'_> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.require()?;
        self.inner.create_notebook(title)
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        self.require()?;
        self.inner.add_source(notebook, title, content)
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.inner.list_sources(notebook)
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.inner.delete_source(notebook, source)
    }

    /// A question carries none of the project's files, so it needs no consent.
    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        self.inner.ask(notebook, question, sources)
    }

    fn media(&self) -> Option<&dyn MediaGenerator> {
        self.inner.media()
    }

    fn account(&self) -> Account {
        self.inner.account()
    }
}
