mod common;

use std::path::{Path, PathBuf};

use common::write;
use livingdocs_core::report_comparison::{ComparedFile, PlaceNow, compare_report};
use livingdocs_core::sync::SyncError;
use serde_json::{Value, json};

const REPORT: &str = "docs/mismatches/2026-12-12-1200.md";
const CLIENT: &str = "docs/client/project.md";
const SPEC: &str = "docs/specs/report.md";
const CLIENT_PACKAGE: &str = "Документация заказчика";
const SPEC_PACKAGE: &str = "Спеки и тикеты";

const CLIENT_TEXT: &str = "# Требования\n\n- **REQ-001** Отчёт пишется на русском.\n- **REQ-002** Отчёт хранится в проекте.\n- **REQ-003** Находки нумеруются.\n";
const SPEC_TEXT: &str = "# Отчёт\n\nОтчёт пишется на английском.\n";

fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(&root, CLIENT, CLIENT_TEXT);
    write(&root, SPEC, SPEC_TEXT);
    (dir, root)
}

fn place(layer: &str, package: &str, path: &str, lines: (usize, usize), cited: &str) -> Value {
    json!({
        "layer": layer,
        "package": package,
        "path": path,
        "line_from": lines.0,
        "line_to": lines.1,
        "cited_text": cited,
        "footnotes": [1],
    })
}

/// Saves a report of one checked pair, client ↔ tech docs, with one item holding `places`.
fn save_report(root: &Path, places: Vec<Value>) {
    let report = json!({
        "started_at": "2026-12-12T12:00:00+02:00",
        "commit": "abc1234def5678",
        "pairs": [{
            "left": "client",
            "right": "tech_docs",
            "state": "checked",
            "items": [{
                "number": 1,
                "kind": "contradiction",
                "text": "Язык отчёта расходится [1].",
                "places": places,
            }],
        }],
    });
    write(
        root,
        "docs/mismatches/2026-12-12-1200.json",
        &report.to_string(),
    );
    write(root, REPORT, "# Сверка\n");
}

#[test]
fn every_place_is_found_on_its_lines_with_the_quote_marked_and_each_file_sent_once() {
    let (_dir, root) = project();
    save_report(
        &root,
        vec![
            place(
                "client",
                CLIENT_PACKAGE,
                CLIENT,
                (3, 3),
                "Отчёт пишется на русском",
            ),
            place(
                "client",
                CLIENT_PACKAGE,
                CLIENT,
                (5, 5),
                "Находки нумеруются",
            ),
            place(
                "tech_docs",
                SPEC_PACKAGE,
                SPEC,
                (3, 3),
                "Отчёт пишется на английском",
            ),
        ],
    );

    let comparison = compare_report(&root, REPORT).unwrap();

    assert_eq!(
        comparison.places_now,
        vec![vec![vec![
            PlaceNow::Found {
                file: 0,
                line_from: 3,
                line_to: 3,
                mark_from: 28,
                mark_to: 52,
                moved_from: None,
            },
            PlaceNow::Found {
                file: 0,
                line_from: 5,
                line_to: 5,
                mark_from: 108,
                mark_to: 126,
                moved_from: None,
            },
            PlaceNow::Found {
                file: 1,
                line_from: 3,
                line_to: 3,
                mark_from: 9,
                mark_to: 36,
                moved_from: None,
            },
        ]]]
    );
    assert_eq!(
        comparison.files,
        vec![
            ComparedFile {
                path: CLIENT.to_string(),
                page: None,
                text: CLIENT_TEXT.to_string(),
            },
            ComparedFile {
                path: SPEC.to_string(),
                page: None,
                text: SPEC_TEXT.to_string(),
            },
        ]
    );
    assert_eq!(comparison.path, REPORT);
    assert_eq!(comparison.report.commit.as_deref(), Some("abc1234def5678"));
}

#[test]
fn a_quote_on_other_lines_since_the_analysis_is_shown_there_with_the_saved_lines_kept() {
    let (_dir, root) = project();
    save_report(
        &root,
        vec![place(
            "client",
            CLIENT_PACKAGE,
            CLIENT,
            (3, 3),
            "Отчёт пишется на русском",
        )],
    );
    write(
        &root,
        CLIENT,
        "# Требования\n\nВведение.\n\n- **REQ-001** Отчёт пишется на русском.\n",
    );

    let comparison = compare_report(&root, REPORT).unwrap();

    assert_eq!(
        comparison.places_now[0][0],
        vec![PlaceNow::Found {
            file: 0,
            line_from: 5,
            line_to: 5,
            mark_from: 39,
            mark_to: 63,
            moved_from: Some((3, 3)),
        }]
    );
}

#[test]
fn a_path_that_names_no_saved_report_is_refused_and_a_place_outside_the_project_is_never_read() {
    let (dir, root) = project();
    let outside = dir.path().join("outside");
    save_report(
        &root,
        vec![place(
            "client",
            CLIENT_PACKAGE,
            "../outside/secret.md",
            (1, 1),
            "Секрет соседа",
        )],
    );
    write(&outside, "secret.md", "Секрет соседа\n");
    write(
        &outside,
        "2026-12-12-1200.json",
        &std::fs::read_to_string(root.join("docs/mismatches/2026-12-12-1200.json")).unwrap(),
    );
    write(
        &root,
        "docs/mismatches/notes.json",
        &std::fs::read_to_string(root.join("docs/mismatches/2026-12-12-1200.json")).unwrap(),
    );

    for path in ["../outside/2026-12-12-1200.md", "docs/mismatches/notes.md"] {
        let refused = compare_report(&root, path);
        assert!(
            matches!(refused, Err(SyncError::ReportUnreadable { .. })),
            "{path}: {refused:?}"
        );
    }
    let comparison = compare_report(&root, REPORT).unwrap();
    assert_eq!(comparison.places_now[0][0], vec![PlaceNow::Gone]);
    assert!(comparison.files.is_empty());
}

#[test]
fn only_a_path_as_the_feed_tells_it_names_a_report() {
    let (_dir, root) = project();
    save_report(&root, Vec::new());

    for path in [
        "CONTEXT.md",
        "docs/mismatches/../CONTEXT.md",
        "docs/mismatches/2026-12-12-1200-2/../../../CONTEXT.md",
        "docs/mismatches/2026-12-12-1200.json",
        "docs\\mismatches\\2026-12-12-1200.md",
        "/docs/mismatches/2026-12-12-1200.md",
    ] {
        let refused = compare_report(&root, path);
        assert!(
            matches!(&refused, Err(SyncError::ReportUnreadable { path: named, .. }) if named == path),
            "{path}: {refused:?}"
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
    let (dir, root) = project();
    save_report(&root, Vec::new());
    let outside = dir.path().join("outside");
    std::fs::rename(root.join("docs/mismatches"), &outside).unwrap();
    if let Err(error) = link_dir(&outside, &root.join("docs/mismatches")) {
        eprintln!("SKIPPED a_report_folder_that_is_a_link_is_not_followed: {error}");
        return;
    }

    let refused = compare_report(&root, REPORT);

    assert!(
        matches!(refused, Err(SyncError::ReportUnreadable { .. })),
        "{refused:?}"
    );
}

#[test]
fn a_rewritten_quote_is_changed_and_a_deleted_file_is_gone() {
    let (_dir, root) = project();
    save_report(
        &root,
        vec![
            place(
                "client",
                CLIENT_PACKAGE,
                CLIENT,
                (3, 3),
                "Отчёт пишется на русском",
            ),
            place(
                "tech_docs",
                SPEC_PACKAGE,
                SPEC,
                (3, 3),
                "Отчёт пишется на английском",
            ),
        ],
    );
    write(
        &root,
        CLIENT,
        "# Требования\n\n- **REQ-001** Отчёт пишется на двух языках.\n",
    );
    std::fs::remove_file(root.join(SPEC)).unwrap();

    let comparison = compare_report(&root, REPORT).unwrap();

    assert_eq!(
        comparison.places_now[0][0],
        vec![PlaceNow::Changed, PlaceNow::Gone]
    );
}

#[test]
fn a_file_still_in_the_project_whose_package_is_not_sent_now_is_told_apart_from_a_gone_one() {
    let (_dir, root) = project();
    save_report(
        &root,
        vec![
            place(
                "client",
                CLIENT_PACKAGE,
                CLIENT,
                (3, 3),
                "Отчёт пишется на русском",
            ),
            place(
                "client",
                CLIENT_PACKAGE,
                "docs/client/removed.md",
                (1, 1),
                "Удалённое требование",
            ),
        ],
    );
    std::fs::write(root.join("docs/client/broken.md"), [0xFF, 0xFE, 0xFD]).unwrap();

    let comparison = compare_report(&root, REPORT).unwrap();

    assert_eq!(
        comparison.places_now[0][0],
        vec![PlaceNow::NotSent, PlaceNow::Gone]
    );
}

#[test]
fn a_file_now_sent_in_another_part_of_its_package_is_still_found() {
    let (_dir, root) = project();
    save_report(
        &root,
        vec![place(
            "tech_docs",
            "Спеки и тикеты (часть 2 из 2)",
            SPEC,
            (3, 3),
            "Отчёт пишется на английском",
        )],
    );

    let comparison = compare_report(&root, REPORT).unwrap();

    assert_eq!(
        comparison.places_now[0][0],
        vec![PlaceNow::Found {
            file: 0,
            line_from: 3,
            line_to: 3,
            mark_from: 9,
            mark_to: 36,
            moved_from: None,
        }]
    );
}

#[test]
fn places_on_two_pages_of_a_client_pdf_each_get_their_page_as_the_notebook_got_it() {
    let (_dir, root) = project();
    let brief = "docs/client/originals/brief.pdf";
    std::fs::create_dir_all(root.join("docs/client/originals")).unwrap();
    std::fs::write(
        root.join(brief),
        common::pdf_fixture("cyrillic-two-pages.pdf"),
    )
    .unwrap();
    let mut first = place(
        "client",
        CLIENT_PACKAGE,
        brief,
        (3, 3),
        "Синхронизация занимает не больше минуты",
    );
    first["page"] = json!(1);
    let mut second = place(
        "client",
        CLIENT_PACKAGE,
        brief,
        (3, 4),
        "Отчёт о несоответствиях пишется на русском",
    );
    second["page"] = json!(2);
    save_report(&root, vec![first, second]);

    let comparison = compare_report(&root, REPORT).unwrap();

    assert_eq!(
        comparison.places_now[0][0],
        vec![
            PlaceNow::Found {
                file: 0,
                line_from: 3,
                line_to: 3,
                mark_from: 24,
                mark_to: 63,
                moved_from: None,
            },
            PlaceNow::Found {
                file: 1,
                line_from: 3,
                line_to: 4,
                mark_from: 24,
                mark_to: 66,
                moved_from: None,
            },
        ]
    );
    assert_eq!(
        comparison.files,
        vec![
            ComparedFile {
                path: brief.to_string(),
                page: Some(1),
                text: "Первая страница брифа.\n\nСинхронизация занимает не больше минуты."
                    .to_string(),
            },
            ComparedFile {
                path: brief.to_string(),
                page: Some(2),
                text: "Вторая страница брифа.\n\nОтчёт о несоответствиях пишется на\nрусском."
                    .to_string(),
            },
        ]
    );
}
