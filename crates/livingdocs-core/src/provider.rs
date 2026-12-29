//! NotebookProvider: the single seam through which LivingDocs reaches a notebook.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::wording;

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

/// The notebook's reply: `text` carries markers like `[1]` or `[2, 3]` for the references.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    pub text: String,
    pub references: Vec<Reference>,
}

/// One citation marker: which source the claim came from and the fragment quoted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub number: u32,
    pub source_id: SourceId,
    pub cited_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[non_exhaustive]
pub enum ProviderError {
    #[error("блокнот {0} не найден")]
    NotebookNotFound(NotebookId),
    #[error("нет доступа к блокноту {0}")]
    NotebookAccessDenied(NotebookId),
    #[error("источник {source_id} не найден в блокноте {notebook}")]
    SourceNotFound {
        notebook: NotebookId,
        source_id: SourceId,
    },
    #[error(
        "вход в Gemini Notebook истёк или не выполнен. Выполните `notebooklm login --browser chrome` \
         и в открывшемся окне дойдите до notebooklm.google.com"
    )]
    AuthRequired,
    #[error("нет связи с Gemini Notebook ({0}). Проверьте подключение к интернету и повторите")]
    Network(String),
    #[error(
        "программа notebooklm не найдена ({program}). Установите её командой \
         `pip install \"notebooklm-py[browser]==0.8.7\"` или укажите путь к notebooklm.exe в настройках"
    )]
    NotInstalled { program: String },
    #[error("лимит Gemini Notebook исчерпан. Попробуйте снова через несколько часов")]
    RateLimited,
    #[error("провайдер не умеет генерировать медиа")]
    MediaUnsupported,
    #[error(
        "Gemini Notebook не успел сгенерировать {} за {}. Попробуйте позже",
        wording::media_accusative(*.kind),
        wording::minutes(*.minutes)
    )]
    MediaTimedOut { kind: MediaKind, minutes: u32 },
    #[error("{0}")]
    Failed(String),
    /// Stopped by the person; `started` is the media the notebook had begun by then, if any.
    #[error("создание отменено")]
    Cancelled { started: Option<StartedArtifact> },
    /// The project's consent is not there, or no longer: nothing was sent. Worded for the person.
    #[error("{0}")]
    NotAllowed(String),
}

/// Media the notebook began before a creation was stopped: its artifact `id`, and whether it was
/// `ready`, generated whole, so that only its download was cut short.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedArtifact {
    pub id: String,
    pub ready: bool,
}

/// What a notebook can generate from its sources on request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    /// A PNG image.
    Infographic,
    /// An audio overview: two hosts discussing the sources, an MPEG-4 audio file (m4a).
    Podcast,
    /// A video overview: narrated slides, an MPEG-4 video file (H.264).
    Video,
}

/// A new kind breaks this match, right next to `MediaKind::ALL`, until it is listed there too.
const _: fn(MediaKind) = |kind| match kind {
    MediaKind::Infographic | MediaKind::Podcast | MediaKind::Video => {}
};

impl MediaKind {
    pub const ALL: [MediaKind; 3] = [MediaKind::Infographic, MediaKind::Podcast, MediaKind::Video];
}

/// The stage a creation is at, in the order it goes: the request is sent, the notebook generates,
/// the result is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreationStage {
    Sending,
    Generating,
    Saving,
}

/// Media the notebook generates from its sources on request; each call takes minutes.
pub trait MediaGenerator {
    /// Writes the media of `kind` to `destination`, replacing any file there. `on_stage` hears of
    /// each stage before it begins.
    fn generate(
        &self,
        kind: MediaKind,
        notebook: &NotebookId,
        destination: &Path,
        on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError>;

    /// Deletes an artifact a stopped generation had begun, so it does not stay in the notebook.
    /// A generator that keeps no artifacts has none to delete.
    fn discard(&self, _notebook: &NotebookId, _artifact: &str) -> Result<(), ProviderError> {
        Err(ProviderError::MediaUnsupported)
    }
}

/// The Google account a provider works under; it tells a lost notebook from one left in another
/// account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Account {
    /// The provider has no accounts (the fake one): there is nothing to compare.
    NotSupported,
    /// The provider has accounts but could not tell which one is signed in.
    Unknown,
    Known(String),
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

    /// Answers only from the notebook's sources; a non-empty `sources` narrows them to that list.
    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError>;

    /// `None` for a provider that cannot generate media.
    fn media(&self) -> Option<&dyn MediaGenerator> {
        None
    }

    fn account(&self) -> Account {
        Account::NotSupported
    }
}
