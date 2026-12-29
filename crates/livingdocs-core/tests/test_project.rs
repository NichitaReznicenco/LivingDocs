mod common;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use common::built_at;
use livingdocs_core::analysis::{
    Item, Layer, MismatchKind, MismatchReport, PairState, Place, analyze_project,
};
use livingdocs_core::discussion::{FileDiscussionStore, create_chat, keep_task, summarize_project};
use livingdocs_core::edits::{EditDecisions, EditState, propose_edits, write_accepted};
use livingdocs_core::fake_edit_model::FakeEditModel;
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::git;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::package::PackageKind;
use livingdocs_core::provider::NotebookProvider;
use livingdocs_core::sync::sync_project;
use livingdocs_core::test_project;

fn unpacked() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("test-project");
    test_project::unpack(&root).unwrap();
    (dir, root)
}

fn files_under(root: &Path) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path.strip_prefix(root).unwrap();
                found.insert(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found
}

#[test]
fn the_unpacked_project_syncs_all_three_layers() {
    let (_dir, root) = unpacked();
    let store_dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(store_dir.path());

    let summary = sync_project(&root, &FakeProvider::new(), &store, built_at()).unwrap();

    let kinds: Vec<_> = summary
        .packages
        .iter()
        .map(|package| package.kind)
        .collect();
    assert!(kinds.contains(&PackageKind::Client), "{summary:?}");
    assert!(kinds.contains(&PackageKind::Docs), "{summary:?}");
    assert!(kinds.contains(&PackageKind::Code), "{summary:?}");
    assert!(
        summary
            .packages
            .iter()
            .all(|package| package.warnings.is_empty()),
        "{summary:?}"
    );
}

#[test]
fn every_file_of_the_fixture_folder_is_built_in() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/test-project");
    let built_in: BTreeSet<String> = test_project::FILES
        .iter()
        .map(|(path, _)| path.to_string())
        .collect();

    assert_eq!(built_in, files_under(&fixture));
}

#[test]
fn unpacking_writes_the_built_in_files_as_they_are() {
    let (_dir, root) = unpacked();

    for (path, text) in test_project::FILES {
        assert_eq!(
            fs::read_to_string(root.join(path)).unwrap(),
            *text,
            "{path}"
        );
    }
}

#[test]
fn the_unpacked_project_is_committed_when_git_is_there() {
    let (_dir, root) = unpacked();

    assert!(git::head_sha(&root).is_some());
    assert!(git::uncommitted_files(&root).is_empty());
}

#[test]
fn unpacking_lands_whole_or_not_at_all() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("test-project");
    let leftover = dir.path().join("test-project.unpacking");
    fs::create_dir_all(&leftover).unwrap();
    fs::write(leftover.join("половина.md"), "прерванная распаковка").unwrap();

    test_project::unpack(&root).unwrap();

    assert!(!root.join("половина.md").exists());
    assert!(!leftover.exists());
    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["test-project"]);
}

fn prepared() -> FakeProvider {
    FakeProvider::with_prepared(&test_project::PREPARED_ANSWERS)
}

fn analyzed(root: &Path, provider: &FakeProvider, store: &FileManifestStore) -> MismatchReport {
    analyze_project(root, provider, store, built_at(), &mut |_| {})
        .unwrap()
        .report
}

fn pair(report: &MismatchReport, left: Layer, right: Layer) -> &PairState {
    &report
        .pairs
        .iter()
        .find(|pair| pair.left == left && pair.right == right)
        .unwrap_or_else(|| panic!("no pair {left:?} ↔ {right:?}: {report:?}"))
        .state
}

fn items(state: &PairState) -> &[Item] {
    match state {
        PairState::Checked { items } => items,
        other => panic!("not checked: {other:?}"),
    }
}

/// The lines `place` points at, joined as they stand in the file.
fn lines_of(root: &Path, place: &Place) -> String {
    let text = fs::read_to_string(root.join(&place.path)).unwrap();
    text.lines()
        .skip(place.line_from - 1)
        .take(place.line_to - place.line_from + 1)
        .collect::<Vec<_>>()
        .join("\n")
}

const LAYER_PAIRS: [(Layer, Layer); 3] = [
    (Layer::Client, Layer::TechDocs),
    (Layer::Client, Layer::Code),
    (Layer::TechDocs, Layer::Code),
];

#[test]
fn the_analysis_finds_the_planted_mismatches_at_exact_lines() {
    let (_dir, root) = unpacked();
    let store_dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(store_dir.path());

    let report = analyzed(&root, &prepared(), &store);

    let mut kinds = BTreeSet::new();
    for (left, right) in LAYER_PAIRS {
        let items = items(pair(&report, left, right));
        assert!(!items.is_empty(), "{left:?} ↔ {right:?}");
        for item in items {
            let kind = item.kind.unwrap_or_else(|| panic!("no kind: {item:?}"));
            kinds.insert(format!("{kind:?}"));
            assert!(!item.places.is_empty(), "no places: {item:?}");
            for place in &item.places {
                assert!(
                    lines_of(&root, place).contains(&place.cited_text),
                    "{place:?} is not verbatim in {}",
                    place.path
                );
            }
        }
    }
    assert_eq!(
        kinds,
        BTreeSet::from(
            [
                "Contradiction",
                "OutOfScope",
                "Unimplemented",
                "Unrequested"
            ]
            .map(String::from)
        )
    );
    let discount = &items(pair(&report, Layer::Client, Layer::Code))[0];
    let at: Vec<String> = discount
        .places
        .iter()
        .map(|place| format!("{}:{}", place.path, place.line_from))
        .collect();
    assert_eq!(
        at,
        [
            "docs/client/features/F-002-regular-guest-discount.md:20",
            "docs/client/features/F-002-regular-guest-discount.md:21",
            "src/discount.ts:3",
            "src/discount.ts:4",
        ]
    );
}

#[test]
fn a_mismatch_whose_quotes_are_gone_leaves_the_report() {
    let (_dir, root) = unpacked();
    let architecture = root.join("docs/architecture.md");
    let text = fs::read_to_string(&architecture).unwrap();
    let fixed = text.replace(
        "Постоянный гость получает скидку 5% на весь заказ.",
        "Постоянный гость получает скидку 10% с шестого заказа.",
    );
    assert_ne!(fixed, text);
    fs::write(&architecture, fixed).unwrap();
    let store_dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(store_dir.path());

    let report = analyzed(&root, &prepared(), &store);

    assert_eq!(
        pair(&report, Layer::Client, Layer::TechDocs),
        &PairState::NoMismatches
    );
    let docs_and_code = items(pair(&report, Layer::TechDocs, Layer::Code));
    assert!(
        docs_and_code
            .iter()
            .all(|item| !item.text.contains("скидка") && !item.places.is_empty()),
        "{docs_and_code:?}"
    );
}

#[test]
fn a_question_without_a_prepared_answer_is_answered_as_before() {
    let (_dir, root) = unpacked();
    let store_dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(store_dir.path());
    let provider = prepared();
    sync_project(&root, &provider, &store, built_at()).unwrap();
    let notebook = provider.notebooks()[0].id.clone();

    let answer = provider
        .ask(&notebook, "Как бариста принимает оплату?", &[])
        .unwrap();

    assert!(
        answer.text.starts_with("Фейковый блокнот: ответ найден в "),
        "{answer:?}"
    );
    assert!(!answer.references.is_empty());
}

#[test]
fn the_summary_names_the_planted_mismatches_and_cites_the_report() {
    let (dir, root) = unpacked();
    let store = FileManifestStore::new(dir.path().join("manifests"));
    let provider = prepared();
    analyzed(&root, &provider, &store);

    let summary = summarize_project(&root, &provider, &store, built_at(), &mut |_| {}).unwrap();

    let text = &summary.answer.answer;
    for expected in [
        "## Что просили",
        "## Что сделано",
        "## Что расходится",
        "## Что дальше",
        "10%",
        "картой",
        "доставк",
        "чаевые",
    ] {
        assert!(text.contains(expected), "no «{expected}» in {text}");
    }
    let next = text.split("## Что дальше\n\n").nth(1).unwrap();
    let steps: Vec<&str> = next.lines().collect();
    assert_eq!(steps.len(), 3, "{next}");
    for (step, (number, todo)) in steps.iter().zip([
        (1, "Согласовать скидку."),
        (2, "Добавить оплату картой."),
        (3, "Решить про доставку и чаевые."),
    ]) {
        assert!(step.starts_with(&format!("{number}. {todo} ")), "{step}");
    }
    let citations = &summary.answer.citations;
    assert!(
        citations.iter().any(|citation| citation
            .report
            .as_ref()
            .is_some_and(|report| report.lines.is_some())),
        "{citations:?}"
    );
    assert!(
        citations
            .iter()
            .any(|citation| citation.cited_text == "const REGULAR_DISCOUNT = 0.15;"),
        "{citations:?}"
    );
}

#[test]
fn the_prepared_edits_leave_only_what_the_client_decides_and_show_two_refusals() {
    let (dir, root) = unpacked();
    let store = FileManifestStore::new(dir.path().join("manifests"));
    let discussions = FileDiscussionStore::new(dir.path().join("discussions"));
    let provider = prepared();
    analyzed(&root, &provider, &store);
    let chat = create_chat(&root, &discussions, built_at()).unwrap().id;
    let chat = discussions.chat(&chat);
    keep_task(&root, "Исправить найденное сверкой", &chat, built_at()).unwrap();

    let proposal = propose_edits(
        &root,
        &FakeEditModel::prepared(test_project::PREPARED_EDITS),
        &store,
        &chat,
    )
    .unwrap();

    let fit: Vec<u32> = proposal
        .edits
        .iter()
        .filter(|edit| edit.state == EditState::Fit)
        .map(|edit| edit.number)
        .collect();
    let refused: Vec<&str> = proposal
        .edits
        .iter()
        .filter(|edit| matches!(edit.state, EditState::Refused { .. }))
        .map(|edit| edit.path.as_str())
        .collect();
    let stale = proposal
        .edits
        .iter()
        .filter(|edit| matches!(edit.state, EditState::Stale { .. }))
        .count();
    assert_eq!(fit.len(), 6, "{proposal:?}");
    assert_eq!(refused, ["docs/client/originals/brief.md"], "{proposal:?}");
    assert_eq!(stale, 1, "{proposal:?}");
    assert!(
        proposal.edits.iter().all(|edit| edit.overlaps.is_empty()),
        "{proposal:?}"
    );

    let decisions = EditDecisions {
        accepted: fit,
        rejected: Vec::new(),
    };
    let written = write_accepted(&root, &proposal, &decisions, &store, &chat, built_at()).unwrap();
    assert_eq!(written.counts.written, 6, "{written:?}");
    let payment = fs::read_to_string(root.join("src/payment.ts")).unwrap();
    assert!(payment.contains("export function payByCard("), "{payment}");

    let report = analyzed(&root, &provider, &store);
    assert_eq!(
        pair(&report, Layer::Client, Layer::TechDocs),
        &PairState::NoMismatches
    );
    assert_eq!(
        pair(&report, Layer::TechDocs, Layer::Code),
        &PairState::NoMismatches
    );
    let left: Vec<_> = items(pair(&report, Layer::Client, Layer::Code))
        .iter()
        .map(|item| item.kind)
        .collect();
    assert_eq!(left, [Some(MismatchKind::Unrequested)]);
}

#[test]
fn a_summary_before_any_analysis_says_there_was_none() {
    let (dir, root) = unpacked();
    let store = FileManifestStore::new(dir.path().join("manifests"));
    let provider = prepared();
    sync_project(&root, &provider, &store, built_at()).unwrap();

    let summary = summarize_project(&root, &provider, &store, built_at(), &mut |_| {}).unwrap();

    let text = &summary.answer.answer;
    let mismatches = text
        .split("## Что расходится")
        .nth(1)
        .and_then(|rest| rest.split("## ").next())
        .unwrap_or_else(|| panic!("no «Что расходится» in {text}"));
    assert!(mismatches.contains("Сверки ещё не было"), "{mismatches}");
    assert!(mismatches.contains("«Сверка»"), "{mismatches}");
    assert!(!mismatches.contains("15%"), "{mismatches}");
    let next = text
        .split("## Что дальше")
        .nth(1)
        .unwrap_or_else(|| panic!("no «Что дальше» in {text}"));
    assert!(
        next.trim_start().starts_with("1. Запустить «Сверка». "),
        "{next}"
    );
    for found_only_by_analysis in ["скидк", "картой", "доставк", "чаевые"] {
        assert!(!next.contains(found_only_by_analysis), "{next}");
    }
    assert!(text.contains("## Что просили"), "{text}");
    assert!(
        summary
            .answer
            .citations
            .iter()
            .all(|citation| citation.report.is_none()),
        "{:?}",
        summary.answer.citations
    );
}

#[test]
fn a_reset_that_cannot_unpack_keeps_the_project_as_it_was() {
    let (dir, root) = unpacked();
    fs::write(root.join("README.md"), "правка до сброса").unwrap();
    fs::write(dir.path().join("test-project.unpacking"), "не папка").unwrap();

    assert!(test_project::reset(&root).is_err());

    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "правка до сброса"
    );
    assert!(!dir.path().join("test-project.removed").exists());
}

/// The window lists the project's files and changes after every sync, which takes up to half a
/// second; Windows renames no folder with a file of it open.
#[test]
fn a_reset_waits_for_a_file_read_for_a_moment() {
    let (_dir, root) = unpacked();
    let (first, original) = test_project::FILES[0];
    fs::write(root.join(first), "правка").unwrap();
    let read = fs::File::open(root.join("src/discount.ts")).unwrap();
    let reader = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(600));
        drop(read);
    });

    test_project::reset(&root).unwrap();

    reader.join().unwrap();
    assert_eq!(fs::read_to_string(root.join(first)).unwrap(), original);
}

#[cfg(windows)]
#[test]
fn a_reset_of_a_project_kept_open_says_so_and_changes_nothing() {
    let (dir, root) = unpacked();
    fs::write(root.join("README.md"), "правка до сброса").unwrap();
    let _kept = fs::File::open(root.join("src/discount.ts")).unwrap();

    let refused = test_project::reset(&root);

    assert!(
        matches!(refused, Err(test_project::ResetError::InUse)),
        "{refused:?}"
    );
    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        "правка до сброса"
    );
    let beside: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(beside, ["test-project"]);
}

#[test]
fn a_leftover_of_an_earlier_reset_never_stops_the_next_one() {
    let (dir, root) = unpacked();
    fs::write(dir.path().join("test-project.removed"), "не удалось убрать").unwrap();
    fs::write(root.join("README.md"), "правка").unwrap();

    test_project::reset(&root).unwrap();

    assert_eq!(
        fs::read_to_string(root.join("README.md")).unwrap(),
        test_project::FILES[0].1
    );
}

#[test]
fn a_reset_brings_back_the_original_files_only() {
    let (_dir, root) = unpacked();
    let (first, original) = test_project::FILES[0];
    fs::write(root.join(first), "испорчено").unwrap();
    fs::write(root.join("лишний.md"), "лишний файл").unwrap();
    fs::remove_file(root.join(test_project::FILES[1].0)).unwrap();

    test_project::reset(&root).unwrap();

    assert_eq!(fs::read_to_string(root.join(first)).unwrap(), original);
    assert!(!root.join("лишний.md").exists());
    let expected: BTreeSet<String> = test_project::FILES
        .iter()
        .map(|(path, _)| path.to_string())
        .collect();
    assert_eq!(files_under(&root), expected);
}
