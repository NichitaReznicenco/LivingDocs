use std::collections::VecDeque;
use std::sync::Mutex;

use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::provider::{
    Answer, NotebookId, NotebookProvider, ProviderError, Reference, SourceId, SourceInfo,
};

/// A prepared answer: its text and `(number, package title, cited text)` references.
pub type Reply = (&'static str, Vec<(u32, &'static str, &'static str)>);

/// The fake notebook, synced for real, answering every question with the next prepared reply,
/// or failing every one, and keeping the questions it was asked.
pub struct Scripted {
    fake: FakeProvider,
    replies: Mutex<VecDeque<Reply>>,
    failing: bool,
    asked: Mutex<Vec<String>>,
}

impl Scripted {
    pub fn new(replies: Vec<Reply>) -> Self {
        Self {
            fake: FakeProvider::new(),
            replies: Mutex::new(replies.into()),
            failing: false,
            asked: Mutex::default(),
        }
    }

    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::new(vec![])
        }
    }

    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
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
        self.fake.add_source(notebook, title, content)
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.fake.list_sources(notebook)
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.fake.delete_source(notebook, source)
    }

    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        _: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        self.asked.lock().unwrap().push(question.to_string());
        if self.failing {
            return Err(ProviderError::Network("connection reset".into()));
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
