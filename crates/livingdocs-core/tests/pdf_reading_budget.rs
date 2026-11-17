//! All client PDFs of one build share one reading budget. Its own test binary: it sets the
//! process-wide PDF reader.

#![cfg(windows)]

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use livingdocs_core::composer::{BuildContext, DEFAULT_MAX_PACKAGE_BYTES, PackageOutcome, compose};
use livingdocs_core::pdf::{ChildReader, read_in_child};

const PDF_COUNT: usize = 5;

/// A reader that never answers and burns its whole timeout on every PDF, without a helper
/// process that the job would refuse; each start adds a line to `runs.txt`.
fn stuck_reader(folder: &Path) -> ChildReader {
    let stuck = folder.join("stuck.bat");
    fs::write(
        &stuck,
        "@echo run>>\"%~dp0runs.txt\"\r\n@:spin\r\n@goto spin\r\n",
    )
    .unwrap();
    ChildReader::new(stuck)
        .with_limits(64 * 1024 * 1024, Duration::from_secs(2))
        .with_refusals(folder.join("pdf-refusals.json"))
}

fn runs(folder: &Path) -> usize {
    fs::read_to_string(folder.join("runs.txt")).map_or(0, |runs| runs.lines().count())
}

fn client_warnings(project: &Path) -> Option<Vec<String>> {
    let outcomes = compose(&BuildContext {
        repo: project,
        project: "LivingDocs",
        built_at: chrono::Local::now().fixed_offset(),
        max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
        max_pdf_reading: Duration::from_secs(1),
        commit_label: &|_| "abc1234".into(),
    });
    outcomes.into_iter().find_map(|outcome| match outcome {
        PackageOutcome::Ready(package) if package.name == "Документация заказчика" => {
            Some(package.warnings)
        }
        _ => None,
    })
}

/// The reader's own timeout is longer than the budget, so the first PDF is cut short by the
/// budget, not given up for itself: it is not remembered, and the next build reads it again.
#[test]
fn pdfs_past_the_build_budget_are_left_out_and_read_again_next_time() {
    let project = tempfile::tempdir().unwrap();
    let originals = project.path().join("docs/client/originals");
    fs::create_dir_all(&originals).unwrap();
    fs::write(
        project.path().join("docs/client/project.md"),
        "# Требования\n",
    )
    .unwrap();
    for index in 1..=PDF_COUNT {
        fs::write(originals.join(format!("{index}.pdf")), "%PDF-1.7\n").unwrap();
    }
    read_in_child(stuck_reader(project.path()));
    let started = Instant::now();

    let warnings = client_warnings(project.path());

    let elapsed = started.elapsed();
    let expected: Vec<String> = (1..=PDF_COUNT)
        .map(|index| {
            format!(
                "docs/client/originals/{index}.pdf — не прочитан: время на чтение PDF вышло, \
                 файл пропущен"
            )
        })
        .collect();
    assert_eq!(warnings, Some(expected));
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    assert_eq!(runs(project.path()), 1);

    client_warnings(project.path());

    assert_eq!(runs(project.path()), 2);
}
