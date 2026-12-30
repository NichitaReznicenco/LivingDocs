use std::fs;
use std::path::PathBuf;

mod common;

use common::{built_at, pdf_fixture};
use livingdocs_core::composer::{
    BuildContext, DEFAULT_MAX_PACKAGE_BYTES, DEFAULT_MAX_PDF_READING, PackageOutcome, compose,
};
use livingdocs_core::consent;
use livingdocs_core::document::open_file;
use livingdocs_core::layers::{self, FileLayer, FileMark, MarkedBy};
use serde_json::{Value, json};

struct Project {
    _tmp: tempfile::TempDir,
    repo: PathBuf,
}

impl Project {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        fs::create_dir(&repo).unwrap();
        Self { _tmp: tmp, repo }
    }

    fn file(&self, relative: &str, contents: impl AsRef<[u8]>) -> &Self {
        let path = self.repo.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
        self
    }

    fn marked(&self, claude_code: Value) -> &Self {
        self.settings(json!({ "layers": { "claude_code": claude_code } }))
    }

    fn settings(&self, settings: Value) -> &Self {
        self.file(".livingdocs.json", settings.to_string())
    }

    fn compose(&self) -> Vec<PackageOutcome> {
        compose(&BuildContext {
            repo: &self.repo,
            project: "LivingDocs",
            built_at: built_at(),
            max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
            max_pdf_reading: DEFAULT_MAX_PDF_READING,
            commit_label: &|_| "abc1234".into(),
        })
    }

    /// The packages that go to the notebook, each with its files.
    fn packages(&self) -> Vec<(String, Vec<String>)> {
        self.compose()
            .into_iter()
            .filter_map(|outcome| match outcome {
                PackageOutcome::Ready(package) => Some((package.name, package.document_files)),
                _ => None,
            })
            .collect()
    }

    fn files_of(&self, name: &str) -> Vec<String> {
        self.packages()
            .into_iter()
            .find(|(package, _)| package == name)
            .map(|(_, files)| files)
            .unwrap_or_default()
    }

    fn packaged_files(&self) -> Vec<String> {
        self.packages()
            .into_iter()
            .flat_map(|(_, files)| files)
            .collect()
    }
}

const CLIENT: &str = "Документация заказчика";
const TECH_DOCS: &str = "Техническая документация";

/// A project kept its own way: the brief right in `docs/`, letters in `notes/`, a guide deep in
/// `handbook/`.
fn unusual_project() -> Project {
    let project = Project::new();
    project
        .file("README.md", "# Магазин\n")
        .file("docs/tz.md", "# ТЗ\n")
        .file("docs/architecture.md", "# Архитектура\n")
        .file("docs/adr/0001-x.md", "# Решение\n")
        .file("notes/letter.md", "# Письмо\n")
        .file("notes/2026/call.md", "# Звонок\n")
        .file("handbook/api/rest.md", "# REST\n")
        .file("LICENSE.md", "# MIT\n")
        .file("new.md", "# Новый\n")
        .file("src/main.rs", "fn main() {}\n")
        .marked(json!({
            "client": ["docs/tz.md", "notes/2026/call.md", "notes/letter.md"],
            "docs": ["README.md", "docs/adr/0001-x.md", "docs/architecture.md", "handbook/api/rest.md"],
            "code": ["src/main.rs"],
            "none": ["LICENSE.md"]
        }));
    project
}

#[test]
fn marked_files_go_to_the_package_of_their_layer_wherever_they_lie() {
    let project = unusual_project();

    assert_eq!(
        project.packages(),
        [
            ("Обзор проекта", vec!["README.md"]),
            ("Архитектурные решения", vec!["docs/adr/0001-x.md"]),
            ("Описание проекта", vec!["docs/architecture.md"]),
            (TECH_DOCS, vec!["handbook/api/rest.md"]),
            (
                CLIENT,
                vec!["docs/tz.md", "notes/2026/call.md", "notes/letter.md"]
            ),
            ("Код: src", vec!["src/main.rs"]),
        ]
        .map(|(name, files)| (
            name.to_string(),
            files.into_iter().map(String::from).collect::<Vec<_>>()
        ))
    );
}

#[test]
fn files_of_no_layer_and_unmarked_ones_go_to_no_package() {
    let files = unusual_project().packaged_files();

    assert!(!files.contains(&"LICENSE.md".to_string()), "{files:?}");
    assert!(!files.contains(&"new.md".to_string()), "{files:?}");
}

#[test]
fn two_builds_by_one_marking_are_the_same() {
    let project = unusual_project();

    assert_eq!(project.compose(), project.compose());
}

#[test]
fn code_may_lie_in_docs_and_a_document_in_a_code_folder() {
    let project = Project::new();
    project
        .file("docs/examples/client.ts", "export {};\n")
        .file("src/design.md", "# Дизайн\n")
        .file("config/rates.json", "{}\n")
        .marked(json!({
            "client": ["config/rates.json"],
            "docs": ["src/design.md"],
            "code": ["docs/examples/client.ts"]
        }));

    assert_eq!(project.files_of("Код: docs"), ["docs/examples/client.ts"]);
    assert_eq!(project.files_of(TECH_DOCS), ["src/design.md"]);
    assert_eq!(project.files_of(CLIENT), ["config/rates.json"]);
}

#[test]
fn pdfs_are_read_in_both_documentation_layers_but_not_beside_their_markdown_twin() {
    let project = Project::new();
    let pdf = pdf_fixture("cyrillic-two-pages.pdf");
    project
        .file("letters/brief.pdf", &pdf)
        .file("manuals/device.pdf", &pdf)
        .file("manuals/guide.pdf", &pdf)
        .file("manuals/guide.md", "# Руководство\n")
        .marked(json!({
            "client": ["letters/brief.pdf"],
            "docs": ["manuals/device.pdf", "manuals/guide.md", "manuals/guide.pdf"]
        }));

    assert_eq!(project.files_of(CLIENT), ["letters/brief.pdf"]);
    assert_eq!(
        project.files_of(TECH_DOCS),
        ["manuals/device.pdf", "manuals/guide.md"]
    );
}

#[test]
fn a_mark_gives_no_access_to_a_file_the_app_would_not_read() {
    let project = Project::new();
    fs::write(
        project.repo.parent().unwrap().join("outside.md"),
        "# Чужое\n",
    )
    .unwrap();
    let outside = project.repo.parent().unwrap().join("outside.md");
    project
        .file(".gitignore", "/private/\n")
        .file("private/keys.md", "# Ключи\n")
        .file(".hidden/plan.md", "# План\n")
        .file(".notes.md", "# Скрытое\n")
        .file(".config/app.json", "{}\n")
        .file("node_modules/pkg/README.md", "# Пакет\n")
        .file("image.svg", "<svg/>\n")
        .file("notes/letter.md", "# Письмо\n")
        .marked(json!({
            "client": [
                "../outside.md",
                outside.to_str().unwrap(),
                "private/keys.md",
                ".hidden/plan.md",
                ".notes.md",
                "node_modules/pkg/README.md",
                "image.svg",
                "notes/../../outside.md",
                "notes/letter.md"
            ],
            "code": [".config/app.json"]
        }));

    assert_eq!(project.packaged_files(), ["notes/letter.md"]);
}

#[test]
fn the_journal_stays_itself_and_the_apps_own_reports_stay_out_whatever_the_marks_say() {
    let project = Project::new();
    project
        .file("docs/journal/2026-12-11/session.md", "# Сессия\n")
        .file("docs/mismatches/2026-12-11-0930.md", "# Сверка\n")
        .file("docs/summaries/2026-12-11.md", "# Сводка\n")
        .file("docs/plan.md", "# План\n")
        .marked(json!({
            "client": ["docs/journal/2026-12-11/session.md"],
            "docs": [
                "docs/mismatches/2026-12-11-0930.md",
                "docs/plan.md",
                "docs/summaries/2026-12-11.md"
            ]
        }));

    assert_eq!(
        project.packages(),
        [
            (
                "История разработки 2026-12".to_string(),
                vec!["docs/journal/2026-12-11/session.md".to_string()]
            ),
            (
                "Описание проекта".to_string(),
                vec!["docs/plan.md".to_string()]
            ),
        ]
    );
}

#[test]
fn the_persons_word_is_stronger_than_claude_codes() {
    let project = Project::new();
    project
        .file("docs/tz.md", "# ТЗ\n")
        .file("docs/plan.md", "# План\n")
        .settings(json!({ "layers": {
            "claude_code": { "docs": ["docs/plan.md", "docs/tz.md"] },
            "person": { "client": ["docs/tz.md"] }
        } }));

    assert_eq!(project.files_of(CLIENT), ["docs/tz.md"]);
    assert_eq!(project.files_of("Описание проекта"), ["docs/plan.md"]);
}

#[test]
fn marks_of_a_wrong_shape_leave_the_layers_to_the_folders_and_the_consents_readable() {
    for layers in [
        json!("client"),
        json!({ "claude_code": ["docs/tz.md"] }),
        json!({ "claude_code": { "customer": ["docs/tz.md"] } }),
        json!({ "claude_code": { "client": "docs/tz.md" } }),
        json!({ "claude_code": { "client": ["docs/tz.md"], "docs": ["docs/tz.md"] } }),
        json!({ "robot": { "client": ["docs/tz.md"] } }),
    ] {
        let project = Project::new();
        project
            .file("docs/tz.md", "# ТЗ\n")
            .file("docs/client/brief.md", "# Бриф\n")
            .settings(json!({ "notebook_upload": true, "layers": layers }));

        assert_eq!(
            project.files_of("Описание проекта"),
            ["docs/tz.md"],
            "{layers}"
        );
        assert_eq!(project.files_of(CLIENT), ["docs/client/brief.md"]);
        assert!(consent::read(&project.repo).unwrap(), "{layers}");
    }
}

#[test]
fn a_marking_of_thousands_of_files_is_read() {
    let project = Project::new();
    let many: Vec<String> = (0..20_000)
        .map(|number| format!("src/generated/module-{number:05}/component.ts"))
        .collect();
    project
        .file("docs/tz.md", "# ТЗ\n")
        .marked(json!({ "client": ["docs/tz.md"], "code": many }));
    let size = fs::metadata(project.repo.join(".livingdocs.json"))
        .unwrap()
        .len();
    assert!(size > 64 * 1024, "{size}");

    assert_eq!(project.files_of(CLIENT), ["docs/tz.md"]);
}

#[test]
fn a_secret_in_a_marked_file_is_cut_out() {
    let project = Project::new();
    project
        .file("notes/access.md", "Доступ:\npassword=hunter2\n")
        .marked(json!({ "client": ["notes/access.md"] }));

    let texts: Vec<String> = project
        .compose()
        .into_iter()
        .filter_map(|outcome| match outcome {
            PackageOutcome::Ready(package) => Some(package.text),
            _ => None,
        })
        .collect();

    assert_eq!(texts.len(), 1);
    assert!(texts[0].contains("Доступ:"));
    assert!(!texts[0].contains("hunter2"), "{}", texts[0]);
}

fn claude_code_marks(
    path: &str,
    layer: FileLayer,
) -> std::collections::BTreeMap<String, FileLayer> {
    [(path.to_string(), layer)].into()
}

fn kept_settings(project: &Project) -> Value {
    serde_json::from_str(&fs::read_to_string(project.repo.join(".livingdocs.json")).unwrap())
        .unwrap()
}

#[test]
fn claude_codes_marks_are_kept_beside_the_consents_and_the_persons_word() {
    let project = Project::new();
    project.settings(json!({
        "notebook_upload": true,
        "language": "ru",
        "layers": {
            "claude_code": { "docs": ["old.md"] },
            "person": { "client": ["docs/tz.md"] }
        }
    }));

    layers::write_claude_code(
        &project.repo,
        &[
            ("src/main.rs".to_string(), FileLayer::Code),
            ("notes/b.md".to_string(), FileLayer::Client),
            ("notes/a.md".to_string(), FileLayer::Client),
            ("LICENSE.md".to_string(), FileLayer::None),
        ]
        .into(),
    )
    .unwrap();

    assert_eq!(
        kept_settings(&project),
        json!({
            "notebook_upload": true,
            "language": "ru",
            "layers": {
                "claude_code": {
                    "client": ["notes/a.md", "notes/b.md"],
                    "code": ["src/main.rs"],
                    "none": ["LICENSE.md"]
                },
                "person": { "client": ["docs/tz.md"] }
            }
        })
    );
    let text = fs::read_to_string(project.repo.join(".livingdocs.json")).unwrap();
    assert!(
        text.lines().any(|line| line.trim() == "\"notes/a.md\","),
        "a path is not on a line of its own: {text}"
    );
}

#[test]
fn settings_or_marks_that_cannot_be_read_are_left_as_they_are() {
    for text in ["{ not json", r#"{ "layers": { "person": "docs/tz.md" } }"#] {
        let project = Project::new();
        project.file(".livingdocs.json", text);

        let written = layers::write_claude_code(
            &project.repo,
            &claude_code_marks("docs/tz.md", FileLayer::Client),
        );

        assert!(written.is_err(), "{text}");
        assert_eq!(
            fs::read_to_string(project.repo.join(".livingdocs.json")).unwrap(),
            text
        );
    }
}

#[test]
fn a_consent_and_marks_written_at_once_both_stay() {
    for _ in 0..25 {
        let project = Project::new();
        std::thread::scope(|scope| {
            scope.spawn(|| consent::write(&project.repo, true).unwrap());
            scope.spawn(|| consent::write_edit_model(&project.repo, true).unwrap());
            scope.spawn(|| {
                layers::write_claude_code(
                    &project.repo,
                    &claude_code_marks("docs/tz.md", FileLayer::Client),
                )
                .unwrap()
            });
        });

        assert_eq!(
            kept_settings(&project),
            json!({
                "notebook_upload": true,
                "edit_model_upload": true,
                "layers": { "claude_code": { "client": ["docs/tz.md"] } }
            })
        );
    }
}

#[test]
fn a_damaged_file_is_set_aside_before_a_consent_replaces_it() {
    let project = Project::new();
    let damaged = "<<<<<<< HEAD\n{ \"layers\": {} }\n";
    project.file(".livingdocs.json", damaged);

    consent::write_over_damaged(&project.repo, true).unwrap();

    assert!(consent::read(&project.repo).unwrap());
    assert_eq!(
        fs::read_to_string(project.repo.join(".livingdocs.damaged.json")).unwrap_or_default(),
        damaged
    );
}

#[test]
fn marks_too_large_to_be_read_back_are_not_written() {
    let project = Project::new();
    project.settings(json!({ "notebook_upload": true }));
    let folder = "папка".repeat(40);
    let marks = (0..12_000)
        .map(|number| (format!("{folder}/{number}.md"), FileLayer::Docs))
        .collect();

    let written = layers::write_claude_code(&project.repo, &marks);

    assert!(written.is_err());
    assert_eq!(kept_settings(&project), json!({ "notebook_upload": true }));
    assert!(consent::read(&project.repo).unwrap());
}

#[test]
fn a_pdf_marked_as_code_is_technical_documentation() {
    let project = Project::new();
    project
        .file("src/main.rs", "fn main() {}\n")
        .file(
            "src/vendor/datasheet.pdf",
            pdf_fixture("cyrillic-two-pages.pdf"),
        )
        .marked(json!({ "code": ["src/main.rs", "src/vendor/datasheet.pdf"] }));

    assert_eq!(project.files_of(TECH_DOCS), ["src/vendor/datasheet.pdf"]);
    assert_eq!(project.files_of("Код: src"), ["src/main.rs"]);
}

#[test]
fn an_unreadable_marked_document_is_left_out_with_a_warning_and_the_rest_go() {
    let project = Project::new();
    project
        .file("notes/old.md", [0xcf, 0xe8, 0xf1, 0xfc, 0xec, 0xee])
        .file("notes/new.md", "# Письмо\n")
        .marked(json!({ "client": ["notes/new.md", "notes/old.md"] }));

    let client = project
        .compose()
        .into_iter()
        .find_map(|outcome| match outcome {
            PackageOutcome::Ready(package) if package.name == CLIENT => Some(package),
            _ => None,
        })
        .expect("the client's package");

    assert_eq!(client.document_files, ["notes/new.md"]);
    assert_eq!(client.left_out, ["notes/old.md"]);
    assert_eq!(
        client.warnings,
        ["notes/old.md — не в кодировке UTF-8, файл пропущен"]
    );
}

fn mark(path: &str, layer: FileLayer, by: MarkedBy) -> FileMark {
    FileMark {
        path: path.into(),
        layer: Some(layer),
        by: Some(by),
    }
}

fn unmarked(path: &str) -> FileMark {
    FileMark {
        path: path.into(),
        layer: None,
        by: None,
    }
}

#[test]
fn without_claude_codes_marks_the_persons_word_goes_over_the_folders() {
    let project = Project::new();
    project
        .file("README.md", "# Магазин\n")
        .file("docs/tz.md", "# ТЗ\n")
        .file("docs/plan.md", "# План\n")
        .file("docs/client/brief.md", "# Бриф\n")
        .file("docs/client/draft.md", "# Черновик\n")
        .file("notes/letter.md", "# Письмо\n")
        .file("notes/other.md", "# Прочее\n")
        .file("src/main.rs", "fn main() {}\n")
        .file(".github/check.ts", "export {};\n");
    let by_folders = project.packages();

    layers::set_by_person(&project.repo, &["docs/tz.md"], FileLayer::Client).unwrap();
    layers::set_by_person(&project.repo, &["notes/letter.md"], FileLayer::Client).unwrap();
    layers::set_by_person(&project.repo, &["docs/client/draft.md"], FileLayer::None).unwrap();

    assert_eq!(
        project.files_of(CLIENT),
        ["docs/client/brief.md", "docs/tz.md", "notes/letter.md"]
    );
    assert_eq!(project.files_of("Описание проекта"), ["docs/plan.md"]);
    let untouched = |packages: Vec<(String, Vec<String>)>| -> Vec<(String, Vec<String>)> {
        packages
            .into_iter()
            .filter(|(name, _)| name != CLIENT && name != "Описание проекта")
            .collect()
    };
    assert_eq!(
        untouched(project.packages()),
        untouched(by_folders),
        "files the person said nothing of must go as before"
    );
    assert_eq!(layers::unmarked(&project.repo).unwrap(), None);
}

#[test]
fn the_list_tells_each_files_layer_and_who_set_it_with_the_unmarked_first() {
    let project = Project::new();
    project
        .file("docs/tz.md", "# ТЗ\n")
        .file("docs/plan.md", "# План\n")
        .file("docs/journal/2026-12-14/day.md", "# День\n")
        .file("notes/new.md", "# Новое\n")
        .file("src/main.rs", "fn main() {}\n")
        .settings(json!({ "layers": {
            "claude_code": { "docs": ["docs/plan.md", "docs/tz.md"], "code": ["src/main.rs"] },
            "person": { "client": ["docs/tz.md"], "none": ["gone.md"] }
        } }));

    assert_eq!(
        layers::files(&project.repo).unwrap(),
        [
            unmarked("notes/new.md"),
            mark("docs/plan.md", FileLayer::Docs, MarkedBy::ClaudeCode),
            mark("docs/tz.md", FileLayer::Client, MarkedBy::Person),
            mark("src/main.rs", FileLayer::Code, MarkedBy::ClaudeCode),
        ]
    );
    assert_eq!(
        layers::unmarked(&project.repo).unwrap(),
        Some(["notes/new.md".to_string()].into())
    );
}

#[test]
fn the_list_of_a_project_without_marks_follows_the_folders() {
    let project = Project::new();
    project
        .file("docs/client/brief.md", "# Бриф\n")
        .file("docs/plan.md", "# План\n")
        .file("notes/letter.md", "# Письмо\n")
        .file("src/main.rs", "fn main() {}\n")
        .settings(json!({ "layers": { "person": { "docs": ["src/main.rs"] } } }));

    assert_eq!(
        layers::files(&project.repo).unwrap(),
        [
            mark("docs/client/brief.md", FileLayer::Client, MarkedBy::Folder),
            mark("docs/plan.md", FileLayer::Docs, MarkedBy::Folder),
            mark("notes/letter.md", FileLayer::None, MarkedBy::Folder),
            mark("src/main.rs", FileLayer::Docs, MarkedBy::Person),
        ]
    );
}

#[test]
fn the_persons_word_is_kept_beside_everything_else_and_may_change() {
    let project = Project::new();
    project.file("docs/tz.md", "# ТЗ\n").settings(json!({
        "notebook_upload": true,
        "layers": { "claude_code": { "docs": ["docs/tz.md"] } }
    }));

    layers::set_by_person(&project.repo, &["docs/tz.md"], FileLayer::None).unwrap();
    layers::set_by_person(&project.repo, &["docs/tz.md"], FileLayer::Client).unwrap();

    assert_eq!(
        kept_settings(&project),
        json!({
            "notebook_upload": true,
            "layers": {
                "claude_code": { "docs": ["docs/tz.md"] },
                "person": { "client": ["docs/tz.md"] }
            }
        })
    );
}

#[test]
fn a_whole_folder_is_marked_at_once_and_its_pdf_never_becomes_code() {
    let project = Project::new();
    project
        .file("parts/motor.rs", "fn main() {}\n")
        .file("parts/notes.md", "# Заметки\n")
        .file("parts/datasheet.pdf", "%PDF-1.4\n")
        .file("docs/tz.md", "# ТЗ\n");
    layers::set_by_person(&project.repo, &["docs/tz.md"], FileLayer::Client).unwrap();

    let folder = ["parts/datasheet.pdf", "parts/motor.rs", "parts/notes.md"];
    layers::set_by_person(&project.repo, &folder, FileLayer::Code).unwrap();

    assert_eq!(
        kept_settings(&project)["layers"]["person"],
        json!({
            "client": ["docs/tz.md"],
            "docs": ["parts/datasheet.pdf"],
            "code": ["parts/motor.rs", "parts/notes.md"]
        })
    );
}

#[test]
fn a_folder_with_a_file_the_project_does_not_offer_is_not_marked_in_part() {
    let project = Project::new();
    project
        .file("docs/plan.md", "# План\n")
        .file("docs/tz.md", "# ТЗ\n");

    let folder = ["docs/plan.md", "docs/gone.md", "docs/tz.md"];
    let refused = layers::set_by_person(&project.repo, &folder, FileLayer::Client).unwrap_err();

    assert!(refused.to_string().contains("docs/gone.md"), "{refused}");
    assert!(!project.repo.join(".livingdocs.json").exists());
}

#[test]
fn the_person_marks_only_files_the_project_offers_and_never_over_unreadable_marks() {
    let project = Project::new();
    project
        .file("docs/tz.md", "# ТЗ\n")
        .file(".gitignore", "private/\n")
        .file("private/notes.md", "# Личное\n")
        .file("docs/mismatches/report.md", "# Отчёт\n");
    for path in [
        "../outside.md",
        "private/notes.md",
        "docs/mismatches/report.md",
        "gone.md",
    ] {
        let refused = layers::set_by_person(&project.repo, &[path], FileLayer::Client);
        assert!(refused.is_err(), "{path}");
    }
    assert!(!project.repo.join(".livingdocs.json").exists());

    let damaged = r#"{ "layers": { "person": "docs/tz.md" } }"#;
    project.file(".livingdocs.json", damaged);
    assert!(layers::set_by_person(&project.repo, &["docs/tz.md"], FileLayer::Client).is_err());
    assert_eq!(
        fs::read_to_string(project.repo.join(".livingdocs.json")).unwrap(),
        damaged
    );
}

/// A document just drafted in the window waits for its mark, but the person may read it.
#[test]
fn a_document_waiting_for_a_mark_opens_though_it_goes_to_no_package() {
    let project = Project::new();
    project
        .file("docs/plan.md", "# План\n")
        .file("docs/decision.md", "# Решение\n")
        .file("docs/aside.md", "# Чужое\n")
        .marked(json!({ "docs": ["docs/plan.md"], "none": ["docs/aside.md"] }));

    let opened = open_file(&project.repo, "docs/decision.md").unwrap();

    assert_eq!(opened.before, "# Решение\n");
    assert!(
        !project
            .packaged_files()
            .contains(&"docs/decision.md".into())
    );
    assert!(open_file(&project.repo, "docs/aside.md").is_err());
    assert!(open_file(&project.repo, "../outside.md").is_err());
}
