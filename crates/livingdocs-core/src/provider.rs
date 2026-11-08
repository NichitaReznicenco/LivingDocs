//! NotebookProvider: the single seam through which LivingDocs reaches a notebook.

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NotebookId(pub String);

impl fmt::Display for NotebookId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SourceId(pub String);

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceInfo {
    pub id: SourceId,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum ProviderError {
    #[error("блокнот {0} не найден")]
    NotebookNotFound(NotebookId),
    #[error("источник {source_id} не найден в блокноте {notebook}")]
    SourceNotFound {
        notebook: NotebookId,
        source_id: SourceId,
    },
    #[error("{0}")]
    Failed(String),
}

/// Blocking by design: real providers shell out to `notebooklm` and wait for it.
pub trait NotebookProvider: Send + Sync {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError>;

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError>;

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError>;

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError>;
}
