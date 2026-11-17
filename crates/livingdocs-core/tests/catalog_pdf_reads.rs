//! Opening a client PDF from the window reads it once, however many places of it are looked up.
//! Its own test binary: it sets the process-wide PDF reader, so it holds a single test.

#![cfg(windows)]

use std::fs;
use std::path::Path;
use std::time::Duration;

use livingdocs_core::document::{open_citation, open_file};
use livingdocs_core::pdf::{ChildReader, read_in_child};

const CLIENT_PACKAGE: &str = "Документация заказчика";
const BRIEF: &str = "docs/client/brief.pdf";

/// A stand-in child that answers every PDF with one page of text and adds a line to `runs.txt`
/// each time it starts.
fn counting_reader(folder: &Path) -> ChildReader {
    let child = folder.join("child.bat");
    fs::write(
        &child,
        "@echo run>>\"%~dp0runs.txt\"\r\n\
         @echo {\"Ok\":[{\"number\":1,\"text\":\"alpha beta gamma delta\"}]}\r\n",
    )
    .unwrap();
    ChildReader::new(child).with_limits(64 * 1024 * 1024, Duration::from_secs(60))
}

fn runs(folder: &Path) -> usize {
    fs::read_to_string(folder.join("runs.txt")).map_or(0, |runs| runs.lines().count())
}

#[test]
fn opening_a_client_pdf_reads_it_once() {
    let project = tempfile::tempdir().unwrap();
    fs::create_dir_all(project.path().join("docs/client")).unwrap();
    fs::write(project.path().join(BRIEF), "%PDF-1.7\n").unwrap();
    read_in_child(counting_reader(project.path()));

    let cited = open_citation(project.path(), CLIENT_PACKAGE, "beta gamma").unwrap();

    assert_eq!(
        (cited.path.as_str(), cited.page, cited.marked.as_deref()),
        (BRIEF, Some(1), Some("beta gamma"))
    );
    assert_eq!(runs(project.path()), 1);

    let opened = open_file(project.path(), BRIEF).unwrap();

    assert_eq!(opened.before, "=== стр. 1 ===\n\nalpha beta gamma delta\n");
    assert_eq!(runs(project.path()), 2);
}
