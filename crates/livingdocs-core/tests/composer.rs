use std::cell::RefCell;
use std::fs;
use std::path::Path;

mod common;

use chrono::DateTime;
use common::built_at;
use livingdocs_core::composer::{BuildContext, PackageOutcome, compose};
use livingdocs_core::package::Package;

/// `Get-FileHash -Algorithm SHA256` of the UTF-8 glossary body used below.
const GLOSSARY_BODY_SHA256: &str =
    "50762a22f99805d1e55dfdf939d36788fe900a7ae1dac11f0d9b7ba22f824578";

fn compose_in(root: &Path, commit_label: &dyn Fn(&[String]) -> String) -> Vec<PackageOutcome> {
    compose(&BuildContext {
        root,
        project: "LivingDocs",
        built_at: built_at(),
        commit_label,
    })
}

#[test]
fn glossary_package_has_header_with_project_contents_commit_and_build_date() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("CONTEXT.md"),
        "# LivingDocs\n\nПакет — единица компоновки.\n",
    )
    .unwrap();
    let asked_files = RefCell::new(Vec::new());
    let label = |files: &[String]| {
        asked_files.replace(files.to_vec());
        "abc1234".to_string()
    };

    let outcomes = compose_in(dir.path(), &label);

    assert_eq!(
        outcomes,
        vec![PackageOutcome::Ready(Package {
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
        })]
    );
    assert_eq!(asked_files.into_inner(), vec!["CONTEXT.md".to_string()]);
}

#[test]
fn glossary_body_drops_utf8_byte_order_mark() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("CONTEXT.md"), "\u{feff}# Глоссарий\n").unwrap();

    let outcomes = compose_in(dir.path(), &|_| "abc1234".into());

    let PackageOutcome::Ready(package) = &outcomes[0] else {
        panic!("expected ready package, got {outcomes:?}");
    };
    assert!(
        package.text.ends_with("---\n\n# Глоссарий\n"),
        "{}",
        package.text
    );
}

#[test]
fn missing_context_file_skips_glossary_with_reason() {
    let dir = tempfile::tempdir().unwrap();

    let outcomes = compose_in(dir.path(), &|_| "abc1234".into());

    assert_eq!(
        outcomes,
        vec![PackageOutcome::Skipped {
            name: "Глоссарий домена".into(),
            reason: "нет CONTEXT.md".into(),
        }]
    );
}

#[test]
fn non_utf8_context_file_fails_glossary_with_reason() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("CONTEXT.md"),
        [0xCF, 0xE0, 0xEA, 0xE5, 0xF2],
    )
    .unwrap();

    let outcomes = compose_in(dir.path(), &|_| "abc1234".into());

    assert_eq!(
        outcomes,
        vec![PackageOutcome::Failed {
            name: "Глоссарий домена".into(),
            reason: "CONTEXT.md не в кодировке UTF-8".into(),
        }]
    );
}

#[test]
fn content_hash_ignores_build_date_and_commit() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("CONTEXT.md"),
        "# LivingDocs\n\nПакет — единица компоновки.\n",
    )
    .unwrap();

    let first = compose_in(dir.path(), &|_| "abc1234".into());
    let later = compose(&BuildContext {
        root: dir.path(),
        project: "LivingDocs",
        built_at: DateTime::parse_from_rfc3339("2026-12-01T10:00:00+02:00").unwrap(),
        commit_label: &|_| "def5678 + незакоммиченные правки".into(),
    });

    let hashes: Vec<&str> = [&first[0], &later[0]]
        .iter()
        .map(|outcome| match outcome {
            PackageOutcome::Ready(package) => package.content_hash.as_str(),
            other => panic!("expected ready package, got {other:?}"),
        })
        .collect();
    assert_eq!(hashes, vec![GLOSSARY_BODY_SHA256, GLOSSARY_BODY_SHA256]);
}
