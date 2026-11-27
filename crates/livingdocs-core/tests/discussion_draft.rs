mod common;

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, FixedOffset};
use common::{built_at, commit_all, init_repo, pdf_fixture, write};
use livingdocs_core::discussion::{
    DocumentDraft, FileDiscussionStore, Remark, RemarkKind, ask_in_discussion, draft_document,
    read_discussion, write_draft,
};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::provider::{
    Answer, NotebookId, NotebookProvider, ProviderError, Reference, SourceId, SourceInfo,
};
use livingdocs_core::sync::{SyncError, sync_project};

/// A prepared answer: its text and `(number, package title, cited text)` references.
type Reply = (&'static str, Vec<(u32, &'static str, &'static str)>);

/// The fake notebook, synced for real, answering every question with the next prepared reply
/// and keeping the questions it was asked.
struct Scripted {
    fake: FakeProvider,
    replies: Mutex<VecDeque<Reply>>,
    asked: Mutex<Vec<String>>,
}

impl Scripted {
    fn new(replies: Vec<Reply>) -> Self {
        Self {
            fake: FakeProvider::new(),
            replies: Mutex::new(replies.into()),
            asked: Mutex::default(),
        }
    }

    fn asked(&self) -> Vec<String> {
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

/// A synced project beside the app's data folder, with a glossary, a decision, the client's
/// brief and code.
struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    manifests: FileManifestStore,
    discussions: FileDiscussionStore,
}

fn synced_project(provider: &Scripted) -> Project {
    let project = project();
    project.sync(provider);
    project
}

fn project() -> Project {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(
        &root,
        "CONTEXT.md",
        "# Глоссарий\n\nПакет — единица компоновки.\nОбсуждение хранит приложение.\n",
    );
    write(
        &root,
        "docs/adr/0001-core.md",
        "# Ядро на Rust\n\nЯдро на Rust, блокнот через notebooklm-py.\n",
    );
    write(
        &root,
        "docs/client/F-001.md",
        "# F-001\n\nREQ-001. Документ пишется по итогам обсуждения.\n",
    );
    write(&root, "src/lib.rs", "pub fn core() {}\n");
    let data = dir.path().join("data");
    Project {
        manifests: FileManifestStore::new(data.join("manifests")),
        discussions: FileDiscussionStore::new(data.join("discussions")),
        root,
        _dir: dir,
    }
}

const GLOSSARY: &str = "Глоссарий домена";
const KEPT_BY_APP: &str = "Обсуждение хранит приложение.";
const DRAFT: &str = "# Решение\n\nОбсуждение хранит приложение [1].\n";
/// Looks like a GitHub token to the redaction, as a credential pasted into a question would.
const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";

fn at() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-11-27T12:00:00+02:00").unwrap()
}

fn answer(text: &'static str) -> Reply {
    (text, vec![(1, GLOSSARY, KEPT_BY_APP)])
}

/// Byte offset of `part` in `text`, or a failure showing both.
fn offset(text: &str, part: &str) -> usize {
    text.find(part)
        .unwrap_or_else(|| panic!("no {part:?} in the request:\n{text}"))
}

impl Project {
    fn sync(&self, provider: &Scripted) {
        sync_project(&self.root, provider, &self.manifests, built_at()).unwrap();
    }

    fn ask(&self, question: &str, provider: &Scripted) {
        ask_in_discussion(
            &self.root,
            question,
            provider,
            &self.manifests,
            &self.discussions,
            at(),
        )
        .unwrap();
    }

    fn draft(&self, path: &str, provider: &Scripted) -> Result<DocumentDraft, SyncError> {
        draft_document(
            &self.root,
            path,
            provider,
            &self.manifests,
            &self.discussions,
        )
    }
}

/// The drafting of `path` is refused with a message naming it, before the notebook is asked.
fn assert_refused(project: &Project, path: &str, provider: &Scripted) {
    match project.draft(path, provider) {
        Err(SyncError::Refused(message)) => {
            assert!(message.contains(path), "{path}: {message}")
        }
        other => panic!("{path}: expected a refusal, got {other:?}"),
    }
    assert!(
        provider.asked().is_empty(),
        "{path}: {:?}",
        provider.asked()
    );
}

#[test]
fn paths_outside_the_documentation_the_notebook_gets_are_refused_before_asking() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    for path in [
        "docs/client/originals/x.md",
        "docs/mismatches/x.md",
        "docs/journal/2026-11-27/x.md",
        "docs/notes/x.md",
        "src/x.md",
        "x.md",
        "../x.md",
        "docs/../src/x.md",
        "docs/x.txt",
        "docs/x",
    ] {
        assert_refused(&project, path, &provider);
    }
}

/// Windows reads `Originals` and `originals.` as the originals folder, and the composer never
/// packages `.MD`, a dot name or a dot folder of the client: each would be a file nobody sees.
#[test]
fn paths_the_file_system_or_the_composer_reads_otherwise_are_refused() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    for path in [
        "docs/client/Originals/x.md",
        "docs/client/originals./x.md",
        "docs/client/originals /x.md",
        "docs/Decision.MD",
        "docs/.decision.md",
        "docs/client/.drafts/x.md",
        "docs/user-guide.md:notes.md",
        "docs/CON.md",
        "docs/x?.md",
    ] {
        assert_refused(&project, path, &provider);
    }
}

#[test]
fn an_absolute_path_is_refused_even_inside_the_project() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    let absolute = project.root.join("docs").join("decision.md");

    assert_refused(&project, &absolute.display().to_string(), &provider);
}

#[test]
fn a_path_of_a_file_already_there_is_refused() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    write(&project.root, "docs/decision.md", "# Было\n");

    assert_refused(&project, "docs/decision.md", &provider);
    assert_eq!(
        fs::read_to_string(project.root.join("docs/decision.md")).unwrap(),
        "# Было\n"
    );
}

#[cfg(windows)]
fn link(target: &Path, link: &Path) -> std::io::Result<()> {
    if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

#[cfg(unix)]
fn link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[test]
fn a_link_and_a_path_through_a_linked_folder_are_refused() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    let outside = project.root.parent().unwrap().join("outside");
    write(&outside, "notes.md", "# Чужой файл\n");
    let made = link(
        &outside.join("notes.md"),
        &project.root.join("docs/linked.md"),
    )
    .and_then(|()| link(&outside, &project.root.join("docs/specs")));
    if let Err(error) = made {
        eprintln!("SKIPPED a_link_and_a_path_through_a_linked_folder_are_refused: {error}");
        return;
    }

    assert_refused(&project, "docs/linked.md", &provider);
    assert_refused(&project, "docs/specs/new.md", &provider);
    assert!(!outside.join("new.md").exists());
}

#[test]
fn the_request_holds_every_remark_in_order_without_old_footnotes_and_asks_for_the_new_document() {
    let provider = Scripted::new(vec![
        answer("Обсуждение хранит приложение [1]."),
        answer("Да, и после перезапуска тоже [1]."),
        answer(DRAFT),
    ]);
    let project = synced_project(&provider);
    project.ask("Где живёт обсуждение?", &provider);
    project.ask("Переживёт ли оно перезапуск?", &provider);

    project.draft("docs/decision.md", &provider).unwrap();

    let asked = provider.asked();
    assert_eq!(asked.len(), 3);
    let request = &asked[2];
    let order = [
        "Вопрос: Где живёт обсуждение?",
        "Ответ: Обсуждение хранит приложение.",
        "Вопрос: Переживёт ли оно перезапуск?",
        "Ответ: Да, и после перезапуска тоже.",
        "Напиши новый документ `docs/decision.md`",
    ];
    let offsets: Vec<usize> = order.iter().map(|part| offset(request, part)).collect();
    assert!(offsets.is_sorted(), "{offsets:?} in:\n{request}");
    assert!(
        request.contains("только текстом документа в Markdown"),
        "{request}"
    );
    assert!(request.contains("на русском"), "{request}");
    assert!(!request.contains("[1]"), "{request}");
}

#[test]
fn a_secret_in_a_remark_does_not_reach_the_notebook_with_the_request() {
    let provider = Scripted::new(vec![answer("Принято [1]."), answer(DRAFT)]);
    let project = synced_project(&provider);
    project.ask(&format!("Токен для CI: {TOKEN}"), &provider);

    project.draft("docs/decision.md", &provider).unwrap();

    let request = &provider.asked()[1];
    assert!(!request.contains(TOKEN), "{request}");
    assert!(
        request.contains("[строка вырезана: похожа на секрет]"),
        "{request}"
    );
}

#[test]
fn a_request_over_the_limit_is_refused_without_asking_the_notebook() {
    let provider = Scripted::new(vec![answer("Принято [1].")]);
    let project = synced_project(&provider);
    project.ask(&"Длинная реплика. ".repeat(7_000), &provider);

    match project.draft("docs/decision.md", &provider) {
        Err(SyncError::Refused(message)) => {
            assert!(message.contains("«Новое обсуждение»"), "{message}")
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(provider.asked().len(), 1);
}

const DECISIONS: &str = "Архитектурные решения";
const CLIENT: &str = "Документация заказчика";
const IN_RUSSIAN: &str = "Отчёт о несоответствиях пишется на русском";

/// The draft of `docs/decision.md` the notebook writes with `reply`, after one question.
fn drafted(project: &Project, provider: &Scripted) -> DocumentDraft {
    project.ask("Где живёт обсуждение?", provider);
    project.draft("docs/decision.md", provider).unwrap()
}

#[test]
fn footnotes_of_the_draft_become_sources_with_exact_lines() {
    let provider = Scripted::new(vec![
        answer("Обсуждение хранит приложение [1]."),
        (
            "# Решение\n\nОбсуждение хранит приложение [1]. Ядро на Rust [2, 3].\n\
             Документ пишется по итогам обсуждения [3]. Старая цитата [4].\n",
            vec![
                (1, GLOSSARY, KEPT_BY_APP),
                (2, DECISIONS, "Ядро на Rust, блокнот через notebooklm-py."),
                (3, CLIENT, "REQ-001. Документ пишется по итогам обсуждения."),
                (4, GLOSSARY, "Этой строки в глоссарии больше нет."),
            ],
        ),
    ]);
    let project = synced_project(&provider);

    let draft = drafted(&project, &provider);

    assert_eq!(draft.path, "docs/decision.md");
    assert_eq!(
        draft.text,
        "# Решение\n\nОбсуждение хранит приложение. Ядро на Rust.\n\
         Документ пишется по итогам обсуждения. Старая цитата.\n\
         \n\
         ## Источники\n\
         \n\
         - [1] `CONTEXT.md:4-4` — техническая документация\n\
         - [2] `docs/adr/0001-core.md:3-3` — техническая документация\n\
         - [3] `docs/client/F-001.md:3-3` — документация заказчика\n\
         - [4] Глоссарий домена — без точных строк\n"
    );
    assert_eq!(draft.base_hash, None);
    assert_eq!(draft.warnings, Vec::<String>::new());
}

#[test]
fn a_footnote_on_a_client_pdf_gives_its_file_and_page() {
    let provider = Scripted::new(vec![
        answer("Принято [1]."),
        (
            "# Язык\n\nОтчёт пишется на русском [1].\n",
            vec![(1, CLIENT, IN_RUSSIAN)],
        ),
    ]);
    let project = project();
    let brief = project.root.join("docs/client/originals/brief.pdf");
    fs::create_dir_all(brief.parent().unwrap()).unwrap();
    fs::write(&brief, pdf_fixture("cyrillic-two-pages.pdf")).unwrap();
    project.sync(&provider);

    let draft = drafted(&project, &provider);

    assert_eq!(
        draft.text,
        "# Язык\n\nОтчёт пишется на русском.\n\n## Источники\n\n\
         - [1] `docs/client/originals/brief.pdf, стр. 2` — документация заказчика\n"
    );
}

#[test]
fn a_draft_without_footnotes_has_no_sources() {
    let provider = Scripted::new(vec![
        answer("Принято [1]."),
        ("# Решение\n\nБез сносок.\n", vec![]),
    ]);
    let project = synced_project(&provider);

    assert_eq!(
        drafted(&project, &provider).text,
        "# Решение\n\nБез сносок.\n"
    );
}

#[test]
fn a_draft_from_a_notebook_behind_the_last_commit_warns_of_it() {
    let provider = Scripted::new(vec![answer("Принято [1]."), answer(DRAFT)]);
    let project = project();
    init_repo(&project.root);
    commit_all(&project.root, "first");
    project.sync(&provider);
    write(&project.root, "docs/adr/0002-store.md", "# Хранилище\n");
    commit_all(&project.root, "second");

    assert_eq!(
        drafted(&project, &provider).warnings,
        vec![
            "Блокнот отстаёт от проекта: после последней синхронизации есть новые коммиты, \
             черновик может их не знать — нажмите «Синхронизировать» и оформите заново"
                .to_string()
        ]
    );
}

fn new_draft(path: &str, text: &str) -> DocumentDraft {
    DocumentDraft {
        path: path.to_string(),
        text: text.to_string(),
        base_hash: None,
        warnings: Vec::new(),
    }
}

impl Project {
    fn write(&self, draft: &DocumentDraft) -> Result<(), SyncError> {
        write_draft(&self.root, draft, &self.discussions, at())
    }

    /// The discussion as a new instance of the app reads it from the same folder.
    fn remarks(&self) -> Vec<Remark> {
        let store = FileDiscussionStore::new(self.discussions_dir());
        read_discussion(&self.root, &store).unwrap().remarks
    }

    fn discussions_dir(&self) -> PathBuf {
        self._dir.path().join("data").join("discussions")
    }
}

#[test]
fn writing_a_draft_creates_the_file_with_its_folders_and_marks_the_discussion() {
    let provider = Scripted::new(vec![answer("Принято [1]."), answer(DRAFT)]);
    let project = synced_project(&provider);
    project.ask("Где живёт обсуждение?", &provider);
    let draft = new_draft(
        "docs/client/requests/F-002.md",
        "# F-002\n\nНовая заявка.\n",
    );

    project.write(&draft).unwrap();

    let dir = project.root.join("docs/client/requests");
    assert_eq!(
        fs::read_to_string(dir.join("F-002.md")).unwrap(),
        "# F-002\n\nНовая заявка.\n"
    );
    let left: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["F-002.md".to_string()]);
    let remarks = project.remarks();
    assert_eq!(remarks.len(), 3);
    assert_eq!(
        remarks[2],
        Remark {
            kind: RemarkKind::Document,
            text: "docs/client/requests/F-002.md".into(),
            citations: Vec::new(),
            at: "2026-11-27T12:00:00+02:00".into(),
        }
    );

    project.draft("docs/decision.md", &provider).unwrap();
    let request = &provider.asked()[1];
    assert!(
        offset(request, "Ответ: Принято.")
            < offset(
                request,
                "Оформлен документ `docs/client/requests/F-002.md`."
            ),
        "{request}"
    );
}

#[test]
fn a_file_that_appeared_after_drafting_is_left_as_it_is() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    let draft = new_draft("docs/decision.md", "# Черновик\n");
    write(&project.root, "docs/decision.md", "# Чужая правка\n");

    match project.write(&draft) {
        Err(SyncError::Refused(message)) => {
            assert!(message.contains("docs/decision.md"), "{message}");
            assert!(message.contains("оформите заново"), "{message}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(project.root.join("docs/decision.md")).unwrap(),
        "# Чужая правка\n"
    );
    assert!(project.remarks().is_empty());
}

#[test]
fn writing_checks_the_path_again() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);

    for path in ["src/x.md", "docs/client/originals/x.md", "../x.md"] {
        assert!(
            matches!(
                project.write(&new_draft(path, "# Черновик\n")),
                Err(SyncError::Refused(_))
            ),
            "{path}"
        );
    }
    assert!(!project.root.join("src/x.md").exists());
    assert!(!project.root.join("docs/client/originals/x.md").exists());
    assert!(!project.root.parent().unwrap().join("x.md").exists());
}

#[test]
fn brackets_in_code_and_link_definitions_are_no_footnotes() {
    let provider = Scripted::new(vec![
        answer("Принято [1]."),
        (
            "# Код\n\n```rust\nlet first = items[0];\n```\n\nИндекс `items[1]` и ссылка [сайт][2] [1].\n\n[2]: https://example.com\n",
            vec![(1, GLOSSARY, KEPT_BY_APP)],
        ),
    ]);
    let project = synced_project(&provider);

    assert_eq!(
        drafted(&project, &provider).text,
        "# Код\n\n```rust\nlet first = items[0];\n```\n\nИндекс `items[1]` и ссылка [сайт][2].\n\n\
         [2]: https://example.com\n\n## Источники\n\n\
         - [1] `CONTEXT.md:4-4` — техническая документация\n"
    );
}

#[test]
fn footnotes_without_a_reference_leave_no_empty_sources() {
    let provider = Scripted::new(vec![
        answer("Принято [1]."),
        (
            "# Решение\n\nБез ссылки [2].\n",
            vec![(1, GLOSSARY, KEPT_BY_APP), (3, GLOSSARY, KEPT_BY_APP)],
        ),
    ]);
    let project = synced_project(&provider);

    assert_eq!(
        drafted(&project, &provider).text,
        "# Решение\n\nБез ссылки.\n"
    );
}

#[test]
fn a_damaged_discussion_stops_the_write_before_the_file_is_made() {
    let provider = Scripted::new(vec![answer("Принято [1].")]);
    let project = synced_project(&provider);
    project.ask("Где живёт обсуждение?", &provider);
    let kept = fs::read_dir(project.discussions_dir())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(&kept, "{").unwrap();

    let result = project.write(&new_draft("docs/decision.md", "# Решение\n"));

    assert!(
        matches!(result, Err(SyncError::Discussion(_))),
        "{result:?}"
    );
    assert!(!project.root.join("docs/decision.md").exists());
}

#[test]
fn writing_leaves_a_file_of_the_project_named_like_a_temp_file_alone() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    write(&project.root, "docs/decision.md.tmp", "мои заметки\n");

    project
        .write(&new_draft("docs/decision.md", "# Решение\n"))
        .unwrap();

    assert_eq!(
        fs::read_to_string(project.root.join("docs/decision.md.tmp")).unwrap(),
        "мои заметки\n"
    );
    let mut names: Vec<String> = fs::read_dir(project.root.join("docs"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["adr", "client", "decision.md", "decision.md.tmp"]);
}
