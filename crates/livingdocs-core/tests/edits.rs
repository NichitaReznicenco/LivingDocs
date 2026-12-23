mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset};
use common::scripted_notebook::{Reply, Scripted};
use common::{built_at, pdf_fixture, write};
use livingdocs_core::analysis::Layer;
use livingdocs_core::discussion::{
    ChatQuery, DiffBlock, DiffKind, DiscussionError, FileDiscussionStore, RejectedEdit, Remark,
    RemarkKind, ask_in_discussion, draft_document, keep_task, list_chats, read_discussion,
};
use livingdocs_core::edits::{
    Edit, EditCounts, EditDecisions, EditFate, EditModel, EditModelError, EditOutcome,
    EditProposal, EditState, EditsWritten, SuggestedEdit, propose_edits, write_accepted,
};
use livingdocs_core::fake_edit_model::FakeEditModel;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::project_files::project_files;
use livingdocs_core::sync::{SyncError, sync_project};
use sha2::{Digest, Sha256};

/// Looks like a GitHub token to the redaction.
const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
const CUT_OUT: &str = "[строка вырезана: похожа на секрет]";

const STORE_PATH: &str = "docs/specs/store.md";
const STORE: &str = "# Хранилище\n\nОбсуждение хранит приложение.\nЧерновик пишет блокнот.\n\
                     Повтор.\nПовтор.\n\n## Запись\n\nФайл пишется атомарно.\n\
                     Token: ghp_abcdefghijklmnopqrstuvwxyz0123456789\n";
const CRLF_PATH: &str = "docs/specs/crlf.md";
const CRLF: &str = "# Окончания\r\n\r\nПервая строка.\r\nВторая строка.\r\nТретья строка.\r\n";
const CONTEXT_PATH: &str = "CONTEXT.md";
const CONTEXT: &str = "# Глоссарий\n\nПакет — единица компоновки.\n";
/// A journal entry: packaged as history, which no layer is, so the model sees it but edits do not.
const JOURNAL_PATH: &str = "docs/journal/2026-11-28/2026-11-28-note.md";
const CODE_PATH: &str = "src/lib.rs";
const CODE: &str = "pub fn core() {}\n";
/// Ignored by git, so packaged nowhere.
const GENERATED_PATH: &str = "src/generated.rs";
const RUN_THE_TESTS: &str = "Изменён код — прогоните тесты.";

/// A project synced with the fake notebook beside the app's data folder: documentation of every
/// layer, code, and what must never reach the edit model.
struct Project {
    dir: tempfile::TempDir,
    root: PathBuf,
    manifests: FileManifestStore,
    discussions: FileDiscussionStore,
    chat: String,
    provider: Scripted,
}

fn project(replies: Vec<Reply>) -> Project {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(&root, CONTEXT_PATH, CONTEXT);
    write(&root, "README.md", "# LivingDocs\n\nОбзор проекта.\n");
    write(&root, JOURNAL_PATH, "# Сессия\n\nЗаписано по итогам дня.\n");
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
    fs::write(
        root.join("docs/client/brief.pdf"),
        pdf_fixture("cyrillic-two-pages.pdf"),
    )
    .unwrap();
    write(
        &root,
        "docs/client/originals/brief.md",
        "# Бриф\n\nКак пришёл.\n",
    );
    write(&root, STORE_PATH, STORE);
    write(&root, CRLF_PATH, CRLF);
    write(&root, CODE_PATH, CODE);
    write(&root, "tests/fixtures/sample.rs", "pub fn sample() {}\n");
    write(&root, ".gitignore", "src/generated.rs\n");
    write(&root, GENERATED_PATH, "pub fn generated() {}\n");
    write(&root, ".env", &format!("GITHUB_TOKEN={TOKEN}\n"));
    write(&root, "notes.txt", "Заметки вне allowlist.\n");
    let data = dir.path().join("data");
    let project = Project {
        manifests: FileManifestStore::new(data.join("manifests")),
        discussions: FileDiscussionStore::new(data.join("discussions")),
        chat: first_chat(&root, &data),
        provider: Scripted::new(replies),
        root,
        dir,
    };
    sync_project(
        &project.root,
        &project.provider,
        &project.manifests,
        built_at(),
    )
    .unwrap();
    project
}

/// A project whose discussion holds one question and its answer.
fn discussed_project() -> Project {
    let project = project(vec![(
        "Обсуждение хранит приложение [1].",
        vec![(1, "Глоссарий домена", "Пакет — единица компоновки.")],
    )]);
    project.ask("Где живёт обсуждение?");
    project
}

fn at() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-11-28T12:00:00+02:00").unwrap()
}

impl Project {
    fn ask(&self, question: &str) {
        ask_in_discussion(
            &self.root,
            question,
            &self.provider,
            &self.manifests,
            &self.discussions.chat(&self.chat),
            at(),
        )
        .unwrap();
    }

    fn propose(&self, model: &dyn EditModel) -> Result<EditProposal, SyncError> {
        propose_edits(
            &self.root,
            model,
            &self.manifests,
            &self.discussions.chat(&self.chat),
        )
    }

    /// The proposal of the prepared `edits`.
    fn proposal(&self, edits: Vec<SuggestedEdit>) -> EditProposal {
        self.propose(&Stub::new(edits)).unwrap()
    }

    fn write_edits(
        &self,
        proposal: &EditProposal,
        accepted: &[u32],
        rejected: &[u32],
    ) -> Result<EditsWritten, SyncError> {
        let decisions = EditDecisions {
            accepted: accepted.to_vec(),
            rejected: rejected.to_vec(),
        };
        write_accepted(
            &self.root,
            proposal,
            &decisions,
            &self.manifests,
            &self.discussions.chat(&self.chat),
            at(),
        )
    }

    fn read(&self, path: &str) -> Vec<u8> {
        fs::read(self.root.join(path)).unwrap()
    }

    fn remarks(&self) -> Vec<Remark> {
        read_discussion(&self.root, &self.discussions.chat(&self.chat))
            .unwrap()
            .remarks
    }
}

/// What the model was given: the mirror's folder, the request, and every file of the mirror by its
/// path with `/`, as it was during the call.
struct Seen {
    mirror: PathBuf,
    request: String,
    files: BTreeMap<String, String>,
}

/// An edit model that keeps what it saw and returns prepared edits, or fails.
struct Stub {
    reply: Result<Vec<SuggestedEdit>, EditModelError>,
    seen: RefCell<Option<Seen>>,
}

impl Stub {
    fn new(edits: Vec<SuggestedEdit>) -> Self {
        Self {
            reply: Ok(edits),
            seen: RefCell::new(None),
        }
    }

    fn failing(error: EditModelError) -> Self {
        Self {
            reply: Err(error),
            seen: RefCell::new(None),
        }
    }

    fn seen(&self) -> Seen {
        self.seen
            .borrow_mut()
            .take()
            .expect("the edit model was not asked")
    }

    fn asked(&self) -> bool {
        self.seen.borrow().is_some()
    }
}

impl EditModel for Stub {
    fn propose(&self, mirror: &Path, request: &str) -> Result<Vec<SuggestedEdit>, EditModelError> {
        let mut files = BTreeMap::new();
        read_tree(mirror, mirror, &mut files);
        *self.seen.borrow_mut() = Some(Seen {
            mirror: mirror.to_path_buf(),
            request: request.to_string(),
            files,
        });
        self.reply.clone()
    }
}

fn read_tree(base: &Path, dir: &Path, files: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            read_tree(base, &path, files);
        } else {
            let relative = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            files.insert(relative, fs::read_to_string(&path).unwrap_or_default());
        }
    }
}

fn suggested(path: &str, old_text: &str, new_text: &str) -> SuggestedEdit {
    SuggestedEdit {
        path: path.to_string(),
        old_text: old_text.to_string(),
        new_text: new_text.to_string(),
        rationale: "Договорились в обсуждении".to_string(),
        remark: 2,
    }
}

/// The one edit proposed for `edit` on the discussed project.
fn checked(edit: SuggestedEdit) -> Edit {
    let project = discussed_project();
    let mut proposal = project.propose(&Stub::new(vec![edit])).unwrap();
    assert_eq!(proposal.edits.len(), 1, "{proposal:?}");
    proposal.edits.remove(0)
}

fn reason_of(edit: &Edit) -> &str {
    match &edit.state {
        EditState::Stale { reason } | EditState::Refused { reason } => reason,
        EditState::Fit => panic!("{} is fit: {edit:?}", edit.path),
    }
}

#[cfg(windows)]
fn symlink_file(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(not(windows))]
fn symlink_file(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[test]
fn the_mirror_holds_the_packaged_files_with_secret_lines_cut_out() {
    let project = discussed_project();
    let stub = Stub::new(vec![]);

    project.propose(&stub).unwrap();

    let files = stub.seen().files;
    for packaged in [
        "CONTEXT.md",
        "docs/adr/0001-core.md",
        "docs/client/F-001.md",
        STORE_PATH,
        "src/lib.rs",
    ] {
        assert!(
            files.contains_key(packaged),
            "{packaged}: {:?}",
            files.keys()
        );
    }
    for kept_out in [
        ".env",
        "notes.txt",
        "tests/fixtures/sample.rs",
        GENERATED_PATH,
        "docs/client/brief.pdf",
    ] {
        assert!(
            !files.contains_key(kept_out),
            "{kept_out}: {:?}",
            files.keys()
        );
    }
    assert_eq!(
        files[STORE_PATH],
        "# Хранилище\n\nОбсуждение хранит приложение.\nЧерновик пишет блокнот.\nПовтор.\n\
         Повтор.\n\n## Запись\n\nФайл пишется атомарно.\n[строка вырезана: похожа на секрет]\n"
    );
}

/// The edit model runs in the mirror, where a tool's own settings (`.claude/settings.json` and its
/// hooks) would be read as the run's; they still go to the notebook, which only reads.
#[test]
fn the_mirror_leaves_out_what_lies_in_hidden_folders_though_it_is_packaged() {
    let project = discussed_project();
    write(
        &project.root,
        ".claude/settings.json",
        r#"{ "hooks": { "SessionStart": [] } }"#,
    );
    write(&project.root, "src/.tool/config.json", "{}\n");
    let packaged: Vec<String> = project_files(&project.root, &project.manifests)
        .unwrap()
        .into_iter()
        .flat_map(|package| package.files)
        .collect();
    for hidden in [".claude/settings.json", "src/.tool/config.json"] {
        assert!(packaged.iter().any(|file| file == hidden), "{packaged:?}");
    }
    let stub = Stub::new(vec![]);

    project.propose(&stub).unwrap();

    let files = stub.seen().files;
    assert!(files.contains_key("src/lib.rs"), "{:?}", files.keys());
    assert!(
        !files.contains_key(".claude/settings.json"),
        "{:?}",
        files.keys()
    );
    assert!(
        !files.contains_key("src/.tool/config.json"),
        "{:?}",
        files.keys()
    );
}

#[test]
fn the_mirror_leaves_out_a_linked_code_file() {
    let project = discussed_project();
    let outside = project.dir.path().join("outside.rs");
    fs::write(&outside, "pub fn outside() {}\n").unwrap();
    if let Err(error) = symlink_file(&outside, &project.root.join("src/linked.rs")) {
        eprintln!("SKIPPED the_mirror_leaves_out_a_linked_code_file: {error}");
        return;
    }
    let stub = Stub::new(vec![]);

    project.propose(&stub).unwrap();

    let files = stub.seen().files;
    assert!(files.contains_key("src/lib.rs"), "{:?}", files.keys());
    assert!(!files.contains_key("src/linked.rs"), "{:?}", files.keys());
}

#[test]
fn the_mirror_is_removed_after_the_run() {
    let project = discussed_project();
    let stub = Stub::new(vec![]);

    project.propose(&stub).unwrap();

    let mirror = stub.seen().mirror;
    assert!(!mirror.exists(), "{}", mirror.display());
}

#[test]
fn the_mirror_is_removed_when_the_model_fails_and_the_failure_is_told() {
    let project = discussed_project();
    let stub = Stub::failing(EditModelError::Failed("сбой процесса".to_string()));

    let error = project.propose(&stub).unwrap_err();

    assert!(
        matches!(&error, SyncError::EditModel(EditModelError::Failed(text)) if text == "сбой процесса"),
        "{error:?}"
    );
    let mirror = stub.seen().mirror;
    assert!(!mirror.exists(), "{}", mirror.display());
}

#[test]
fn the_request_numbers_every_remark_in_order_and_lists_the_files_edits_may_change() {
    let project = project(vec![
        (
            "Обсуждение хранит приложение [1].",
            vec![(1, "Глоссарий домена", "Пакет — единица компоновки.")],
        ),
        ("Черновик пишет блокнот.", vec![]),
    ]);
    project.ask("Где живёт обсуждение?");
    project.ask(&format!("Кто пишет черновик? Мой токен {TOKEN}"));
    let stub = Stub::new(vec![]);

    project.propose(&stub).unwrap();

    let request = stub.seen().request;
    let order = [
        "[1] Вопрос: Где живёт обсуждение?",
        "[2] Ответ: Обсуждение хранит приложение.",
        "[3] [строка вырезана: похожа на секрет]",
        "[4] Ответ: Черновик пишет блокнот.",
        "один файл и один непрерывный фрагмент",
        "дословно",
        "ровно один раз",
        "Не создавай новых файлов и не удаляй",
        "Сохраняй язык файла",
        "обоснование пиши на русском",
        "- CONTEXT.md",
        "- README.md",
        "- docs/adr/0001-core.md",
        "- docs/client/F-001.md",
        "- docs/specs/crlf.md",
        "- docs/specs/store.md",
        "- src/lib.rs",
    ];
    let mut from = 0;
    for part in order {
        let found = request[from..]
            .find(part)
            .unwrap_or_else(|| panic!("no {part:?} after byte {from} of the request:\n{request}"));
        from += found + part.len();
    }
    assert!(!request.contains(TOKEN), "{request}");
    for not_editable in [
        "- docs/journal/",
        "- docs/client/originals/brief.md",
        "- tests/fixtures/sample.rs",
        "- src/generated.rs",
        "- notes.txt",
    ] {
        assert!(
            !request.contains(not_editable),
            "{not_editable}:\n{request}"
        );
    }
}

#[test]
fn edits_outside_the_documentation_and_code_or_to_missing_files_are_refused_with_a_reason() {
    let project = discussed_project();
    let stub = Stub::new(vec![
        suggested("docs/client/originals/brief.md", "Как пришёл.", "Иначе."),
        suggested("docs/specs/none.md", "Строка.", "Другая строка."),
        suggested(
            "tests/fixtures/sample.rs",
            "pub fn sample() {}",
            "pub fn sample() -> u8 { 0 }",
        ),
        suggested(
            GENERATED_PATH,
            "pub fn generated() {}",
            "pub fn generated() -> u8 { 0 }",
        ),
        suggested("notes.txt", "Заметки вне allowlist.", "Заметки."),
        suggested(JOURNAL_PATH, "Записано по итогам дня.", "Переписано."),
        suggested(".claude/settings.json", "{}", r#"{ "hooks": {} }"#),
        suggested("../outside.md", "Строка.", "Другая строка."),
        suggested("docs/specs/Store.md", "Повтор.", "Иначе."),
        suggested(STORE_PATH, "", "Новая строка."),
    ]);

    let other_case = match project.root.join("docs/specs/Store.md").exists() {
        true => "называется `store.md`",
        false => "файла нет",
    };

    let proposal = project.propose(&stub).unwrap();

    let refusals: Vec<(&str, &str)> = proposal
        .edits
        .iter()
        .map(|edit| match &edit.state {
            EditState::Refused { reason } => (edit.path.as_str(), reason.as_str()),
            other => panic!("{} is {other:?}", edit.path),
        })
        .collect();
    let expected_words = [
        ("docs/client/originals/brief.md", "оригиналы заказчика"),
        ("docs/specs/none.md", "файла нет"),
        ("tests/fixtures/sample.rs", "модель его не видела"),
        (GENERATED_PATH, "модель его не видела"),
        ("notes.txt", "модель его не видела"),
        (JOURNAL_PATH, "журнал разработки"),
        (".claude/settings.json", "точка в начале"),
        ("../outside.md", "без «..»"),
        ("docs/specs/Store.md", other_case),
        (STORE_PATH, "пустой прежний фрагмент"),
    ];
    assert_eq!(refusals.len(), expected_words.len(), "{refusals:?}");
    for ((path, reason), (expected_path, words)) in refusals.iter().zip(expected_words) {
        assert_eq!(*path, expected_path);
        assert!(reason.contains(words), "{path}: {reason}");
        assert!(
            !reason.contains(path),
            "the reason repeats the path: {reason}"
        );
    }
    assert_eq!(
        proposal
            .edits
            .iter()
            .map(|edit| edit.number)
            .collect::<Vec<_>>(),
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]
    );
}

/// The glossary is a package of its own at the root, not a draftable place, yet edits reach it.
#[test]
fn an_edit_of_the_glossary_is_fit_and_written() {
    let project = discussed_project();
    let proposal = project.proposal(vec![suggested(
        CONTEXT_PATH,
        "Пакет — единица компоновки.",
        "Пакет — единица компоновки и источник блокнота.",
    )]);

    assert_eq!(proposal.edits[0].state, EditState::Fit, "{proposal:?}");
    assert_eq!(proposal.edits[0].layer, Some(Layer::TechDocs));

    let written = project.write_edits(&proposal, &[1], &[]).unwrap();

    assert_eq!(written.counts.written, 1, "{written:?}");
    assert_eq!(
        String::from_utf8(project.read(CONTEXT_PATH)).unwrap(),
        "# Глоссарий\n\nПакет — единица компоновки и источник блокнота.\n"
    );
}

#[test]
fn an_edit_of_a_packaged_code_file_is_fit_with_the_code_layer() {
    let edit = checked(suggested(
        CODE_PATH,
        "pub fn core() {}",
        "pub fn core() -> u8 { 0 }",
    ));

    assert_eq!(edit.state, EditState::Fit, "{edit:?}");
    assert_eq!(edit.layer, Some(Layer::Code));
    assert_eq!(
        edit.diff,
        [
            DiffBlock {
                kind: DiffKind::Removed,
                old_start: 1,
                new_start: 1,
                lines: vec!["pub fn core() {}".to_string()],
            },
            DiffBlock {
                kind: DiffKind::Added,
                old_start: 2,
                new_start: 1,
                lines: vec!["pub fn core() -> u8 { 0 }".to_string()],
            },
        ]
    );
}

#[test]
fn a_written_code_edit_asks_to_run_the_tests_and_a_documentation_one_does_not() {
    let store_edit = || {
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет ядро.",
        )
    };
    let with_code = discussed_project();
    let proposal = with_code.proposal(vec![
        store_edit(),
        suggested(CODE_PATH, "pub fn core() {}", "pub fn core() -> u8 { 0 }"),
    ]);

    let written = with_code.write_edits(&proposal, &[1, 2], &[]).unwrap();

    assert_eq!(
        String::from_utf8(with_code.read(CODE_PATH)).unwrap(),
        "pub fn core() -> u8 { 0 }\n"
    );
    let summary = "Итог правок: предложено 2, записано 2, отклонено 0, отпало 0. Изменены файлы: \
                   `docs/specs/store.md`, `src/lib.rs`. Изменён код — прогоните тесты.";
    assert_eq!(written.summary, summary);
    assert_eq!(with_code.remarks().last().unwrap().text, summary);

    let docs_only = discussed_project();
    let proposal = docs_only.proposal(vec![store_edit()]);

    let written = docs_only.write_edits(&proposal, &[1], &[]).unwrap();

    assert_eq!(written.counts.written, 1, "{written:?}");
    assert!(
        !written.summary.contains(RUN_THE_TESTS),
        "{}",
        written.summary
    );
}

#[test]
fn a_fragment_found_twice_or_nowhere_is_stale() {
    let twice = checked(suggested(STORE_PATH, "Повтор.", "Один раз."));
    let nowhere = checked(suggested(STORE_PATH, "Этой строки нет.", "Иначе."));

    assert!(matches!(twice.state, EditState::Stale { .. }), "{twice:?}");
    assert!(reason_of(&twice).contains("2 раза"), "{twice:?}");
    assert!(
        matches!(nowhere.state, EditState::Stale { .. }),
        "{nowhere:?}"
    );
    assert!(reason_of(&nowhere).contains("нет в файле"), "{nowhere:?}");
}

#[test]
fn a_fragment_overlapping_itself_counts_every_place() {
    let project = discussed_project();
    write(&project.root, STORE_PATH, "# Хранилище\n\nааа\n");
    let proposal = project
        .propose(&Stub::new(vec![suggested(STORE_PATH, "аа", "б")]))
        .unwrap();

    assert!(
        reason_of(&proposal.edits[0]).contains("2 раза"),
        "{proposal:?}"
    );
}

#[test]
fn a_fragment_touching_a_line_cut_out_as_a_secret_is_stale_for_that_reason() {
    let edit = checked(suggested(
        STORE_PATH,
        &format!("Файл пишется атомарно.\n{CUT_OUT}"),
        "Файл пишется атомарно.",
    ));

    assert!(matches!(edit.state, EditState::Stale { .. }), "{edit:?}");
    assert!(
        reason_of(&edit).contains("задевает строку, похожую на секрет"),
        "{edit:?}"
    );
}

#[test]
fn a_fragment_sent_with_lf_is_found_in_a_file_with_crlf() {
    let edit = checked(suggested(
        CRLF_PATH,
        "Первая строка.\nВторая строка.",
        "Первая и вторая строки.",
    ));

    assert_eq!(edit.state, EditState::Fit, "{edit:?}");
}

/// Fragments overlap when they share characters of the file, as the write checks them: two that
/// only meet in one line, one ending where the other starts, do not.
#[test]
fn edits_of_one_file_sharing_characters_carry_each_others_numbers_and_others_none() {
    let project = discussed_project();

    let proposal = project.proposal(vec![
        suggested(
            STORE_PATH,
            "Обсуждение хранит приложение.\nЧерновик пишет блокнот.",
            "Обсуждение и черновик — у приложения.",
        ),
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет ядро.",
        ),
        suggested(STORE_PATH, "Файл пишется", "Файл записывается"),
        suggested(STORE_PATH, " атомарно.", " через временный файл."),
        suggested(
            F001_PATH,
            "REQ-001. Документ пишется по итогам обсуждения.",
            "REQ-001. Документ пишется после подтверждения.",
        ),
        suggested(STORE_PATH, "Повтор.", "Один раз."),
        suggested(
            CRLF_PATH,
            "Первая строка.\nВторая строка.",
            "Первая и вторая строки.",
        ),
        suggested(
            CRLF_PATH,
            "Вторая строка.\nТретья строка.",
            "Вторая и третья строки.",
        ),
    ]);

    let overlaps: Vec<(u32, &[u32])> = proposal
        .edits
        .iter()
        .map(|edit| (edit.number, edit.overlaps.as_slice()))
        .collect();
    assert_eq!(
        overlaps,
        [
            (1, &[2][..]),
            (2, &[1][..]),
            (3, &[][..]),
            (4, &[][..]),
            (5, &[][..]),
            (6, &[][..]),
            (7, &[8][..]),
            (8, &[7][..]),
        ]
    );
    assert!(
        matches!(proposal.edits[5].state, EditState::Stale { .. }),
        "{:?}",
        proposal.edits[5]
    );
}

#[test]
fn a_fit_edit_carries_its_layer_remark_rationale_and_a_small_diff_with_neighbouring_lines() {
    let project = discussed_project();
    let proposal = project
        .propose(&Stub::new(vec![
            suggested(
                STORE_PATH,
                "Черновик пишет блокнот.",
                "Черновик пишет блокнот по тексту с диска.",
            ),
            suggested(
                "docs/client/F-001.md",
                "REQ-001. Документ пишется по итогам обсуждения.",
                "REQ-001. Документ пишется по итогам обсуждения и записывается после подтверждения.",
            ),
        ]))
        .unwrap();

    let lines = |lines: &[&str]| lines.iter().map(|line| line.to_string()).collect();
    let block = |kind, (old_start, new_start), text: &[&str]| DiffBlock {
        kind,
        old_start,
        new_start,
        lines: lines(text),
    };
    assert_eq!(
        proposal.edits[0],
        Edit {
            number: 1,
            path: STORE_PATH.to_string(),
            layer: Some(Layer::TechDocs),
            old_text: "Черновик пишет блокнот.".to_string(),
            new_text: "Черновик пишет блокнот по тексту с диска.".to_string(),
            rationale: "Договорились в обсуждении".to_string(),
            remark: 2,
            diff: vec![
                block(
                    DiffKind::Unchanged,
                    (2, 2),
                    &["", "Обсуждение хранит приложение."]
                ),
                block(DiffKind::Removed, (4, 4), &["Черновик пишет блокнот."]),
                block(
                    DiffKind::Added,
                    (5, 4),
                    &["Черновик пишет блокнот по тексту с диска."]
                ),
                block(DiffKind::Unchanged, (5, 5), &["Повтор.", "Повтор."]),
            ],
            overlaps: Vec::new(),
            state: EditState::Fit,
        }
    );
    assert_eq!(proposal.edits[1].layer, Some(Layer::Client));
    assert_eq!(proposal.edits[1].state, EditState::Fit);
    let sha = |text: &str| format!("{:x}", Sha256::digest(text.as_bytes()));
    assert_eq!(proposal.file_hashes[STORE_PATH], sha(STORE));
    assert_eq!(
        proposal.file_hashes["docs/client/F-001.md"],
        sha("# F-001\n\nREQ-001. Документ пишется по итогам обсуждения.\n")
    );
    assert!(proposal.warnings.is_empty(), "{:?}", proposal.warnings);
}

/// A file the client's package fails on leaves the whole package out of the notebook, and so out
/// of the mirror: the model is neither offered its files nor let to change them.
#[test]
fn a_file_of_a_package_left_out_is_neither_offered_nor_editable() {
    let project = discussed_project();
    fs::write(
        project.root.join("docs/client/latin1.md"),
        [b'#', b' ', 0xE9, b'\n'],
    )
    .unwrap();
    let stub = Stub::new(vec![suggested(
        "docs/client/F-001.md",
        "REQ-001.",
        "REQ-002.",
    )]);

    let proposal = project.propose(&stub).unwrap();

    let seen = stub.seen();
    assert!(
        !seen.files.contains_key("docs/client/F-001.md"),
        "{:?}",
        seen.files.keys()
    );
    assert!(
        !seen.request.contains("- docs/client/F-001.md"),
        "{}",
        seen.request
    );
    assert!(
        matches!(&proposal.edits[0].state, EditState::Refused { reason } if reason.contains("модель его не видела")),
        "{proposal:?}"
    );
}

#[test]
fn an_edit_that_changes_nothing_is_refused() {
    let same = checked(suggested(
        STORE_PATH,
        "Черновик пишет блокнот.",
        "Черновик пишет блокнот.",
    ));
    let endings_only = checked(suggested(
        CRLF_PATH,
        "Первая строка.\nВторая строка.",
        "Первая строка.\r\nВторая строка.",
    ));

    for edit in [same, endings_only] {
        assert!(matches!(edit.state, EditState::Refused { .. }), "{edit:?}");
        assert!(reason_of(&edit).contains("ничего не меняет"), "{edit:?}");
    }
}

#[test]
fn an_edit_that_would_write_the_mark_of_a_cut_out_line_is_refused() {
    let edit = checked(suggested(
        STORE_PATH,
        "Файл пишется атомарно.",
        &format!("Файл пишется атомарно.\n{CUT_OUT}"),
    ));

    assert!(matches!(edit.state, EditState::Refused { .. }), "{edit:?}");
    assert!(
        reason_of(&edit).contains("пометку вырезанной строки"),
        "{edit:?}"
    );
}

#[test]
fn an_edit_resting_on_a_remark_the_discussion_has_not_is_refused() {
    let project = discussed_project();
    let on = |remark| SuggestedEdit {
        remark,
        ..suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет ядро.",
        )
    };

    let proposal = project
        .propose(&Stub::new(vec![on(0), on(3), on(2)]))
        .unwrap();

    for edit in &proposal.edits[..2] {
        assert!(matches!(edit.state, EditState::Refused { .. }), "{edit:?}");
        assert!(
            reason_of(edit).contains("в обсуждении 2 реплики"),
            "{edit:?}"
        );
    }
    assert_eq!(proposal.edits[2].state, EditState::Fit);
}

#[test]
fn an_edit_of_a_document_with_a_pdf_twin_warns_that_the_pdf_stays() {
    let project = discussed_project();
    fs::write(project.root.join("docs/client/F-001.pdf"), b"%PDF-1.4\n").unwrap();

    let proposal = project
        .propose(&Stub::new(vec![suggested(
            "docs/client/F-001.md",
            "REQ-001.",
            "REQ-002.",
        )]))
        .unwrap();

    assert_eq!(
        proposal.warnings,
        ["У `docs/client/F-001.md` есть PDF-двойник `docs/client/F-001.pdf` — он не обновится"]
    );
}

#[test]
fn an_empty_discussion_is_refused_before_the_model_is_asked() {
    let project = project(vec![]);
    let stub = Stub::new(vec![]);

    let error = project.propose(&stub).unwrap_err();

    assert!(
        matches!(&error, SyncError::Refused(message) if message.contains("обсуждение пусто")),
        "{error:?}"
    );
    assert!(!stub.asked());
}

#[test]
fn a_damaged_discussion_is_refused_before_the_model_is_asked() {
    let project = discussed_project();
    for entry in fs::read_dir(project.dir.path().join("data/discussions")).unwrap() {
        fs::write(entry.unwrap().path(), "{").unwrap();
    }
    let stub = Stub::new(vec![]);

    let error = project.propose(&stub).unwrap_err();

    assert!(
        matches!(
            error,
            SyncError::Discussion(DiscussionError::Corrupt { .. })
        ),
        "{error:?}"
    );
    assert!(!stub.asked());
}

/// Enough fit edits for a demo to accept one, reject one and leave one undecided, two of them in
/// one file, one more that overlaps the first, and one of code at the end.
#[test]
fn the_fake_model_proposes_three_fit_a_stale_an_originals_an_overlapping_and_a_code_edit() {
    let project = discussed_project();

    let proposal = project.propose(&FakeEditModel::default()).unwrap();

    let states: Vec<(&str, &EditState)> = proposal
        .edits
        .iter()
        .map(|edit| (edit.path.as_str(), &edit.state))
        .collect();
    assert_eq!(states.len(), 7, "{states:?}");
    assert_eq!(states[0], ("docs/adr/0001-core.md", &EditState::Fit));
    assert_eq!(states[1], ("docs/adr/0001-core.md", &EditState::Fit));
    assert_eq!(states[2], ("docs/client/F-001.md", &EditState::Fit));
    assert!(
        matches!(
            states[3],
            ("docs/adr/0001-core.md", EditState::Stale { .. })
        ),
        "{states:?}"
    );
    assert!(
        matches!(
            states[4],
            ("docs/client/originals/brief.md", EditState::Refused { .. })
        ),
        "{states:?}"
    );
    assert_eq!(states[5], ("docs/adr/0001-core.md", &EditState::Fit));
    assert_eq!(states[6], (CODE_PATH, &EditState::Fit));
    assert_eq!(proposal.edits[6].layer, Some(Layer::Code));
    let overlaps: Vec<&[u32]> = proposal
        .edits
        .iter()
        .map(|edit| edit.overlaps.as_slice())
        .collect();
    assert_eq!(overlaps, [&[6][..], &[], &[], &[], &[], &[1], &[]]);
    let written = project.write_edits(&proposal, &[1, 2, 3, 7], &[]).unwrap();
    assert_eq!(written.counts.written, 4, "{written:?}");
    assert_eq!(
        String::from_utf8(project.read(CODE_PATH)).unwrap(),
        "pub fn core() {} // по итогам обсуждения\n"
    );
    assert!(
        written.summary.ends_with(RUN_THE_TESTS),
        "{}",
        written.summary
    );
}

const F001_PATH: &str = "docs/client/F-001.md";
const F001: &str = "# F-001\n\nREQ-001. Документ пишется по итогам обсуждения.\n";
const ADR_PATH: &str = "docs/adr/0001-core.md";
const ADR: &str = "# Ядро на Rust\n\nЯдро на Rust, блокнот через notebooklm-py.\n";

fn outcomes(written: &EditsWritten) -> Vec<(u32, EditFate)> {
    written
        .edits
        .iter()
        .map(|EditOutcome { number, fate }| (*number, fate.clone()))
        .collect()
}

fn dropped_reason(written: &EditsWritten, number: u32) -> String {
    match written.edits.iter().find(|edit| edit.number == number) {
        Some(EditOutcome {
            fate: EditFate::Dropped { reason },
            ..
        }) => reason.clone(),
        other => panic!("edit {number} is not dropped: {other:?}"),
    }
}

#[test]
fn an_accepted_edit_is_written_and_rejected_or_undecided_ones_are_not() {
    let project = discussed_project();
    let proposal = project.proposal(vec![
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет блокнот по тексту с диска.",
        ),
        suggested(
            F001_PATH,
            "REQ-001. Документ пишется по итогам обсуждения.",
            "REQ-001. Документ пишется после подтверждения.",
        ),
        suggested(
            ADR_PATH,
            "Ядро на Rust, блокнот через notebooklm-py.",
            "Ядро на Rust.",
        ),
    ]);

    let written = project.write_edits(&proposal, &[1], &[2]).unwrap();

    assert_eq!(
        String::from_utf8(project.read(STORE_PATH)).unwrap(),
        "# Хранилище\n\nОбсуждение хранит приложение.\nЧерновик пишет блокнот по тексту с диска.\n\
         Повтор.\nПовтор.\n\n## Запись\n\nФайл пишется атомарно.\n\
         Token: ghp_abcdefghijklmnopqrstuvwxyz0123456789\n"
    );
    assert_eq!(project.read(F001_PATH), F001.as_bytes());
    assert_eq!(project.read(ADR_PATH), ADR.as_bytes());
    assert_eq!(
        outcomes(&written),
        [
            (1, EditFate::Written),
            (2, EditFate::Rejected),
            (3, EditFate::Undecided)
        ]
    );
    assert_eq!(
        written.counts,
        EditCounts {
            proposed: 3,
            written: 1,
            rejected: 1,
            dropped: 0
        }
    );
    assert!(written.warnings.is_empty(), "{:?}", written.warnings);
}

#[test]
fn two_accepted_edits_of_one_file_are_written_together() {
    let project = discussed_project();
    let proposal = project.proposal(vec![
        suggested(
            STORE_PATH,
            "Обсуждение хранит приложение.",
            "Обсуждение хранит ядро.",
        ),
        suggested(
            STORE_PATH,
            "Файл пишется атомарно.",
            "Файл пишется через временный файл.",
        ),
    ]);

    let written = project.write_edits(&proposal, &[1, 2], &[]).unwrap();

    assert_eq!(
        String::from_utf8(project.read(STORE_PATH)).unwrap(),
        "# Хранилище\n\nОбсуждение хранит ядро.\nЧерновик пишет блокнот.\nПовтор.\nПовтор.\n\n\
         ## Запись\n\nФайл пишется через временный файл.\n\
         Token: ghp_abcdefghijklmnopqrstuvwxyz0123456789\n"
    );
    assert_eq!(
        outcomes(&written),
        [(1, EditFate::Written), (2, EditFate::Written)]
    );
}

#[test]
fn a_file_with_crlf_and_a_byte_order_mark_keeps_them_and_its_missing_final_newline() {
    let project = discussed_project();
    fs::write(
        project.root.join(CRLF_PATH),
        "\u{FEFF}# Окончания\r\n\r\nПервая строка.\r\nВторая строка.\r\nТретья строка.",
    )
    .unwrap();
    let proposal = project.proposal(vec![
        suggested(
            CRLF_PATH,
            "Первая строка.\nВторая строка.",
            "Первая строка.\nНовая вторая.\nЕщё строка.",
        ),
        suggested(CRLF_PATH, "Третья строка.", "Последняя строка.\n"),
        suggested(
            F001_PATH,
            "REQ-001. Документ пишется по итогам обсуждения.\n",
            "REQ-001. Документ пишется.",
        ),
    ]);

    let written = project.write_edits(&proposal, &[1, 2, 3], &[]).unwrap();

    assert_eq!(
        outcomes(&written),
        [
            (1, EditFate::Written),
            (2, EditFate::Written),
            (3, EditFate::Written)
        ]
    );
    assert_eq!(
        project.read(CRLF_PATH),
        "\u{FEFF}# Окончания\r\n\r\nПервая строка.\r\nНовая вторая.\r\nЕщё строка.\r\n\
         Последняя строка."
            .as_bytes()
    );
    assert_eq!(
        project.read(F001_PATH),
        "# F-001\n\nREQ-001. Документ пишется.\n".as_bytes()
    );
}

#[test]
fn a_file_changed_elsewhere_since_the_run_is_written_with_a_warning_and_in_the_same_place_drops_the_edit()
 {
    let project = discussed_project();
    let proposal = project.proposal(vec![
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет блокнот по тексту с диска.",
        ),
        suggested(
            STORE_PATH,
            "Файл пишется атомарно.",
            "Файл пишется через временный файл.",
        ),
    ]);
    let changed = STORE
        .replace("Обсуждение хранит приложение.", "Обсуждение хранит ядро.")
        .replace("Файл пишется атомарно.", "Файл пишется сразу.");
    write(&project.root, STORE_PATH, &changed);

    let written = project.write_edits(&proposal, &[1, 2], &[]).unwrap();

    assert_eq!(
        String::from_utf8(project.read(STORE_PATH)).unwrap(),
        changed.replace(
            "Черновик пишет блокнот.",
            "Черновик пишет блокнот по тексту с диска."
        )
    );
    assert_eq!(written.edits[0].fate, EditFate::Written);
    assert!(
        dropped_reason(&written, 2).contains("нет в файле"),
        "{written:?}"
    );
    assert_eq!(written.counts.dropped, 1);
    assert_eq!(written.warnings.len(), 1, "{:?}", written.warnings);
    assert!(
        written.warnings[0].contains(STORE_PATH) && written.warnings[0].contains("изменился"),
        "{:?}",
        written.warnings
    );
}

/// The outcome names the rejected edit for the next run, and neither the undecided one nor the
/// one dropped as stale.
#[test]
fn the_discussion_keeps_the_outcome_with_its_numbers_and_rejected_edits_and_a_closed_list_leaves_none()
 {
    let project = discussed_project();
    let proposal = project.proposal(vec![
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет блокнот по тексту с диска.",
        ),
        suggested(
            F001_PATH,
            "REQ-001. Документ пишется по итогам обсуждения.",
            "REQ-001. Документ пишется после подтверждения.",
        ),
        suggested(
            ADR_PATH,
            "Ядро на Rust, блокнот через notebooklm-py.",
            "Ядро на Rust.",
        ),
        suggested(STORE_PATH, "Этой строки нет.", "Иначе."),
    ]);
    assert_eq!(project.remarks().len(), 2, "proposing alone keeps nothing");

    let written = project.write_edits(&proposal, &[1], &[2]).unwrap();

    let summary = "Итог правок: предложено 4, записано 1, отклонено 1, отпало 1. Изменены \
                   файлы: `docs/specs/store.md`.";
    assert_eq!(written.summary, summary);
    assert_eq!(
        written.counts,
        EditCounts {
            proposed: 4,
            written: 1,
            rejected: 1,
            dropped: 1
        }
    );
    let remarks = project.remarks();
    assert_eq!(remarks.len(), 3, "{remarks:?}");
    assert_eq!(
        remarks[2],
        Remark {
            kind: RemarkKind::Edits,
            text: summary.to_string(),
            citations: Vec::new(),
            at: at().to_rfc3339(),
            rejected: vec![RejectedEdit {
                path: F001_PATH.to_string(),
                rationale: "Договорились в обсуждении".to_string(),
                old_text: "REQ-001. Документ пишется по итогам обсуждения.".to_string(),
                new_text: "REQ-001. Документ пишется после подтверждения.".to_string(),
            }],
            sources: Vec::new(),
            file: None,
            file_deleted: false,
            mismatches: Vec::new(),
            attached: Vec::new(),
            decision: None,
            replaced: false,
        }
    );
}

#[test]
fn the_next_request_lists_the_rejected_edits_of_the_run_before_and_asks_not_to_propose_them_again()
{
    let project = discussed_project();
    let proposal = project.proposal(vec![
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет блокнот по тексту с диска.",
        ),
        suggested(
            CRLF_PATH,
            "Первая строка.\nВторая строка.",
            "Первая и вторая строки.",
        ),
        suggested(
            ADR_PATH,
            "Ядро на Rust, блокнот через notebooklm-py.",
            "Ядро на Rust.",
        ),
        suggested(STORE_PATH, "Повтор.\nПовтор.", ""),
    ]);
    project.write_edits(&proposal, &[1], &[2, 4]).unwrap();
    let model = Stub::new(Vec::new());

    project.propose(&model).unwrap();

    let request = model.seen().request;
    let outcome = concat!(
        "[3] Итог правок: предложено 4, записано 1, отклонено 2, отпало 0. Изменены файлы: ",
        "`docs/specs/store.md`.\n",
        "Отклонённые правки:\n",
        "- `docs/specs/crlf.md`: Договорились в обсуждении\n",
        "  Было:\n",
        "    Первая строка.\n",
        "    Вторая строка.\n",
        "  Стало:\n",
        "    Первая и вторая строки.\n",
        "- `docs/specs/store.md`: Договорились в обсуждении\n",
        "  Было:\n",
        "    Повтор.\n",
        "    Повтор.\n",
        "  Стало: пусто — фрагмент убран\n\n",
    );
    assert!(request.contains(outcome), "{request}");
    assert!(
        request.contains(
            "Правки, отклонённые в прежних итогах правок, не предлагай снова, если после них в \
             обсуждении о них не договорились заново."
        ),
        "{request}"
    );
    assert!(!request.contains("Ядро на Rust"), "{request}");
}

#[test]
fn a_damaged_discussion_stops_the_write_before_any_file() {
    let project = discussed_project();
    let proposal = project.proposal(vec![suggested(
        STORE_PATH,
        "Черновик пишет блокнот.",
        "Черновик пишет ядро.",
    )]);
    for entry in fs::read_dir(project.dir.path().join("data/discussions")).unwrap() {
        fs::write(entry.unwrap().path(), "{").unwrap();
    }

    let error = project.write_edits(&proposal, &[1], &[]).unwrap_err();

    assert!(
        matches!(
            error,
            SyncError::Discussion(DiscussionError::Corrupt { .. })
        ),
        "{error:?}"
    );
    assert_eq!(project.read(STORE_PATH), STORE.as_bytes());
}

/// The window hands the proposal back, so nothing in it is taken on trust: a path the edits may
/// not change and a fragment bringing the mark of a cut-out line stay unwritten though marked fit.
#[test]
fn a_forged_fit_edit_into_the_originals_is_dropped_not_written() {
    let project = discussed_project();
    let mut proposal = project.proposal(vec![
        suggested("docs/client/originals/brief.md", "Как пришёл.", "Иначе."),
        suggested(
            STORE_PATH,
            "Файл пишется атомарно.",
            &format!("Файл пишется атомарно.\n{CUT_OUT}"),
        ),
    ]);
    for edit in &mut proposal.edits {
        edit.state = EditState::Fit;
    }

    let written = project.write_edits(&proposal, &[1, 2], &[]).unwrap();

    assert!(
        dropped_reason(&written, 1).contains("оригиналы заказчика"),
        "{written:?}"
    );
    assert!(
        dropped_reason(&written, 2).contains("пометку вырезанной строки"),
        "{written:?}"
    );
    assert_eq!(
        project.read("docs/client/originals/brief.md"),
        "# Бриф\n\nКак пришёл.\n".as_bytes()
    );
    assert_eq!(project.read(STORE_PATH), STORE.as_bytes());
}

/// The proposal comes back from the window: a file of code edits may not change, or a layer
/// claimed for a document, is told by the packages as they are when written, not by the proposal.
#[test]
fn a_forged_fit_edit_of_a_file_edits_may_not_change_drops_with_the_reason_of_the_run() {
    let project = discussed_project();
    let mut proposal = project.proposal(vec![
        suggested(
            "tests/fixtures/sample.rs",
            "pub fn sample() {}",
            "pub fn sample() -> u8 { 0 }",
        ),
        suggested(
            GENERATED_PATH,
            "pub fn generated() {}",
            "pub fn generated() -> u8 { 0 }",
        ),
        suggested(".claude/settings.json", "{}", r#"{ "hooks": {} }"#),
        suggested(JOURNAL_PATH, "Записано по итогам дня.", "Переписано."),
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет ядро.",
        ),
    ]);
    for edit in &mut proposal.edits {
        edit.state = EditState::Fit;
        edit.layer = Some(Layer::Code);
    }

    let written = project
        .write_edits(&proposal, &[1, 2, 3, 4, 5], &[])
        .unwrap();

    for (number, words) in [
        (1, "модель его не видела"),
        (2, "модель его не видела"),
        (3, "точка в начале"),
        (4, "журнал разработки"),
    ] {
        let reason = dropped_reason(&written, number);
        assert!(reason.contains(words), "{number}: {reason}");
    }
    assert_eq!(
        written.summary,
        "Итог правок: предложено 5, записано 1, отклонено 0, отпало 4. Изменены файлы: \
         `docs/specs/store.md`."
    );
    assert_eq!(
        project.read("tests/fixtures/sample.rs"),
        b"pub fn sample() {}\n"
    );
    assert_eq!(project.read(GENERATED_PATH), b"pub fn generated() {}\n");
    assert_eq!(
        project.read(JOURNAL_PATH),
        "# Сессия\n\nЗаписано по итогам дня.\n".as_bytes()
    );
}

#[test]
fn a_write_without_accepted_or_with_a_number_twice_or_unknown_is_refused_and_touches_nothing() {
    let project = discussed_project();
    let proposal = project.proposal(vec![suggested(
        STORE_PATH,
        "Черновик пишет блокнот.",
        "Черновик пишет ядро.",
    )]);

    for (accepted, rejected, words) in [
        (&[][..], &[1][..], "не принята ни одна"),
        (&[1][..], &[1][..], "и принята, и отклонена"),
        (&[7][..], &[][..], "нет правки 7"),
    ] {
        let error = project
            .write_edits(&proposal, accepted, rejected)
            .unwrap_err();

        assert!(
            matches!(&error, SyncError::Refused(message) if message.contains(words)),
            "{words}: {error:?}"
        );
    }
    assert_eq!(project.read(STORE_PATH), STORE.as_bytes());
    assert_eq!(project.remarks().len(), 2);
}

#[test]
fn accepted_edits_overlapping_in_one_file_refuse_the_write_and_touch_nothing() {
    let project = discussed_project();
    let proposal = project.proposal(vec![
        suggested(
            ADR_PATH,
            "Ядро на Rust, блокнот через notebooklm-py.",
            "Ядро на Rust.",
        ),
        suggested(
            STORE_PATH,
            "Обсуждение хранит приложение.\nЧерновик пишет блокнот.",
            "Обсуждение и черновик — у приложения.",
        ),
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет ядро.",
        ),
    ]);

    let error = project.write_edits(&proposal, &[1, 2, 3], &[]).unwrap_err();

    assert!(
        matches!(&error, SyncError::Refused(message) if message.contains("пересекаются")),
        "{error:?}"
    );
    assert_eq!(project.read(STORE_PATH), STORE.as_bytes());
    assert_eq!(project.read(ADR_PATH), ADR.as_bytes());
    assert_eq!(project.remarks().len(), 2);
}

#[test]
fn a_draft_after_written_edits_tells_the_notebook_their_outcome_briefly() {
    let project = project(vec![
        (
            "Обсуждение хранит приложение [1].",
            vec![(1, "Глоссарий домена", "Пакет — единица компоновки.")],
        ),
        ("# Решение\n\n## Правки\n", vec![]),
        ("Правки записаны.", vec![]),
    ]);
    project.ask("Где живёт обсуждение?");
    let proposal = project.proposal(vec![
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет ядро.",
        ),
        suggested(
            F001_PATH,
            "REQ-001. Документ пишется по итогам обсуждения.",
            "REQ-001. Документ пишется после подтверждения.",
        ),
    ]);
    let written = project.write_edits(&proposal, &[1], &[2]).unwrap();

    draft_document(
        &project.root,
        "docs/decision.md",
        &project.provider,
        &project.manifests,
        &project.discussions.chat(&project.chat),
        &mut |_| {},
    )
    .unwrap();

    let added = project.provider.added();
    let materials = &added
        .iter()
        .rfind(|added| added.title == "Материалы обсуждения")
        .expect("the draft uploads the discussion materials")
        .content;
    let mark = format!("\n\n{}\n", written.summary);
    assert!(materials.contains(&mark), "{materials}");
    let asked = project.provider.asked();
    let draft_questions = &asked[asked.len() - 2..];
    for told in std::iter::once(materials).chain(draft_questions) {
        assert!(
            !told.contains("после подтверждения"),
            "the rejected fragments stay out of the notebook: {told}"
        );
    }
}

/// A package left out since the run takes its files out of what edits may change, as it would
/// for a new run: the proposal handed back is not trusted to know.
#[test]
fn an_accepted_edit_of_a_file_no_longer_offered_is_dropped_not_written() {
    let project = discussed_project();
    let proposal = project.proposal(vec![suggested(
        F001_PATH,
        "REQ-001. Документ пишется по итогам обсуждения.",
        "REQ-001. Документ пишется после подтверждения.",
    )]);
    assert_eq!(proposal.edits[0].state, EditState::Fit);
    fs::write(
        project.root.join("docs/client/latin1.md"),
        [b'#', b' ', 0xE9, b'\n'],
    )
    .unwrap();

    let written = project.write_edits(&proposal, &[1], &[]).unwrap();

    assert!(
        dropped_reason(&written, 1).contains("модель его не видела"),
        "{written:?}"
    );
    assert_eq!(project.read(F001_PATH), F001.as_bytes());
}

#[test]
fn a_proposal_with_an_edit_number_twice_is_refused_and_touches_nothing() {
    let project = discussed_project();
    let mut proposal = project.proposal(vec![suggested(
        STORE_PATH,
        "Черновик пишет блокнот.",
        "Черновик пишет ядро.",
    )]);
    let mut twin = proposal.edits[0].clone();
    twin.old_text = "Файл пишется атомарно.".to_string();
    twin.new_text = "Файл пишется сразу.".to_string();
    proposal.edits.push(twin);

    let error = project.write_edits(&proposal, &[1], &[]).unwrap_err();

    assert!(
        matches!(&error, SyncError::Refused(message) if message.contains("повторяется")),
        "{error:?}"
    );
    assert_eq!(project.read(STORE_PATH), STORE.as_bytes());
}

/// Files are written one by one, with no atomicity across them: one that cannot be written drops
/// its edits, the others are written, and the outcome kept tells what really changed.
#[test]
fn a_file_that_cannot_be_written_drops_its_edits_and_the_others_are_written_and_kept() {
    let project = discussed_project();
    let proposal = project.proposal(vec![
        suggested(
            F001_PATH,
            "REQ-001. Документ пишется по итогам обсуждения.",
            "REQ-001. Документ пишется после подтверждения.",
        ),
        suggested(
            STORE_PATH,
            "Черновик пишет блокнот.",
            "Черновик пишет ядро.",
        ),
    ]);
    fs::create_dir(project.root.join("docs/client/.F-001.md.livingdocs.tmp")).unwrap();

    let written = project.write_edits(&proposal, &[1, 2], &[]).unwrap();

    assert!(
        dropped_reason(&written, 1).contains("файл не записан"),
        "{written:?}"
    );
    assert_eq!(written.edits[1].fate, EditFate::Written);
    assert_eq!(project.read(F001_PATH), F001.as_bytes());
    assert_eq!(
        String::from_utf8(project.read(STORE_PATH)).unwrap(),
        STORE.replace("Черновик пишет блокнот.", "Черновик пишет ядро.")
    );
    let remarks = project.remarks();
    assert_eq!(remarks.last().unwrap().text, written.summary);
    assert_eq!(
        written.summary,
        "Итог правок: предложено 2, записано 1, отклонено 0, отпало 1. Изменены файлы: \
         `docs/specs/store.md`."
    );
}

#[test]
fn a_changed_file_none_of_whose_edits_is_written_is_not_said_to_be_written() {
    let project = discussed_project();
    let proposal = project.proposal(vec![suggested(
        STORE_PATH,
        "Файл пишется атомарно.",
        "Файл пишется через временный файл.",
    )]);
    let changed = STORE.replace("Файл пишется атомарно.", "Файл пишется сразу.");
    write(&project.root, STORE_PATH, &changed);

    let written = project.write_edits(&proposal, &[1], &[]).unwrap();

    assert!(
        dropped_reason(&written, 1).contains("нет в файле"),
        "{written:?}"
    );
    assert!(written.warnings.is_empty(), "{:?}", written.warnings);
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

#[test]
fn a_task_from_an_empty_chat_is_its_first_remark_and_reaches_the_model_as_the_request() {
    let project = project(vec![]);
    let chat = project.discussions.chat(&project.chat);
    let task = format!("Обнови глоссарий: пакет — единица синхронизации.\nТокен {TOKEN}");
    let stub = Stub::new(vec![]);

    keep_task(&project.root, &task, &chat, at()).unwrap();
    project.propose(&stub).unwrap();

    let remarks = read_discussion(&project.root, &chat).unwrap().remarks;
    assert_eq!(remarks.len(), 1);
    assert_eq!(remarks[0].kind, RemarkKind::Task);
    assert_eq!(remarks[0].text, task);
    let request = stub.seen().request;
    assert!(
        request
            .contains("[1] Задание для правок: Обнови глоссарий: пакет — единица синхронизации."),
        "{request}"
    );
    assert!(!request.contains(TOKEN), "{request}");
    assert!(
        request.contains("реплики «Задание для правок» — это прямые указания"),
        "{request}"
    );
    let listed = list_chats(
        &project.root,
        &project.discussions,
        &ChatQuery {
            text: "",
            archived: false,
        },
    )
    .unwrap();
    assert_eq!(listed[0].title, "Обнови глоссарий: пакет — единица…");
}

#[test]
fn a_blank_task_is_refused_and_keeps_nothing() {
    let project = project(vec![]);
    let chat = project.discussions.chat(&project.chat);

    let error = keep_task(&project.root, "  \n ", &chat, at()).unwrap_err();

    assert!(
        matches!(&error, SyncError::Refused(message) if message.contains("Напишите, что изменить")),
        "{error:?}"
    );
    assert!(
        read_discussion(&project.root, &chat)
            .unwrap()
            .remarks
            .is_empty()
    );
}
