mod common;

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset};
use common::scripted_notebook::{Added, Reply, Scripted};
use common::{built_at, commit_all, init_repo, pdf_fixture, write};
use livingdocs_core::discussion::{
    DiffBlock, DiffKind, DiscussionStep, DocumentDraft, FileDiscussionStore, Remark, RemarkKind,
    ask_in_discussion, draft_document, draftable_documents, read_discussion, write_draft,
};
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::provider::ProviderError;
use livingdocs_core::sync::{SyncError, project_key, sync_project};

/// A synced project beside the app's data folder, with a glossary, a decision, the client's
/// brief and code.
struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    manifests: FileManifestStore,
    discussions: FileDiscussionStore,
    chat: String,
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
        chat: first_chat(&root, &data),
        root,
        _dir: dir,
    }
}

const GLOSSARY: &str = "Глоссарий домена";
const KEPT_BY_APP: &str = "Обсуждение хранит приложение.";
/// The plan of `docs/decision.md`, as the notebook answers the plan question.
const DECISION_PLAN: &str = "# Решение\n\n## Хранение\n";
/// Looks like a GitHub token to the redaction, as a credential pasted into a question would.
const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";

fn at() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-11-27T12:00:00+02:00").unwrap()
}

fn answer(text: &'static str) -> Reply {
    (text, vec![(1, GLOSSARY, KEPT_BY_APP)])
}

/// The answers of a draft: the plan, then each part of the document in order.
fn drafted_as(plan: &'static str, parts: Vec<Reply>) -> Vec<Reply> {
    let mut replies = vec![(plan, vec![])];
    replies.extend(parts);
    replies
}

/// `docs/decision.md` of one section citing the glossary.
fn decision_draft() -> Vec<Reply> {
    drafted_as(
        DECISION_PLAN,
        vec![answer("Обсуждение хранит приложение [1].")],
    )
}

/// The answer to a question of the discussion, then `draft`.
fn after_a_remark(draft: Vec<Reply>) -> Vec<Reply> {
    [vec![answer("Принято [1].")], draft].concat()
}

/// Byte offset of `part` in `text`, or a failure showing both.
fn offset(text: &str, part: &str) -> usize {
    text.find(part)
        .unwrap_or_else(|| panic!("no {part:?} in:\n{text}"))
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
            &self.discussions.chat(&self.chat),
            at(),
        )
        .unwrap();
    }

    fn draft(&self, path: &str, provider: &Scripted) -> Result<DocumentDraft, SyncError> {
        self.draft_noting_steps(path, provider).0
    }

    /// The draft and the steps it told, in order.
    fn draft_noting_steps(
        &self,
        path: &str,
        provider: &Scripted,
    ) -> (Result<DocumentDraft, SyncError>, Vec<DiscussionStep>) {
        let mut steps = Vec::new();
        let draft = draft_document(
            &self.root,
            path,
            provider,
            &self.manifests,
            &self.discussions.chat(&self.chat),
            &mut |step| steps.push(step),
        );
        (draft, steps)
    }

    /// The sources of the project's packages, as the manifest has them, in order of their ids.
    fn package_sources(&self) -> Vec<String> {
        let manifest = self
            .manifests
            .load(&project_key(&self.root).unwrap())
            .unwrap();
        let mut ids: Vec<String> = manifest
            .packages
            .values()
            .map(|entry| entry.source_id.0.clone())
            .collect();
        ids.sort();
        ids
    }
}

const MATERIALS: &str = "Материалы обсуждения";
/// `MAX_QUESTION_CHARS`: what one question to the notebook may carry.
const QUESTION_LIMIT: usize = 3_500;

/// The materials the notebook was given, in order.
fn materials_added(provider: &Scripted) -> Vec<Added> {
    provider
        .added()
        .into_iter()
        .filter(|added| added.title == MATERIALS)
        .collect()
}

/// The text of the last materials the notebook was given.
fn last_materials(provider: &Scripted) -> String {
    materials_added(provider)
        .pop()
        .expect("no discussion materials were uploaded")
        .content
}

/// The last question asked: short, and pointing at the discussion materials.
fn short_question(provider: &Scripted) -> String {
    short(provider.asked().pop().unwrap())
}

/// The questions of a draft, asked after the first `before`: each short, and pointing at the
/// discussion materials.
fn draft_questions(provider: &Scripted, before: usize) -> Vec<String> {
    provider
        .asked()
        .into_iter()
        .skip(before)
        .map(short)
        .collect()
}

fn short(question: String) -> String {
    let length = question.chars().count();
    assert!(length < QUESTION_LIMIT, "{length} chars:\n{question}");
    assert!(question.contains("«Материалы обсуждения»"), "{question}");
    question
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
fn a_draft_before_any_sync_is_not_synced_and_neither_uploads_nor_asks() {
    let provider = Scripted::new(vec![]);
    let project = project();

    let (draft, steps) = project.draft_noting_steps("docs/decision.md", &provider);

    assert!(matches!(draft, Err(SyncError::NotSynced)), "{draft:?}");
    assert!(provider.added().is_empty(), "{:?}", provider.added());
    assert!(provider.asked().is_empty(), "{:?}", provider.asked());
    assert_eq!(steps, Vec::<DiscussionStep>::new());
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
fn a_folder_or_a_file_not_in_utf8_is_refused_before_asking() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    fs::create_dir_all(project.root.join("docs/folder.md")).unwrap();
    fs::write(
        project.root.join("docs/latin1.md"),
        [b'#', b' ', 0xE9, b'\n'],
    )
    .unwrap();

    assert_refused(&project, "docs/folder.md", &provider);
    assert_refused(&project, "docs/latin1.md", &provider);
}

const STORE_PATH: &str = "docs/specs/store.md";
/// What the notebook got with the last sync; the file changed on disk after it.
const STORE_SYNCED: &str = "# Хранилище\n\nУстаревшая строка из блокнота.\n";
const STORE: &str = "# Хранилище\n\nОбсуждение хранит приложение.\nЧерновик пишет блокнот.\n\n\
                     ## Запись\n\nФайл пишется атомарно.\n";
const STORE_DRAFT: &str = "# Хранилище\n\nОбсуждение хранит приложение.\n\
                           Черновик пишет блокнот по тексту с диска.\nДифф считает ядро.\n\n\
                           ## Запись\n\nФайл пишется атомарно.\n";
const STORE_PLAN: &str = "# Хранилище\n## Запись\n";

/// `STORE_DRAFT` as the notebook writes it: the plan, the intro of the file on disk, then its one
/// section.
fn store_draft() -> Vec<Reply> {
    drafted_as(
        STORE_PLAN,
        vec![
            (
                "Обсуждение хранит приложение.\nЧерновик пишет блокнот по тексту с диска.\n\
                 Дифф считает ядро.",
                vec![],
            ),
            ("Файл пишется атомарно.", vec![]),
        ],
    )
}

/// Any rewrite of a document without sections of its own, so without an intro asked apart.
fn some_rewrite() -> Vec<Reply> {
    drafted_as("# Документ\n## Раздел\n", vec![("Обновлено.", vec![])])
}

/// A project synced with `STORE_SYNCED`, whose file on disk then became `on_disk`.
fn project_with_store(provider: &Scripted, on_disk: &str) -> Project {
    let project = project();
    write(&project.root, STORE_PATH, STORE_SYNCED);
    project.sync(provider);
    write(&project.root, STORE_PATH, on_disk);
    project
}

#[test]
fn rewriting_a_document_puts_the_remarks_and_its_text_from_disk_into_the_materials() {
    let provider = Scripted::new(
        [
            vec![answer("Обсуждение хранит приложение [1].")],
            store_draft(),
        ]
        .concat(),
    );
    let project = project_with_store(&provider, STORE);
    project.ask("Где живёт обсуждение?", &provider);

    let draft = project.draft(STORE_PATH, &provider).unwrap();

    let materials = last_materials(&provider);
    let order = [
        "# Материалы обсуждения\n\n## Обсуждение\n\n",
        "Вопрос: Где живёт обсуждение?",
        "Ответ: Обсуждение хранит приложение.",
        "## Текущий текст документа `docs/specs/store.md`\n\n",
        "Черновик пишет блокнот.\n\n## Запись\n\nФайл пишется атомарно.",
    ];
    let offsets: Vec<usize> = order.iter().map(|part| offset(&materials, part)).collect();
    assert!(offsets.is_sorted(), "{offsets:?} in:\n{materials}");
    assert!(
        !materials.contains("Устаревшая строка из блокнота."),
        "{materials}"
    );
    let questions = draft_questions(&provider, 1);
    assert_eq!(questions.len(), 3, "{questions:#?}");
    for question in &questions {
        assert!(question.contains("`docs/specs/store.md`"), "{question}");
        assert!(question.contains("текущий текст документа"), "{question}");
        assert!(!question.contains("Где живёт обсуждение?"), "{question}");
        assert!(!question.contains("Файл пишется атомарно."), "{question}");
        assert!(question.contains("Сохрани язык документа"), "{question}");
        assert!(!question.contains("Пиши на русском"), "{question}");
        assert!(!question.contains("нового документа"), "{question}");
    }
    assert!(
        questions[0].contains("Составь план документа `docs/specs/store.md`"),
        "{}",
        questions[0]
    );
    assert!(
        questions[1].contains("Перепиши вступление документа"),
        "{}",
        questions[1]
    );
    assert!(
        questions[2].contains("Перепиши раздел «Запись» документа"),
        "{}",
        questions[2]
    );
    assert!(
        questions[2].contains("Раздел «Источники» не пиши"),
        "{}",
        questions[2]
    );
    let mut expected = project.package_sources();
    expected.push(materials_added(&provider)[0].id.0.clone());
    expected.sort();
    for sources in &provider.asked_sources()[1..] {
        let mut asked: Vec<String> = sources.iter().map(|id| id.0.clone()).collect();
        asked.sort();
        assert_eq!(asked, expected);
    }
    assert_eq!(draft.path, STORE_PATH);
    assert_eq!(draft.text, STORE_DRAFT);
    assert!(draft.base_hash.is_some());
    assert_eq!(draft.warnings, Vec::<String>::new());
}

#[test]
fn a_draft_stopped_by_the_person_is_told_cancelled_and_leaves_the_document_as_it_was() {
    let provider = Scripted::cancelled_from(1, after_a_remark(store_draft()));
    let project = project_with_store(&provider, STORE);
    project.ask("Где живёт обсуждение?", &provider);

    let error = project.draft(STORE_PATH, &provider).unwrap_err();

    assert!(
        matches!(
            error,
            SyncError::Provider(ProviderError::Cancelled { started: None })
        ),
        "{error:?}"
    );
    assert_eq!(
        fs::read_to_string(project.root.join(STORE_PATH)).unwrap(),
        STORE
    );
}

#[test]
fn a_secret_in_the_document_does_not_reach_the_notebook_and_is_warned_of() {
    let provider = Scripted::new(after_a_remark(store_draft()));
    let project = project_with_store(&provider, &format!("{STORE}\nТокен CI: {TOKEN}\n"));
    project.ask("Где живёт обсуждение?", &provider);

    let draft = project.draft(STORE_PATH, &provider).unwrap();

    let materials = last_materials(&provider);
    assert!(!materials.contains(TOKEN), "{materials}");
    assert!(
        materials.contains("[строка вырезана: похожа на секрет]"),
        "{materials}"
    );
    assert!(!short_question(&provider).contains(TOKEN));
    assert_eq!(
        draft.warnings,
        vec![
            "Строки документа, похожие на секрет, не ушли в блокнот: он их не видел и мог \
             выкинуть — проверьте дифф"
                .to_string()
        ]
    );
}

/// A block whose first line is `old_start` of the text before and `new_start` of the one after.
fn block(kind: DiffKind, (old_start, new_start): (usize, usize), lines: &[&str]) -> DiffBlock {
    DiffBlock {
        kind,
        old_start,
        new_start,
        lines: lines.iter().map(|line| line.to_string()).collect(),
    }
}

/// `STORE` to `STORE_DRAFT`, worked out by hand.
fn store_diff() -> Vec<DiffBlock> {
    vec![
        block(
            DiffKind::Unchanged,
            (1, 1),
            &["# Хранилище", "", "Обсуждение хранит приложение."],
        ),
        block(DiffKind::Removed, (4, 4), &["Черновик пишет блокнот."]),
        block(
            DiffKind::Added,
            (5, 4),
            &[
                "Черновик пишет блокнот по тексту с диска.",
                "Дифф считает ядро.",
            ],
        ),
        block(
            DiffKind::Unchanged,
            (5, 6),
            &["", "## Запись", "", "Файл пишется атомарно."],
        ),
    ]
}

#[test]
fn the_draft_of_a_document_there_carries_its_diff_in_blocks() {
    let provider = Scripted::new(after_a_remark(store_draft()));
    let project = project_with_store(&provider, STORE);
    project.ask("Где живёт обсуждение?", &provider);

    assert_eq!(
        project.draft(STORE_PATH, &provider).unwrap().diff,
        store_diff()
    );
}

#[test]
fn line_endings_of_the_file_on_disk_make_no_difference_in_the_diff() {
    let provider = Scripted::new(after_a_remark(store_draft()));
    let project = project_with_store(&provider, &STORE.replace('\n', "\r\n"));
    project.ask("Где живёт обсуждение?", &provider);

    assert_eq!(
        project.draft(STORE_PATH, &provider).unwrap().diff,
        store_diff()
    );
}

#[test]
fn the_draft_of_a_new_document_is_all_added() {
    let provider = Scripted::new(after_a_remark(decision_draft()));
    let project = synced_project(&provider);

    assert_eq!(
        drafted(&project, &provider).diff,
        vec![block(
            DiffKind::Added,
            (1, 1),
            &[
                "# Решение",
                "",
                "## Хранение",
                "",
                "Обсуждение хранит приложение.",
                "",
                "## Источники",
                "",
                "- [1] `CONTEXT.md:4-4` — техническая документация",
            ],
        )]
    );
}

#[test]
fn only_a_document_with_a_pdf_of_the_same_name_beside_it_warns_of_its_twin() {
    let provider = Scripted::new([after_a_remark(some_rewrite()), some_rewrite()].concat());
    let project = synced_project(&provider);
    fs::write(project.root.join("docs/client/F-001.pdf"), b"%PDF-1.4\n").unwrap();
    project.ask("Где живёт обсуждение?", &provider);

    let with_twin = project.draft("docs/client/F-001.md", &provider).unwrap();
    let without = project.draft("docs/adr/0001-core.md", &provider).unwrap();

    assert_eq!(
        with_twin.warnings,
        vec!["У файла есть PDF-двойник `docs/client/F-001.pdf` — он не обновится".to_string()]
    );
    assert_eq!(without.warnings, Vec::<String>::new());
}

#[test]
fn a_twin_with_its_extension_in_capitals_is_named_as_it_lies() {
    let provider = Scripted::new(after_a_remark(some_rewrite()));
    let project = synced_project(&provider);
    fs::write(project.root.join("docs/client/F-001.PDF"), b"%PDF-1.4\n").unwrap();
    project.ask("Где живёт обсуждение?", &provider);

    assert_eq!(
        project
            .draft("docs/client/F-001.md", &provider)
            .unwrap()
            .warnings,
        vec!["У файла есть PDF-двойник `docs/client/F-001.PDF` — он не обновится".to_string()]
    );
}

/// On a file system that ignores case, `Store.md` would rewrite `store.md` and rename it.
#[test]
fn a_document_typed_in_another_case_than_on_disk_is_refused_with_its_name() {
    let provider = Scripted::new(vec![]);
    let project = project_with_store(&provider, STORE);
    if !project.root.join("docs/specs/Store.md").exists() {
        eprintln!("SKIPPED: the file system tells names apart by case");
        return;
    }

    match project.draft("docs/specs/Store.md", &provider) {
        Err(SyncError::Refused(message)) => {
            assert!(message.contains("`store.md`"), "{message}")
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert!(provider.asked().is_empty());
}

const OLD_SOURCES: &str = "\n## Источники\n\n- [1] `docs/adr/0001-core.md:3-3` — техническая \
                           документация\n";

#[test]
fn the_old_sources_neither_reach_the_notebook_nor_stay_twice_in_the_draft() {
    let provider = Scripted::new(after_a_remark(drafted_as(
        STORE_PLAN,
        vec![
            answer("Обсуждение хранит приложение [1]."),
            (
                "Файл пишется атомарно.\n\n## Источники\n\n\
                 - [1] `docs/adr/0001-core.md:3-3` — техническая документация\n",
                vec![],
            ),
        ],
    )));
    let project = project_with_store(&provider, &format!("{STORE}{OLD_SOURCES}"));
    project.ask("Где живёт обсуждение?", &provider);

    let draft = project.draft(STORE_PATH, &provider).unwrap();

    let materials = last_materials(&provider);
    assert!(!materials.contains("0001-core.md:3-3"), "{materials}");
    assert!(materials.contains("Файл пишется атомарно."), "{materials}");
    assert_eq!(
        draft.text,
        "# Хранилище\n\nОбсуждение хранит приложение.\n\n## Запись\n\nФайл пишется атомарно.\
         \n\n## Источники\n\n- [1] `CONTEXT.md:4-4` — техническая документация\n"
    );
}

#[test]
fn bracketed_numbers_of_the_document_past_the_references_stay_and_are_warned_of() {
    let provider = Scripted::new(after_a_remark(drafted_as(
        STORE_PLAN,
        vec![
            answer("См. пункт [7] приложения. Обсуждение хранит приложение [1]."),
            ("Файл пишется атомарно.", vec![]),
        ],
    )));
    let project = project_with_store(
        &provider,
        "# Хранилище\n\nСм. пункт [7] приложения.\n\n## Запись\n\nАтомарно.\n",
    );
    project.ask("Где живёт обсуждение?", &provider);

    let draft = project.draft(STORE_PATH, &provider).unwrap();

    assert!(
        draft.text.starts_with(
            "# Хранилище\n\nСм. пункт [7] приложения. Обсуждение хранит приложение.\n"
        ),
        "{}",
        draft.text
    );
    assert_eq!(
        draft.warnings,
        vec![
            "В документе есть числа в квадратных скобках, как у сносок: если блокнот сослался \
             на источник с тем же номером, число пропало — проверьте дифф"
                .to_string()
        ]
    );
}

#[test]
fn a_placeholder_of_a_cut_line_in_the_draft_is_warned_of_before_it_replaces_the_line() {
    let provider = Scripted::new(after_a_remark(drafted_as(
        STORE_PLAN,
        vec![("[строка вырезана: похожа на секрет]", vec![])],
    )));
    let project = project_with_store(&provider, &format!("# Хранилище\n\nТокен CI: {TOKEN}\n"));
    project.ask("Где живёт обсуждение?", &provider);

    let draft = project.draft(STORE_PATH, &provider).unwrap();

    assert!(
        draft.warnings.contains(
            &"В черновике осталась пометка «[строка вырезана: похожа на секрет]»: «Записать» \
              положит её в файл вместо исходной строки"
                .to_string()
        ),
        "{:?}",
        draft.warnings
    );
}

#[test]
fn a_byte_order_mark_makes_no_difference_in_the_diff() {
    let provider = Scripted::new(after_a_remark(store_draft()));
    let project = project_with_store(&provider, &format!("\u{FEFF}{STORE}"));
    project.ask("Где живёт обсуждение?", &provider);

    assert_eq!(
        project.draft(STORE_PATH, &provider).unwrap().diff,
        store_diff()
    );
}

#[test]
fn a_document_far_longer_than_a_question_is_drafted_through_the_materials() {
    let long = format!(
        "{}\n## Запись\n\nФайл пишется атомарно.\n",
        "Длинная строка документа.\n".repeat(5_000)
    );
    let provider = Scripted::new(store_draft());
    let project = project_with_store(&provider, &long);

    let draft = project.draft(STORE_PATH, &provider).unwrap();

    assert_eq!(draft.text, STORE_DRAFT);
    assert!(last_materials(&provider).contains(&long));
    assert_eq!(draft_questions(&provider, 0).len(), 3);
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
fn the_materials_of_a_new_document_hold_every_remark_in_order_without_old_footnotes_alone() {
    let provider = Scripted::new(
        [
            vec![
                answer("Обсуждение хранит приложение [1]."),
                answer("Да, и после перезапуска тоже [1]."),
            ],
            decision_draft(),
        ]
        .concat(),
    );
    let project = synced_project(&provider);
    project.ask("Где живёт обсуждение?", &provider);
    project.ask("Переживёт ли оно перезапуск?", &provider);

    project.draft("docs/decision.md", &provider).unwrap();

    assert_eq!(materials_added(&provider).len(), 1);
    assert_eq!(
        last_materials(&provider),
        "# Материалы обсуждения\n\n## Обсуждение\n\n\
         Вопрос: Где живёт обсуждение?\n\n\
         Ответ: Обсуждение хранит приложение.\n\n\
         Вопрос: Переживёт ли оно перезапуск?\n\n\
         Ответ: Да, и после перезапуска тоже.\n"
    );
    let questions = draft_questions(&provider, 2);
    assert_eq!(questions.len(), 2, "{questions:#?}");
    for question in &questions {
        assert!(
            question.contains("нового документа `docs/decision.md`"),
            "{question}"
        );
        assert!(question.contains("Пиши на русском"), "{question}");
        assert!(!question.contains("текущий текст"), "{question}");
        assert!(!question.contains("Где живёт обсуждение?"), "{question}");
    }
}

#[test]
fn the_plan_is_asked_first_then_a_question_per_section_with_the_whole_plan() {
    let provider = Scripted::new(drafted_as(
        "# Руководство\n\n## Установка [1]\n## Окно\n## Источники\n## Ограничения\n",
        vec![
            ("Установка.", vec![]),
            ("Окно.", vec![]),
            ("Ограничения.", vec![]),
        ],
    ));
    let project = synced_project(&provider);

    project.draft("docs/guide.md", &provider).unwrap();

    let questions = draft_questions(&provider, 0);
    assert_eq!(questions.len(), 4, "{questions:#?}");
    let plan = &questions[0];
    assert!(
        plan.contains("Составь план нового документа `docs/guide.md`"),
        "{plan}"
    );
    assert!(plan.contains("`# …`"), "{plan}");
    assert!(plan.contains("`## …`"), "{plan}");
    let outline = "# Руководство\n## Установка\n## Окно\n## Ограничения";
    for (question, section) in questions[1..]
        .iter()
        .zip(["Установка", "Окно", "Ограничения"])
    {
        assert!(
            question.contains(&format!(
                "Напиши раздел «{section}» нового документа `docs/guide.md`"
            )),
            "{question}"
        );
        assert!(question.contains(outline), "{question}");
        assert!(
            question.contains("только текстом этого раздела в Markdown"),
            "{question}"
        );
        assert!(question.contains("не длиннее 5000 знаков"), "{question}");
        assert!(!question.contains("объёмом"), "{question}");
        assert!(
            question.contains("Раздел «Источники» не пиши"),
            "{question}"
        );
    }
}

#[test]
fn the_sections_are_joined_in_the_order_of_the_plan_under_its_title() {
    let provider = Scripted::new(drafted_as(
        "Вот план:\n\n# Руководство\n\n## Установка\n\nКак поставить.\n\n## Окно\n",
        vec![
            (
                "## Установка\n\nПоставьте Rust.\n\n### Блокнот\n\nВойдите в Gemini.\n",
                vec![],
            ),
            (
                "# Окно\n\nТри колонки.\n\n## Источники\n\n- [1] старое\n",
                vec![],
            ),
        ],
    ));
    let project = synced_project(&provider);

    let draft = project.draft("docs/guide.md", &provider).unwrap();

    assert_eq!(
        draft.text,
        "# Руководство\n\n## Установка\n\nПоставьте Rust.\n\n### Блокнот\n\nВойдите в Gemini.\
         \n\n## Окно\n\nТри колонки.\n"
    );
}

#[test]
fn a_plan_without_a_title_keeps_the_title_on_disk() {
    let provider = Scripted::new(drafted_as(
        "## Запись\n",
        vec![
            ("Обсуждение хранит приложение.", vec![]),
            ("Файл пишется атомарно.", vec![]),
        ],
    ));
    let project = project_with_store(&provider, STORE);

    let draft = project.draft(STORE_PATH, &provider).unwrap();

    assert_eq!(
        draft.text,
        "# Хранилище\n\nОбсуждение хранит приложение.\n\n## Запись\n\nФайл пишется атомарно.\n"
    );
}

#[test]
fn a_document_without_an_intro_is_asked_for_its_sections_alone() {
    let provider = Scripted::new(drafted_as(
        "# Хранилище\n## Запись\n",
        vec![("Файл пишется атомарно.", vec![])],
    ));
    let project = project_with_store(&provider, "# Хранилище\n\n## Запись\n\nСтарое.\n");

    let draft = project.draft(STORE_PATH, &provider).unwrap();

    let questions = draft_questions(&provider, 0);
    assert_eq!(questions.len(), 2, "{questions:#?}");
    assert!(
        questions[1].contains("Перепиши раздел «Запись»"),
        "{}",
        questions[1]
    );
    assert_eq!(
        draft.text,
        "# Хранилище\n\n## Запись\n\nФайл пишется атомарно.\n"
    );
}

/// All of it would be an intro, and the sections of the plan would write it again.
#[test]
fn a_document_without_sections_is_rewritten_by_the_plan_alone() {
    let provider = Scripted::new(drafted_as(
        STORE_PLAN,
        vec![("Файл пишется атомарно.", vec![])],
    ));
    let project = project_with_store(&provider, "# Хранилище\n\nПервый абзац.\n\nВторой.\n");

    let draft = project.draft(STORE_PATH, &provider).unwrap();

    assert_eq!(draft_questions(&provider, 0).len(), 2);
    assert_eq!(
        draft.text,
        "# Хранилище\n\n## Запись\n\nФайл пишется атомарно.\n"
    );
}

#[test]
fn a_section_new_to_the_document_is_asked_to_be_written_not_rewritten() {
    let provider = Scripted::new(drafted_as(
        "# Хранилище\n## Запись\n## Ограничения\n",
        vec![
            ("Вступление.", vec![]),
            ("Атомарно.", vec![]),
            ("Без сети.", vec![]),
        ],
    ));
    let project = project_with_store(&provider, STORE);

    project.draft(STORE_PATH, &provider).unwrap();

    let questions = draft_questions(&provider, 0);
    assert!(
        questions[2].contains("Перепиши раздел «Запись» документа `docs/specs/store.md`"),
        "{}",
        questions[2]
    );
    assert!(
        questions[3].contains("Напиши новый раздел «Ограничения» документа `docs/specs/store.md`"),
        "{}",
        questions[3]
    );
}

#[test]
fn a_section_answer_repeating_the_title_and_its_heading_keeps_one_heading() {
    let provider = Scripted::new(drafted_as(
        DECISION_PLAN,
        vec![("# Решение\n\n## Хранение\n\nХранит приложение.", vec![])],
    ));
    let project = synced_project(&provider);

    let draft = project.draft("docs/decision.md", &provider).unwrap();

    assert_eq!(
        draft.text,
        "# Решение\n\n## Хранение\n\nХранит приложение.\n"
    );
}

#[test]
fn a_plan_of_more_than_twenty_sections_fails_the_draft_before_any_section_is_asked() {
    let headings: String = (1..=21).map(|n| format!("## Раздел {n}\n")).collect();
    let plan: &'static str = Box::leak(format!("# Руководство\n{headings}").into_boxed_str());
    let provider = Scripted::new(vec![(plan, vec![])]);
    let project = synced_project(&provider);

    let draft = project.draft("docs/guide.md", &provider);

    match draft {
        Err(SyncError::DraftNotComposed(message)) => {
            assert!(message.contains("`docs/guide.md`"), "{message}");
            assert!(message.contains("21"), "{message}");
            assert!(message.contains("20"), "{message}");
        }
        other => panic!("expected a plan too long, got {other:?}"),
    }
    assert_eq!(provider.asked().len(), 1);
}

#[test]
fn the_sources_of_all_sections_go_in_one_sequence_each_line_once() {
    let provider = Scripted::new(drafted_as(
        "# Решение\n## Хранение\n## Ядро\n",
        vec![
            (
                "По обсуждению [1]. Обсуждение хранит приложение [2].",
                vec![
                    (1, MATERIALS, "Вопрос: Где живёт обсуждение?"),
                    (2, GLOSSARY, KEPT_BY_APP),
                ],
            ),
            (
                "Ядро на Rust [1]. Его хранит приложение [2]. Заявка [3].",
                vec![
                    (1, DECISIONS, "Ядро на Rust, блокнот через notebooklm-py."),
                    (2, GLOSSARY, KEPT_BY_APP),
                    (3, CLIENT, "REQ-001. Документ пишется по итогам обсуждения."),
                ],
            ),
        ],
    ));
    let project = synced_project(&provider);

    let draft = project.draft("docs/decision.md", &provider).unwrap();

    assert_eq!(
        draft.text,
        "# Решение\n\n## Хранение\n\nПо обсуждению. Обсуждение хранит приложение.\n\n\
         ## Ядро\n\nЯдро на Rust. Его хранит приложение. Заявка.\n\n## Источники\n\n\
         - [1] `CONTEXT.md:4-4` — техническая документация\n\
         - [2] `docs/adr/0001-core.md:3-3` — техническая документация\n\
         - [3] `docs/client/F-001.md:3-3` — документация заказчика\n"
    );
}

/// The discussion as it is kept, to tell that a failed draft left it as it was.
fn kept_remarks(project: &Project) -> Vec<Remark> {
    read_discussion(&project.root, &project.discussions.chat(&project.chat))
        .unwrap()
        .remarks
}

#[test]
fn a_plan_without_sections_fails_the_draft_before_any_section_is_asked() {
    let provider = Scripted::new(after_a_remark(vec![(
        "# Руководство\n\nУстановка, окно, ограничения.\n",
        vec![],
    )]));
    let project = synced_project(&provider);
    project.ask("Где живёт обсуждение?", &provider);
    let before = kept_remarks(&project);

    let draft = project.draft("docs/guide.md", &provider);

    match draft {
        Err(SyncError::DraftNotComposed(message)) => {
            assert!(message.contains("`docs/guide.md`"), "{message}");
            assert!(message.contains("план"), "{message}");
        }
        other => panic!("expected no plan, got {other:?}"),
    }
    assert_eq!(provider.asked().len(), 2);
    assert_eq!(kept_remarks(&project), before);
}

#[test]
fn a_plan_too_long_for_a_section_question_fails_the_draft_before_any_section_is_asked() {
    let long_name = "очень длинное название раздела ".repeat(6);
    let headings: String = (1..=20)
        .map(|n| format!("## Раздел {n}: {long_name}\n"))
        .collect();
    let plan: &'static str = Box::leak(format!("# Руководство\n{headings}").into_boxed_str());
    let provider = Scripted::new(vec![(plan, vec![])]);
    let project = synced_project(&provider);

    let draft = project.draft("docs/guide.md", &provider);

    match draft {
        Err(SyncError::DraftNotComposed(message)) => {
            assert!(message.contains("`docs/guide.md`"), "{message}");
            assert!(message.contains("3500"), "{message}");
        }
        other => panic!("expected a plan too long, got {other:?}"),
    }
    assert_eq!(provider.asked().len(), 1);
}

#[test]
fn a_failed_plan_or_section_fails_the_whole_draft_and_leaves_the_discussion() {
    for answered in [1, 3] {
        let provider = Scripted::failing_from(
            answered,
            after_a_remark(drafted_as(
                "# Решение\n## Хранение\n## Ядро\n",
                vec![("Хранит приложение.", vec![])],
            )),
        );
        let project = synced_project(&provider);
        project.ask("Где живёт обсуждение?", &provider);
        let before = kept_remarks(&project);

        let draft = project.draft("docs/decision.md", &provider);

        assert!(matches!(draft, Err(SyncError::Provider(_))), "{draft:?}");
        assert_eq!(provider.asked().len(), answered + 1, "{answered}");
        assert_eq!(kept_remarks(&project), before);
        assert!(!project.root.join("docs/decision.md").exists());
    }
}

#[test]
fn a_secret_in_a_remark_does_not_reach_the_notebook_with_the_request() {
    let provider = Scripted::new(after_a_remark(decision_draft()));
    let project = synced_project(&provider);
    project.ask(&format!("Токен для CI: {TOKEN}"), &provider);

    project.draft("docs/decision.md", &provider).unwrap();

    let materials = last_materials(&provider);
    assert!(!materials.contains(TOKEN), "{materials}");
    assert!(
        materials.contains("[строка вырезана: похожа на секрет]"),
        "{materials}"
    );
    assert!(!short_question(&provider).contains(TOKEN));
}

#[test]
fn a_discussion_far_longer_than_a_question_is_drafted_through_the_materials() {
    let provider = Scripted::new(
        [
            vec![answer("Принято [1].")],
            after_a_remark(decision_draft()),
        ]
        .concat(),
    );
    let project = synced_project(&provider);
    let within_the_limit_alone = "Длинная реплика. ".repeat(200);
    project.ask(&within_the_limit_alone, &provider);
    project.ask(&within_the_limit_alone, &provider);

    project.draft("docs/decision.md", &provider).unwrap();

    let materials = last_materials(&provider);
    assert_eq!(
        materials
            .matches(&format!("Вопрос: {within_the_limit_alone}"))
            .count(),
        2,
        "{materials}"
    );
    short_question(&provider);
}

#[test]
fn drafting_again_uploads_the_materials_only_after_a_new_remark_or_an_edit_of_the_file() {
    let provider = Scripted::new(
        [
            after_a_remark(store_draft()),
            store_draft(),
            store_draft(),
            after_a_remark(store_draft()),
        ]
        .concat(),
    );
    let project = project_with_store(&provider, STORE);
    project.ask("Где живёт обсуждение?", &provider);
    project.draft(STORE_PATH, &provider).unwrap();

    project.draft(STORE_PATH, &provider).unwrap();
    assert_eq!(materials_added(&provider).len(), 1);

    write(&project.root, STORE_PATH, &format!("{STORE}\nПравка.\n"));
    project.draft(STORE_PATH, &provider).unwrap();
    project.ask("А после перезапуска?", &provider);
    project.draft(STORE_PATH, &provider).unwrap();

    let added = materials_added(&provider);
    assert_eq!(added.len(), 3, "{added:?}");
    assert!(added[1].content.contains("Правка."), "{}", added[1].content);
    assert!(
        added[2].content.contains("Вопрос: А после перезапуска?"),
        "{}",
        added[2].content
    );
    assert_eq!(
        provider.deleted(),
        vec![added[0].id.clone(), added[1].id.clone()]
    );
}

#[test]
fn a_draft_tells_the_upload_of_the_materials_the_plan_then_each_part() {
    let provider = Scripted::new([after_a_remark(store_draft()), decision_draft()].concat());
    let project = project_with_store(&provider, STORE);
    project.ask("Где живёт обсуждение?", &provider);

    let (rewrite, uploading) = project.draft_noting_steps(STORE_PATH, &provider);
    let (new, reused) = project.draft_noting_steps("docs/decision.md", &provider);

    rewrite.unwrap();
    new.unwrap();
    assert_eq!(
        uploading,
        vec![
            DiscussionStep::Materials,
            DiscussionStep::Planning,
            DiscussionStep::Intro,
            DiscussionStep::Section { number: 1, of: 1 },
        ]
    );
    assert_eq!(
        reused,
        vec![
            DiscussionStep::Materials,
            DiscussionStep::Planning,
            DiscussionStep::Section { number: 1, of: 1 },
        ]
    );
}

#[test]
fn drafting_again_without_a_new_remark_asks_without_uploading() {
    let provider = Scripted::new([after_a_remark(decision_draft()), decision_draft()].concat());
    let project = synced_project(&provider);
    project.ask("Где живёт обсуждение?", &provider);
    project.draft("docs/decision.md", &provider).unwrap();

    let (again, steps) = project.draft_noting_steps("docs/decision.md", &provider);

    again.unwrap();
    assert_eq!(
        steps,
        vec![
            DiscussionStep::Planning,
            DiscussionStep::Section { number: 1, of: 1 },
        ]
    );
}

#[test]
fn footnotes_on_the_materials_stay_out_of_the_sources() {
    let provider = Scripted::new(after_a_remark(drafted_as(
        DECISION_PLAN,
        vec![(
            "По обсуждению [1]. Обсуждение хранит приложение [2].",
            vec![
                (1, MATERIALS, "Вопрос: Где живёт обсуждение?"),
                (2, GLOSSARY, KEPT_BY_APP),
            ],
        )],
    )));
    let project = synced_project(&provider);

    assert_eq!(
        drafted(&project, &provider).text,
        "# Решение\n\n## Хранение\n\nПо обсуждению. Обсуждение хранит приложение.\n\n\
         ## Источники\n\n- [1] `CONTEXT.md:4-4` — техническая документация\n"
    );
}

#[test]
fn a_draft_citing_the_materials_alone_has_no_sources() {
    let provider = Scripted::new(after_a_remark(drafted_as(
        DECISION_PLAN,
        vec![(
            "По обсуждению [1].",
            vec![(1, MATERIALS, "Вопрос: Где живёт обсуждение?")],
        )],
    )));
    let project = synced_project(&provider);

    assert_eq!(
        drafted(&project, &provider).text,
        "# Решение\n\n## Хранение\n\nПо обсуждению.\n"
    );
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
    let provider = Scripted::new(after_a_remark(drafted_as(
        DECISION_PLAN,
        vec![(
            "Обсуждение хранит приложение [1]. Ядро на Rust [2, 3].\n\
             Документ пишется по итогам обсуждения [3]. Старая цитата [4].\n",
            vec![
                (1, GLOSSARY, KEPT_BY_APP),
                (2, DECISIONS, "Ядро на Rust, блокнот через notebooklm-py."),
                (3, CLIENT, "REQ-001. Документ пишется по итогам обсуждения."),
                (4, GLOSSARY, "Этой строки в глоссарии больше нет."),
            ],
        )],
    )));
    let project = synced_project(&provider);

    let draft = drafted(&project, &provider);

    assert_eq!(draft.path, "docs/decision.md");
    assert_eq!(
        draft.text,
        "# Решение\n\n## Хранение\n\nОбсуждение хранит приложение. Ядро на Rust.\n\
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
    let provider = Scripted::new(after_a_remark(drafted_as(
        "# Язык\n## Отчёт\n",
        vec![(
            "Отчёт пишется на русском [1].",
            vec![(1, CLIENT, IN_RUSSIAN)],
        )],
    )));
    let project = project();
    let brief = project.root.join("docs/client/originals/brief.pdf");
    fs::create_dir_all(brief.parent().unwrap()).unwrap();
    fs::write(&brief, pdf_fixture("cyrillic-two-pages.pdf")).unwrap();
    project.sync(&provider);

    let draft = drafted(&project, &provider);

    assert_eq!(
        draft.text,
        "# Язык\n\n## Отчёт\n\nОтчёт пишется на русском.\n\n## Источники\n\n\
         - [1] `docs/client/originals/brief.pdf, стр. 2` — документация заказчика\n"
    );
}

#[test]
fn a_draft_without_footnotes_has_no_sources() {
    let provider = Scripted::new(after_a_remark(drafted_as(
        DECISION_PLAN,
        vec![("Без сносок.", vec![])],
    )));
    let project = synced_project(&provider);

    assert_eq!(
        drafted(&project, &provider).text,
        "# Решение\n\n## Хранение\n\nБез сносок.\n"
    );
}

/// The draft of `docs/decision.md` with the glossary edited and synced before its second section
/// is asked, and the project's packages before and after that.
fn drafted_through_a_sync(provider: &Scripted) -> (DocumentDraft, Vec<String>, Vec<String>) {
    let project = synced_project(provider);
    let before = project.package_sources();
    let draft = draft_document(
        &project.root,
        "docs/decision.md",
        provider,
        &project.manifests,
        &project.discussions.chat(&project.chat),
        &mut |step| {
            if step == (DiscussionStep::Section { number: 2, of: 2 }) {
                write(
                    &project.root,
                    "CONTEXT.md",
                    "# Глоссарий\n\nПакет собирают по слоям.\n\nОбсуждение хранит приложение.\n",
                );
                project.sync(provider);
            }
        },
    )
    .unwrap();
    (draft, before, project.package_sources())
}

fn draft_of_two_sections() -> Vec<Reply> {
    drafted_as(
        "# Решение\n## Хранение\n## Единицы\n",
        vec![
            answer("Обсуждение хранит приложение [1]."),
            (
                "Пакет собирают по слоям [1].",
                vec![(1, GLOSSARY, "Пакет собирают по слоям.")],
            ),
        ],
    )
}

#[test]
fn a_section_asked_after_a_sync_goes_by_the_packages_synced() {
    let provider = Scripted::new(draft_of_two_sections());

    let (_, before, after) = drafted_through_a_sync(&provider);

    assert_ne!(before, after, "the sync replaced no package");
    let materials = materials_added(&provider);
    let asked: Vec<Vec<String>> = provider
        .asked_sources()
        .into_iter()
        .map(|sources| {
            let mut packages: Vec<String> = sources
                .into_iter()
                .filter(|source| materials.iter().all(|added| added.id != *source))
                .map(|source| source.0)
                .collect();
            packages.sort();
            packages
        })
        .collect();
    assert_eq!(asked, vec![before.clone(), before, after]);
}

#[test]
fn footnotes_of_sections_before_and_after_a_sync_lead_to_the_file_as_it_is_now() {
    let provider = Scripted::new(draft_of_two_sections());

    let (draft, _, _) = drafted_through_a_sync(&provider);

    assert_eq!(
        draft.text,
        "# Решение\n\n## Хранение\n\nОбсуждение хранит приложение.\n\n\
         ## Единицы\n\nПакет собирают по слоям.\n\n## Источники\n\n\
         - [1] `CONTEXT.md:5-5` — техническая документация\n\
         - [2] `CONTEXT.md:3-3` — техническая документация\n"
    );
}

#[test]
fn a_draft_from_a_notebook_behind_the_last_commit_warns_of_it() {
    let provider = Scripted::new(after_a_remark(decision_draft()));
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
             черновик может их не знать — дождитесь «Знания актуальны» в шапке чата и оформите заново"
                .to_string()
        ]
    );
}

fn new_draft(path: &str, text: &str) -> DocumentDraft {
    DocumentDraft {
        path: path.to_string(),
        text: text.to_string(),
        base_hash: None,
        diff: Vec::new(),
        warnings: Vec::new(),
    }
}

impl Project {
    fn write(&self, draft: &DocumentDraft) -> Result<(), SyncError> {
        write_draft(&self.root, draft, &self.discussions.chat(&self.chat), at())
    }

    /// The discussion as a new instance of the app reads it from the same folder.
    fn remarks(&self) -> Vec<Remark> {
        let store = FileDiscussionStore::new(self.discussions_dir());
        read_discussion(&self.root, &store.chat(&self.chat))
            .unwrap()
            .remarks
    }

    fn discussions_dir(&self) -> PathBuf {
        self._dir.path().join("data").join("discussions")
    }
}

#[test]
fn writing_a_draft_creates_the_file_with_its_folders_and_marks_the_discussion() {
    let provider = Scripted::new(after_a_remark(decision_draft()));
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
            rejected: Vec::new(),
            sources: Vec::new(),
            file: None,
            file_deleted: false,
            mismatches: Vec::new(),
            attached: Vec::new(),
            decision: None,
            replaced: false,
        }
    );

    project.draft("docs/decision.md", &provider).unwrap();
    let materials = last_materials(&provider);
    assert!(
        offset(&materials, "Ответ: Принято.")
            < offset(
                &materials,
                "Оформлен документ `docs/client/requests/F-002.md`."
            ),
        "{materials}"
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

/// The draft of `STORE_PATH` from one question, the file on disk being `STORE`.
fn drafted_store(provider: &Scripted) -> (Project, DocumentDraft) {
    let project = project_with_store(provider, STORE);
    project.ask("Где живёт обсуждение?", provider);
    let draft = project.draft(STORE_PATH, provider).unwrap();
    (project, draft)
}

fn store_provider() -> Scripted {
    Scripted::new(after_a_remark(store_draft()))
}

#[test]
fn writing_the_draft_of_a_document_left_as_it_was_replaces_it_and_marks_the_discussion() {
    let provider = store_provider();
    let (project, draft) = drafted_store(&provider);

    project.write(&draft).unwrap();

    assert_eq!(
        fs::read_to_string(project.root.join(STORE_PATH)).unwrap(),
        STORE_DRAFT
    );
    let remarks = project.remarks();
    assert_eq!(remarks.last().unwrap().kind, RemarkKind::Document);
    assert_eq!(remarks.last().unwrap().text, STORE_PATH);
}

#[test]
fn a_document_changed_after_drafting_is_left_as_it_is() {
    let provider = store_provider();
    let (project, draft) = drafted_store(&provider);
    write(&project.root, STORE_PATH, "# Чужая правка\n");

    match project.write(&draft) {
        Err(SyncError::Refused(message)) => {
            assert!(message.contains("оформите заново"), "{message}")
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert_eq!(
        fs::read_to_string(project.root.join(STORE_PATH)).unwrap(),
        "# Чужая правка\n"
    );
    assert_eq!(project.remarks().len(), 2);
}

#[test]
fn a_document_removed_after_drafting_is_not_brought_back() {
    let provider = store_provider();
    let (project, draft) = drafted_store(&provider);
    fs::remove_file(project.root.join(STORE_PATH)).unwrap();

    assert!(matches!(project.write(&draft), Err(SyncError::Refused(_))));
    assert!(!project.root.join(STORE_PATH).exists());
}

#[test]
fn documents_to_rewrite_are_the_markdown_files_a_draft_may_go_to() {
    let provider = Scripted::new(vec![]);
    let project = project();
    write(&project.root, "docs/user-guide.md", "# Руководство\n");
    write(&project.root, STORE_PATH, STORE);
    write(
        &project.root,
        "docs/client/originals/note.md",
        "# Оригинал\n",
    );
    write(
        &project.root,
        "docs/mismatches/2026-11-27-1200.md",
        "# Отчёт\n",
    );
    write(
        &project.root,
        "docs/journal/2026-11-27/entry.md",
        "# Журнал\n",
    );
    write(&project.root, "src/notes.md", "# Заметки к коду\n");
    fs::write(
        project.root.join("docs/client/F-001.pdf"),
        pdf_fixture("cyrillic-two-pages.pdf"),
    )
    .unwrap();
    let outside = project.root.parent().unwrap().join("outside");
    write(&outside, "notes.md", "# Чужой файл\n");
    if let Err(error) = link(
        &outside.join("notes.md"),
        &project.root.join("docs/linked.md"),
    ) {
        eprintln!("no link among the files listed: {error}");
    }
    project.sync(&provider);

    assert_eq!(
        draftable_documents(&project.root, &project.manifests).unwrap(),
        vec![
            "docs/adr/0001-core.md".to_string(),
            "docs/client/F-001.md".to_string(),
            STORE_PATH.to_string(),
            "docs/user-guide.md".to_string(),
        ]
    );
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
    let provider = Scripted::new(after_a_remark(drafted_as(
        "# Код\n## Пример\n",
        vec![answer(
            "```rust\nlet first = items[0];\n```\n\nИндекс `items[1]` и ссылка [сайт][2] [1].\n\n\
             [2]: https://example.com\n",
        )],
    )));
    let project = synced_project(&provider);

    assert_eq!(
        drafted(&project, &provider).text,
        "# Код\n\n## Пример\n\n```rust\nlet first = items[0];\n```\n\n\
         Индекс `items[1]` и ссылка [сайт][2].\n\n\
         [2]: https://example.com\n\n## Источники\n\n\
         - [1] `CONTEXT.md:4-4` — техническая документация\n"
    );
}

#[test]
fn footnotes_without_a_reference_leave_no_empty_sources() {
    let provider = Scripted::new(after_a_remark(drafted_as(
        DECISION_PLAN,
        vec![(
            "Без ссылки [2].",
            vec![(1, GLOSSARY, KEPT_BY_APP), (3, GLOSSARY, KEPT_BY_APP)],
        )],
    )));
    let project = synced_project(&provider);

    assert_eq!(
        drafted(&project, &provider).text,
        "# Решение\n\n## Хранение\n\nБез ссылки.\n"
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

/// The chat the project's discussion goes on in: the first one, made before anything is asked.
fn first_chat(root: &std::path::Path, data: &std::path::Path) -> String {
    livingdocs_core::discussion::create_chat(
        root,
        &FileDiscussionStore::new(data.join("discussions")),
        chrono::DateTime::parse_from_rfc3339("2026-11-27T11:00:00+02:00").unwrap(),
    )
    .unwrap()
    .id
}
