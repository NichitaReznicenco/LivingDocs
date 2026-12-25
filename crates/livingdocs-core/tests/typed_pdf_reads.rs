//! A PDF a mismatch of the file being typed has a side in is read once, not at every pause in the
//! typing, until the PDF itself changes.
//! Its own test binary: it sets the process-wide PDF reader, so it holds a single test.

#![cfg(windows)]

use std::fs;
use std::path::Path;
use std::time::Duration;

use livingdocs_core::pdf::{ChildReader, read_in_child};
use livingdocs_core::problems::{FileProblems, file_problems};
use serde_json::json;

const CODE: &str = "src/discount.ts";
const BRIEF: &str = "docs/client/brief.pdf";

/// A stand-in child that answers every PDF with one page of text and adds a line to `runs.txt`
/// each time it starts.
fn counting_reader(folder: &Path) -> ChildReader {
    let child = folder.join("child.bat");
    fs::write(
        &child,
        "@echo run>>\"%~dp0runs.txt\"\r\n\
         @echo {\"Ok\":[{\"number\":1,\"text\":\"regular guests get ten percent\"}]}\r\n",
    )
    .unwrap();
    ChildReader::new(child).with_limits(64 * 1024 * 1024, Duration::from_secs(60))
}

fn runs(folder: &Path) -> usize {
    fs::read_to_string(folder.join("runs.txt")).map_or(0, |runs| runs.lines().count())
}

fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

#[test]
fn a_pdf_against_the_typed_file_is_read_again_only_once_it_changes() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    write(root, CODE, "const DISCOUNT = 0.15;\n");
    write(root, BRIEF, "%PDF-1.7\n");
    let place = |layer: &str, path: &str, page: Option<u32>, cited: &str| {
        json!({
            "layer": layer, "package": "", "path": path, "page": page, "line_from": 1, "line_to": 1,
            "cited_text": cited, "footnotes": [1],
        })
    };
    let report = json!({
        "started_at": "2026-12-12T12:00:00+02:00",
        "commit": "abc1234def5678",
        "pairs": [{ "left": "client", "right": "code", "state": "checked", "items": [{
            "number": 1, "kind": "contradiction", "text": "Скидка разная [1].",
            "places": [
                place("code", CODE, None, "const DISCOUNT = 0.15"),
                place("client", BRIEF, Some(1), "regular guests get ten percent"),
            ],
        }] }],
    });
    write(
        root,
        "docs/mismatches/2026-12-12-1200.json",
        &report.to_string(),
    );
    write(root, "docs/mismatches/2026-12-12-1200.md", "# Отчёт\n");
    read_in_child(counting_reader(root));
    let typed =
        |text: &str| -> FileProblems { file_problems(root, CODE, None, Some(text), &[]).unwrap() };

    for text in ["\nconst DISCOUNT = 0.15;\n", "\n\nconst DISCOUNT = 0.15;\n"] {
        let sides = typed(text).problems.remove(0).sides;
        assert_eq!((sides[1].page, sides[1].found), (Some(1), true));
    }
    assert_eq!(runs(root), 1);

    write(root, BRIEF, "%PDF-1.7 changed\n");
    typed("const DISCOUNT = 0.15;\n");
    assert_eq!(runs(root), 2);
}
