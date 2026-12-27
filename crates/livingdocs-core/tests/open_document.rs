mod common;

use std::path::{Path, PathBuf};

use common::{pdf_fixture, write};
use livingdocs_core::analysis::{Layer, Place};
use livingdocs_core::document::{ViewKind, open_citation, open_citation_at, open_file, open_place};
use livingdocs_core::report_files::open_report_citation;
use livingdocs_core::sync::SyncError;

fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(
        &root,
        "CONTEXT.md",
        "# LivingDocs\n\n**Манифест**:\nЗапись о последней синхронизации проекта.\n_Избегать_: индекс\n",
    );
    write(
        &root,
        "src/app.ts",
        "export function sync() {\n  return 1;\n}\nconst API_KEY = \"abcd1234abcd1234abcd1234\";\n",
    );
    write(&root, ".env", "TOKEN=1\n");
    write(&root, "docs/issues/020-tree.md", "# 020\n\nДерево слева.\n");
    (dir, root)
}

#[test]
fn citation_is_found_despite_stripped_markdown_and_joined_lines() {
    let (_dir, root) = project();

    let view = open_citation(
        &root,
        "Глоссарий домена",
        "Манифест — Запись о последней синхронизации проекта.",
    )
    .unwrap();

    assert_eq!(view.path, "CONTEXT.md");
    assert_eq!(view.kind, ViewKind::Docs);
    assert_eq!(view.before, "# LivingDocs\n\n**");
    assert_eq!(
        view.marked.as_deref(),
        Some("Манифест**:\nЗапись о последней синхронизации проекта")
    );
    assert_eq!(view.after, ".\n_Избегать_: индекс\n");
}

#[test]
fn citation_of_code_opens_the_code_file() {
    let (_dir, root) = project();

    let view = open_citation(&root, "Код: src", "return 1;").unwrap();

    assert_eq!(view.path, "src/app.ts");
    assert_eq!(view.kind, ViewKind::Code);
    assert_eq!(view.marked.as_deref(), Some("return 1"));
}

#[test]
fn citation_of_a_ticket_opens_it_from_the_repository() {
    let (_dir, root) = project();
    write(
        &root,
        "docs/issues/021-flow.md",
        "# 021\n\nЖурнал лежит в репозитории.\n",
    );

    let view = open_citation(&root, "Спеки и тикеты", "Журнал лежит в репозитории").unwrap();

    assert_eq!(view.path, "docs/issues/021-flow.md");
    assert_eq!(view.kind, ViewKind::Docs);
    assert_eq!(view.marked.as_deref(), Some("Журнал лежит в репозитории"));
}

#[test]
fn citation_of_a_client_document_opens_it_with_the_requirement_marked() {
    let (_dir, root) = project();
    write(&root, "docs/client/README.md", "# Как читать заявки\n");
    write(
        &root,
        "docs/client/project.md",
        "# Общие требования\n\n- **NFR-003** Документы уходят в блокнот только с разрешения.\n- **NFR-004** PDF читаются.\n",
    );
    write(&root, "docs/client/project.pdf", "%PDF-1.7");

    let view = open_citation(
        &root,
        "Документация заказчика",
        "NFR-003 Документы уходят в блокнот только с разрешения.",
    )
    .unwrap();

    assert_eq!(view.path, "docs/client/project.md");
    assert_eq!(view.kind, ViewKind::Client);
    assert_eq!(view.page, None);
    assert_eq!(view.before, "# Общие требования\n\n- **");
    assert_eq!(
        view.marked.as_deref(),
        Some("NFR-003** Документы уходят в блокнот только с разрешения")
    );
    assert_eq!(view.after, ".\n- **NFR-004** PDF читаются.\n");
}

#[test]
fn citation_starting_and_ending_in_markdown_link_texts_marks_the_links_whole() {
    let (_dir, root) = project();
    write(
        &root,
        "docs/client/F-002.md",
        "# F-002. Сводка\n\n- **Источник:** [бриф](../originals/2026-11-11-brief.pdf), п. 2.2\n- **Связано:** F-001 — см. [общие требования](../project.md)\n",
    );

    let view = open_citation(
        &root,
        "Документация заказчика",
        "бриф, п. 2.2 Связано: F-001 — см. общие требования",
    )
    .unwrap();

    assert_eq!(view.path, "docs/client/F-002.md");
    assert_eq!(view.before, "# F-002. Сводка\n\n- **Источник:** ");
    assert_eq!(
        view.marked.as_deref(),
        Some(
            "[бриф](../originals/2026-11-11-brief.pdf), п. 2.2\n- **Связано:** F-001 — см. [общие требования](../project.md)"
        )
    );
    assert_eq!(view.after, "\n");
}

const BADGE: &str = "[![CI](https://github.com/o/r/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/o/r/actions/workflows/ci.yml)";

fn project_with_badge() -> (tempfile::TempDir, PathBuf) {
    let (dir, root) = project();
    write(
        &root,
        "docs/client/F-002.md",
        &format!(
            "# F-002. Сводка\n\nСтатус сборки: {BADGE} — сборка проходит на каждом пулл-реквесте.\n"
        ),
    );
    (dir, root)
}

#[test]
fn citation_starting_in_a_badge_caption_marks_the_badge_whole() {
    let (_dir, root) = project_with_badge();

    let view = open_citation(
        &root,
        "Документация заказчика",
        "CI — сборка проходит на каждом пулл-реквесте",
    )
    .unwrap();

    assert_eq!(view.path, "docs/client/F-002.md");
    assert_eq!(view.before, "# F-002. Сводка\n\nСтатус сборки: ");
    assert_eq!(
        view.marked.as_deref(),
        Some(format!("{BADGE} — сборка проходит на каждом пулл-реквесте").as_str())
    );
    assert_eq!(view.after, ".\n");
}

#[test]
fn citation_ending_in_a_badge_caption_marks_the_badge_whole() {
    let (_dir, root) = project_with_badge();

    let view = open_citation(&root, "Документация заказчика", "Статус сборки: CI").unwrap();

    assert_eq!(view.path, "docs/client/F-002.md");
    assert_eq!(
        view.marked.as_deref(),
        Some(format!("Статус сборки: {BADGE}").as_str())
    );
}

#[test]
fn citation_quoting_a_link_with_its_address_is_found_as_before() {
    let (_dir, root) = project();
    write(
        &root,
        "docs/issues/033-links.md",
        "# 033\n\nАдрес ссылки `[текст](адрес)` не сравнивается.\n",
    );

    let view = open_citation(
        &root,
        "Спеки и тикеты",
        "Адрес ссылки [текст](адрес) не сравнивается.",
    )
    .unwrap();

    assert_eq!(view.path, "docs/issues/033-links.md");
    assert_eq!(
        view.marked.as_deref(),
        Some("Адрес ссылки `[текст](адрес)` не сравнивается")
    );
}

#[test]
fn citation_of_code_with_link_like_brackets_is_found_as_before() {
    let (_dir, root) = project();
    write(
        &root,
        "src/links.rs",
        "pub fn link(text: &str, url: &str) -> String {\n    format!(\"[{text}]({url})\")\n}\n",
    );

    let view = open_citation(&root, "Код: src", "format!(\"[{text}]({url})\")").unwrap();

    assert_eq!(view.path, "src/links.rs");
    assert_eq!(view.marked.as_deref(), Some("format!(\"[{text}]({url"));
}

/// The client's folder with a Markdown file and a brief in PDF only, which sorts first.
fn project_with_pdf_brief() -> (tempfile::TempDir, PathBuf) {
    let (dir, root) = project();
    write(&root, "docs/client/project.md", "# Общие требования\n");
    let brief = root.join("docs/client/originals/brief.pdf");
    std::fs::create_dir_all(brief.parent().unwrap()).unwrap();
    std::fs::write(brief, pdf_fixture("cyrillic-two-pages.pdf")).unwrap();
    (dir, root)
}

#[test]
fn citation_of_a_client_pdf_opens_the_page_holding_it_with_the_quote_marked() {
    let (_dir, root) = project_with_pdf_brief();

    let view = open_citation(
        &root,
        "Документация заказчика",
        "Отчёт о несоответствиях пишется на русском",
    )
    .unwrap();

    assert_eq!(view.path, "docs/client/originals/brief.pdf");
    assert_eq!(view.kind, ViewKind::Client);
    assert_eq!(view.page, Some(2));
    assert_eq!(view.before, "Вторая страница брифа.\n\n");
    assert_eq!(
        view.marked.as_deref(),
        Some("Отчёт о несоответствиях пишется на\nрусском")
    );
    assert_eq!(view.after, ".");
}

#[test]
fn client_pdf_opens_by_path_page_by_page() {
    let (_dir, root) = project_with_pdf_brief();

    let view = open_file(&root, "docs/client/originals/brief.pdf").unwrap();

    assert_eq!(view.kind, ViewKind::Client);
    assert_eq!(view.page, None);
    assert_eq!(
        view.before,
        "=== стр. 1 ===\n\
         \n\
         Первая страница брифа.\n\
         \n\
         Синхронизация занимает не больше минуты.\n\
         \n\
         === стр. 2 ===\n\
         \n\
         Вторая страница брифа.\n\
         \n\
         Отчёт о несоответствиях пишется на\n\
         русском.\n"
    );
    assert_eq!(view.marked, None);
}

#[test]
fn client_and_description_files_open_by_path_and_the_pdf_does_not() {
    let (_dir, root) = project();
    write(&root, "docs/client/features/F-001.md", "# F-001\n");
    write(&root, "docs/client/features/F-001.pdf", "%PDF-1.7");
    write(&root, "docs/architecture.md", "# Архитектура\n");

    let client = open_file(&root, "docs/client/features/F-001.md").unwrap();
    let description = open_file(&root, "docs/architecture.md").unwrap();
    let pdf = open_file(&root, "docs/client/features/F-001.pdf");

    assert_eq!(client.kind, ViewKind::Client);
    assert_eq!(client.before, "# F-001\n");
    assert_eq!(description.kind, ViewKind::Docs);
    assert_eq!(description.before, "# Архитектура\n");
    assert!(matches!(pdf, Err(SyncError::NotInNotebook(_))), "{pdf:?}");
}

#[test]
fn citation_no_longer_in_the_file_opens_it_unmarked() {
    let (_dir, root) = project();

    let view = open_citation(&root, "Глоссарий домена", "Этого текста в файле больше нет").unwrap();

    assert_eq!(view.path, "CONTEXT.md");
    assert_eq!(view.marked, None);
    assert!(view.before.starts_with("# LivingDocs"), "{}", view.before);
}

#[test]
fn file_opens_with_secrets_cut_out() {
    let (_dir, root) = project();

    let view = open_file(&root, "src/app.ts").unwrap();

    assert_eq!(view.kind, ViewKind::Code);
    assert_eq!(view.marked, None);
    assert!(!view.before.contains("abcd1234abcd1234"), "{}", view.before);
    assert!(
        view.before.contains("export function sync()"),
        "{}",
        view.before
    );
}

#[test]
fn file_outside_the_notebook_is_refused() {
    let (_dir, root) = project();

    for path in [".env", "../secret.md", "src/missing.ts"] {
        let result = open_file(&root, path);
        assert!(
            matches!(result, Err(SyncError::NotInNotebook(_))),
            "{path}: {result:?}"
        );
    }
}

fn code_place(path: &str, line: usize, cited_text: &str) -> Place {
    Place {
        layer: Layer::Code,
        package: "Код: прежний пакет".into(),
        path: path.into(),
        line_from: line,
        line_to: line,
        page: None,
        cited_text: cited_text.into(),
        footnotes: Vec::new(),
    }
}

#[test]
fn a_place_opens_the_file_it_names_though_an_earlier_one_holds_the_quote_too() {
    let (_dir, root) = project();
    write(&root, "src/zeta.ts", "// zeta\nreturn 1;\n");

    let view = open_place(&root, &code_place("src/zeta.ts", 2, "return 1;")).unwrap();

    assert_eq!(view.path, "src/zeta.ts");
    assert_eq!(view.kind, ViewKind::Code);
    assert_eq!(view.before, "// zeta\n");
    assert_eq!(view.marked.as_deref(), Some("return 1"));
}

#[test]
fn a_place_whose_quote_is_gone_opens_its_own_file_unmarked() {
    let (_dir, root) = project();
    write(&root, "src/zeta.ts", "// zeta\nreturn 2;\n");

    let view = open_place(&root, &code_place("src/zeta.ts", 2, "return 1;")).unwrap();

    assert_eq!(view.path, "src/zeta.ts");
    assert_eq!(view.before, "// zeta\nreturn 2;\n");
    assert_eq!(view.marked, None);
}

#[test]
fn a_place_in_a_file_the_notebook_does_not_get_is_refused() {
    let (_dir, root) = project();

    let result = open_place(&root, &code_place(".env", 1, "TOKEN=1"));

    assert!(
        matches!(result, Err(SyncError::NotInNotebook(_))),
        "{result:?}"
    );
}

const REPORT: &str = "docs/mismatches/2026-11-08-0346.md";
/// A saved report, its mismatch's text broken over two lines.
const REPORT_TEXT: &str = "# Отчёт о несоответствиях\n\n### 1. Требование без реализации\n\n\
                           REQ-001 не описан\nв решениях [1].\n";

#[test]
fn a_footnote_on_the_report_opens_its_file_with_the_quote_marked() {
    let (_dir, root) = project();
    write(&root, REPORT, REPORT_TEXT);

    let view = open_report_citation(&root, REPORT, "REQ-001 не описан в решениях").unwrap();

    assert_eq!(view.path, REPORT);
    assert_eq!(view.kind, ViewKind::Report);
    assert_eq!(view.page, None);
    assert_eq!(
        view.before,
        "# Отчёт о несоответствиях\n\n### 1. Требование без реализации\n\n"
    );
    assert_eq!(
        view.marked.as_deref(),
        Some("REQ-001 не описан\nв решениях")
    );
    assert_eq!(view.after, " [1].\n");
}

#[test]
fn a_quote_the_report_does_not_hold_opens_the_whole_report_unmarked() {
    let (_dir, root) = project();
    write(&root, REPORT, REPORT_TEXT);

    let view = open_report_citation(&root, REPORT, "Этого в отчёте нет").unwrap();

    assert_eq!(view.path, REPORT);
    assert_eq!(view.kind, ViewKind::Report);
    assert_eq!(view.before, REPORT_TEXT);
    assert_eq!(view.marked, None);
    assert_eq!(view.after, "");
}

#[test]
fn only_a_saved_report_opens_as_a_report() {
    let (_dir, root) = project();
    write(&root, REPORT, REPORT_TEXT);
    write(&root, "docs/mismatches/notes.md", "# Заметки\n");

    for path in [
        "CONTEXT.md",
        "docs/mismatches/notes.md",
        "docs/mismatches/../CONTEXT.md",
        "docs/mismatches/2026-11-08-0346-2/../../../CONTEXT.md",
        "docs/mismatches/2026-11-08-0346.json",
        "docs\\mismatches\\2026-11-08-0346.md",
        "/docs/mismatches/2026-11-08-0346.md",
        "docs/mismatches/2026-11-09-1000.md",
    ] {
        let result = open_report_citation(&root, path, "Манифест");
        assert!(
            matches!(&result, Err(SyncError::ReportUnreadable { path: named, .. }) if named == path),
            "{path}: {result:?}"
        );
    }
}

#[cfg(windows)]
fn link_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_dir(target, link)
}

#[cfg(unix)]
fn link_dir(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[test]
fn a_report_folder_that_is_a_link_is_not_followed() {
    let (_dir, root) = project();
    let outside = root.parent().unwrap().join("outside");
    write(&outside, "2026-11-08-0346.md", "LEAK-LINKED-REPORT\n");
    std::fs::create_dir_all(root.join("docs")).unwrap();
    if let Err(error) = link_dir(&outside, &root.join("docs/mismatches")) {
        eprintln!("SKIPPED a_report_folder_that_is_a_link_is_not_followed: {error}");
        return;
    }

    let result = open_report_citation(&root, REPORT, "LEAK-LINKED-REPORT");

    assert!(
        matches!(&result, Err(SyncError::ReportUnreadable { path, .. }) if path == REPORT),
        "{result:?}"
    );
}

#[test]
fn a_quote_of_several_files_opens_the_one_its_footnote_was_led_to() {
    let (_dir, root) = project();
    write(
        &root,
        "src/menu.ts",
        "export const MENU = [\"espresso\", \"cappuccino\", \"latte\", \"cheesecake\", \"americano\"];\n",
    );
    let cited = "=== файл: src/app.ts ===export function sync() { return 1; }=== файл: src/menu.ts ===export const MENU = [\"espresso\", \"cappuccino\", \"latte\", \"cheesecake\", \"americano\"];";

    let at = open_citation_at(&root, "Код: src", "src/app.ts", None, cited).unwrap();
    let gone = open_citation_at(&root, "Код: src", "src/gone.ts", None, cited).unwrap();

    assert_eq!(at.path, "src/app.ts");
    assert!(at.marked.unwrap().starts_with("export function sync()"));
    assert_eq!(gone.path, "src/menu.ts");
}

/// A quote of both pages of the brief, longer on the first.
const TWO_PAGES: &str = "=== файл: docs/client/originals/brief.pdf, стр. 1 ===Первая страница брифа.Синхронизация занимает не больше минуты.=== файл: docs/client/originals/brief.pdf, стр. 2 ===Отчёт о несоответствиях пишется на русском";

#[test]
fn a_place_quoted_with_the_page_before_it_opens_on_its_own_page() {
    let (_dir, root) = project_with_pdf_brief();
    let place = Place {
        layer: Layer::Client,
        package: "Документация заказчика".into(),
        path: "docs/client/originals/brief.pdf".into(),
        line_from: 3,
        line_to: 4,
        page: Some(2),
        cited_text: TWO_PAGES.into(),
        footnotes: Vec::new(),
    };

    let footnote =
        open_citation_at(&root, &place.package, &place.path, place.page, TWO_PAGES).unwrap();
    assert_eq!(footnote.page, Some(2));

    let view = open_place(&root, &place).unwrap();

    assert_eq!(view.page, Some(2));
    assert!(view.marked.unwrap().starts_with("Отчёт о несоответствиях"));
}
