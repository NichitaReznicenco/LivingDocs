//! In-memory provider for offline work and tests; forgets everything on restart.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use crate::analysis::{self, Layer, MismatchKind};
use crate::discussion::{NO_ANALYSIS, SUMMARY_TASK};
use crate::draft_plan::PLAN_REPLY;
use crate::provider::{
    Answer, CreationStage, MediaGenerator, MediaKind, NotebookId, NotebookProvider, ProviderError,
    Reference, SourceId, SourceInfo,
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
    prepared: Option<&'static PreparedAnswers>,
}

/// Answers written ahead for one project: what the analysis of each pair of layers finds and what
/// the summary says. Every quote is a verbatim line of the project's files.
#[derive(Debug)]
pub struct PreparedAnswers {
    pub analysis: &'static [PreparedPair],
    pub summary: &'static [PreparedSection],
    /// Each takes the place of the summary's section with its heading while there is no report yet.
    pub summary_without_report: &'static [PreparedSection],
}

#[derive(Debug)]
pub struct PreparedPair {
    pub left: Layer,
    pub right: Layer,
    pub items: &'static [PreparedItem],
}

/// One mismatch: its kind, its gist and the quotes its footnotes lead to.
#[derive(Debug)]
pub struct PreparedItem {
    pub kind: MismatchKind,
    pub point: PreparedPoint,
}

/// A sentence and the quotes of its footnotes, in order.
#[derive(Debug)]
pub struct PreparedPoint {
    pub text: &'static str,
    pub quotes: &'static [&'static str],
}

/// `numbered`: its points are steps, a numbered list instead of bullets.
#[derive(Debug)]
pub struct PreparedSection {
    pub heading: &'static str,
    pub numbered: bool,
    pub points: &'static [PreparedPoint],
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

    /// Answers the analysis and the summary as `prepared` says; any other question as `new` does.
    pub fn with_prepared(prepared: &'static PreparedAnswers) -> Self {
        Self {
            prepared: Some(prepared),
            ..Self::default()
        }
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
        let asked: Vec<&Source> = notebook
            .sources
            .iter()
            .filter(|source| sources.is_empty() || sources.contains(&source.info.id))
            .collect();
        if let Some(answer) = self
            .prepared
            .and_then(|prepared| prepared.answer(question, &asked))
        {
            return Ok(answer);
        }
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
        on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        on_stage(CreationStage::Sending);
        self.lock().notebook_mut(notebook)?;
        on_stage(CreationStage::Generating);
        on_stage(CreationStage::Saving);
        let (prepared, not_saved) = match kind {
            MediaKind::Infographic => (PREPARED_INFOGRAPHIC, "инфографика не сохранена"),
            MediaKind::Podcast => (PREPARED_PODCAST, "подкаст не сохранён"),
            MediaKind::Video => (PREPARED_VIDEO, "видео не сохранено"),
        };
        std::fs::write(destination, prepared)
            .map_err(|error| ProviderError::Failed(format!("{not_saved}: {error}")))
    }

    /// The fake notebook keeps no artifacts: a generation it began leaves nothing behind.
    fn discard(&self, notebook: &NotebookId, _artifact: &str) -> Result<(), ProviderError> {
        self.lock().notebook_mut(notebook).map(|_| ())
    }
}

impl PreparedAnswers {
    /// The prepared answer to `question` from the `asked` sources, if one is written for it.
    fn answer(&self, question: &str, asked: &[&Source]) -> Option<Answer> {
        if question.starts_with(SUMMARY_TASK) {
            return Some(self.summary_answer(asked, question.contains(NO_ANALYSIS)));
        }
        self.analysis_answer(question, asked)
    }

    /// The sections in order, each point under its heading as a bullet or a numbered step; a point
    /// whose quotes are gone is left out. Before any analysis the sections on mismatches and next steps say there
    /// was none.
    fn summary_answer(&self, asked: &[&Source], no_report: bool) -> Answer {
        let mut cited = Cited::new(asked);
        let sections: Vec<String> = self
            .summary
            .iter()
            .map(|section| {
                let instead = self
                    .summary_without_report
                    .iter()
                    .find(|instead| no_report && instead.heading == section.heading);
                let section = instead.unwrap_or(section);
                let points: Vec<String> = section
                    .points
                    .iter()
                    .filter_map(|point| {
                        let footnotes = cited.footnotes(point)?;
                        Some(format!("{}{footnotes}", point.text))
                    })
                    .zip(1..)
                    .map(|(point, number)| match section.numbered {
                        true => format!("{number}. {point}"),
                        false => format!("- {point}"),
                    })
                    .collect();
                format!("## {}\n\n{}", section.heading, points.join("\n"))
            })
            .collect();
        Answer {
            text: sections.join("\n\n"),
            references: cited.references,
        }
    }

    fn analysis_answer(&self, question: &str, asked: &[&Source]) -> Option<Answer> {
        let (left, right) = analysis::pair_of_question(question)?;
        let pair = self
            .analysis
            .iter()
            .find(|pair| pair.left == left && pair.right == right)?;
        let mut cited = Cited::new(asked);
        let lines: Vec<String> = pair
            .items
            .iter()
            .filter_map(|item| {
                let footnotes = cited.footnotes(&item.point)?;
                Some(format!(
                    "{}: {}{footnotes}",
                    item.kind.label(),
                    item.point.text
                ))
            })
            .zip(1..)
            .map(|(line, number)| format!("{number}. {line}"))
            .collect();
        let text = if lines.is_empty() {
            format!("{}.", analysis::CLEAN_ANSWER)
        } else {
            lines.join("\n")
        };
        Some(Answer {
            text,
            references: cited.references,
        })
    }
}

/// The references of a prepared answer as its points cite them, numbered in order.
struct Cited<'s> {
    asked: &'s [&'s Source],
    references: Vec<Reference>,
}

impl<'s> Cited<'s> {
    fn new(asked: &'s [&'s Source]) -> Self {
        Self {
            asked,
            references: Vec::new(),
        }
    }

    /// " [1, 2]" for the point's quotes, each a new reference to the asked source holding it; `None`
    /// when a quote is in none of them any more, since the point no longer holds as written.
    fn footnotes(&mut self, point: &PreparedPoint) -> Option<String> {
        let holding: Vec<&Source> = point
            .quotes
            .iter()
            .map(|quote| {
                self.asked
                    .iter()
                    .copied()
                    .find(|source| source.content.contains(quote))
            })
            .collect::<Option<_>>()?;
        let mut numbers = Vec::new();
        for (quote, source) in point.quotes.iter().zip(holding) {
            let number = self.references.len() as u32 + 1;
            self.references.push(Reference {
                number,
                source_id: source.info.id.clone(),
                cited_text: quote.to_string(),
            });
            numbers.push(number.to_string());
        }
        Some(if numbers.is_empty() {
            String::new()
        } else {
            format!(" [{}]", numbers.join(", "))
        })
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
