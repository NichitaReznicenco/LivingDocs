//! All client PDFs of one build share one reading budget. Its own test binary: it sets the
//! process-wide PDF reader.

#![cfg(windows)]

use std::fs;
use std::time::{Duration, Instant};

use livingdocs_core::composer::{BuildContext, DEFAULT_MAX_PACKAGE_BYTES, PackageOutcome, compose};
use livingdocs_core::pdf::{ChildReader, read_in_child};

const PDF_COUNT: usize = 5;

/// A reader that never answers and burns its whole timeout on every PDF, without a helper
/// process that the job would refuse.
fn stuck_reader(folder: &std::path::Path) -> ChildReader {
    let stuck = folder.join("stuck.bat");
    fs::write(&stuck, "@:spin\r\n@goto spin\r\n").unwrap();
    ChildReader::new(stuck).with_limits(64 * 1024 * 1024, Duration::from_secs(2))
}

#[test]
fn pdfs_past_the_build_budget_are_left_out_without_being_read() {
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

    let outcomes = compose(&BuildContext {
        repo: project.path(),
        project: "LivingDocs",
        built_at: chrono::Local::now().fixed_offset(),
        max_package_bytes: DEFAULT_MAX_PACKAGE_BYTES,
        max_pdf_reading: Duration::from_secs(1),
        commit_label: &|_| "abc1234".into(),
    });

    let elapsed = started.elapsed();
    let warnings = outcomes.iter().find_map(|outcome| match outcome {
        PackageOutcome::Ready(package) if package.name == "Документация заказчика" => {
            Some(package.warnings.clone())
        }
        _ => None,
    });
    let mut expected =
        vec!["docs/client/originals/1.pdf — читается слишком долго, файл пропущен".to_string()];
    expected.extend((2..=PDF_COUNT).map(|index| {
        format!("docs/client/originals/{index}.pdf — не прочитан: время на чтение PDF вышло, файл пропущен")
    }));
    assert_eq!(warnings, Some(expected));
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
}
