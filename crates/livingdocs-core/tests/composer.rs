use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

mod common;

use chrono::DateTime;
use common::{built_at, hostile_pdf, pdf_fixture};
use livingdocs_core::composer::{
    BuildContext, DEFAULT_MAX_PACKAGE_BYTES, DEFAULT_MAX_PDF_READING, PackageOutcome, compose,
};
use livingdocs_core::package::Package;

/// `sha256sum` of the UTF-8 bodies of the literal packages below.
const GLOSSARY_BODY_SHA256: &str =
    "50762a22f99805d1e55dfdf939d36788fe900a7ae1dac11f0d9b7ba22f824578";
const OVERVIEW_BODY_SHA256: &str =
    "312cf308a6cad999dbdf6633554deef72bd99749ee0e11c9ff6c6573cc4793f8";
const DECISIONS_BODY_SHA256: &str =
    "5b3762d6401c1c66de7471e0b063ee72d7923f0faa15dcc7b463b1938aa4d87f";
const HISTORY_BODY_SHA256: &str =
    "33542cfc1e921e42aba6f54556b4a18d50dfaade509a89f8762d0a0fc713a8b7";
const SPECS_BODY_SHA256: &str = "c0870c281398082c998cf888bd057d26d9b253cca741e31fbecaab09f3932f17";
const DESCRIPTION_BODY_SHA256: &str =
    "ed69acf144d0e7871e5d9ba2c29d66153a5c8a557cda4bc784d2d9dbd840aa94";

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

    fn repo_file(&self, relative: &str, contents: impl AsRef<[u8]>) -> &Self {
        write_file(&self.repo, relative, contents);
        self
    }

    fn compose(&self) -> Vec<PackageOutcome> {
        self.compose_with(&|_| "abc1234".into(), DEFAULT_MAX_PACKAGE_BYTES)
    }

    fn compose_with(
        &self,
        commit_label: &dyn Fn(&[String]) -> String,
        max_package_bytes: usize,
    ) -> Vec<PackageOutcome> {
        compose(&BuildContext {
            repo: &self.repo,
            project: "LivingDocs",
            built_at: built_at(),
            max_package_bytes,
            max_pdf_reading: DEFAULT_MAX_PDF_READING,
            commit_label,
        })
    }
}

fn write_file(root: &Path, relative: &str, contents: impl AsRef<[u8]>) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn names(outcomes: &[PackageOutcome]) -> Vec<&str> {
    outcomes
        .iter()
        .map(|outcome| match outcome {
            PackageOutcome::Ready(package) => package.name.as_str(),
            PackageOutcome::Skipped { name, .. } | PackageOutcome::Failed { name, .. } => {
                name.as_str()
            }
        })
        .collect()
}

fn outcome<'a>(outcomes: &'a [PackageOutcome], name: &str) -> &'a PackageOutcome {
    let position = names(outcomes).iter().position(|n| *n == name);
    &outcomes[position.unwrap_or_else(|| panic!("no package {name:?} in {outcomes:?}"))]
}

fn ready<'a>(outcomes: &'a [PackageOutcome], name: &str) -> &'a Package {
    match outcome(outcomes, name) {
        PackageOutcome::Ready(package) => package,
        other => panic!("expected ready {name:?}, got {other:?}"),
    }
}

fn skipped(name: &str, reason: &str) -> PackageOutcome {
    PackageOutcome::Skipped {
        name: name.into(),
        reason: reason.into(),
        files: Vec::new(),
    }
}

#[test]
fn empty_project_skips_every_catalog_package_with_reason_in_catalog_order() {
    let project = Project::new();

    assert_eq!(
        project.compose(),
        vec![
            skipped("Обзор проекта", "нет README.md"),
            skipped("Глоссарий домена", "нет CONTEXT.md"),
            skipped("Архитектурные решения", "нет ADR в docs/adr"),
            skipped("История разработки", "нет журналов в docs/journal"),
            skipped("Спеки и тикеты", "нет docs/specs и docs/issues"),
            skipped("Описание проекта", "нет .md в docs"),
            skipped("Документация заказчика", "нет docs/client"),
        ]
    );
}

#[test]
fn project_description_is_the_top_level_docs_without_nested_folders() {
    let project = Project::new();
    project
        .repo_file("docs/user-guide.md", "# Руководство\n")
        .repo_file("docs/architecture.md", "# Архитектура\n")
        .repo_file("docs/notes.txt", "LEAK-NOT-MARKDOWN")
        .repo_file("docs/.draft.md", "LEAK-HIDDEN")
        .repo_file("docs/adr/0001-core.md", "# ADR\n")
        .repo_file("docs/client/project.md", "# Требования заказчика\n")
        .repo_file("docs/mismatches/2026-11-16-1200.md", "LEAK-MISMATCH-REPORT");

    let outcomes = project.compose();

    assert_eq!(
        ready(&outcomes, "Описание проекта"),
        &Package {
            name: "Описание проекта".into(),
            document_files: vec![
                "docs/architecture.md".to_string(),
                "docs/user-guide.md".to_string(),
            ],
            text: "---\n\
                   проект: LivingDocs\n\
                   содержимое: описание проекта (docs/*.md)\n\
                   коммит: abc1234\n\
                   дата сборки: 2026-11-08 03:46 +02:00\n\
                   ---\n\
                   \n\
                   === файл: docs/architecture.md ===\n\
                   \n\
                   # Архитектура\n\
                   \n\
                   === файл: docs/user-guide.md ===\n\
                   \n\
                   # Руководство\n"
                .into(),
            content_hash: DESCRIPTION_BODY_SHA256.into(),
            commit: "abc1234".into(),
            built_at: "2026-11-08 03:46 +02:00".into(),
            warnings: vec![],
            left_out: vec![],
        }
    );
    let texts = ready_texts(&outcomes);
    assert!(!texts.contains("LEAK"), "{texts}");
}

#[test]
fn client_documentation_is_every_markdown_file_under_docs_client() {
    let project = Project::new();
    project
        .repo_file("docs/client/project.md", "# Общие требования\n")
        .repo_file("docs/client/README.md", "# Как читать\n")
        .repo_file("docs/client/features/F-001-mismatch.md", "# F-001\n")
        .repo_file("docs/client/meetings/2026-11-11-first.md", "# Итоги\n")
        .repo_file("docs/client/project.pdf", "LEAK-PDF")
        .repo_file("docs/client/features/F-001-mismatch.pdf", "LEAK-NESTED-PDF")
        .repo_file("docs/client/_template/client.css", "LEAK-STYLE")
        .repo_file("docs/client/_template/feature.html", "LEAK-TEMPLATE")
        .repo_file("docs/client/features/.draft.md", "LEAK-HIDDEN");

    let outcomes = project.compose();

    let client = ready(&outcomes, "Документация заказчика");
    assert_eq!(
        client.document_files,
        vec![
            "docs/client/README.md".to_string(),
            "docs/client/features/F-001-mismatch.md".to_string(),
            "docs/client/meetings/2026-11-11-first.md".to_string(),
            "docs/client/project.md".to_string(),
        ]
    );
    assert_eq!(
        client.text,
        "---\n\
         проект: LivingDocs\n\
         содержимое: документация заказчика (docs/client)\n\
         коммит: abc1234\n\
         дата сборки: 2026-11-08 03:46 +02:00\n\
         ---\n\
         \n\
         === файл: docs/client/README.md ===\n\
         \n\
         # Как читать\n\
         \n\
         === файл: docs/client/features/F-001-mismatch.md ===\n\
         \n\
         # F-001\n\
         \n\
         === файл: docs/client/meetings/2026-11-11-first.md ===\n\
         \n\
         # Итоги\n\
         \n\
         === файл: docs/client/project.md ===\n\
         \n\
         # Общие требования\n"
    );
    let texts = ready_texts(&outcomes);
    assert!(!texts.contains("LEAK"), "{texts}");
    assert_eq!(
        outcome(&outcomes, "Описание проекта"),
        &skipped("Описание проекта", "нет .md в docs")
    );
}

#[test]
fn client_documents_are_read_however_deep_their_folder_is() {
    let project = Project::new();
    let deep = "docs/client/a/b/c/d/e/f/g/h/i/j/deep.md";
    project.repo_file(deep, "# Глубоко\n");

    let outcomes = project.compose();

    assert_eq!(
        ready(&outcomes, "Документация заказчика").document_files,
        vec![deep.to_string()]
    );
}

#[test]
fn client_folder_without_markdown_skips_the_package_with_its_own_reason() {
    let project = Project::new();
    project.repo_file("docs/client/_template/client.css", "body {}\n");

    let outcomes = project.compose();

    assert_eq!(
        outcome(&outcomes, "Документация заказчика"),
        &skipped("Документация заказчика", "нет .md и .pdf в docs/client")
    );
}

#[test]
fn client_pdf_without_a_markdown_twin_goes_in_marked_page_by_page() {
    let project = Project::new();
    project
        .repo_file("docs/client/project.md", "# Общие требования\n")
        .repo_file(
            "docs/client/originals/brief.pdf",
            pdf_fixture("cyrillic-two-pages.pdf"),
        )
        .repo_file("docs/client/features/F-001.md", "# F-001\n")
        .repo_file("docs/client/features/F-001.pdf", "LEAK-TWIN-PDF")
        .repo_file("docs/client/originals/brief.docx", "LEAK-DOCX");

    let outcomes = project.compose();

    let client = ready(&outcomes, "Документация заказчика");
    assert_eq!(
        client.document_files,
        vec![
            "docs/client/features/F-001.md".to_string(),
            "docs/client/originals/brief.pdf".to_string(),
            "docs/client/project.md".to_string(),
        ]
    );
    assert_eq!(
        body(client),
        "=== файл: docs/client/features/F-001.md ===\n\
         \n\
         # F-001\n\
         \n\
         === файл: docs/client/originals/brief.pdf, стр. 1 ===\n\
         \n\
         Первая страница брифа.\n\
         \n\
         Синхронизация занимает не больше минуты.\n\
         \n\
         === файл: docs/client/originals/brief.pdf, стр. 2 ===\n\
         \n\
         Вторая страница брифа.\n\
         \n\
         Отчёт о несоответствиях пишется на\n\
         русском.\n\
         \n\
         === файл: docs/client/project.md ===\n\
         \n\
         # Общие требования\n"
    );
    assert!(client.warnings.is_empty(), "{:?}", client.warnings);
    let texts = ready_texts(&outcomes);
    assert!(!texts.contains("LEAK"), "{texts}");
}

#[test]
fn client_pdf_without_a_text_layer_is_left_out_with_a_warning_naming_it() {
    let project = Project::new();
    project
        .repo_file("docs/client/project.md", "# Общие требования\n")
        .repo_file(
            "docs/client/originals/scan.pdf",
            pdf_fixture("no-text-layer.pdf"),
        )
        .repo_file("docs/client/originals/broken.pdf", "%PDF-1.7 не PDF");
    // A sparse file one byte over the limit: the size is checked before anything is read.
    let huge = project.repo.join("docs/client/originals/huge.pdf");
    fs::File::create(&huge)
        .unwrap()
        .set_len(20 * 1024 * 1024 + 1)
        .unwrap();

    let outcomes = project.compose();

    let client = ready(&outcomes, "Документация заказчика");
    assert_eq!(
        client.document_files,
        vec!["docs/client/project.md".to_string()]
    );
    assert_eq!(
        client.warnings,
        vec![
            "docs/client/originals/broken.pdf — не читается как PDF, файл пропущен".to_string(),
            "docs/client/originals/huge.pdf — больше 20 МБ, файл пропущен".to_string(),
            "docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен".to_string(),
        ]
    );
    assert_eq!(
        client.left_out,
        vec![
            "docs/client/originals/broken.pdf".to_string(),
            "docs/client/originals/huge.pdf".to_string(),
            "docs/client/originals/scan.pdf".to_string(),
        ]
    );
}

/// The client package of `project.md` plus one PDF built to exhaust the reader, with the warning
/// expected for it.
fn hostile_pdf_is_left_out_with_warning(name: &str, pdf: Vec<u8>, problem: &str) {
    let project = Project::new();
    let relative = format!("docs/client/originals/{name}");
    project
        .repo_file("docs/client/project.md", "# Общие требования\n")
        .repo_file(&relative, pdf);

    let outcomes = project.compose();

    let client = ready(&outcomes, "Документация заказчика");
    assert_eq!(
        client.document_files,
        vec!["docs/client/project.md".to_string()]
    );
    assert_eq!(
        client.warnings,
        vec![format!("{relative} — {problem}, файл пропущен")]
    );
}

#[test]
fn client_pdf_that_inflates_past_the_budget_is_left_out_before_it_is_read() {
    hostile_pdf_is_left_out_with_warning(
        "bomb.pdf",
        hostile_pdf::flate_bomb(96),
        "после распаковки больше 64 МБ",
    );
}

#[test]
fn client_pdf_whose_form_draws_itself_is_left_out() {
    hostile_pdf_is_left_out_with_warning(
        "loop.pdf",
        hostile_pdf::self_referencing_form(),
        "зацикленная структура",
    );
}

#[test]
fn client_pdf_whose_page_parent_is_its_own_parent_is_left_out() {
    hostile_pdf_is_left_out_with_warning(
        "knot.pdf",
        hostile_pdf::parent_loop(),
        "зацикленная структура",
    );
}

#[test]
fn client_pdf_whose_forms_fan_out_past_the_budget_is_left_out() {
    hostile_pdf_is_left_out_with_warning(
        "fan.pdf",
        hostile_pdf::fanned_out_forms(10, 128),
        "после распаковки больше 64 МБ",
    );
}

#[test]
fn client_pdf_drawing_an_empty_form_too_many_times_is_left_out() {
    hostile_pdf_is_left_out_with_warning(
        "draws.pdf",
        hostile_pdf::many_empty_draws(70_000),
        "после распаковки больше 64 МБ",
    );
}

#[test]
fn client_pdf_whose_packed_objects_outweigh_the_budget_is_left_out() {
    hostile_pdf_is_left_out_with_warning(
        "packed.pdf",
        hostile_pdf::packed_strings(70),
        "после распаковки больше 64 МБ",
    );
}

#[test]
fn client_pdf_with_too_many_pages_is_left_out() {
    hostile_pdf_is_left_out_with_warning(
        "tome.pdf",
        hostile_pdf::many_pages(1001),
        "больше 1000 страниц",
    );
}

#[test]
fn client_folder_with_only_a_pdf_without_text_skips_the_package_naming_the_file() {
    let project = Project::new();
    project.repo_file("docs/client/scan.pdf", pdf_fixture("no-text-layer.pdf"));

    let outcomes = project.compose();

    assert_eq!(
        outcome(&outcomes, "Документация заказчика"),
        &PackageOutcome::Skipped {
            name: "Документация заказчика".into(),
            reason: "docs/client/scan.pdf — нет текстового слоя, файл пропущен".into(),
            files: vec!["docs/client/scan.pdf".into()],
        }
    );
}

#[test]
fn token_lines_are_cut_from_client_documents() {
    let project = Project::new();
    let token = format!("github_pat_{}_{}", "1A".repeat(11), "z".repeat(59));
    project.repo_file(
        "docs/client/project.md",
        format!("# Требования\nДоступ: {token}\nNFR-003: только с разрешения.\n"),
    );

    let outcomes = project.compose();

    let client = &ready(&outcomes, "Документация заказчика").text;
    assert!(!client.contains(&token), "{client}");
    assert!(
        client.ends_with(
            "# Требования\n[строка вырезана: похожа на секрет]\nNFR-003: только с разрешения.\n"
        ),
        "{client}"
    );
}

#[test]
fn oversized_client_documentation_splits_into_named_parts() {
    let project = Project::new();
    // Each section is 148 bytes: a 36-byte marker block and a 112-byte document.
    for name in ["a", "b", "c"] {
        project.repo_file(
            &format!("docs/client/{name}.md"),
            format!("# Док {name}\n{}\n", "а".repeat(50)),
        );
    }

    let outcomes = project.compose_with(&|_| "abc1234".into(), 300);

    let first = ready(&outcomes, "Документация заказчика (часть 1 из 2)");
    let second = ready(&outcomes, "Документация заказчика (часть 2 из 2)");
    assert!(!names(&outcomes).contains(&"Документация заказчика"));
    assert_eq!(
        first.document_files,
        vec![
            "docs/client/a.md".to_string(),
            "docs/client/b.md".to_string()
        ]
    );
    assert_eq!(second.document_files, vec!["docs/client/c.md".to_string()]);
    assert_eq!(body(first).len(), 297);
}

#[test]
fn project_overview_is_the_readme_verbatim_under_a_header() {
    let project = Project::new();
    project.repo_file("README.md", "# LivingDocs\n\nСинхронизация знаний.\n");

    let outcomes = project.compose();

    assert_eq!(
        ready(&outcomes, "Обзор проекта"),
        &Package {
            name: "Обзор проекта".into(),
            document_files: vec!["README.md".into()],
            text: "---\n\
                   проект: LivingDocs\n\
                   содержимое: обзор проекта (README.md)\n\
                   коммит: abc1234\n\
                   дата сборки: 2026-11-08 03:46 +02:00\n\
                   ---\n\
                   \n\
                   # LivingDocs\n\nСинхронизация знаний.\n"
                .into(),
            content_hash: OVERVIEW_BODY_SHA256.into(),
            commit: "abc1234".into(),
            built_at: "2026-11-08 03:46 +02:00".into(),
            warnings: vec![],
            left_out: vec![],
        }
    );
}

#[test]
fn glossary_package_has_header_with_project_contents_commit_and_build_date() {
    let project = Project::new();
    project.repo_file(
        "CONTEXT.md",
        "# LivingDocs\n\nПакет — единица компоновки.\n",
    );
    let asked_files = RefCell::new(Vec::new());
    let label = |files: &[String]| {
        if files == ["CONTEXT.md"] {
            asked_files.replace(files.to_vec());
        }
        "abc1234".to_string()
    };

    let outcomes = project.compose_with(&label, DEFAULT_MAX_PACKAGE_BYTES);

    assert_eq!(
        ready(&outcomes, "Глоссарий домена"),
        &Package {
            name: "Глоссарий домена".into(),
            document_files: vec!["CONTEXT.md".into()],
            text: "---\n\
                   проект: LivingDocs\n\
                   содержимое: глоссарий предметной области (CONTEXT.md)\n\
                   коммит: abc1234\n\
                   дата сборки: 2026-11-08 03:46 +02:00\n\
                   ---\n\
                   \n\
                   # LivingDocs\n\nПакет — единица компоновки.\n"
                .into(),
            content_hash: GLOSSARY_BODY_SHA256.into(),
            commit: "abc1234".into(),
            built_at: "2026-11-08 03:46 +02:00".into(),
            warnings: vec![],
            left_out: vec![],
        }
    );
    assert_eq!(asked_files.into_inner(), vec!["CONTEXT.md".to_string()]);
}

#[test]
fn glossary_body_drops_utf8_byte_order_mark() {
    let project = Project::new();
    project.repo_file("CONTEXT.md", "\u{feff}# Глоссарий\n");

    let outcomes = project.compose();

    let text = &ready(&outcomes, "Глоссарий домена").text;
    assert!(text.ends_with("---\n\n# Глоссарий\n"), "{text}");
}

#[test]
fn non_utf8_context_file_fails_glossary_with_reason() {
    let project = Project::new();
    project.repo_file("CONTEXT.md", [0xCF, 0xE0, 0xEA, 0xE5, 0xF2]);

    let outcomes = project.compose();

    assert_eq!(
        outcome(&outcomes, "Глоссарий домена"),
        &PackageOutcome::Failed {
            name: "Глоссарий домена".into(),
            reason: "CONTEXT.md не в кодировке UTF-8".into(),
            files: vec!["CONTEXT.md".into()],
        }
    );
}

fn left_out_files<'a>(outcomes: &'a [PackageOutcome], name: &str) -> Vec<&'a str> {
    let files = match outcome(outcomes, name) {
        PackageOutcome::Skipped { files, .. } | PackageOutcome::Failed { files, .. } => files,
        other => panic!("expected {name:?} left out, got {other:?}"),
    };
    let mut files: Vec<&str> = files.iter().map(String::as_str).collect();
    files.sort_unstable();
    files
}

#[test]
fn decision_that_is_not_utf8_fails_the_package_with_all_its_files() {
    let project = Project::new();
    project
        .repo_file("docs/adr/0001-rust-core.md", "# Ядро на Rust\n")
        .repo_file("docs/adr/0002-bad.md", [0xCF, 0xE0, 0xEA, 0xE5, 0xF2]);

    let outcomes = project.compose();

    assert!(
        matches!(
            outcome(&outcomes, "Архитектурные решения"),
            PackageOutcome::Failed { .. }
        ),
        "{outcomes:?}"
    );
    assert_eq!(
        left_out_files(&outcomes, "Архитектурные решения"),
        vec!["docs/adr/0001-rust-core.md", "docs/adr/0002-bad.md"]
    );
}

#[test]
fn client_folder_of_refused_pdfs_skips_the_package_with_those_pdfs() {
    let project = Project::new();
    project
        .repo_file("docs/client/brief.pdf", "%PDF-1.7 не PDF")
        .repo_file("docs/client/originals/scan.pdf", "%PDF-1.7 тоже не PDF");

    let outcomes = project.compose();

    assert!(
        matches!(
            outcome(&outcomes, "Документация заказчика"),
            PackageOutcome::Skipped { .. }
        ),
        "{outcomes:?}"
    );
    assert_eq!(
        left_out_files(&outcomes, "Документация заказчика"),
        vec!["docs/client/brief.pdf", "docs/client/originals/scan.pdf"]
    );
}

/// `Привет` in cp1251: text, but not UTF-8.
const NOT_UTF8: [u8; 6] = [0xCF, 0xF0, 0xE8, 0xE2, 0xE5, 0xF2];

#[test]
fn code_file_not_in_utf8_is_left_out_of_its_module_with_a_warning() {
    let project = Project::new();
    project
        .repo_file("src/good.ts", "export const good = 1;\n")
        .repo_file("src/bad.ts", NOT_UTF8);

    let outcomes = project.compose();

    let code = ready(&outcomes, "Код: src");
    assert_eq!(code.document_files, vec!["src/good.ts".to_string()]);
    assert_eq!(
        code.warnings,
        vec!["src/bad.ts — не в кодировке UTF-8, файл пропущен".to_string()]
    );
    assert_eq!(code.left_out, vec!["src/bad.ts".to_string()]);
}

#[test]
fn code_module_of_only_unreadable_files_is_skipped_with_them() {
    let project = Project::new();
    project.repo_file("src/bad.ts", NOT_UTF8);

    let outcomes = project.compose();

    assert_eq!(
        outcome(&outcomes, "Код: src"),
        &PackageOutcome::Skipped {
            name: "Код: src".into(),
            reason: "src/bad.ts — не в кодировке UTF-8, файл пропущен".into(),
            files: vec!["src/bad.ts".into()],
        }
    );
}

#[test]
fn left_out_code_file_does_not_change_the_package_hash() {
    let project = Project::new();
    project
        .repo_file("src/good.ts", "export const good = 1;\n")
        .repo_file("src/bad.ts", NOT_UTF8);
    let with_left_out = ready(&project.compose(), "Код: src").content_hash.clone();

    fs::remove_file(project.repo.join("src/bad.ts")).unwrap();

    let without = ready(&project.compose(), "Код: src").content_hash.clone();
    assert_eq!(with_left_out, without);
}

#[test]
fn decisions_are_one_package_newest_first_with_file_markers() {
    let project = Project::new();
    project
        .repo_file("docs/adr/0001-rust-core.md", "# Ядро на Rust\n")
        .repo_file("docs/adr/0002-manifest.md", "# Манифест\n")
        .repo_file("docs/adr/notes.txt", "не ADR")
        .repo_file("docs/adr/.draft.md", "черновик");
    let asked = RefCell::new(Vec::new());
    let label = |files: &[String]| {
        asked.borrow_mut().push(files.to_vec());
        "abc1234".to_string()
    };

    let outcomes = project.compose_with(&label, DEFAULT_MAX_PACKAGE_BYTES);

    let decision_files = vec![
        "docs/adr/0002-manifest.md".to_string(),
        "docs/adr/0001-rust-core.md".to_string(),
    ];
    assert_eq!(
        ready(&outcomes, "Архитектурные решения"),
        &Package {
            name: "Архитектурные решения".into(),
            document_files: decision_files.clone(),
            text: "---\n\
                   проект: LivingDocs\n\
                   содержимое: архитектурные решения (docs/adr), новые сверху\n\
                   коммит: abc1234\n\
                   дата сборки: 2026-11-08 03:46 +02:00\n\
                   ---\n\
                   \n\
                   === файл: docs/adr/0002-manifest.md ===\n\
                   \n\
                   # Манифест\n\
                   \n\
                   === файл: docs/adr/0001-rust-core.md ===\n\
                   \n\
                   # Ядро на Rust\n"
                .into(),
            content_hash: DECISIONS_BODY_SHA256.into(),
            commit: "abc1234".into(),
            built_at: "2026-11-08 03:46 +02:00".into(),
            warnings: vec![],
            left_out: vec![],
        }
    );
    assert!(asked.into_inner().contains(&decision_files));
}

/// Marks any non-empty file list as edited, so a header shows whether files were passed.
fn label_marking_files(files: &[String]) -> String {
    if files.is_empty() {
        "abc1234".into()
    } else {
        "abc1234 + незакоммиченные правки".into()
    }
}

#[test]
fn journals_become_one_history_package_per_month_in_date_order() {
    let project = Project::new();
    project
        .repo_file(
            "docs/journal/2026-11-08/first-sync.md",
            "# Первая синхронизация\n",
        )
        .repo_file("docs/journal/2026-11-08/first-sync.html", "<html>")
        .repo_file("docs/journal/2026-11-08/first-sync.json", "{}")
        .repo_file("docs/journal/2026-11-08/raw/notes.md", "вложенная папка")
        .repo_file(
            "docs/journal/2026-11-07/001-rust-toolchain.md",
            "# Тулчейн\n",
        )
        .repo_file("docs/journal/2026-10-30/kickoff.md", "# Старт\n")
        .repo_file("docs/journal/index.md", "# Оглавление\n")
        .repo_file("docs/journal/drafts/idea.md", "не дата");

    let outcomes = project.compose_with(&label_marking_files, DEFAULT_MAX_PACKAGE_BYTES);

    assert_eq!(
        names(&outcomes),
        vec![
            "Обзор проекта",
            "Глоссарий домена",
            "Архитектурные решения",
            "История разработки 2026-10",
            "История разработки 2026-11",
            "Спеки и тикеты",
            "Описание проекта",
            "Документация заказчика",
        ]
    );
    assert_eq!(
        ready(&outcomes, "История разработки 2026-10").document_files,
        vec!["docs/journal/2026-10-30/kickoff.md".to_string()]
    );
    assert_eq!(
        ready(&outcomes, "История разработки 2026-11"),
        &Package {
            name: "История разработки 2026-11".into(),
            document_files: vec![
                "docs/journal/2026-11-07/001-rust-toolchain.md".into(),
                "docs/journal/2026-11-08/first-sync.md".into(),
            ],
            text: "---\n\
                   проект: LivingDocs\n\
                   содержимое: журнал разработки за 2026-11 (docs/journal)\n\
                   коммит: abc1234 + незакоммиченные правки\n\
                   дата сборки: 2026-11-08 03:46 +02:00\n\
                   ---\n\
                   \n\
                   === файл: docs/journal/2026-11-07/001-rust-toolchain.md ===\n\
                   \n\
                   # Тулчейн\n\
                   \n\
                   === файл: docs/journal/2026-11-08/first-sync.md ===\n\
                   \n\
                   # Первая синхронизация\n"
                .into(),
            content_hash: HISTORY_BODY_SHA256.into(),
            commit: "abc1234 + незакоммиченные правки".into(),
            built_at: "2026-11-08 03:46 +02:00".into(),
            warnings: vec![],
            left_out: vec![],
        }
    );
}

#[test]
fn specs_then_tickets_form_one_package() {
    let project = Project::new();
    project
        .repo_file("docs/specs/sync.md", "# Spec синхронизации\n")
        .repo_file("docs/issues/002-second.md", "# 002\n")
        .repo_file("docs/issues/001-first.md", "# 001\n");

    let outcomes = project.compose_with(&label_marking_files, DEFAULT_MAX_PACKAGE_BYTES);

    assert_eq!(
        ready(&outcomes, "Спеки и тикеты"),
        &Package {
            name: "Спеки и тикеты".into(),
            document_files: vec![
                "docs/specs/sync.md".into(),
                "docs/issues/001-first.md".into(),
                "docs/issues/002-second.md".into(),
            ],
            text: "---\n\
                   проект: LivingDocs\n\
                   содержимое: спецификации и тикеты (docs/specs, docs/issues)\n\
                   коммит: abc1234 + незакоммиченные правки\n\
                   дата сборки: 2026-11-08 03:46 +02:00\n\
                   ---\n\
                   \n\
                   === файл: docs/specs/sync.md ===\n\
                   \n\
                   # Spec синхронизации\n\
                   \n\
                   === файл: docs/issues/001-first.md ===\n\
                   \n\
                   # 001\n\
                   \n\
                   === файл: docs/issues/002-second.md ===\n\
                   \n\
                   # 002\n"
                .into(),
            content_hash: SPECS_BODY_SHA256.into(),
            commit: "abc1234 + незакоммиченные правки".into(),
            built_at: "2026-11-08 03:46 +02:00".into(),
            warnings: vec![],
            left_out: vec![],
        }
    );
}

#[test]
fn tickets_alone_still_form_the_specs_package() {
    let project = Project::new();
    project.repo_file("docs/issues/001-first.md", "# 001\n");

    let outcomes = project.compose();

    assert_eq!(
        ready(&outcomes, "Спеки и тикеты").document_files,
        vec!["docs/issues/001-first.md".to_string()]
    );
}

#[test]
fn journals_are_read_from_docs_in_the_repository() {
    let project = Project::new();
    project
        .repo_file("docs/journal/2026-11-08/day.md", "# День\n")
        .repo_file("docs/journal/index.md", "LEAK-INDEX\n");

    let outcomes = project.compose();

    let history = ready(&outcomes, "История разработки 2026-11");
    assert_eq!(
        history.document_files,
        vec!["docs/journal/2026-11-08/day.md".to_string()]
    );
    assert!(
        history
            .text
            .contains("=== файл: docs/journal/2026-11-08/day.md ===\n\n# День\n"),
        "{}",
        history.text
    );
    let texts = ready_texts(&outcomes);
    assert!(!texts.contains("LEAK"), "{texts}");
}

#[test]
fn specs_and_tickets_are_read_from_docs_in_the_repository() {
    let project = Project::new();
    project
        .repo_file("docs/issues/001-first.md", "# 001\n")
        .repo_file("docs/specs/sync.md", "# Spec синхронизации\n");

    let outcomes = project.compose();

    assert_eq!(
        ready(&outcomes, "Спеки и тикеты").document_files,
        vec![
            "docs/specs/sync.md".to_string(),
            "docs/issues/001-first.md".to_string(),
        ]
    );
}

fn ready_texts(outcomes: &[PackageOutcome]) -> String {
    outcomes
        .iter()
        .filter_map(|outcome| match outcome {
            PackageOutcome::Ready(package) => Some(package.text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn nothing_outside_the_allowlist_reaches_any_package() {
    let project = Project::new();
    project
        .repo_file("README.md", "# Обзор\n")
        .repo_file("CONTEXT.md", "# Глоссарий\n")
        .repo_file("docs/adr/0001-core.md", "# ADR\n")
        .repo_file(".env", "LEAK-REPO-ENV")
        .repo_file(".env.local", "LEAK-REPO-ENV-LOCAL")
        .repo_file("docs/adr/.env.md", "LEAK-HIDDEN-MD")
        .repo_file("docs/adr/id_rsa.pem", "LEAK-PEM")
        .repo_file("docs/adr/server.key", "LEAK-KEY")
        .repo_file("docs/adr/drafts/0003-draft.md", "LEAK-NESTED")
        .repo_file("docs/guide.md", "# Руководство\n")
        .repo_file("docs/guide.html", "LEAK-OTHER-DOCS")
        .repo_file("docs/client/project.md", "# Требования\n")
        .repo_file("docs/client/project.pdf", "LEAK-CLIENT-PDF")
        .repo_file("docs/client/_template/client.css", "LEAK-CLIENT-STYLE")
        .repo_file("docs/mismatches/2026-11-16-1200.md", "LEAK-MISMATCHES")
        .repo_file(
            "docs/mismatches/2026-11-16-1200.json",
            "LEAK-MISMATCHES-JSON",
        )
        .repo_file("src/notes.txt", "LEAK-TEXT-NOT-CODE")
        .repo_file("docs/journal/2026-11-08/day.md", "# День\n")
        .repo_file("docs/journal/2026-11-08/.env", "LEAK-STORE-ENV")
        .repo_file("docs/issues/001-first.md", "# 001\n")
        .repo_file("docs/agents/domain.md", "LEAK-AGENTS")
        .repo_file("docs/research/note.md", "LEAK-RESEARCH")
        .repo_file("docs/research/.venv/lib/site.py", "LEAK-VENV");

    let outcomes = project.compose();

    assert!(
        outcomes
            .iter()
            .all(|outcome| matches!(outcome, PackageOutcome::Ready(_))),
        "{outcomes:?}"
    );
    let texts = ready_texts(&outcomes);
    assert!(!texts.contains("LEAK"), "{texts}");
}

#[test]
fn symlinked_document_is_not_followed_out_of_the_root() {
    let project = Project::new();
    let outside = project.repo.parent().unwrap().join("secret.md");
    fs::write(&outside, "LEAK-THROUGH-LINK").unwrap();
    project.repo_file("docs/adr/0001-core.md", "# ADR\n");
    let link = project.repo.join("docs/adr/0002-link.md");
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&outside, &link);
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&outside, &link);
    if let Err(error) = made {
        eprintln!("SKIPPED symlinked_document_is_not_followed_out_of_the_root: {error}");
        return;
    }

    let outcomes = project.compose();

    let decisions = ready(&outcomes, "Архитектурные решения");
    assert_eq!(
        decisions.document_files,
        vec!["docs/adr/0001-core.md".to_string()]
    );
    assert!(!decisions.text.contains("LEAK"), "{}", decisions.text);
}

#[test]
fn token_lines_are_cut_from_documents_before_packaging() {
    let project = Project::new();
    let token = format!("github_pat_{}_{}", "1A".repeat(11), "z".repeat(59));
    project
        .repo_file(
            "docs/journal/2026-11-08/day.md",
            format!("# День\nPAT: {token}\nДальше по плану.\n"),
        )
        .repo_file(
            "CONTEXT.md",
            format!("# Глоссарий\nsecret = {}\n", "s".repeat(20)),
        );

    let outcomes = project.compose();

    let history = &ready(&outcomes, "История разработки 2026-11").text;
    assert!(!history.contains(&token), "{history}");
    assert!(
        history.ends_with("# День\n[строка вырезана: похожа на секрет]\nДальше по плану.\n"),
        "{history}"
    );
    let glossary = &ready(&outcomes, "Глоссарий домена").text;
    assert!(
        glossary.ends_with("# Глоссарий\n[строка вырезана: похожа на секрет]\n"),
        "{glossary}"
    );
}

fn body(package: &Package) -> &str {
    package
        .text
        .split_once("\n---\n\n")
        .map(|(_, body)| body)
        .unwrap_or_else(|| panic!("no header in {}", package.text))
}

fn header_line<'a>(package: &'a Package, key: &str) -> &'a str {
    package
        .text
        .lines()
        .find(|line| line.starts_with(key))
        .unwrap_or_else(|| panic!("no {key} in {}", package.text))
}

#[test]
fn oversized_package_splits_at_document_boundaries_into_named_parts() {
    let project = Project::new();
    // Each section is 147 bytes: a 38-byte marker block and a 109-byte document.
    for number in 1..=3 {
        project.repo_file(
            &format!("docs/adr/000{number}-x.md"),
            format!("# ADR {number}\n{}\n", "а".repeat(50)),
        );
    }

    let outcomes = project.compose_with(&|_| "abc1234".into(), 300);

    let first = ready(&outcomes, "Архитектурные решения (часть 1 из 2)");
    let second = ready(&outcomes, "Архитектурные решения (часть 2 из 2)");
    assert!(!names(&outcomes).contains(&"Архитектурные решения"));
    assert_eq!(
        first.document_files,
        vec![
            "docs/adr/0003-x.md".to_string(),
            "docs/adr/0002-x.md".to_string()
        ]
    );
    assert_eq!(
        second.document_files,
        vec!["docs/adr/0001-x.md".to_string()]
    );
    assert_eq!(
        header_line(first, "содержимое:"),
        "содержимое: архитектурные решения (docs/adr), новые сверху, часть 1 из 2"
    );
    assert_eq!(body(first).len(), 295);
    assert!(body(second).starts_with("=== файл: docs/adr/0001-x.md ===\n\n# ADR 1\n"));
}

#[test]
fn document_larger_than_the_limit_splits_by_lines_under_repeated_marker() {
    let project = Project::new();
    // A 46-byte marker block leaves 254 bytes per part: five 48-byte lines.
    let lines: Vec<String> = (10..20)
        .map(|n| format!("строка {n}: {}", "x".repeat(30)))
        .collect();
    project.repo_file("docs/journal/2026-11-08/long.md", lines.join("\n") + "\n");

    let outcomes = project.compose_with(&|_| "abc1234".into(), 300);

    let marker = "=== файл: docs/journal/2026-11-08/long.md ===\n\n";
    let parts: Vec<&Package> = (1..=2)
        .map(|i| {
            ready(
                &outcomes,
                &format!("История разработки 2026-11 (часть {i} из 2)"),
            )
        })
        .collect();
    let mut restored = Vec::new();
    for part in &parts {
        assert_eq!(
            part.document_files,
            vec!["docs/journal/2026-11-08/long.md".to_string()]
        );
        let rest = body(part)
            .strip_prefix(marker)
            .unwrap_or_else(|| panic!("no marker in {}", part.text));
        assert!(body(part).len() <= 300, "{}", body(part).len());
        restored.extend(rest.lines().map(str::to_string));
    }
    assert_eq!(restored, lines);
}

#[test]
fn content_hash_ignores_build_date_and_commit() {
    let project = Project::new();
    project.repo_file(
        "CONTEXT.md",
        "# LivingDocs\n\nПакет — единица компоновки.\n",
    );

    let first = project.compose();
    let later = compose(&BuildContext {
        repo: &project.repo,
        project: "LivingDocs",
        built_at: DateTime::parse_from_rfc3339("2026-12-01T10:00:00+02:00").unwrap(),
        max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
        max_pdf_reading: DEFAULT_MAX_PDF_READING,
        commit_label: &|_| "def5678 + незакоммиченные правки".into(),
    });

    let hashes = [
        ready(&first, "Глоссарий домена").content_hash.as_str(),
        ready(&later, "Глоссарий домена").content_hash.as_str(),
    ];
    assert_eq!(hashes, [GLOSSARY_BODY_SHA256, GLOSSARY_BODY_SHA256]);
}

#[test]
fn each_part_of_a_split_package_hashes_only_its_own_body() {
    let project = Project::new();
    for number in 1..=3 {
        project.repo_file(
            &format!("docs/adr/000{number}-x.md"),
            format!("# ADR {number}\n{}\n", "а".repeat(50)),
        );
    }

    let outcomes = project.compose_with(&|_| "abc1234".into(), 300);

    let first = ready(&outcomes, "Архитектурные решения (часть 1 из 2)");
    let second = ready(&outcomes, "Архитектурные решения (часть 2 из 2)");
    assert_ne!(first.content_hash, second.content_hash);
    assert_eq!(first.content_hash.len(), 64);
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
fn linked_catalog_files_and_folders_are_not_followed_out_of_the_roots() {
    let project = Project::new();
    let outside = project.repo.parent().unwrap().join("outside");
    write_file(&outside, "notes.md", "LEAK-LINKED-README");
    write_file(&outside, "adr/0001-x.md", "LEAK-LINKED-ADR");
    write_file(&outside, "journal/2026-11-08/day.md", "LEAK-LINKED-JOURNAL");
    write_file(&outside, "client/project.md", "LEAK-LINKED-CLIENT");
    fs::create_dir_all(project.repo.join("docs")).unwrap();
    let links = [
        (outside.join("notes.md"), project.repo.join("README.md")),
        (outside.join("adr"), project.repo.join("docs/adr")),
        (outside.join("journal"), project.repo.join("docs/journal")),
        (outside.join("client"), project.repo.join("docs/client")),
    ];
    for (target, path) in &links {
        if let Err(error) = link(target, path) {
            eprintln!("SKIPPED linked_catalog_files_and_folders: {error}");
            return;
        }
    }

    let outcomes = project.compose();

    let texts = ready_texts(&outcomes);
    assert!(!texts.contains("LEAK"), "{texts}");
    assert_eq!(
        outcome(&outcomes, "Обзор проекта"),
        &skipped("Обзор проекта", "README.md — ссылка, не читается")
    );
    assert_eq!(
        outcome(&outcomes, "Архитектурные решения"),
        &skipped("Архитектурные решения", "нет ADR в docs/adr")
    );
    assert_eq!(
        outcome(&outcomes, "История разработки"),
        &skipped("История разработки", "нет журналов в docs/journal")
    );
    assert_eq!(
        outcome(&outcomes, "Документация заказчика"),
        &skipped(
            "Документация заказчика",
            "docs/client — ссылка, не читается"
        )
    );
}

/// Only Windows links tell a folder link from a file link without their target.
#[cfg(windows)]
#[test]
fn linked_folder_named_like_a_code_file_is_no_left_out_file() {
    let project = Project::new();
    let outside = project.repo.parent().unwrap().join("outside");
    write_file(&outside, "shared/config.ts", "LEAK-LINKED-FOLDER");
    project.repo_file("src/good.ts", "export const good = 1;\n");
    if let Err(error) = link(
        &outside.join("shared"),
        &project.repo.join("src/shared.json"),
    ) {
        eprintln!("SKIPPED linked_folder_named_like_a_code_file_is_no_left_out_file: {error}");
        return;
    }

    let outcomes = project.compose();

    let code = ready(&outcomes, "Код: src");
    assert_eq!(code.document_files, vec!["src/good.ts".to_string()]);
    assert_eq!(code.warnings, Vec::<String>::new());
    assert_eq!(code.left_out, Vec::<String>::new());
}

/// A link is told a file link by its own kind, never by touching its target: a target on
/// another machine would be contacted, with the user's credentials, just to be classified.
#[cfg(windows)]
#[test]
fn dangling_code_file_link_is_left_out_without_resolving_its_target() {
    let project = Project::new();
    project.repo_file("src/good.ts", "export const good = 1;\n");
    let gone = project.repo.parent().unwrap().join("outside/gone.ts");
    if let Err(error) = link(&gone, &project.repo.join("src/dangling.ts")) {
        eprintln!(
            "SKIPPED dangling_code_file_link_is_left_out_without_resolving_its_target: {error}"
        );
        return;
    }

    let outcomes = project.compose();

    let code = ready(&outcomes, "Код: src");
    assert_eq!(
        code.warnings,
        vec!["src/dangling.ts — ссылка, не читается, файл пропущен".to_string()]
    );
    assert_eq!(code.left_out, vec!["src/dangling.ts".to_string()]);
}

#[test]
fn linked_code_file_is_left_out_with_a_warning() {
    let project = Project::new();
    let outside = project.repo.parent().unwrap().join("outside");
    write_file(&outside, "leak.ts", "LEAK-LINKED-CODE");
    project.repo_file("src/good.ts", "export const good = 1;\n");
    if let Err(error) = link(
        &outside.join("leak.ts"),
        &project.repo.join("src/linked.ts"),
    ) {
        eprintln!("SKIPPED linked_code_file_is_left_out_with_a_warning: {error}");
        return;
    }

    let outcomes = project.compose();

    let texts = ready_texts(&outcomes);
    assert!(!texts.contains("LEAK"), "{texts}");
    let code = ready(&outcomes, "Код: src");
    assert_eq!(code.document_files, vec!["src/good.ts".to_string()]);
    assert_eq!(
        code.warnings,
        vec!["src/linked.ts — ссылка, не читается, файл пропущен".to_string()]
    );
    assert_eq!(code.left_out, vec!["src/linked.ts".to_string()]);
}

#[test]
fn only_zero_padded_real_dates_name_journal_folders() {
    let project = Project::new();
    project
        .repo_file("docs/journal/2026-1-5/unpadded.md", "LEAK-UNPADDED")
        .repo_file("docs/journal/1-1-1/short.md", "LEAK-SHORT")
        .repo_file("docs/journal/2026-02-30/impossible.md", "LEAK-IMPOSSIBLE")
        .repo_file("docs/journal/2026-11-08/day.md", "# День\n");

    let outcomes = project.compose();

    assert_eq!(
        names(&outcomes),
        vec![
            "Обзор проекта",
            "Глоссарий домена",
            "Архитектурные решения",
            "История разработки 2026-11",
            "Спеки и тикеты",
            "Описание проекта",
            "Документация заказчика",
        ]
    );
    let texts = ready_texts(&outcomes);
    assert!(!texts.contains("LEAK"), "{texts}");
}
