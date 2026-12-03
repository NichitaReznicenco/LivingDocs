use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, FixedOffset};
use livingdocs_core::chat::{ChatAnswer, Citation};
use livingdocs_core::discussion::{
    Discussion, DiscussionError, FileDiscussionStore, Remark, RemarkKind, ask_in_discussion,
    new_discussion, read_discussion,
};
use livingdocs_core::manifest::{FileManifestStore, Manifest, PackageEntry};
use livingdocs_core::package::PackageKind;
use livingdocs_core::provider::{
    Answer, NotebookId, NotebookProvider, ProviderError, Reference, SourceId, SourceInfo,
};
use livingdocs_core::sync::SyncError;

const DECISIONS: &str = "Архитектурные решения";
const DECISIONS_SOURCE: &str = "ecf1f2ab-07be-4162-a939-646210cf0296";
const ANSWER: &str = "Ядро на Rust по выбору автора [1].";
const CITED: &str = "Ядро на Rust, блокнот через notebooklm-py.";
const FIRST_AT: &str = "2026-11-26T19:00:00+02:00";
const SECOND_AT: &str = "2026-11-26T19:05:00+02:00";

/// What another instance of the app does to the discussion while this one waits for the notebook.
type Meanwhile = Box<dyn FnOnce() + Send>;

/// The project's notebook as the discussion meets it: it answers or fails as told, keeps every
/// question it was asked, and lets `meanwhile` run while it thinks.
struct Notebook {
    reply: Result<Answer, ProviderError>,
    asked: Mutex<Vec<String>>,
    meanwhile: Mutex<Option<Meanwhile>>,
}

impl Notebook {
    fn answering(text: &str) -> Self {
        Self {
            reply: Ok(Answer {
                text: text.into(),
                references: vec![Reference {
                    number: 1,
                    source_id: SourceId(DECISIONS_SOURCE.into()),
                    cited_text: CITED.into(),
                }],
            }),
            asked: Mutex::default(),
            meanwhile: Mutex::default(),
        }
    }

    fn failing() -> Self {
        Self {
            reply: Err(ProviderError::Network("connection reset".into())),
            asked: Mutex::default(),
            meanwhile: Mutex::default(),
        }
    }

    fn answering_while(text: &str, meanwhile: impl FnOnce() + Send + 'static) -> Self {
        let notebook = Self::answering(text);
        *notebook.meanwhile.lock().unwrap() = Some(Box::new(meanwhile));
        notebook
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

impl NotebookProvider for Notebook {
    fn create_notebook(&self, _: &str) -> Result<NotebookId, ProviderError> {
        unreachable!("a discussion only asks")
    }

    fn add_source(&self, _: &NotebookId, _: &str, _: &str) -> Result<SourceId, ProviderError> {
        unreachable!("a discussion only asks")
    }

    fn list_sources(&self, _: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        unreachable!("a discussion only asks")
    }

    fn delete_source(&self, _: &NotebookId, _: &SourceId) -> Result<(), ProviderError> {
        unreachable!("a discussion only asks")
    }

    fn ask(&self, _: &NotebookId, question: &str, _: &[SourceId]) -> Result<Answer, ProviderError> {
        self.asked.lock().unwrap().push(question.into());
        if let Some(meanwhile) = self.meanwhile.lock().unwrap().take() {
            meanwhile();
        }
        self.reply.clone()
    }
}

/// The app's data folder with a project folder beside it; the manifest of a synced project is
/// filed under the key a sync would use.
struct App {
    _dir: tempfile::TempDir,
    data: PathBuf,
    projects: PathBuf,
    manifests: FileManifestStore,
}

fn app() -> App {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let projects = dir.path().join("projects");
    fs::create_dir_all(&projects).unwrap();
    App {
        manifests: FileManifestStore::new(data.join("manifests").join("fake")),
        data,
        projects,
        _dir: dir,
    }
}

impl App {
    fn synced_project(&self, name: &str) -> PathBuf {
        let root = self.projects.join(name);
        fs::create_dir(&root).unwrap();
        let manifest = Manifest {
            notebook: Some(NotebookId("notebook-1".into())),
            account: None,
            packages: BTreeMap::from([(
                DECISIONS.to_string(),
                PackageEntry {
                    content_hash: "hash".into(),
                    source_id: SourceId(DECISIONS_SOURCE.into()),
                    commit: Some("abc1234".into()),
                    built_at: Some("2026-11-09 10:00 +02:00".into()),
                },
            )]),
            last_sync: None,
            materials: None,
        };
        self.manifests
            .save(&fs::canonicalize(&root).unwrap(), &manifest)
            .unwrap();
        root
    }

    fn discussions_dir(&self, provider: &str) -> PathBuf {
        self.data.join("discussions").join(provider)
    }

    fn discussions(&self, provider: &str) -> FileDiscussionStore {
        FileDiscussionStore::new(self.discussions_dir(provider))
    }
}

fn at(text: &str) -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339(text).unwrap()
}

fn decisions_citation() -> Citation {
    Citation {
        number: 1,
        package: Some(DECISIONS.into()),
        kind: Some(PackageKind::Docs),
        commit: Some("abc1234".into()),
        built_at: Some("2026-11-09 10:00 +02:00".into()),
        cited_text: CITED.into(),
        page: None,
        report: None,
    }
}

fn question(text: &str, at: &str) -> Remark {
    Remark {
        kind: RemarkKind::Question,
        text: text.into(),
        citations: Vec::new(),
        at: at.into(),
        rejected: Vec::new(),
    }
}

fn answer(text: &str, at: &str) -> Remark {
    Remark {
        kind: RemarkKind::Answer,
        text: text.into(),
        citations: vec![decisions_citation()],
        at: at.into(),
        rejected: Vec::new(),
    }
}

fn ask(
    app: &App,
    root: &Path,
    asked: &str,
    notebook: &Notebook,
    store: &FileDiscussionStore,
    when: &str,
) -> Result<ChatAnswer, SyncError> {
    ask_in_discussion(root, asked, notebook, &app.manifests, store, at(when))
}

/// The one file the store keeps in `dir`, found on disk rather than named the way the store
/// names it.
fn only_file(dir: &Path) -> PathBuf {
    let files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "{files:?}");
    files.into_iter().next().unwrap()
}

#[test]
fn questions_and_answers_with_citations_are_kept_and_read_by_a_new_store_on_the_same_folder() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let notebook = Notebook::answering(ANSWER);

    let first = ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &notebook,
        &app.discussions("fake"),
        FIRST_AT,
    )
    .unwrap();
    ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &notebook,
        &app.discussions("fake"),
        SECOND_AT,
    )
    .unwrap();

    assert_eq!(
        first,
        ChatAnswer {
            answer: ANSWER.into(),
            citations: vec![decisions_citation()],
        }
    );
    assert_eq!(
        read_discussion(&root, &app.discussions("fake")).unwrap(),
        Discussion {
            remarks: vec![
                question("Почему ядро на Rust?", FIRST_AT),
                answer(ANSWER, FIRST_AT),
                question("Кто выбрал Rust?", SECOND_AT),
                answer(ANSWER, SECOND_AT),
            ],
        }
    );
}

#[test]
fn the_question_goes_to_the_notebook_as_typed() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let notebook = Notebook::answering(ANSWER);

    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &notebook,
        &app.discussions("fake"),
        FIRST_AT,
    )
    .unwrap();

    assert_eq!(notebook.asked(), vec!["Почему ядро на Rust?".to_string()]);
}

#[test]
fn a_project_never_discussed_has_an_empty_discussion() {
    let app = app();
    let root = app.synced_project("LivingDocs");

    assert_eq!(
        read_discussion(&root, &app.discussions("fake")).unwrap(),
        Discussion::default()
    );
}

#[test]
fn a_question_the_notebook_did_not_answer_is_not_kept() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store,
        FIRST_AT,
    )
    .unwrap();

    let error = ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &Notebook::failing(),
        &store,
        SECOND_AT,
    )
    .unwrap_err();

    assert!(
        matches!(
            error,
            SyncError::Provider(ProviderError::Network(ref reason)) if reason == "connection reset"
        ),
        "{error:?}"
    );
    assert_eq!(
        read_discussion(&root, &store).unwrap().remarks,
        vec![
            question("Почему ядро на Rust?", FIRST_AT),
            answer(ANSWER, FIRST_AT),
        ]
    );
}

#[test]
fn a_question_over_the_limit_is_refused_with_its_length_asks_nothing_and_is_not_kept() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store,
        FIRST_AT,
    )
    .unwrap();
    let notebook = Notebook::answering(ANSWER);

    let error = ask(
        &app,
        &root,
        &"я".repeat(3_501),
        &notebook,
        &store,
        SECOND_AT,
    )
    .unwrap_err();

    let SyncError::Refused(reason) = &error else {
        panic!("{error:?}");
    };
    for told in ["3501", "3500", "сократите"] {
        assert!(reason.contains(told), "{reason}");
    }
    assert!(notebook.asked().is_empty());
    assert_eq!(
        read_discussion(&root, &store).unwrap().remarks,
        vec![
            question("Почему ядро на Rust?", FIRST_AT),
            answer(ANSWER, FIRST_AT),
        ]
    );
}

#[test]
fn a_question_at_the_limit_goes_to_the_notebook() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let notebook = Notebook::answering(ANSWER);
    let at_the_limit = "я".repeat(3_500);

    ask(
        &app,
        &root,
        &at_the_limit,
        &notebook,
        &app.discussions("fake"),
        FIRST_AT,
    )
    .unwrap();

    assert_eq!(notebook.asked(), vec![at_the_limit]);
}

#[test]
fn a_question_before_any_sync_is_not_kept() {
    let app = app();
    let root = app.projects.join("NeverSynced");
    fs::create_dir(&root).unwrap();
    let store = app.discussions("fake");

    let error = ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store,
        FIRST_AT,
    )
    .unwrap_err();

    assert!(matches!(error, SyncError::NotSynced), "{error:?}");
    assert_eq!(
        read_discussion(&root, &store).unwrap(),
        Discussion::default()
    );
}

#[test]
fn discussions_of_projects_and_of_providers_are_kept_apart() {
    let app = app();
    let living_docs = app.synced_project("LivingDocs");
    let other = app.synced_project("Other");
    let notebook = Notebook::answering(ANSWER);

    ask(
        &app,
        &living_docs,
        "Почему ядро на Rust?",
        &notebook,
        &app.discussions("fake"),
        FIRST_AT,
    )
    .unwrap();
    ask(
        &app,
        &other,
        "Кто выбрал Rust?",
        &notebook,
        &app.discussions("fake"),
        SECOND_AT,
    )
    .unwrap();

    assert_eq!(
        read_discussion(&living_docs, &app.discussions("fake"))
            .unwrap()
            .remarks,
        vec![
            question("Почему ядро на Rust?", FIRST_AT),
            answer(ANSWER, FIRST_AT),
        ]
    );
    assert_eq!(
        read_discussion(&other, &app.discussions("fake"))
            .unwrap()
            .remarks,
        vec![
            question("Кто выбрал Rust?", SECOND_AT),
            answer(ANSWER, SECOND_AT),
        ]
    );
    assert_eq!(
        read_discussion(&living_docs, &app.discussions("notebooklm")).unwrap(),
        Discussion::default()
    );
}

#[test]
fn a_new_discussion_keeps_nothing_of_the_earlier_one() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let notebook = Notebook::answering(ANSWER);
    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &notebook,
        &app.discussions("fake"),
        FIRST_AT,
    )
    .unwrap();

    new_discussion(&root, &app.discussions("fake")).unwrap();

    assert_eq!(
        read_discussion(&root, &app.discussions("fake")).unwrap(),
        Discussion::default()
    );
    ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &notebook,
        &app.discussions("fake"),
        SECOND_AT,
    )
    .unwrap();
    assert_eq!(
        read_discussion(&root, &app.discussions("fake"))
            .unwrap()
            .remarks,
        vec![
            question("Кто выбрал Rust?", SECOND_AT),
            answer(ANSWER, SECOND_AT),
        ]
    );
}

#[test]
fn a_damaged_discussion_is_an_error_naming_its_file_asks_nothing_and_can_be_started_anew() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store,
        FIRST_AT,
    )
    .unwrap();
    let file = only_file(&app.discussions_dir("fake"));
    fs::write(&file, "{ \"remarks\": [").unwrap();
    let notebook = Notebook::answering(ANSWER);

    let read = read_discussion(&root, &store).unwrap_err();
    let asked = ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &notebook,
        &store,
        SECOND_AT,
    )
    .unwrap_err();

    for error in [&read, &asked] {
        assert!(
            matches!(
                error,
                SyncError::Discussion(DiscussionError::Corrupt { path, .. }) if *path == file
            ),
            "{error:?}"
        );
        assert!(
            error.to_string().contains(&file.display().to_string()),
            "{error}"
        );
    }
    assert!(notebook.asked().is_empty());

    new_discussion(&root, &store).unwrap();
    assert_eq!(
        read_discussion(&root, &store).unwrap(),
        Discussion::default()
    );
}

#[test]
fn a_question_kept_by_another_instance_while_the_notebook_answers_is_not_lost() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let (other_root, other_manifests, other_store) =
        (root.clone(), app.manifests.clone(), app.discussions("fake"));
    let notebook = Notebook::answering_while(ANSWER, move || {
        ask_in_discussion(
            &other_root,
            "Кто выбрал Rust?",
            &Notebook::answering(ANSWER),
            &other_manifests,
            &other_store,
            at(SECOND_AT),
        )
        .unwrap();
    });

    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &notebook,
        &app.discussions("fake"),
        FIRST_AT,
    )
    .unwrap();

    assert_eq!(
        read_discussion(&root, &app.discussions("fake"))
            .unwrap()
            .remarks,
        vec![
            question("Кто выбрал Rust?", SECOND_AT),
            answer(ANSWER, SECOND_AT),
            question("Почему ядро на Rust?", FIRST_AT),
            answer(ANSWER, FIRST_AT),
        ]
    );
}

#[test]
fn a_discussion_started_anew_while_the_notebook_answers_keeps_only_that_answer() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store,
        FIRST_AT,
    )
    .unwrap();
    let (other_root, other_store) = (root.clone(), app.discussions("fake"));
    let notebook = Notebook::answering_while(ANSWER, move || {
        new_discussion(&other_root, &other_store).unwrap();
    });

    ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &notebook,
        &store,
        SECOND_AT,
    )
    .unwrap();

    assert_eq!(
        read_discussion(&root, &store).unwrap().remarks,
        vec![
            question("Кто выбрал Rust?", SECOND_AT),
            answer(ANSWER, SECOND_AT),
        ]
    );
}
