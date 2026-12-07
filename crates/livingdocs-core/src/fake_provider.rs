//! In-memory provider for offline work and tests; forgets everything on restart.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::draft_plan::PLAN_REPLY;
use crate::provider::{
    Answer, MediaGenerator, MediaKind, NotebookId, NotebookProvider, ProviderError, Reference,
    SourceId, SourceInfo,
};

/// Shorter words ("на", "что") match almost every line and say nothing about the question.
const MIN_QUESTION_WORD_CHARS: usize = 4;

const MAX_CITED_SOURCES: usize = 3;

const NO_ANSWER: &str = "В источниках проекта нет ответа на этот вопрос.";

/// The plan of every document drafted here: one section, which the next question asks for.
const PREPARED_PLAN: &str = "# Черновик фейкового блокнота\n\n## Итог обсуждения\n";

const PREPARED_INFOGRAPHIC: &[u8] = include_bytes!("../assets/fake-infographic.png");

/// A three-note chime, AAC in MPEG-4 like the real audio overview.
const PREPARED_PODCAST: &[u8] = include_bytes!("../assets/fake-podcast.m4a");

/// The prepared infographic for 3 s over the chime, H.264 in MPEG-4 like the real video overview.
const PREPARED_VIDEO: &[u8] = include_bytes!("../assets/fake-video.mp4");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeNotebook {
    pub id: NotebookId,
    pub title: String,
}

/// A provider call that changes the notebook side, in call order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOp {
    CreateNotebook {
        title: String,
    },
    AddSource {
        notebook: NotebookId,
        title: String,
    },
    DeleteSource {
        notebook: NotebookId,
        source: SourceId,
    },
}

#[derive(Default)]
pub struct FakeProvider {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    next_id: u64,
    notebooks: Vec<Notebook>,
    writes: Vec<WriteOp>,
}

struct Notebook {
    id: NotebookId,
    title: String,
    sources: Vec<Source>,
}

struct Source {
    info: SourceInfo,
    content: String,
}

impl FakeProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn source_content(&self, notebook: &NotebookId, source: &SourceId) -> Option<String> {
        let state = self.lock();
        let notebook = state.notebooks.iter().find(|n| &n.id == notebook)?;
        notebook
            .sources
            .iter()
            .find(|s| &s.info.id == source)
            .map(|s| s.content.clone())
    }

    /// Notebooks in creation order.
    pub fn notebooks(&self) -> Vec<FakeNotebook> {
        self.lock()
            .notebooks
            .iter()
            .map(|n| FakeNotebook {
                id: n.id.clone(),
                title: n.title.clone(),
            })
            .collect()
    }

    /// Successful writes since creation, oldest first.
    pub fn writes(&self) -> Vec<WriteOp> {
        self.lock().writes.clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl State {
    fn issue_id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        format!("{prefix}-{}", self.next_id)
    }

    fn notebook_mut(&mut self, id: &NotebookId) -> Result<&mut Notebook, ProviderError> {
        self.notebooks
            .iter_mut()
            .find(|n| &n.id == id)
            .ok_or_else(|| ProviderError::NotebookNotFound(id.clone()))
    }
}

impl NotebookProvider for FakeProvider {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        let mut state = self.lock();
        let id = NotebookId(state.issue_id("fake-notebook"));
        state.notebooks.push(Notebook {
            id: id.clone(),
            title: title.into(),
            sources: Vec::new(),
        });
        state.writes.push(WriteOp::CreateNotebook {
            title: title.into(),
        });
        Ok(id)
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        let mut state = self.lock();
        let id = SourceId(state.issue_id("fake-source"));
        state.notebook_mut(notebook)?.sources.push(Source {
            info: SourceInfo {
                id: id.clone(),
                title: title.into(),
            },
            content: content.into(),
        });
        state.writes.push(WriteOp::AddSource {
            notebook: notebook.clone(),
            title: title.into(),
        });
        Ok(id)
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        let mut state = self.lock();
        let notebook = state.notebook_mut(notebook)?;
        Ok(notebook.sources.iter().map(|s| s.info.clone()).collect())
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        let mut state = self.lock();
        let sources = &mut state.notebook_mut(notebook)?.sources;
        let index = sources
            .iter()
            .position(|s| &s.info.id == source)
            .ok_or_else(|| ProviderError::SourceNotFound {
                notebook: notebook.clone(),
                source_id: source.clone(),
            })?;
        sources.remove(index);
        state.writes.push(WriteOp::DeleteSource {
            notebook: notebook.clone(),
            source: source.clone(),
        });
        Ok(())
    }

    /// Cites, per source, the line sharing the most words with the question; sources with
    /// more shared words come first. A non-empty `sources` leaves only the listed ones in play.
    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        let mut state = self.lock();
        let notebook = state.notebook_mut(notebook)?;
        if question.contains(PLAN_REPLY) {
            return Ok(Answer {
                text: PREPARED_PLAN.into(),
                references: Vec::new(),
            });
        }
        let words = question_words(question);
        let mut hits: Vec<(usize, &Source, &str)> = notebook
            .sources
            .iter()
            .filter(|source| sources.is_empty() || sources.contains(&source.info.id))
            .filter_map(|source| {
                best_line(&source.content, &words).map(|(score, line)| (score, source, line))
            })
            .collect();
        if hits.is_empty() {
            return Ok(Answer {
                text: NO_ANSWER.into(),
                references: Vec::new(),
            });
        }
        hits.sort_by_key(|(score, _, _)| std::cmp::Reverse(*score));
        hits.truncate(MAX_CITED_SOURCES);

        let cited = hits
            .iter()
            .zip(1..)
            .map(|((_, source, _), number)| format!("«{}» [{number}]", source.info.title))
            .collect::<Vec<_>>()
            .join(", ");
        let references = hits
            .into_iter()
            .zip(1..)
            .map(|((_, source, line), number)| Reference {
                number,
                source_id: source.info.id.clone(),
                cited_text: line.to_string(),
            })
            .collect();
        Ok(Answer {
            text: format!("Фейковый блокнот: ответ найден в {cited}."),
            references,
        })
    }

    fn media(&self) -> Option<&dyn MediaGenerator> {
        Some(self)
    }
}

impl MediaGenerator for FakeProvider {
    fn generate(
        &self,
        kind: MediaKind,
        notebook: &NotebookId,
        destination: &Path,
    ) -> Result<(), ProviderError> {
        self.lock().notebook_mut(notebook)?;
        let (prepared, not_saved) = match kind {
            MediaKind::Infographic => (PREPARED_INFOGRAPHIC, "инфографика не сохранена"),
            MediaKind::Podcast => (PREPARED_PODCAST, "подкаст не сохранён"),
            MediaKind::Video => (PREPARED_VIDEO, "видео не сохранено"),
        };
        std::fs::write(destination, prepared)
            .map_err(|error| ProviderError::Failed(format!("{not_saved}: {error}")))
    }
}

fn question_words(question: &str) -> Vec<String> {
    question
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().count() >= MIN_QUESTION_WORD_CHARS)
        .map(str::to_lowercase)
        .collect()
}

/// The first of the lines sharing the most words with the question, with that count.
/// Lines are walked in reverse because `max_by_key` keeps the last of equal maxima.
fn best_line<'a>(content: &'a str, words: &[String]) -> Option<(usize, &'a str)> {
    content
        .lines()
        .rev()
        .map(|line| {
            let lower = line.to_lowercase();
            let score = words.iter().filter(|w| lower.contains(w.as_str())).count();
            (score, line.trim())
        })
        .filter(|(score, _)| *score > 0)
        .max_by_key(|(score, _)| *score)
}
