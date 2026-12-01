mod common;

use std::fs;
use std::path::PathBuf;

use chrono::{DateTime, FixedOffset};
use common::scripted_notebook::{Reply, Scripted};
use common::{built_at, commit_all, init_repo, write};
use livingdocs_core::discussion::{
    DiscussionError, FileDiscussionStore, ProjectSummary, Remark, RemarkKind, draft_document,
    read_discussion, summarize_project,
};
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::package::PackageKind;
use livingdocs_core::provider::ProviderError;
use livingdocs_core::sync::{SyncError, sync_project};

/// A project beside the app's data folder, with a glossary, a decision, the client's brief and
/// code.
struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    manifests: FileManifestStore,
    discussions: FileDiscussionStore,
}

fn project() -> Project {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(
        &root,
        "CONTEXT.md",
        "# Глоссарий\n\nПакет — единица компоновки.\nОбсуждение хранит приложение.\n",
    );
    write(
        &root,
        "docs/adr/0001-core.md",
        "# Ядро на Rust\n\nЯдро на Rust, блокнот через notebooklm-py.\n",
    );
    write(
        &root,
        "docs/client/F-001.md",
        "# F-001\n\nREQ-001. Документ пишется по итогам обсуждения.\n",
    );
    write(&root, "src/lib.rs", "pub fn core() {}\n");
    let data = dir.path().join("data");
    Project {
        manifests: FileManifestStore::new(data.join("manifests")),
        discussions: FileDiscussionStore::new(data.join("discussions")),
        root,
        _dir: dir,
    }
}

/// Synced at `built_at()`: 2026-11-08 03:46 +02:00.
fn synced_project(provider: &Scripted) -> Project {
    let project = project();
    project.sync(provider);
    project
}

const GLOSSARY: &str = "Глоссарий домена";
const KEPT_BY_APP: &str = "Обсуждение хранит приложение.";
const SUMMARY: &str = "## Что просили\n\nДокумент по итогам обсуждения [1].\n";
/// Looks like a GitHub token to the redaction, as one pasted into a mismatch would.
const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
const REPORT_JSON: &str = "docs/mismatches/2026-11-08-0346.json";

fn at() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-11-27T12:00:00+02:00").unwrap()
}

fn summary_reply() -> Reply {
    (SUMMARY, vec![(1, GLOSSARY, KEPT_BY_APP)])
}

/// A report started at `started_at` with one mismatch between the client's documentation and
/// the decisions, and one whose text carries a token.
fn report(started_at: &str) -> String {
    format!(
        r#"{{"started_at":"{started_at}","commit":null,"pairs":[
            {{"left":"client","right":"tech_docs","state":"checked","items":[
                {{"number":1,"kind":"unimplemented","text":"REQ-001 не описан в решениях [1].",
                  "places":[{{"layer":"tech_docs","package":"Архитектурные решения",
                    "path":"docs/adr/0001-core.md","line_from":3,"line_to":3,
                    "cited_text":"Ядро на Rust, блокнот через notebooklm-py."}}]}},
                {{"number":2,"kind":"contradiction","text":"В решении лежит токен {TOKEN}.",
                  "places":[]}}]}},
            {{"left":"tech_docs","right":"code","state":"no_mismatches"}}]}}"#
    )
}

impl Project {
    fn sync(&self, provider: &Scripted) {
        sync_project(&self.root, provider, &self.manifests, built_at()).unwrap();
    }

    fn summarize(&self, provider: &Scripted) -> Result<ProjectSummary, SyncError> {
        summarize_project(
            &self.root,
            provider,
            &self.manifests,
            &self.discussions,
            at(),
        )
    }

    /// The one question the summary asked the notebook.
    fn summary_question(&self, provider: &Scripted) -> String {
        self.summarize(provider).unwrap();
        let asked = provider.asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        asked.into_iter().next().unwrap()
    }
}

fn assert_contains(question: &str, part: &str) {
    assert!(
        question.contains(part),
        "no {part:?} in the question:\n{question}"
    );
}

#[test]
fn the_summary_asks_for_four_sections_in_russian_and_carries_the_latest_report() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );

    let question = project.summary_question(&provider);

    for section in [
        "## Что просили",
        "## Что сделано",
        "## Что расходится",
        "## Что дальше",
    ] {
        assert_contains(&question, section);
    }
    for part in [
        "на русском",
        "документацию заказчика, техническую документацию и код",
        "### 1. Требование без реализации",
        "Слои: документация заказчика ↔ техническая документация",
        "REQ-001 не описан в решениях [1].",
        "- `docs/adr/0001-core.md:3-3` — техническая документация",
        "Техническая документация ↔ код",
        "Несоответствий нет.",
    ] {
        assert_contains(&question, part);
    }
    assert!(!question.contains("не было"), "{question}");
    assert!(
        !question.contains("раньше последней синхронизации"),
        "{question}"
    );
}

#[test]
fn without_a_report_the_summary_says_no_analysis_was_made_and_advises_one() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);

    let question = project.summary_question(&provider);

    assert_contains(&question, "Анализа несоответствий ещё не было");
    assert_contains(&question, "«Найти несоответствия»");
    assert_contains(&question, "## Что расходится");
}

#[test]
fn a_report_older_than_the_last_sync_comes_with_a_caveat_naming_its_date() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        "docs/mismatches/2026-11-07-1000.json",
        &report("2026-11-07T10:00:00+02:00"),
    );

    let question = project.summary_question(&provider);

    assert_contains(
        &question,
        "Последний отчёт о несоответствиях составлен 2026-11-07 10:00 +02:00, раньше последней \
         синхронизации",
    );
    assert_contains(&question, "«Найти несоответствия»");
    assert_contains(&question, "REQ-001 не описан в решениях [1].");
}

#[test]
fn a_secret_in_the_report_does_not_reach_the_notebook() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );

    let question = project.summary_question(&provider);

    assert!(!question.contains(TOKEN), "{question}");
    assert_contains(&question, "### 2. Слои говорят разное");
}

#[test]
fn a_summary_is_kept_as_a_summary_remark_with_its_citations_and_no_question() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);

    let summary = project.summarize(&provider).unwrap();

    assert_eq!(summary.answer.answer, SUMMARY);
    assert_eq!(summary.warnings, Vec::<String>::new());
    let cited = &summary.answer.citations;
    assert_eq!(cited.len(), 1, "{cited:?}");
    assert_eq!(cited[0].package.as_deref(), Some(GLOSSARY));
    assert_eq!(cited[0].kind, Some(PackageKind::Docs));
    assert_eq!(cited[0].cited_text, KEPT_BY_APP);
    let data = project.root.parent().unwrap().join("data");
    let read_anew = FileDiscussionStore::new(data.join("discussions"));
    assert_eq!(
        read_discussion(&project.root, &read_anew).unwrap().remarks,
        vec![Remark {
            kind: RemarkKind::Summary,
            text: SUMMARY.into(),
            citations: summary.answer.citations.clone(),
            at: "2026-11-27T12:00:00+02:00".into(),
            rejected: Vec::new(),
        }]
    );
}

#[test]
fn a_summary_the_notebook_did_not_answer_is_not_kept() {
    let provider = Scripted::failing();
    let project = synced_project(&provider);

    let error = project.summarize(&provider).unwrap_err();

    assert!(
        matches!(error, SyncError::Provider(ProviderError::Network(_))),
        "{error:?}"
    );
    assert_eq!(
        read_discussion(&project.root, &project.discussions)
            .unwrap()
            .remarks,
        vec![]
    );
}

#[test]
fn a_summary_before_any_sync_asks_to_sync_first_and_asks_nothing() {
    let provider = Scripted::new(vec![]);
    let project = project();

    let error = project.summarize(&provider).unwrap_err();

    assert!(matches!(error, SyncError::NotSynced), "{error:?}");
    assert!(provider.asked().is_empty(), "{:?}", provider.asked());
}

#[test]
fn a_damaged_discussion_stops_the_summary_before_asking() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    project.summarize(&provider).unwrap();
    let dir = project
        .root
        .parent()
        .unwrap()
        .join("data")
        .join("discussions");
    let file = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    fs::write(&file, "{ \"remarks\": [").unwrap();

    let error = project.summarize(&provider).unwrap_err();

    assert!(
        matches!(
            error,
            SyncError::Discussion(DiscussionError::Corrupt { ref path, .. }) if *path == file
        ),
        "{error:?}"
    );
    assert_eq!(provider.asked().len(), 1);
}

#[test]
fn an_unreadable_report_stops_the_summary_naming_its_file_before_asking() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    write(&project.root, REPORT_JSON, "{ обрыв");

    let error = project.summarize(&provider).unwrap_err();

    assert!(
        matches!(error, SyncError::ReportUnreadable { ref path, .. } if path == REPORT_JSON),
        "{error:?}"
    );
    assert!(provider.asked().is_empty(), "{:?}", provider.asked());
}

#[test]
fn a_notebook_behind_the_project_is_marked_with_the_commits_it_lacks() {
    let provider = Scripted::new(vec![summary_reply(), summary_reply()]);
    let project = project();
    init_repo(&project.root);
    commit_all(&project.root, "начало");
    project.sync(&provider);

    let up_to_date = project.summarize(&provider).unwrap();
    commit_all(&project.root, "первый после синхронизации");
    commit_all(&project.root, "второй после синхронизации");
    let behind = project.summarize(&provider).unwrap();

    assert_eq!(up_to_date.warnings, Vec::<String>::new());
    assert_eq!(
        behind.warnings,
        vec![
            "Блокнот отстаёт от проекта на 2 коммита: сводка не знает о последних \
             изменениях — нажмите «Синхронизировать»"
                .to_string()
        ]
    );
}

#[test]
fn a_document_drafted_after_a_summary_is_asked_with_the_summary_among_the_remarks() {
    let provider = Scripted::new(vec![summary_reply(), ("# Решение\n", vec![])]);
    let project = synced_project(&provider);
    project.summarize(&provider).unwrap();

    draft_document(
        &project.root,
        "docs/decision.md",
        &provider,
        &project.manifests,
        &project.discussions,
    )
    .unwrap();

    let asked = provider.asked();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_contains(&asked[1], "Сводка: ## Что просили");
    assert!(!asked[1].contains("[1]"), "{}", asked[1]);
}

#[test]
fn a_notebook_synced_on_a_later_commit_than_the_one_checked_out_is_marked_without_a_count() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = project();
    init_repo(&project.root);
    commit_all(&project.root, "начало");
    commit_all(&project.root, "второй");
    project.sync(&provider);
    common::git(&project.root, &["checkout", "-q", "HEAD~1"]);

    let summary = project.summarize(&provider).unwrap();

    assert_eq!(
        summary.warnings,
        vec![
            "Блокнот собран не по текущему коммиту: сводка может не знать о последних \
             изменениях — нажмите «Синхронизировать»"
                .to_string()
        ]
    );
}

#[test]
fn a_report_too_large_for_one_question_is_refused_before_asking() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    let long = "а".repeat(3_500);
    write(
        &project.root,
        REPORT_JSON,
        &format!(
            r#"{{"started_at":"2026-11-08T03:46:00+02:00","commit":null,"pairs":[
                {{"left":"client","right":"code","state":"checked","items":[
                    {{"number":1,"kind":null,"text":"{long}","places":[]}}]}}]}}"#
        ),
    );

    let error = project.summarize(&provider).unwrap_err();

    match error {
        SyncError::Refused(message) => {
            assert!(message.contains("из 3500"), "{message}");
            assert!(
                message.contains("docs/mismatches/2026-11-08-0346.md"),
                "{message}"
            );
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    assert!(provider.asked().is_empty(), "{:?}", provider.asked());
}
