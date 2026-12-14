use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use livingdocs_core::provider::{
    Account, Answer, CreationStage, MediaGenerator, MediaKind, NotebookId, NotebookProvider,
    ProviderError, SourceId, SourceInfo,
};

/// A provider under a Google account, as the real one works: everything else is the inner one's.
pub struct SignedIn<'a> {
    inner: &'a dyn NotebookProvider,
    account: Account,
    account_checks: AtomicUsize,
}

impl<'a> SignedIn<'a> {
    pub fn as_email(email: &str, inner: &'a dyn NotebookProvider) -> Self {
        Self::with(Account::Known(email.into()), inner)
    }

    pub fn with(account: Account, inner: &'a dyn NotebookProvider) -> Self {
        Self {
            inner,
            account,
            account_checks: AtomicUsize::new(0),
        }
    }

    pub fn account_checks(&self) -> usize {
        self.account_checks.load(Ordering::SeqCst)
    }
}

impl NotebookProvider for SignedIn<'_> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.inner.create_notebook(title)
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        self.inner.add_source(notebook, title, content)
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.inner.list_sources(notebook)
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.inner.delete_source(notebook, source)
    }

    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        self.inner.ask(notebook, question, sources)
    }

    fn media(&self) -> Option<&dyn MediaGenerator> {
        Some(self)
    }

    fn account(&self) -> Account {
        self.account_checks.fetch_add(1, Ordering::SeqCst);
        self.account.clone()
    }
}

impl MediaGenerator for SignedIn<'_> {
    fn generate(
        &self,
        kind: MediaKind,
        notebook: &NotebookId,
        destination: &Path,
        on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        self.inner
            .media()
            .expect("the inner provider generates media")
            .generate(kind, notebook, destination, on_stage)
    }
}
