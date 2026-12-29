use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, FixedOffset};
use livingdocs_core::chat::{AnswerSource, ChatAnswer, Citation};
use livingdocs_core::discussion::{
    ChatEntry, ChatQuery, ChatStore, Discussion, DiscussionError, FileDiscussionStore, Remark,
    RemarkKind, archive_chat, ask_in_discussion, create_chat, delete_chat, list_chats,
    read_discussion, rename_chat, start_chats_over,
};
use livingdocs_core::manifest::{FileManifestStore, Manifest, PackageEntry};
use livingdocs_core::package::PackageKind;
use livingdocs_core::provider::{
    Answer, NotebookId, NotebookProvider, ProviderError, Reference, SourceId, SourceInfo,
};
use livingdocs_core::store_file::project_key_name;
use livingdocs_core::sync::SyncError;

const DECISIONS: &str = "Архитектурные решения";
const DECISIONS_SOURCE: &str = "ecf1f2ab-07be-4162-a939-646210cf0296";
const ANSWER: &str = "Ядро на Rust по выбору автора [1].";
const CITED: &str = "Ядро на Rust, блокнот через notebooklm-py.";
const CREATED_AT: &str = "2026-11-26T18:55:00+02:00";
const FIRST_AT: &str = "2026-11-26T19:00:00+02:00";
const SECOND_AT: &str = "2026-11-26T19:05:00+02:00";
const THIRD_AT: &str = "2026-11-26T19:10:00+02:00";
const NEW_CHAT: &str = "Новый чат";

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

    fn last_asked(&self) -> String {
        self.asked().pop().expect("the notebook was asked")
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

    /// The record an earlier version kept: one discussion per project and provider.
    fn legacy_file(&self, root: &Path, provider: &str) -> PathBuf {
        let name = project_key_name(&fs::canonicalize(root).unwrap());
        self.discussions_dir(provider).join(format!("{name}.json"))
    }

    fn write_legacy(&self, root: &Path, provider: &str, discussion: &Discussion) -> PathBuf {
        let file = self.legacy_file(root, provider);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, serde_json::to_string_pretty(discussion).unwrap()).unwrap();
        file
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

fn remark(kind: RemarkKind, text: &str, at: &str) -> Remark {
    Remark {
        kind,
        text: text.into(),
        citations: Vec::new(),
        at: at.into(),
        rejected: Vec::new(),
        sources: Vec::new(),
        file: None,
        file_deleted: false,
        mismatches: Vec::new(),
        attached: Vec::new(),
        decision: None,
        replaced: false,
    }
}

fn question(text: &str, at: &str) -> Remark {
    remark(RemarkKind::Question, text, at)
}

/// An answer citing the decisions, whose quote leads to no file: the project folder is empty.
fn answer(text: &str, at: &str) -> Remark {
    Remark {
        citations: vec![decisions_citation()],
        sources: vec![AnswerSource {
            number: 1,
            path: None,
            package: Some(DECISIONS.into()),
            kind: Some(PackageKind::Docs),
            lines: Vec::new(),
            footnotes: vec![1],
        }],
        ..remark(RemarkKind::Answer, text, at)
    }
}

fn new_chat(root: &Path, store: &FileDiscussionStore, when: &str) -> String {
    create_chat(root, store, at(when)).unwrap().id
}

fn ask(
    app: &App,
    root: &Path,
    asked: &str,
    notebook: &Notebook,
    chat: &ChatStore<'_>,
    when: &str,
) -> Result<ChatAnswer, SyncError> {
    ask_in_discussion(root, asked, notebook, &app.manifests, chat, at(when))
}

fn active(text: &str) -> ChatQuery<'_> {
    ChatQuery {
        text,
        archived: false,
    }
}

fn archived(text: &str) -> ChatQuery<'_> {
    ChatQuery {
        text,
        archived: true,
    }
}

fn titles(chats: &[ChatEntry]) -> Vec<&str> {
    chats.iter().map(|chat| chat.title.as_str()).collect()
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
fn a_new_chat_is_empty_active_and_named_new_chat() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");

    let created = create_chat(&root, &store, at(CREATED_AT)).unwrap();

    assert_eq!(
        created,
        ChatEntry {
            id: created.id.clone(),
            title: NEW_CHAT.into(),
            created_at: CREATED_AT.into(),
            last_at: CREATED_AT.into(),
            archived: false,
        }
    );
    assert_eq!(
        list_chats(&root, &store, &active("")).unwrap(),
        vec![created.clone()]
    );
    assert_eq!(
        read_discussion(&root, &store.chat(&created.id)).unwrap(),
        Discussion::default()
    );
}

#[test]
fn a_project_never_discussed_has_no_chats() {
    let app = app();
    let root = app.synced_project("LivingDocs");

    assert_eq!(
        list_chats(&root, &app.discussions("fake"), &active("")).unwrap(),
        Vec::new()
    );
}

#[test]
fn questions_and_answers_with_citations_are_kept_and_read_by_a_new_store_on_the_same_folder() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let notebook = Notebook::answering(ANSWER);
    let id = new_chat(&root, &app.discussions("fake"), CREATED_AT);

    let first = ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &notebook,
        &app.discussions("fake").chat(&id),
        FIRST_AT,
    )
    .unwrap();
    ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &notebook,
        &app.discussions("fake").chat(&id),
        SECOND_AT,
    )
    .unwrap();

    assert_eq!(first.answer, ANSWER);
    assert_eq!(first.citations, vec![decisions_citation()]);
    assert_eq!(
        read_discussion(&root, &app.discussions("fake").chat(&id)).unwrap(),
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
fn each_chat_keeps_its_own_history_after_a_restart() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let notebook = Notebook::answering(ANSWER);
    let store = app.discussions("fake");
    let podcast = new_chat(&root, &store, CREATED_AT);
    let code = new_chat(&root, &store, CREATED_AT);

    ask(
        &app,
        &root,
        "Сколько стоит подкаст?",
        &notebook,
        &store.chat(&podcast),
        FIRST_AT,
    )
    .unwrap();
    ask(
        &app,
        &root,
        "Где живёт синхронизация?",
        &notebook,
        &store.chat(&code),
        SECOND_AT,
    )
    .unwrap();

    let restarted = app.discussions("fake");
    assert_eq!(
        read_discussion(&root, &restarted.chat(&podcast))
            .unwrap()
            .remarks,
        vec![
            question("Сколько стоит подкаст?", FIRST_AT),
            answer(ANSWER, FIRST_AT),
        ]
    );
    assert_eq!(
        read_discussion(&root, &restarted.chat(&code))
            .unwrap()
            .remarks,
        vec![
            question("Где живёт синхронизация?", SECOND_AT),
            answer(ANSWER, SECOND_AT),
        ]
    );
}

#[test]
fn a_chat_is_named_by_its_first_question_cut_at_a_word_near_forty_characters() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let notebook = Notebook::answering(ANSWER);
    let long = new_chat(&root, &store, CREATED_AT);
    let short = new_chat(&root, &store, CREATED_AT);

    ask(
        &app,
        &root,
        "Как устроена синхронизация знаний с блокнотом Gemini Notebook?",
        &notebook,
        &store.chat(&long),
        FIRST_AT,
    )
    .unwrap();
    ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &notebook,
        &store.chat(&long),
        THIRD_AT,
    )
    .unwrap();
    ask(
        &app,
        &root,
        "  Почему ядро на Rust?  ",
        &notebook,
        &store.chat(&short),
        SECOND_AT,
    )
    .unwrap();

    assert_eq!(
        titles(&list_chats(&root, &store, &active("")).unwrap()),
        vec![
            "Как устроена синхронизация знаний с…",
            "Почему ядро на Rust?"
        ]
    );
}

#[test]
fn a_renamed_chat_keeps_its_name_and_a_blank_name_gives_back_the_first_question() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);
    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store.chat(&id),
        FIRST_AT,
    )
    .unwrap();

    rename_chat(&root, &store, &id, "  Выбор языка  ").unwrap();
    assert_eq!(
        titles(&list_chats(&root, &store, &active("")).unwrap()),
        vec!["Выбор языка"]
    );

    rename_chat(&root, &store, &id, "   ").unwrap();
    assert_eq!(
        titles(&list_chats(&root, &store, &active("")).unwrap()),
        vec!["Почему ядро на Rust?"]
    );
}

#[test]
fn chats_are_listed_by_their_last_message_newest_first() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let notebook = Notebook::answering(ANSWER);
    let older = new_chat(&root, &store, CREATED_AT);
    let newer = new_chat(&root, &store, CREATED_AT);
    ask(
        &app,
        &root,
        "Первый вопрос?",
        &notebook,
        &store.chat(&newer),
        FIRST_AT,
    )
    .unwrap();
    ask(
        &app,
        &root,
        "Второй вопрос?",
        &notebook,
        &store.chat(&older),
        SECOND_AT,
    )
    .unwrap();
    let empty = create_chat(&root, &store, at(THIRD_AT)).unwrap();

    let listed = list_chats(&root, &store, &active("")).unwrap();

    assert_eq!(
        titles(&listed),
        vec![NEW_CHAT, "Второй вопрос?", "Первый вопрос?"]
    );
    assert_eq!(listed[0].id, empty.id);
    assert_eq!(listed[1].last_at, SECOND_AT);
}

#[test]
fn the_search_finds_chats_by_their_name_or_by_the_text_of_any_remark_whatever_the_case() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let notebook = Notebook::answering(ANSWER);
    let podcast = new_chat(&root, &store, CREATED_AT);
    let code = new_chat(&root, &store, CREATED_AT);
    ask(
        &app,
        &root,
        "Сколько стоит подкаст?",
        &notebook,
        &store.chat(&podcast),
        FIRST_AT,
    )
    .unwrap();
    ask(
        &app,
        &root,
        "Где живёт синхронизация?",
        &notebook,
        &store.chat(&code),
        SECOND_AT,
    )
    .unwrap();
    rename_chat(&root, &store, &code, "Код").unwrap();

    assert_eq!(
        titles(&list_chats(&root, &store, &active("ПОДКАСТ")).unwrap()),
        vec!["Сколько стоит подкаст?"]
    );
    assert_eq!(
        titles(&list_chats(&root, &store, &active("код")).unwrap()),
        vec!["Код"]
    );
    assert_eq!(
        titles(&list_chats(&root, &store, &active("автора")).unwrap()),
        vec!["Код", "Сколько стоит подкаст?"]
    );
    assert_eq!(
        list_chats(&root, &store, &active("видео")).unwrap(),
        Vec::new()
    );
}

#[test]
fn an_archived_chat_is_listed_only_under_the_archive_until_it_is_brought_back() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let kept = new_chat(&root, &store, CREATED_AT);
    let shelved = new_chat(&root, &store, CREATED_AT);
    rename_chat(&root, &store, &kept, "Рабочий").unwrap();
    rename_chat(&root, &store, &shelved, "Старый").unwrap();

    archive_chat(&root, &store, &shelved, true).unwrap();

    assert_eq!(
        titles(&list_chats(&root, &store, &active("")).unwrap()),
        vec!["Рабочий"]
    );
    let shelf = list_chats(&root, &store, &archived("")).unwrap();
    assert_eq!(titles(&shelf), vec!["Старый"]);
    assert!(shelf[0].archived);

    archive_chat(&root, &store, &shelved, false).unwrap();

    assert_eq!(
        list_chats(&root, &store, &archived("")).unwrap(),
        Vec::new()
    );
    assert_eq!(
        titles(&list_chats(&root, &store, &active("")).unwrap()).len(),
        2
    );
}

#[test]
fn a_question_in_an_archived_chat_brings_it_back_among_the_active() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);
    archive_chat(&root, &store, &id, true).unwrap();

    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store.chat(&id),
        FIRST_AT,
    )
    .unwrap();

    assert_eq!(
        list_chats(&root, &store, &archived("")).unwrap(),
        Vec::new()
    );
    assert_eq!(
        titles(&list_chats(&root, &store, &active("")).unwrap()),
        vec!["Почему ядро на Rust?"]
    );
}

#[test]
fn a_deleted_chat_is_gone_while_other_chats_and_the_projects_documents_stay() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let document = root.join("docs").join("decision.md");
    fs::create_dir_all(document.parent().unwrap()).unwrap();
    fs::write(&document, "# Решение\n").unwrap();
    let store = app.discussions("fake");
    let gone = new_chat(&root, &store, CREATED_AT);
    let stays = new_chat(&root, &store, CREATED_AT);
    rename_chat(&root, &store, &stays, "Остаётся").unwrap();

    delete_chat(&root, &store, &gone).unwrap();

    assert_eq!(
        titles(&list_chats(&root, &store, &active("")).unwrap()),
        vec!["Остаётся"]
    );
    let error = read_discussion(&root, &store.chat(&gone)).unwrap_err();
    assert!(
        matches!(
            error,
            SyncError::Discussion(DiscussionError::ChatNotFound { .. })
        ),
        "{error:?}"
    );
    assert_eq!(fs::read_to_string(&document).unwrap(), "# Решение\n");
}

#[test]
fn a_new_chat_never_takes_the_id_of_a_deleted_one() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let first = new_chat(&root, &store, CREATED_AT);
    let second = new_chat(&root, &store, CREATED_AT);
    delete_chat(&root, &store, &second).unwrap();

    let third = new_chat(&root, &store, CREATED_AT);

    assert_ne!(third, second);
    assert_ne!(third, first);
}

#[test]
fn the_single_discussion_of_an_earlier_version_becomes_the_first_chat_and_its_file_stays() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let earlier = Discussion {
        remarks: vec![
            question("Почему ядро на Rust?", FIRST_AT),
            answer(ANSWER, FIRST_AT),
            remark(RemarkKind::Document, "docs/decision.md", SECOND_AT),
        ],
    };
    let legacy = app.write_legacy(&root, "fake", &earlier);
    let store = app.discussions("fake");

    let chats = list_chats(&root, &store, &active("")).unwrap();

    assert_eq!(
        chats,
        vec![ChatEntry {
            id: chats[0].id.clone(),
            title: "Почему ядро на Rust?".into(),
            created_at: FIRST_AT.into(),
            last_at: SECOND_AT.into(),
            archived: false,
        }]
    );
    assert_eq!(
        read_discussion(&root, &store.chat(&chats[0].id)).unwrap(),
        earlier
    );

    let added = new_chat(&root, &store, THIRD_AT);
    let restarted = app.discussions("fake");
    assert_eq!(list_chats(&root, &restarted, &active("")).unwrap().len(), 2);
    assert_eq!(
        read_discussion(&root, &restarted.chat(&chats[0].id)).unwrap(),
        earlier
    );
    assert_eq!(
        read_discussion(&root, &restarted.chat(&added)).unwrap(),
        Discussion::default()
    );
    assert_eq!(
        serde_json::from_str::<Discussion>(&fs::read_to_string(&legacy).unwrap()).unwrap(),
        earlier
    );
}

#[test]
fn an_empty_discussion_of_an_earlier_version_leaves_no_chat() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    app.write_legacy(&root, "fake", &Discussion::default());

    assert_eq!(
        list_chats(&root, &app.discussions("fake"), &active("")).unwrap(),
        Vec::new()
    );
}

#[test]
fn the_first_question_of_a_chat_goes_to_the_notebook_as_typed() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let notebook = Notebook::answering(ANSWER);
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);

    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &notebook,
        &store.chat(&id),
        FIRST_AT,
    )
    .unwrap();

    assert_eq!(notebook.asked(), vec!["Почему ядро на Rust?".to_string()]);
}

#[test]
fn a_question_carries_the_last_pairs_of_its_own_chat_and_not_of_another() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let podcast = new_chat(&root, &store, CREATED_AT);
    let sync = new_chat(&root, &store, CREATED_AT);
    ask(
        &app,
        &root,
        "Как устроена синхронизация?",
        &Notebook::answering("Синхронизация сверяет хеши пакетов [1]."),
        &store.chat(&sync),
        FIRST_AT,
    )
    .unwrap();
    ask(
        &app,
        &root,
        "Сколько стоит подкаст?",
        &Notebook::answering("Подкаст стоит одну генерацию [1]."),
        &store.chat(&podcast),
        SECOND_AT,
    )
    .unwrap();
    let notebook = Notebook::answering(ANSWER);

    ask(
        &app,
        &root,
        "А где это в коде?",
        &notebook,
        &store.chat(&sync),
        THIRD_AT,
    )
    .unwrap();

    let asked = notebook.last_asked();
    assert!(asked.starts_with("Контекст разговора"), "{asked}");
    assert!(
        asked.contains("Вопрос: Как устроена синхронизация?"),
        "{asked}"
    );
    assert!(
        asked.contains("Ответ: Синхронизация сверяет хеши пакетов."),
        "{asked}"
    );
    assert!(asked.ends_with("А где это в коде?"), "{asked}");
    assert!(!asked.contains("подкаст"), "{asked}");
    assert_eq!(
        read_discussion(&root, &store.chat(&sync)).unwrap().remarks[2],
        question("А где это в коде?", THIRD_AT)
    );
}

#[test]
fn the_context_holds_three_pairs_at_most_without_summaries_documents_edits_or_secrets() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    app.write_legacy(
        &root,
        "fake",
        &Discussion {
            remarks: vec![
                question("первый вопрос", FIRST_AT),
                answer("первый ответ", FIRST_AT),
                question("второй вопрос", FIRST_AT),
                answer("второй ответ", FIRST_AT),
                remark(RemarkKind::Summary, "сводка проекта", FIRST_AT),
                question(
                    "третий вопрос: token = sk-abcdefghijklmnopqrstuvwxyz",
                    FIRST_AT,
                ),
                answer("третий ответ", FIRST_AT),
                remark(RemarkKind::Document, "docs/decision.md", FIRST_AT),
                remark(RemarkKind::Edits, "Итог правок: записано 1", FIRST_AT),
                question("четвёртый вопрос", SECOND_AT),
                answer("четвёртый ответ", SECOND_AT),
            ],
        },
    );
    let store = app.discussions("fake");
    let id = list_chats(&root, &store, &active("")).unwrap()[0]
        .id
        .clone();
    let notebook = Notebook::answering(ANSWER);

    ask(
        &app,
        &root,
        "А дальше?",
        &notebook,
        &store.chat(&id),
        THIRD_AT,
    )
    .unwrap();

    let asked = notebook.last_asked();
    for kept in [
        "второй ответ",
        "третий ответ",
        "четвёртый вопрос",
        "четвёртый ответ",
        "[строка вырезана: похожа на секрет]",
    ] {
        assert!(asked.contains(kept), "{kept}: {asked}");
    }
    for left_out in [
        "первый",
        "сводка проекта",
        "docs/decision.md",
        "Итог правок",
        "sk-abcdefghij",
    ] {
        assert!(!asked.contains(left_out), "{left_out}: {asked}");
    }
}

#[test]
fn the_oldest_pairs_drop_first_so_the_question_with_its_context_fits_the_limit() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);
    let notebook = Notebook::answering(ANSWER);
    for label in ["первый", "второй", "третий"] {
        let long = format!("{label} {}", "я".repeat(900));
        ask(&app, &root, &long, &notebook, &store.chat(&id), FIRST_AT).unwrap();
    }
    let asked_now = format!("новый {}", "ю".repeat(2_400));

    ask(
        &app,
        &root,
        &asked_now,
        &notebook,
        &store.chat(&id),
        SECOND_AT,
    )
    .unwrap();

    let asked = notebook.last_asked();
    assert!(asked.chars().count() <= 3_500, "{}", asked.chars().count());
    assert!(asked.contains("Вопрос: третий"), "{asked}");
    assert!(!asked.contains("первый"), "{asked}");
    assert!(asked.ends_with(&asked_now));
}

#[test]
fn a_question_the_notebook_did_not_answer_is_not_kept() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);
    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store.chat(&id),
        FIRST_AT,
    )
    .unwrap();

    let error = ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &Notebook::failing(),
        &store.chat(&id),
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
        read_discussion(&root, &store.chat(&id)).unwrap().remarks,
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
    let id = new_chat(&root, &store, CREATED_AT);
    let notebook = Notebook::answering(ANSWER);

    let error = ask(
        &app,
        &root,
        &"я".repeat(3_501),
        &notebook,
        &store.chat(&id),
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
        read_discussion(&root, &store.chat(&id)).unwrap(),
        Discussion::default()
    );
}

#[test]
fn a_question_at_the_limit_goes_to_the_notebook() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let notebook = Notebook::answering(ANSWER);
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);
    let at_the_limit = "я".repeat(3_500);

    ask(
        &app,
        &root,
        &at_the_limit,
        &notebook,
        &store.chat(&id),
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
    let id = new_chat(&root, &store, CREATED_AT);

    let error = ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store.chat(&id),
        FIRST_AT,
    )
    .unwrap_err();

    assert!(matches!(error, SyncError::NotSynced), "{error:?}");
    assert_eq!(
        read_discussion(&root, &store.chat(&id)).unwrap(),
        Discussion::default()
    );
}

#[test]
fn chats_of_projects_and_of_providers_are_kept_apart() {
    let app = app();
    let living_docs = app.synced_project("LivingDocs");
    let other = app.synced_project("Other");
    let store = app.discussions("fake");
    let id = new_chat(&living_docs, &store, CREATED_AT);
    rename_chat(&living_docs, &store, &id, "Свой").unwrap();

    assert_eq!(list_chats(&other, &store, &active("")).unwrap(), Vec::new());
    assert_eq!(
        list_chats(&living_docs, &app.discussions("notebooklm"), &active("")).unwrap(),
        Vec::new()
    );
    assert_eq!(
        titles(&list_chats(&living_docs, &store, &active("")).unwrap()),
        vec!["Свой"]
    );
}

#[test]
fn a_damaged_record_of_chats_is_an_error_naming_its_file_and_asks_nothing() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);
    let file = only_file(&app.discussions_dir("fake"));
    fs::write(&file, "{ \"chats\": [").unwrap();
    let notebook = Notebook::answering(ANSWER);

    let listed = list_chats(&root, &store, &active("")).unwrap_err();
    let asked = ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &notebook,
        &store.chat(&id),
        SECOND_AT,
    )
    .unwrap_err();
    let created = create_chat(&root, &store, at(SECOND_AT)).unwrap_err();

    for error in [&listed, &asked, &created] {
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
}

#[test]
fn a_damaged_record_of_chats_is_set_aside_by_starting_over_and_kept_beside() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    new_chat(&root, &store, CREATED_AT);
    let file = only_file(&app.discussions_dir("fake"));
    fs::write(&file, "{ \"chats\": [").unwrap();

    let kept = start_chats_over(&root, &store).unwrap();

    assert_eq!(fs::read_to_string(&kept).unwrap(), "{ \"chats\": [");
    assert_ne!(kept, file);
    assert_eq!(list_chats(&root, &store, &active("")).unwrap(), Vec::new());
    new_chat(&root, &store, SECOND_AT);
    assert_eq!(
        titles(&list_chats(&root, &store, &active("")).unwrap()),
        vec![NEW_CHAT]
    );
}

#[test]
fn a_damaged_discussion_of_an_earlier_version_is_left_in_place_by_starting_over() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let legacy = app.legacy_file(&root, "fake");
    fs::create_dir_all(legacy.parent().unwrap()).unwrap();
    fs::write(&legacy, "{ \"remarks\": [").unwrap();
    let store = app.discussions("fake");
    assert!(list_chats(&root, &store, &active("")).is_err());

    start_chats_over(&root, &store).unwrap();

    assert_eq!(list_chats(&root, &store, &active("")).unwrap(), Vec::new());
    assert_eq!(fs::read_to_string(&legacy).unwrap(), "{ \"remarks\": [");
}

#[test]
fn starting_over_leaves_a_sound_record_alone() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);
    rename_chat(&root, &store, &id, "Свой").unwrap();

    let error = start_chats_over(&root, &store).unwrap_err();

    assert!(matches!(error, SyncError::Refused(_)), "{error:?}");
    assert_eq!(
        titles(&list_chats(&root, &store, &active("")).unwrap()),
        vec!["Свой"]
    );
}

#[test]
fn chats_changed_at_once_by_many_threads_are_all_kept() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let (root, dir) = (root.clone(), app.discussions_dir("fake"));
            std::thread::spawn(move || {
                let store = FileDiscussionStore::new(dir);
                for _ in 0..10 {
                    create_chat(&root, &store, at(CREATED_AT)).unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }

    assert_eq!(
        list_chats(&root, &app.discussions("fake"), &active(""))
            .unwrap()
            .len(),
        80
    );
}

#[test]
fn a_secret_cut_short_by_the_context_still_never_reaches_the_notebook() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);
    let pasted = format!(
        "{} ghp_abcdefghijklmnopqrstuvwxyz0123456789ABCD",
        "я".repeat(570)
    );
    ask(
        &app,
        &root,
        &pasted,
        &Notebook::answering(ANSWER),
        &store.chat(&id),
        FIRST_AT,
    )
    .unwrap();
    let notebook = Notebook::answering(ANSWER);

    ask(
        &app,
        &root,
        "А дальше?",
        &notebook,
        &store.chat(&id),
        SECOND_AT,
    )
    .unwrap();

    let asked = notebook.last_asked();
    assert!(!asked.contains("ghp_abc"), "{asked}");
}

#[test]
fn a_question_kept_by_another_instance_while_the_notebook_answers_is_not_lost() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let id = new_chat(&root, &app.discussions("fake"), CREATED_AT);
    let (other_root, other_manifests, other_store, other_id) = (
        root.clone(),
        app.manifests.clone(),
        app.discussions("fake"),
        id.clone(),
    );
    let notebook = Notebook::answering_while(ANSWER, move || {
        ask_in_discussion(
            &other_root,
            "Кто выбрал Rust?",
            &Notebook::answering(ANSWER),
            &other_manifests,
            &other_store.chat(&other_id),
            at(SECOND_AT),
        )
        .unwrap();
    });

    ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &notebook,
        &app.discussions("fake").chat(&id),
        FIRST_AT,
    )
    .unwrap();

    assert_eq!(
        read_discussion(&root, &app.discussions("fake").chat(&id))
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
fn an_answer_the_chat_could_not_be_written_with_is_given_all_the_same_and_says_why() {
    type Spoil = fn(&Path);
    let spoilt: [(&str, Spoil); 2] = [
        ("damaged", |file| {
            fs::write(file, "{ \"chats\": [").unwrap();
        }),
        ("unreadable", |file| {
            fs::remove_file(file).unwrap();
            fs::create_dir(file).unwrap();
        }),
    ];
    for (how, spoil) in spoilt {
        let app = app();
        let root = app.synced_project("LivingDocs");
        let store = app.discussions("fake");
        let id = new_chat(&root, &store, CREATED_AT);
        let file = only_file(&app.discussions_dir("fake"));
        let spoilt_file = file.clone();
        let notebook = Notebook::answering_while(ANSWER, move || spoil(&spoilt_file));

        let given = ask(
            &app,
            &root,
            "Почему ядро на Rust?",
            &notebook,
            &store.chat(&id),
            FIRST_AT,
        )
        .unwrap();

        assert_eq!(given.answer, ANSWER, "{how}");
        assert_eq!(given.citations, vec![decisions_citation()], "{how}");
        let why = given.not_kept.expect(how);
        assert!(why.contains(&file.display().to_string()), "{how}: {why}");
    }
}

#[test]
fn an_answer_kept_in_its_chat_has_nothing_to_warn_of() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);

    let given = ask(
        &app,
        &root,
        "Почему ядро на Rust?",
        &Notebook::answering(ANSWER),
        &store.chat(&id),
        FIRST_AT,
    )
    .unwrap();

    assert_eq!(given.not_kept, None);
    assert!(
        serde_json::to_value(&given)
            .unwrap()
            .get("not_kept")
            .is_none()
    );
}

#[test]
fn an_answer_for_a_chat_deleted_while_the_notebook_answers_is_refused_and_the_chat_stays_gone() {
    let app = app();
    let root = app.synced_project("LivingDocs");
    let store = app.discussions("fake");
    let id = new_chat(&root, &store, CREATED_AT);
    let (other_root, other_store, other_id) = (root.clone(), app.discussions("fake"), id.clone());
    let notebook = Notebook::answering_while(ANSWER, move || {
        delete_chat(&other_root, &other_store, &other_id).unwrap();
    });

    let error = ask(
        &app,
        &root,
        "Кто выбрал Rust?",
        &notebook,
        &store.chat(&id),
        SECOND_AT,
    )
    .unwrap_err();

    assert!(
        matches!(
            error,
            SyncError::Discussion(DiscussionError::ChatNotFound { .. })
        ),
        "{error:?}"
    );
    assert_eq!(list_chats(&root, &store, &active("")).unwrap(), Vec::new());
}
