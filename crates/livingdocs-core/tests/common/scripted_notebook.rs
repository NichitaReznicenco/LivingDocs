use std::collections::VecDeque;
use std::sync::Mutex;

use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::provider::{
    Answer, NotebookId, NotebookProvider, ProviderError, Reference, SourceId, SourceInfo,
};

/// A prepared answer: its text and `(number, package title, cited text)` references.
pub type Reply = (&'static str, Vec<(u32, &'static str, &'static str)>);

/// A source the notebook was given: its title and text, and the id it got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    pub id: SourceId,
    pub title: String,
    pub content: String,
}

/// The fake notebook, synced for real, answering every question with the next prepared reply,
/// or failing every one from some question on, and keeping the questions it was asked with the
/// sources each was narrowed to, and the sources it was given and lost.
pub struct Scripted {
    fake: FakeProvider,
    replies: Mutex<VecDeque<Reply>>,
    /// The questions answered before every next one fails.
    failing_from: Option<usize>,
    /// What every failing question fails with.
    failure: ProviderError,
    asked: Mutex<Vec<(String, Vec<SourceId>)>>,
    added: Mutex<Vec<Added>>,
    deleted: Mutex<Vec<SourceId>>,
}

impl Scripted {
    pub fn new(replies: Vec<Reply>) -> Self {
        Self {
            fake: FakeProvider::new(),
            replies: Mutex::new(replies.into()),
            failing_from: None,
            failure: ProviderError::Network("connection reset".into()),
            asked: Mutex::default(),
            added: Mutex::default(),
            deleted: Mutex::default(),
        }
    }

    pub fn failing() -> Self {
        Self::failing_from(0, vec![])
    }

    /// Every question is stopped by the person while the notebook thinks.
    pub fn cancelled() -> Self {
        Self::cancelled_from(0, vec![])
    }

    /// Answers the first `answered` questions with `replies`, then the person stops every one.
    pub fn cancelled_from(answered: usize, replies: Vec<Reply>) -> Self {
        Self {
            failure: ProviderError::Cancelled { started: None },
            ..Self::failing_from(answered, replies)
        }
    }

    /// Answers the first `answered` questions with `replies`, then fails every one.
    pub fn failing_from(answered: usize, replies: Vec<Reply>) -> Self {
        Self {
            failing_from: Some(answered),
            ..Self::new(replies)
        }
    }

    pub fn asked(&self) -> Vec<String> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .map(|(question, _)| question.clone())
            .collect()
    }

    /// The sources each question was narrowed to, in order; empty for the whole notebook.
    pub fn asked_sources(&self) -> Vec<Vec<SourceId>> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .map(|(_, sources)| sources.clone())
            .collect()
    }

    pub fn added(&self) -> Vec<Added> {
        self.added.lock().unwrap().clone()
    }

    pub fn deleted(&self) -> Vec<SourceId> {
        self.deleted.lock().unwrap().clone()
    }

    /// The notebook's sources now, as the web version would list them.
    pub fn live(&self, notebook: &NotebookId) -> Vec<SourceInfo> {
        self.fake.list_sources(notebook).unwrap()
    }

    /// Removes a source behind the app's back, as a person would in the web version.
    pub fn remove_by_hand(&self, notebook: &NotebookId, source: &SourceId) {
        self.fake.delete_source(notebook, source).unwrap();
    }
}

impl NotebookProvider for Scripted {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.fake.create_notebook(title)
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        let id = self.fake.add_source(notebook, title, content)?;
        self.added.lock().unwrap().push(Added {
            id: id.clone(),
            title: title.to_string(),
            content: content.to_string(),
        });
        Ok(id)
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.fake.list_sources(notebook)
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.fake.delete_source(notebook, source)?;
        self.deleted.lock().unwrap().push(source.clone());
        Ok(())
    }

    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        let asked_before = {
            let mut asked = self.asked.lock().unwrap();
            asked.push((question.to_string(), sources.to_vec()));
            asked.len() - 1
        };
        if self
            .failing_from
            .is_some_and(|answered| asked_before >= answered)
        {
            return Err(self.failure.clone());
        }
        let known = self.fake.list_sources(notebook)?;
        let (text, references) = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("asked more questions than replies were prepared");
        let source_of = |title: &str| {
            known
                .iter()
                .find(|source| source.title == title)
                .map(|source| source.id.clone())
                .unwrap_or_else(|| SourceId(format!("{title}-id")))
        };
        Ok(Answer {
            text: text.to_string(),
            references: references
                .into_iter()
                .map(|(number, title, cited)| Reference {
                    number,
                    source_id: source_of(title),
                    cited_text: cited.to_string(),
                })
                .collect(),
        })
    }
}
