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
    DiffBlock, DiffKind, DiscussionError, FileDiscussionStore, ask_in_discussion,
};
use livingdocs_core::edits::{
    Edit, EditModel, EditModelError, EditProposal, EditState, SuggestedEdit, propose_edits,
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

/// A project synced with the fake notebook beside the app's data folder: documentation of every
/// layer, code, and what must never reach the edit model.
struct Project {
    dir: tempfile::TempDir,
    root: PathBuf,
    manifests: FileManifestStore,
    discussions: FileDiscussionStore,
    provider: Scripted,
}

fn project(replies: Vec<Reply>) -> Project {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(
        &root,
        "CONTEXT.md",
        "# Глоссарий\n\nПакет — единица компоновки.\n",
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
    write(&root, "src/lib.rs", "pub fn core() {}\n");
    write(&root, "tests/fixtures/sample.rs", "pub fn sample() {}\n");
    write(&root, ".env", &format!("GITHUB_TOKEN={TOKEN}\n"));
    write(&root, "notes.txt", "Заметки вне allowlist.\n");
    let data = dir.path().join("data");
    let project = Project {
        manifests: FileManifestStore::new(data.join("manifests")),
        discussions: FileDiscussionStore::new(data.join("discussions")),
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
            &self.discussions,
            at(),
        )
        .unwrap();
    }

    fn propose(&self, model: &dyn EditModel) -> Result<EditProposal, SyncError> {
        propose_edits(&self.root, model, &self.manifests, &self.discussions)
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
        "- docs/adr/0001-core.md",
        "- docs/client/F-001.md",
        "- docs/specs/crlf.md",
        "- docs/specs/store.md",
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
        "- CONTEXT.md",
        "- src/lib.rs",
        "- docs/client/originals/brief.md",
    ] {
        assert!(
            !request.contains(not_editable),
            "{not_editable}:\n{request}"
        );
    }
}

#[test]
fn edits_outside_the_documentation_or_to_missing_files_are_refused_with_a_reason() {
    let project = discussed_project();
    let stub = Stub::new(vec![
        suggested("docs/client/originals/brief.md", "Как пришёл.", "Иначе."),
        suggested("docs/specs/none.md", "Строка.", "Другая строка."),
        suggested(
            "src/lib.rs",
            "pub fn core() {}",
            "pub fn core() -> u8 { 0 }",
        ),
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
        ("src/lib.rs", "только .md документации"),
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
        [1, 2, 3, 4, 5, 6]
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
    let block = |kind, text: &[&str]| DiffBlock {
        kind,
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
                block(DiffKind::Unchanged, &["", "Обсуждение хранит приложение."]),
                block(DiffKind::Removed, &["Черновик пишет блокнот."]),
                block(
                    DiffKind::Added,
                    &["Черновик пишет блокнот по тексту с диска."]
                ),
                block(DiffKind::Unchanged, &["Повтор.", "Повтор."]),
            ],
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

#[test]
fn the_fake_model_proposes_a_fit_a_stale_and_an_originals_edit() {
    let project = discussed_project();

    let proposal = project.propose(&FakeEditModel).unwrap();

    let states: Vec<(&str, &EditState)> = proposal
        .edits
        .iter()
        .map(|edit| (edit.path.as_str(), &edit.state))
        .collect();
    assert_eq!(states.len(), 3, "{states:?}");
    assert_eq!(states[0], ("docs/adr/0001-core.md", &EditState::Fit));
    assert!(
        matches!(
            states[1],
            ("docs/adr/0001-core.md", EditState::Stale { .. })
        ),
        "{states:?}"
    );
    assert!(
        matches!(
            states[2],
            ("docs/client/originals/brief.md", EditState::Refused { .. })
        ),
        "{states:?}"
    );
}
