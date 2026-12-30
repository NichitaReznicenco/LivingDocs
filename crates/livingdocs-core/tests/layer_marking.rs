use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

mod common;

use common::{built_at, pdf_fixture};
use livingdocs_core::claude_code::ClaudeCodeError;
use livingdocs_core::fake_layer_model::FakeLayerModel;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::layer_marking::{
    LayerMarkingError, LayerModel, LayerRule, propose, propose_new,
};
use livingdocs_core::layers::{self, FileLayer, LayerCounts};
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::project_files::project_files;
use livingdocs_core::sync::sync_project;

/// Answers with the rules it was given and keeps what it was shown.
struct ScriptedModel {
    reply: Result<Vec<LayerRule>, ClaudeCodeError>,
    seen: RefCell<Vec<Seen>>,
}

struct Seen {
    request: String,
    files: BTreeMap<String, String>,
}

impl ScriptedModel {
    fn answering(rules: &[(&str, FileLayer)]) -> Self {
        Self::with(Ok(rules
            .iter()
            .map(|(path, layer)| LayerRule {
                path: path.to_string(),
                layer: *layer,
            })
            .collect()))
    }

    fn with(reply: Result<Vec<LayerRule>, ClaudeCodeError>) -> Self {
        Self {
            reply,
            seen: RefCell::default(),
        }
    }

    fn mirror(&self) -> BTreeMap<String, String> {
        self.seen.borrow()[0].files.clone()
    }
}

impl LayerModel for ScriptedModel {
    fn rules(&self, mirror: &Path, request: &str) -> Result<Vec<LayerRule>, ClaudeCodeError> {
        let mut files = BTreeMap::new();
        collect(mirror, mirror, &mut files);
        self.seen.borrow_mut().push(Seen {
            request: request.to_string(),
            files,
        });
        self.reply.clone()
    }
}

fn collect(base: &Path, dir: &Path, files: &mut BTreeMap<String, String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect(base, &path, files);
        } else {
            let relative = path.strip_prefix(base).unwrap().to_str().unwrap();
            files.insert(
                relative.replace('\\', "/"),
                fs::read_to_string(&path).unwrap(),
            );
        }
    }
}

fn project(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Shop");
    fs::create_dir(&root).unwrap();
    for (path, text) in files {
        common::write(&root, path, text);
    }
    (dir, root)
}

fn marks(pairs: &[(&str, FileLayer)]) -> BTreeMap<String, FileLayer> {
    pairs
        .iter()
        .map(|(path, layer)| (path.to_string(), *layer))
        .collect()
}

#[test]
fn the_most_exact_rule_decides_the_layer_of_a_file() {
    let (_dir, root) = project(&[
        ("docs/tz.md", "# ТЗ\n"),
        ("docs/plan.md", "# План\n"),
        ("docs-old/a.md", "# Старое\n"),
        ("notes/letter.md", "# Письмо\n"),
        ("notes/dev/setup.md", "# Сборка\n"),
        ("src/main.rs", "fn main() {}\n"),
        ("LICENSE.md", "# MIT\n"),
    ]);
    let model = ScriptedModel::answering(&[
        ("docs", FileLayer::Docs),
        ("docs/tz.md", FileLayer::Client),
        ("notes/", FileLayer::Client),
        ("./notes/dev", FileLayer::Docs),
        ("src\\", FileLayer::Code),
        ("LICENSE.md", FileLayer::None),
    ]);

    assert_eq!(
        propose(&root, &model).unwrap(),
        marks(&[
            ("LICENSE.md", FileLayer::None),
            ("docs/plan.md", FileLayer::Docs),
            ("docs/tz.md", FileLayer::Client),
            ("notes/dev/setup.md", FileLayer::Docs),
            ("notes/letter.md", FileLayer::Client),
            ("src/main.rs", FileLayer::Code),
        ]),
        "docs-old/a.md, covered by no rule, must stay unmarked"
    );
}

#[test]
fn a_rule_for_the_project_folder_covers_every_file() {
    let (_dir, root) = project(&[("a.md", "a\n"), ("src/b.rs", "b\n")]);
    let model = ScriptedModel::answering(&[(".", FileLayer::Docs), ("src", FileLayer::Code)]);

    assert_eq!(
        propose(&root, &model).unwrap(),
        marks(&[("a.md", FileLayer::Docs), ("src/b.rs", FileLayer::Code)])
    );
}

#[test]
fn rules_about_paths_the_project_does_not_offer_are_dropped() {
    let (_dir, root) = project(&[
        ("docs/plan.md", "# План\n"),
        (".gitignore", "/private/\n"),
        ("private/keys.md", "# Ключи\n"),
    ]);
    let model = ScriptedModel::answering(&[
        ("docs/plan.md", FileLayer::Docs),
        ("docs/missing.md", FileLayer::Client),
        ("private", FileLayer::Client),
        ("../outside", FileLayer::Client),
        ("C:\\Users", FileLayer::Client),
    ]);

    assert_eq!(
        propose(&root, &model).unwrap(),
        marks(&[("docs/plan.md", FileLayer::Docs)])
    );
}

#[test]
fn two_layers_for_one_path_or_no_marked_file_at_all_is_no_answer() {
    let (_dir, root) = project(&[("docs/tz.md", "# ТЗ\n")]);
    for rules in [
        vec![("docs", FileLayer::Docs), ("docs/", FileLayer::Client)],
        vec![("elsewhere", FileLayer::Docs)],
        vec![],
    ] {
        let error = propose(&root, &ScriptedModel::answering(&rules)).unwrap_err();

        assert!(
            matches!(
                error,
                LayerMarkingError::ClaudeCode(ClaudeCodeError::Unreadable(_))
            ),
            "{rules:?}: {error}"
        );
    }
}

#[test]
fn the_same_layer_said_twice_is_fine() {
    let (_dir, root) = project(&[("docs/tz.md", "# ТЗ\n")]);
    let model = ScriptedModel::answering(&[("docs", FileLayer::Docs), ("docs/", FileLayer::Docs)]);

    assert_eq!(
        propose(&root, &model).unwrap(),
        marks(&[("docs/tz.md", FileLayer::Docs)])
    );
}

#[test]
fn the_mirror_holds_every_candidate_without_secrets_and_pdfs_as_text() {
    let (_dir, root) = project(&[
        ("notes/access.md", "Доступ:\npassword=hunter2\n"),
        ("src/main.rs", "fn main() {}\n"),
        (".gitignore", "/private/\n"),
        ("private/keys.md", "# Ключи\n"),
        (".claude/settings.json", "{}\n"),
        ("docs/journal/2026-12-11/session.md", "# Сессия\n"),
        ("docs/mismatches/2026-12-11-0930.md", "# Сверка\n"),
        ("docs/summaries/2026-12-11.md", "# Сводка\n"),
    ]);
    fs::write(
        root.join("brief.pdf"),
        pdf_fixture("cyrillic-two-pages.pdf"),
    )
    .unwrap();
    fs::write(root.join("scan.pdf"), pdf_fixture("no-text-layer.pdf")).unwrap();
    let model = ScriptedModel::answering(&[
        ("brief.pdf", FileLayer::Client),
        ("scan.pdf.txt", FileLayer::Client),
        ("src", FileLayer::Code),
    ]);

    let proposed = propose(&root, &model).unwrap();

    let mirror = model.mirror();
    assert_eq!(
        mirror.keys().collect::<Vec<_>>(),
        [
            "brief.pdf.txt",
            "notes/access.md",
            "scan.pdf.txt",
            "src/main.rs"
        ]
    );
    assert!(mirror["notes/access.md"].contains("Доступ:"));
    assert!(!mirror["notes/access.md"].contains("hunter2"));
    assert!(
        mirror["brief.pdf.txt"].contains("Первая страница брифа"),
        "{}",
        mirror["brief.pdf.txt"]
    );
    assert_eq!(
        proposed,
        marks(&[
            ("brief.pdf", FileLayer::Client),
            ("scan.pdf", FileLayer::Client),
            ("src/main.rs", FileLayer::Code),
        ])
    );
}

#[test]
fn the_request_names_the_files_and_the_layers() {
    let (_dir, root) = project(&[("docs/tz.md", "# ТЗ\n")]);
    let model = ScriptedModel::answering(&[("docs", FileLayer::Client)]);

    propose(&root, &model).unwrap();

    let request = model.seen.borrow()[0].request.clone();
    for part in ["docs/tz.md", "client", "docs", "code", "none"] {
        assert!(request.contains(part), "{part}: {request}");
    }
}

#[test]
fn a_project_without_files_to_mark_costs_no_run() {
    let (_dir, root) = project(&[("image.svg", "<svg/>\n")]);
    let model = ScriptedModel::answering(&[(".", FileLayer::Docs)]);

    let error = propose(&root, &model).unwrap_err();

    assert!(matches!(error, LayerMarkingError::NothingToMark), "{error}");
    assert!(model.seen.borrow().is_empty());
}

#[test]
fn a_failed_run_is_told_and_writes_nothing() {
    let (_dir, root) = project(&[("docs/tz.md", "# ТЗ\n")]);
    let model = ScriptedModel::with(Err(ClaudeCodeError::TimedOut));

    let error = propose(&root, &model).unwrap_err();

    assert_eq!(error.to_string(), "Claude Code не ответил вовремя");
    assert!(!root.join(".livingdocs.json").exists());
}

/// ACC-15 and ACC-17: the brief and the letters are the client's wherever they lie, and the
/// second sync neither asks the model again nor changes a package.
#[test]
fn a_marked_project_syncs_by_its_marks_the_same_every_time() {
    let (_dir, root) = project(&[
        ("docs/tz.md", "# ТЗ\n"),
        ("notes/letter.md", "# Письмо\n"),
        ("handbook/rest.md", "# REST\n"),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    let model = ScriptedModel::answering(&[
        ("docs/tz.md", FileLayer::Client),
        ("notes", FileLayer::Client),
        ("handbook", FileLayer::Docs),
        ("src", FileLayer::Code),
    ]);
    let data = tempfile::tempdir().unwrap();
    let manifests = FileManifestStore::new(data.path().to_path_buf());
    let provider = FakeProvider::new();

    let marks = propose(&root, &model).unwrap();
    layers::write_claude_code(&root, &marks).unwrap();
    sync_project(&root, &provider, &manifests, built_at()).unwrap();
    let again = sync_project(&root, &provider, &manifests, built_at()).unwrap();

    assert_eq!(
        LayerCounts::of(marks.values().copied()),
        LayerCounts {
            client: 2,
            docs: 1,
            code: 1
        }
    );
    let packaged: BTreeMap<String, Vec<String>> = project_files(&root, &manifests)
        .unwrap()
        .into_iter()
        .filter(|package| !package.files.is_empty())
        .map(|package| (package.name, package.files))
        .collect();
    assert_eq!(
        packaged["Документация заказчика"],
        ["docs/tz.md", "notes/letter.md"]
    );
    assert_eq!(packaged["Техническая документация"], ["handbook/rest.md"]);
    assert_eq!(packaged["Код: src"], ["src/main.rs"]);
    let statuses = serde_json::to_value(&again.packages).unwrap();
    let changed: Vec<_> = statuses
        .as_array()
        .unwrap()
        .iter()
        .filter(|package| ["added", "replaced"].contains(&package["status"].as_str().unwrap()))
        .collect();
    assert!(changed.is_empty(), "{changed:?}");
    assert_eq!(model.seen.borrow().len(), 1);
}

/// The test mode's marks are the folders' rules, so the packages stay as without marks.
#[test]
fn the_fake_model_marks_by_the_folders() {
    let (_dir, root) = project(&[
        ("README.md", "# Магазин\n"),
        ("CLAUDE.md", "# Агенту\n"),
        ("docs/plan.md", "# План\n"),
        ("docs/adr/0001-x.md", "# Решение\n"),
        ("docs/deep/more.md", "# Глубоко\n"),
        ("docs/client/brief.md", "# Бриф\n"),
        ("docs/client/originals/mail.md", "# Письмо\n"),
        ("src/main.rs", "fn main() {}\n"),
    ]);
    fs::write(
        root.join("docs/client/scan.pdf"),
        pdf_fixture("cyrillic-two-pages.pdf"),
    )
    .unwrap();

    assert_eq!(
        propose(&root, &FakeLayerModel).unwrap(),
        marks(&[
            ("CLAUDE.md", FileLayer::None),
            ("README.md", FileLayer::Docs),
            ("docs/adr/0001-x.md", FileLayer::Docs),
            ("docs/client/brief.md", FileLayer::Client),
            ("docs/client/originals/mail.md", FileLayer::Client),
            ("docs/client/scan.pdf", FileLayer::Client),
            ("docs/deep/more.md", FileLayer::None),
            ("docs/plan.md", FileLayer::Docs),
            ("src/main.rs", FileLayer::Code),
        ])
    );
}

fn marked_by_claude_code(root: &Path, pairs: &[(&str, FileLayer)]) {
    layers::write_claude_code(root, &marks(pairs)).unwrap();
}

fn kept_layers(root: &Path) -> serde_json::Value {
    let text = fs::read_to_string(root.join(".livingdocs.json")).unwrap();
    serde_json::from_str::<serde_json::Value>(&text).unwrap()["layers"].clone()
}

/// The rules touch the new files alone, and the person's word outlives them.
#[test]
fn acc_16_new_files_are_marked_and_the_marks_before_stay() {
    let (_dir, root) = project(&[
        ("docs/tz.md", "# ТЗ\n"),
        ("docs/plan.md", "# План\n"),
        ("notes/letter.md", "# Письмо\n"),
    ]);
    marked_by_claude_code(
        &root,
        &[
            ("docs/tz.md", FileLayer::Docs),
            ("docs/plan.md", FileLayer::Docs),
            ("notes/letter.md", FileLayer::Client),
        ],
    );
    layers::set_by_person(&root, &["docs/tz.md"], FileLayer::Client).unwrap();
    common::write(&root, "notes/second.md", "# Второе письмо\n");
    common::write(&root, "src/main.rs", "fn main() {}\n");
    let model = ScriptedModel::answering(&[
        (".", FileLayer::None),
        ("notes", FileLayer::Client),
        ("src", FileLayer::Code),
    ]);

    let proposed = propose_new(&root, &model).unwrap();
    assert_eq!(
        proposed,
        marks(&[
            ("notes/second.md", FileLayer::Client),
            ("src/main.rs", FileLayer::Code),
        ])
    );
    layers::add_claude_code(&root, &proposed).unwrap();

    assert_eq!(
        kept_layers(&root),
        serde_json::json!({
            "claude_code": {
                "client": ["notes/letter.md", "notes/second.md"],
                "docs": ["docs/plan.md", "docs/tz.md"],
                "code": ["src/main.rs"]
            },
            "person": { "client": ["docs/tz.md"] }
        })
    );
}

#[test]
fn the_request_for_new_files_names_them_and_shows_the_marks_as_a_sample() {
    let (_dir, root) = project(&[
        ("docs/plan.md", "# План\n"),
        ("notes/letter.md", "# Письмо\n"),
        ("notes/second.md", "# Второе\npassword=hunter22\n"),
    ]);
    fs::write(
        root.join("notes/old.pdf"),
        pdf_fixture("cyrillic-two-pages.pdf"),
    )
    .unwrap();
    marked_by_claude_code(
        &root,
        &[
            ("docs/plan.md", FileLayer::Docs),
            ("notes/letter.md", FileLayer::Client),
            ("notes/old.pdf", FileLayer::Client),
        ],
    );
    let model = ScriptedModel::answering(&[("notes", FileLayer::Client)]);

    propose_new(&root, &model).unwrap();

    let request = model.seen.borrow()[0].request.clone();
    let (sample, new) = request
        .split_once("Новые файлы:")
        .expect("the new files have no list of their own");
    assert!(sample.contains("- notes/letter.md: client"), "{sample}");
    assert!(sample.contains("- docs/plan.md: docs"), "{sample}");
    assert!(!sample.contains("second.md"), "{sample}");
    assert!(new.contains("- notes/second.md"), "{new}");
    assert!(!new.contains("letter.md"), "{new}");
    let mirror = model.mirror();
    assert_eq!(
        mirror.keys().collect::<Vec<_>>(),
        ["docs/plan.md", "notes/letter.md", "notes/second.md"],
        "a PDF marked before is slow to read and stays out"
    );
    assert!(!mirror["notes/second.md"].contains("hunter22"));
}

/// A renamed file is a new one; Claude Code's word about the old path goes, the person's stays
/// for the file to come back to.
#[test]
fn a_renamed_file_is_marked_anew_and_only_the_persons_word_stays_for_the_old_path() {
    let (_dir, root) = project(&[
        ("notes/a.md", "# А\n"),
        ("notes/b.md", "# Б\n"),
        ("notes/stays.md", "# В\n"),
    ]);
    marked_by_claude_code(
        &root,
        &[
            ("notes/a.md", FileLayer::Docs),
            ("notes/b.md", FileLayer::Docs),
            ("notes/stays.md", FileLayer::Docs),
        ],
    );
    layers::set_by_person(&root, &["notes/b.md"], FileLayer::Client).unwrap();
    fs::rename(root.join("notes/a.md"), root.join("notes/a2.md")).unwrap();
    fs::rename(root.join("notes/b.md"), root.join("notes/b2.md")).unwrap();
    let model = ScriptedModel::answering(&[("notes", FileLayer::Client)]);

    let proposed = propose_new(&root, &model).unwrap();
    layers::add_claude_code(&root, &proposed).unwrap();

    assert_eq!(
        kept_layers(&root),
        serde_json::json!({
            "claude_code": {
                "client": ["notes/a2.md", "notes/b2.md"],
                "docs": ["notes/stays.md"]
            },
            "person": { "client": ["notes/b.md"] }
        })
    );
}

#[test]
fn an_answer_about_old_files_only_is_no_answer_for_the_new_ones() {
    let (_dir, root) = project(&[("docs/plan.md", "# План\n"), ("notes/new.md", "# Новое\n")]);
    marked_by_claude_code(&root, &[("docs/plan.md", FileLayer::Docs)]);
    let model = ScriptedModel::answering(&[("docs", FileLayer::Client)]);

    assert!(matches!(
        propose_new(&root, &model),
        Err(LayerMarkingError::ClaudeCode(ClaudeCodeError::Unreadable(
            _
        )))
    ));
}

#[test]
fn without_new_files_there_is_nothing_to_ask() {
    let (_dir, root) = project(&[("docs/plan.md", "# План\n")]);
    marked_by_claude_code(&root, &[("docs/plan.md", FileLayer::Docs)]);
    let model = ScriptedModel::answering(&[(".", FileLayer::Client)]);

    assert!(matches!(
        propose_new(&root, &model),
        Err(LayerMarkingError::NothingToMark)
    ));
    assert!(model.seen.borrow().is_empty());
}

/// A branch switch may take the marks away while Claude Code works: the new files' marks alone
/// would leave every other file unmarked.
#[test]
fn marks_of_new_files_are_not_kept_once_the_marks_they_add_to_are_gone() {
    let (_dir, root) = project(&[("docs/plan.md", "# План\n"), ("notes/new.md", "# Новое\n")]);

    let added = layers::add_claude_code(&root, &marks(&[("notes/new.md", FileLayer::Client)]));

    assert!(added.is_err());
    assert!(!root.join(".livingdocs.json").exists());
}
