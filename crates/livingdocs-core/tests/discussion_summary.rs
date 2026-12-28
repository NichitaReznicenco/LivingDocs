mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use chrono::{DateTime, FixedOffset};
use common::scripted_notebook::{Added, Reply, Scripted};
use common::{built_at, commit_all, init_repo, write};
use livingdocs_core::chat::{Citation, CitedLineSpan, CitedReport};
use livingdocs_core::discussion::{
    DiscussionStep, FileDiscussionStore, ProjectSummary, Remark, ask_in_discussion, draft_document,
    read_discussion, summarize_project,
};
use livingdocs_core::manifest::{FileManifestStore, Manifest};
use livingdocs_core::package::PackageKind;
use livingdocs_core::provider::{NotebookId, NotebookProvider, ProviderError, SourceId};
use livingdocs_core::sync::{SyncError, project_key, sync_project};

/// A project beside the app's data folder, with a glossary, a decision, the client's brief and
/// code.
struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    manifests: FileManifestStore,
    discussions: FileDiscussionStore,
    chat: String,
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
        chat: first_chat(&root, &data),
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
const LATER_REPORT_JSON: &str = "docs/mismatches/2026-11-09-1000.json";
const MATERIALS: &str = "Материалы обсуждения";
const MATERIALS_HEAD: &str =
    "# Материалы обсуждения\n\n## Последний отчёт о несоответствиях\n\n# Отчёт о несоответствиях\n";
/// `MAX_QUESTION_CHARS`: what one question to the notebook may carry.
const QUESTION_LIMIT: usize = 3_500;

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
        self.summarize_noting_steps(provider).0
    }

    /// The summary and the steps it told, in order.
    fn summarize_noting_steps(
        &self,
        provider: &Scripted,
    ) -> (Result<ProjectSummary, SyncError>, Vec<DiscussionStep>) {
        let mut steps = Vec::new();
        let summary = summarize_project(&self.root, provider, &self.manifests, at(), &mut |step| {
            steps.push(step)
        });
        (summary, steps)
    }

    /// The one question the summary asked the notebook.
    fn summary_question(&self, provider: &Scripted) -> String {
        self.summarize(provider).unwrap();
        let asked = provider.asked();
        assert_eq!(asked.len(), 1, "{asked:?}");
        asked.into_iter().next().unwrap()
    }

    fn ask(&self, provider: &Scripted, question: &str) {
        ask_in_discussion(
            &self.root,
            question,
            provider,
            &self.manifests,
            &self.discussions.chat(&self.chat),
            at(),
        )
        .unwrap();
    }

    fn draft(&self, provider: &Scripted) {
        draft_document(
            &self.root,
            "docs/decision.md",
            provider,
            &self.manifests,
            &self.discussions.chat(&self.chat),
            &mut |_| {},
        )
        .unwrap();
    }

    fn manifest(&self) -> Manifest {
        self.manifests
            .load(&project_key(&self.root).unwrap())
            .unwrap()
    }

    fn notebook(&self) -> NotebookId {
        self.manifest().notebook.unwrap()
    }

    /// The sources of the project's packages, as the manifest has them, in order of their ids.
    fn package_sources(&self) -> Vec<String> {
        sorted(
            self.manifest()
                .packages
                .values()
                .map(|entry| entry.source_id.clone()),
        )
    }
}

fn sorted(ids: impl IntoIterator<Item = SourceId>) -> Vec<String> {
    let mut ids: Vec<String> = ids.into_iter().map(|id| id.0).collect();
    ids.sort();
    ids
}

/// The materials the notebook was given, in order.
fn materials_added(provider: &Scripted) -> Vec<Added> {
    provider
        .added()
        .into_iter()
        .filter(|added| added.title == MATERIALS)
        .collect()
}

/// The one upload of the materials there was.
fn the_materials(provider: &Scripted) -> Added {
    let added = materials_added(provider);
    assert_eq!(added.len(), 1, "{added:?}");
    added.into_iter().next().unwrap()
}

fn assert_contains(text: &str, part: &str) {
    assert!(text.contains(part), "no {part:?} in:\n{text}");
}

#[test]
fn the_summary_puts_the_latest_report_into_the_materials_and_asks_a_short_question_about_them() {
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
    assert_contains(&question, "на русском");
    assert_contains(&question, "## Что дальше\n\nШаги нумерованным списком");
    assert_contains(
        &question,
        "Первое предложение шага — что сделать, дальше — почему",
    );
    assert_contains(
        &question,
        "документацию заказчика, техническую документацию и код",
    );
    assert_contains(&question, "«Материалы обсуждения»");
    assert!(question.chars().count() < QUESTION_LIMIT, "{question}");
    assert!(!question.contains("REQ-001"), "{question}");
    assert!(!question.contains("не было"), "{question}");
    assert!(
        !question.contains("раньше последней синхронизации"),
        "{question}"
    );
    let materials = the_materials(&provider).content;
    assert!(materials.starts_with(MATERIALS_HEAD), "{materials}");
    for part in [
        "### 1. Требование без реализации",
        "Слои: документация заказчика ↔ техническая документация",
        "REQ-001 не описан в решениях [1].",
        "- `docs/adr/0001-core.md:3-3` — техническая документация",
        "Техническая документация ↔ код",
        "Несоответствий нет.",
    ] {
        assert_contains(&materials, part);
    }
    assert_eq!(
        project.manifest().materials.unwrap().source_id,
        the_materials(&provider).id
    );
}

#[test]
fn without_a_report_the_summary_says_no_analysis_was_made_and_leaves_the_materials_alone() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);

    let question = project.summary_question(&provider);

    assert_contains(&question, "Анализа несоответствий ещё не было");
    assert_contains(&question, "«Сверка»");
    assert_contains(&question, "## Что расходится");
    assert_eq!(materials_added(&provider), vec![]);
    assert_eq!(project.manifest().materials, None);
    assert_eq!(
        provider
            .asked_sources()
            .into_iter()
            .map(sorted)
            .collect::<Vec<_>>(),
        vec![project.package_sources()]
    );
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
    assert_contains(&question, "«Сверка»");
    assert_contains(&question, "«Материалы обсуждения»");
    assert_contains(
        &the_materials(&provider).content,
        "REQ-001 не описан в решениях [1].",
    );
}

#[test]
fn a_secret_in_the_report_does_not_reach_the_materials() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );

    let question = project.summary_question(&provider);

    let materials = the_materials(&provider).content;
    assert!(!materials.contains(TOKEN), "{materials}");
    assert_contains(&materials, "### 2. Слои говорят разное");
    assert!(!question.contains(TOKEN), "{question}");
}

#[test]
fn a_report_longer_than_one_question_goes_whole_into_the_materials() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    let long = format!("{}конец отчёта", "а".repeat(10_000));
    write(
        &project.root,
        REPORT_JSON,
        &format!(
            r#"{{"started_at":"2026-11-08T03:46:00+02:00","commit":null,"pairs":[
                {{"left":"client","right":"code","state":"checked","items":[
                    {{"number":1,"kind":null,"text":"{long}","places":[]}}]}}]}}"#
        ),
    );

    let question = project.summary_question(&provider);

    assert!(question.chars().count() < QUESTION_LIMIT, "{question}");
    assert_contains(&the_materials(&provider).content, &long);
}

#[test]
fn a_second_summary_on_the_same_report_uploads_nothing_and_asks_by_the_same_materials() {
    let provider = Scripted::new(vec![summary_reply(), summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );
    project.summarize(&provider).unwrap();
    let deleted_before = provider.deleted();

    project.summarize(&provider).unwrap();

    let materials = the_materials(&provider);
    assert_eq!(provider.deleted(), deleted_before);
    let mut expected = project.package_sources();
    expected.push(materials.id.0.clone());
    expected.sort();
    assert_eq!(
        provider
            .asked_sources()
            .into_iter()
            .map(sorted)
            .collect::<Vec<_>>(),
        vec![expected.clone(), expected]
    );
}

#[test]
fn a_new_report_replaces_the_materials_and_the_old_source_is_deleted() {
    let provider = Scripted::new(vec![summary_reply(), summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );
    project.summarize(&provider).unwrap();
    write(
        &project.root,
        LATER_REPORT_JSON,
        &report("2026-11-09T10:00:00+02:00"),
    );

    project.summarize(&provider).unwrap();

    let added = materials_added(&provider);
    assert_eq!(added.len(), 2, "{added:?}");
    assert_contains(&added[1].content, "- Запуск: 2026-11-09 10:00 +02:00");
    assert!(
        provider.deleted().contains(&added[0].id),
        "{:?}",
        provider.deleted()
    );
    let live: Vec<SourceId> = provider
        .live(&project.notebook())
        .into_iter()
        .filter(|source| source.title == MATERIALS)
        .map(|source| source.id)
        .collect();
    assert_eq!(live, vec![added[1].id.clone()]);
    assert_eq!(project.manifest().materials.unwrap().source_id, added[1].id);
}

#[test]
fn materials_gone_from_the_notebook_are_uploaded_again_though_the_report_is_the_same() {
    let provider = Scripted::new(vec![summary_reply(), summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );
    project.summarize(&provider).unwrap();
    let first = the_materials(&provider);
    provider.remove_by_hand(&project.notebook(), &first.id);

    project.summarize(&provider).unwrap();

    let added = materials_added(&provider);
    assert_eq!(added.len(), 2, "{added:?}");
    assert_eq!(added[1].content, first.content);
    assert_eq!(project.manifest().materials.unwrap().source_id, added[1].id);
}

#[test]
fn materials_left_by_an_interrupted_run_are_deleted_when_the_materials_are_uploaded() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    let stray = provider
        .add_source(
            &project.notebook(),
            MATERIALS,
            "# Материалы обсуждения\n\nстарые\n",
        )
        .unwrap();
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );

    project.summarize(&provider).unwrap();

    assert!(
        provider.deleted().contains(&stray),
        "{:?}",
        provider.deleted()
    );
    let live: Vec<String> = provider
        .live(&project.notebook())
        .into_iter()
        .filter(|source| source.title == MATERIALS)
        .map(|source| source.id.0)
        .collect();
    assert_eq!(
        live,
        vec![project.manifest().materials.unwrap().source_id.0]
    );
}

#[test]
fn materials_left_over_are_deleted_even_when_the_recorded_ones_are_kept() {
    let provider = Scripted::new(vec![summary_reply(), summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );
    project.summarize(&provider).unwrap();
    let kept = the_materials(&provider);
    let stray = provider
        .add_source(
            &project.notebook(),
            MATERIALS,
            "# Материалы обсуждения\n\nстарые\n",
        )
        .unwrap();

    project.summarize(&provider).unwrap();

    assert!(
        provider.deleted().contains(&stray),
        "{:?}",
        provider.deleted()
    );
    let live: Vec<SourceId> = provider
        .live(&project.notebook())
        .into_iter()
        .filter(|source| source.title == MATERIALS)
        .map(|source| source.id)
        .collect();
    assert_eq!(live, vec![kept.id]);
    assert_eq!(
        materials_added(&provider).len(),
        2,
        "the stray and the kept"
    );
}

/// The notebook of `inner`, running `alongside` once, the first time it is given a package: as
/// a summary of the same project would, while a sync runs.
struct Alongside<'a> {
    inner: &'a Scripted,
    alongside: Mutex<Option<Box<dyn FnOnce() + Send + 'a>>>,
}

impl NotebookProvider for Alongside<'_> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.inner.create_notebook(title)
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        let id = self.inner.add_source(notebook, title, content)?;
        if let Some(run) = self.alongside.lock().unwrap().take() {
            run();
        }
        Ok(id)
    }

    fn list_sources(
        &self,
        notebook: &NotebookId,
    ) -> Result<Vec<livingdocs_core::provider::SourceInfo>, ProviderError> {
        self.inner.list_sources(notebook)
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.inner.delete_source(notebook, source)
    }

    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<livingdocs_core::provider::Answer, ProviderError> {
        self.inner.ask(notebook, question, sources)
    }
}

#[test]
fn materials_recorded_by_a_summary_while_a_sync_runs_stay_recorded() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );
    write(
        &project.root,
        "CONTEXT.md",
        "# Глоссарий\n\nПакет — единица компоновки.\nМатериалы кладёт сводка.\n",
    );
    let syncing = Alongside {
        inner: &provider,
        alongside: Mutex::new(Some(Box::new(|| {
            project.summarize(&provider).unwrap();
        }))),
    };

    sync_project(&project.root, &syncing, &project.manifests, built_at()).unwrap();

    let materials = the_materials(&provider);
    assert_eq!(
        project.manifest().materials.map(|entry| entry.source_id),
        Some(materials.id)
    );
}

#[test]
fn a_question_in_the_chat_is_asked_by_the_packages_alone_even_with_materials_there() {
    let provider = Scripted::new(vec![summary_reply(), summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );
    project.summarize(&provider).unwrap();

    project.ask(&provider, "Что такое пакет?");

    let asked = provider.asked_sources();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert_eq!(sorted(asked[1].clone()), project.package_sources());
}

#[test]
fn a_sync_after_the_materials_were_uploaded_keeps_them() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );
    project.summarize(&provider).unwrap();
    let materials = the_materials(&provider);
    write(
        &project.root,
        "CONTEXT.md",
        "# Глоссарий\n\nПакет — единица компоновки.\nМатериалы кладёт сводка.\n",
    );

    project.sync(&provider);

    assert!(
        !provider.deleted().contains(&materials.id),
        "{:?}",
        provider.deleted()
    );
    assert!(
        provider
            .live(&project.notebook())
            .iter()
            .any(|source| source.id == materials.id),
    );
    assert_eq!(
        project.manifest().materials.unwrap().source_id,
        materials.id
    );
}

#[test]
fn the_summary_tells_the_materials_step_only_when_it_uploads_them() {
    let provider = Scripted::new(vec![summary_reply(), summary_reply(), summary_reply()]);
    let project = synced_project(&provider);

    let (_, without_report) = project.summarize_noting_steps(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );
    let (_, uploading) = project.summarize_noting_steps(&provider);
    let (_, same_report) = project.summarize_noting_steps(&provider);

    assert_eq!(
        without_report,
        vec![DiscussionStep::Asking, DiscussionStep::Saving]
    );
    assert_eq!(
        uploading,
        vec![
            DiscussionStep::Materials,
            DiscussionStep::Asking,
            DiscussionStep::Saving
        ]
    );
    assert_eq!(
        same_report,
        vec![DiscussionStep::Asking, DiscussionStep::Saving]
    );
}

#[test]
fn a_summary_is_the_projects_file_and_no_chat_hears_of_it() {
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
    assert!(project.root.join(SUMMARY_FILE).is_file());
    assert_eq!(project.remarks(), vec![]);
}

/// The file of a summary the notebook answered with `answer`, from its first section on.
fn saved_summary(answer: &'static str) -> String {
    let provider = Scripted::new(vec![(answer, vec![])]);
    let project = synced_project(&provider);
    project.summarize(&provider).unwrap();
    let file = fs::read_to_string(project.root.join(SUMMARY_FILE)).unwrap();
    let (_, sections) = file.split_once("+02:00\n\n").unwrap();
    sections.to_string()
}

/// The end of a live summary of 2026-12-25, its question a space in from the edge.
#[test]
fn the_notebooks_closing_question_is_left_out_of_the_summarys_file() {
    let saved = saved_summary(
        "## Что сделано\n\nСводка.\n\n## Что дальше\n\n\
         1. **Запустите заново операцию «Сверка».** Прошлый замер устарел.\n\
         2. **Проведите тестирование перед сборкой.** Нужна проверка установщика.\n\n \
         🔄 Хотите детально разобрать один из шагов дальнейших действий или перепроверить \
         конкретный модуль перед сборкой?",
    );

    assert_eq!(
        saved,
        "## Что сделано\n\nСводка.\n\n## Что дальше\n\n\
         1. **Запустите заново операцию «Сверка».** Прошлый замер устарел.\n\
         2. **Проведите тестирование перед сборкой.** Нужна проверка установщика.\n"
    );
}

#[test]
fn everything_after_the_last_step_is_left_out_up_to_the_next_section() {
    assert_eq!(
        saved_summary(
            "## Что дальше\r\n\r\n1) Сверка.\r\n\r\n---\r\n\r\nХотите продолжить?\r\n\r\n\
             Выберите шаг.\r\n\r\n## Что просили\r\n\r\nОтчёт.\r\n\r\nИ сводку."
        ),
        "## Что дальше\r\n\r\n1) Сверка.\r\n\r\n## Что просили\r\n\r\nОтчёт.\r\n\r\nИ сводку.\n"
    );
}

#[test]
fn what_belongs_to_the_steps_stays_in_the_summarys_file() {
    for kept in [
        "## Что дальше\n\n1. Сверка.\n2. Решения:\n   1. медиа;\n   2. хук.\n\n   Потом ADR.\n",
        "## Что дальше\n\n1. Решения:\n\n  - медиа;\n  - хук.\n",
        "## Что дальше\n\n1. Решения:\n\n- медиа;\n- хук.\n",
        "## Что дальше\n\n1. Сверка.\nПрошлая устарела.\n",
        "## Что дальше\n\n1. Сверка.\n\nПосле неё:\n\n2. Решения.\n",
        "## Что дальше\n\nСначала сверка.\n\nПотом решения?\n",
        "## Что дальше\n\n- Сверка.\n\nПотом решения?\n",
        "## Что просили\n\n1. Отчёт.\n\nНужен ли он?\n",
    ] {
        assert_eq!(saved_summary(kept), kept);
    }
}

#[test]
fn a_subsection_after_the_last_step_stays_in_the_summarys_file() {
    for kept in [
        "## Что дальше\n\n1. Сверка.\n2. Решения.\n\n### Что решить\n\n- Нужна ли оплата картой.\n",
        "## Что дальше\n\n1. Сверка.\n\n#### Что решить\n\n- Оплата.\n\n## Что просили\n\nОтчёт.\n",
        "## Что дальше\n\n1. Сверка.\n\n### Риски\n\n- Сроки.\n\nИх два.\n\n### Что решить\n\n- Оплата.\n",
        "## Что дальше\n\n1. Сверка.\n\n### Что решить\n\nОплату картой.\n\nНужна ли доставка?\n",
        "## Что дальше\n\n1. Сверка.\n\n### Что решить\n\n> Нужна оплата картой.\n\nСрок не назван.\n",
        "## Что дальше\n\n1. Сверка.\n\n   ### Как сверять\n\n   Кнопкой.\n\n- Долго.\n",
        "## Что дальше\n\n1. Сверка.\n\n ### Что решить\n\n- Оплата.\n",
        "## Что дальше\n\n1. Сверка.\n\n ## Что просили\n\n- Отчёт.\n\nИ сводку.\n",
        "## Что дальше\n\n 1. Сверка.\n\n### Что решить\n\n- Оплата.\n\n  Картой или наличными.\n",
    ] {
        assert_eq!(saved_summary(kept), kept);
    }
}

#[test]
fn a_code_block_after_a_step_stays_and_its_lines_are_no_headings_steps_or_bullets() {
    for kept in [
        "## Что дальше\n\n1. Запустите:\n\n```bash\n# собрать\n\ncargo build\n```\n\n2. Проверьте.\n",
        "## Что дальше\n\n1. Запустите:\n\n~~~\n## Что дальше\n```\n1. cargo build\n~~~\n",
        "## Что дальше\n\n1. Сверка.\n\n### Команды\n\nСборка:\n\n```\n- cargo build\n```\n\nИ проверка.\n",
        "## Что дальше\n\n1. Запустите:\n\n```bash\n# собрать\n\ncargo build\n",
    ] {
        assert_eq!(saved_summary(kept), kept);
    }
    assert_eq!(
        saved_summary(
            "## Что дальше\n\n1. Запустите:\n\n```bash\n# собрать\ncargo build\n```\n\n\
             Хотите продолжить?\n\n## Что просили\n\nОтчёт.\n"
        ),
        "## Что дальше\n\n1. Запустите:\n\n```bash\n# собрать\ncargo build\n```\n\n\
         ## Что просили\n\nОтчёт.\n"
    );
}

#[test]
fn the_notebooks_closing_words_are_left_out_around_a_subsection_too() {
    for (answer, saved) in [
        (
            "## Что дальше\n\n1. Сверка.\n\n### Что решить\n\n- Оплата:\n  - картой;\n\n  - сразу.\n\n \
             🔄 Хотите разобрать один из шагов?\n\nВыберите шаг.\n\n## Что просили\n\nОтчёт.\n",
            "## Что дальше\n\n1. Сверка.\n\n### Что решить\n\n- Оплата:\n  - картой;\n\n  - сразу.\n\n\
             ## Что просили\n\nОтчёт.\n",
        ),
        (
            "## Что дальше\n\n1. Сверка.\n\nХотите продолжить?\n\n### Что решить\n\n- Оплата.\n",
            "## Что дальше\n\n1. Сверка.\n\n### Что решить\n\n- Оплата.\n",
        ),
        (
            "## Что дальше\n\n1. Сверка.\n\n### Что решить\n\n1. Оплата.\n\nХотите продолжить?\n",
            "## Что дальше\n\n1. Сверка.\n\n### Что решить\n\n1. Оплата.\n",
        ),
        (
            "## Что дальше\n\n1. Сверка.\n\n   ### Как сверять\n\n   Кнопкой.\n\nХотите продолжить?\n",
            "## Что дальше\n\n1. Сверка.\n\n   ### Как сверять\n\n   Кнопкой.\n",
        ),
    ] {
        assert_eq!(saved_summary(answer), saved);
    }
}

#[test]
fn the_summary_asks_to_end_with_the_last_step() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);

    assert_contains(
        &project.summary_question(&provider),
        "Закончи последним шагом: без вопросов и предложений после списка.",
    );
}

const REPORT_MD: &str = "docs/mismatches/2026-11-08-0346.md";
/// The report's Markdown file as people read it, the first mismatch's text broken over lines 9
/// and 10.
const REPORT_MD_TEXT: &str = "# Отчёт о несоответствиях\n\n- Запуск: 2026-11-08 03:46 +02:00\n\n\
                              ## Документация заказчика ↔ техническая документация\n\n\
                              ### 1. Требование без реализации\n\nREQ-001 не описан\n\
                              в решениях [1].\n";
const REPORT_QUOTE: &str = "REQ-001 не описан в решениях";

/// A summary leaning on the glossary [1] and on the report in the discussion materials [2].
fn summary_on_the_report_reply() -> Reply {
    (
        "## Что расходится\n\nREQ-001 не описан в решениях [2]. Обсуждение хранит приложение [1].\n",
        vec![(1, GLOSSARY, KEPT_BY_APP), (2, MATERIALS, REPORT_QUOTE)],
    )
}

impl Project {
    /// The report of `report()` saved as the analysis saves it, its Markdown file holding
    /// `markdown`.
    fn save_report(&self, markdown: &str) {
        write(
            &self.root,
            REPORT_JSON,
            &report("2026-11-08T03:46:00+02:00"),
        );
        write(&self.root, REPORT_MD, markdown);
    }
}

fn report_citation(lines: Option<CitedLineSpan>) -> Citation {
    Citation {
        number: 2,
        package: None,
        kind: None,
        commit: None,
        built_at: None,
        cited_text: REPORT_QUOTE.into(),
        page: None,
        report: Some(CitedReport {
            path: REPORT_MD.into(),
            lines,
        }),
    }
}

#[test]
fn a_summary_footnote_on_the_materials_leads_to_the_lines_of_the_report_file() {
    let provider = Scripted::new(vec![summary_on_the_report_reply()]);
    let project = synced_project(&provider);
    project.save_report(REPORT_MD_TEXT);

    let summary = project.summarize(&provider).unwrap();

    let cited = &summary.answer.citations;
    assert_eq!(cited.len(), 2, "{cited:?}");
    assert_eq!(cited[0].package.as_deref(), Some(GLOSSARY));
    assert_eq!(cited[0].kind, Some(PackageKind::Docs));
    assert_eq!(cited[0].report, None);
    assert_eq!(
        cited[1],
        report_citation(Some(CitedLineSpan { from: 9, to: 10 }))
    );
}

#[test]
fn a_quote_the_report_file_does_not_hold_leaves_a_footnote_on_the_report_without_lines() {
    let provider = Scripted::new(vec![
        summary_on_the_report_reply(),
        summary_on_the_report_reply(),
    ]);
    let project = synced_project(&provider);
    project.save_report("# Отчёт о несоответствиях\n\nНесоответствий нет.\n");

    let changed = project.summarize(&provider).unwrap();
    fs::remove_file(project.root.join(REPORT_MD)).unwrap();
    let gone = project.summarize(&provider).unwrap();

    assert_eq!(changed.answer.citations[1], report_citation(None));
    assert_eq!(gone.answer.citations[1], report_citation(None));
}

#[test]
fn a_footnote_on_the_report_keeps_its_file_and_lines_in_json_and_one_on_a_package_has_none() {
    let provider = Scripted::new(vec![summary_on_the_report_reply()]);
    let project = synced_project(&provider);
    project.save_report(REPORT_MD_TEXT);

    let cited = project.summarize(&provider).unwrap().answer.citations;

    assert_eq!(
        serde_json::to_value(&cited[1]).unwrap()["report"],
        serde_json::json!({ "path": REPORT_MD, "lines": { "from": 9, "to": 10 } })
    );
    let on_a_package = serde_json::to_value(&cited[0]).unwrap();
    assert!(on_a_package.get("report").is_none(), "{on_a_package}");
    let kept_before: Citation = serde_json::from_value(serde_json::json!({
        "number": 1, "package": GLOSSARY, "kind": "docs", "commit": null, "built_at": null,
        "cited_text": KEPT_BY_APP, "page": null
    }))
    .unwrap();
    assert_eq!(kept_before.report, None);
}

#[test]
fn a_summary_the_notebook_did_not_answer_leaves_no_file() {
    let provider = Scripted::failing();
    let project = synced_project(&provider);

    let error = project.summarize(&provider).unwrap_err();

    assert!(
        matches!(error, SyncError::Provider(ProviderError::Network(_))),
        "{error:?}"
    );
    assert!(!project.root.join("docs/summaries").exists());
}

#[test]
fn a_summary_stopped_by_the_person_is_told_cancelled_and_leaves_no_file() {
    let provider = Scripted::cancelled();
    let project = synced_project(&provider);

    let error = project.summarize(&provider).unwrap_err();

    assert!(
        matches!(
            error,
            SyncError::Provider(ProviderError::Cancelled { started: None })
        ),
        "{error:?}"
    );
    assert!(!project.root.join("docs/summaries").exists());
}

#[test]
fn a_summary_before_any_sync_asks_to_sync_first_and_sends_nothing() {
    let provider = Scripted::new(vec![]);
    let project = project();
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );

    let error = project.summarize(&provider).unwrap_err();

    assert!(matches!(error, SyncError::NotSynced), "{error:?}");
    assert!(provider.asked().is_empty(), "{:?}", provider.asked());
    assert_eq!(provider.added(), vec![]);
}

#[test]
fn a_damaged_record_of_chats_does_not_stop_the_summary() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    let dir = project
        .root
        .parent()
        .unwrap()
        .join("data")
        .join("discussions");
    let file = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    fs::write(&file, "{ \"remarks\": [").unwrap();

    let summary = project.summarize(&provider).unwrap();

    assert_eq!(summary.path, SUMMARY_FILE);
}

#[test]
fn an_unreadable_report_stops_the_summary_naming_its_file_before_sending_anything() {
    let provider = Scripted::new(vec![]);
    let project = synced_project(&provider);
    write(&project.root, REPORT_JSON, "{ обрыв");
    let added_by_sync = provider.added().len();

    let error = project.summarize(&provider).unwrap_err();

    assert!(
        matches!(error, SyncError::ReportUnreadable { ref path, .. } if path == REPORT_JSON),
        "{error:?}"
    );
    assert!(provider.asked().is_empty(), "{:?}", provider.asked());
    assert_eq!(provider.added().len(), added_by_sync);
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
             изменениях — дождитесь «Знания актуальны» в шапке чата и повторите"
                .to_string()
        ]
    );
}

#[test]
fn a_document_drafted_after_a_summary_hears_nothing_of_it() {
    let provider = Scripted::new(vec![
        summary_reply(),
        ("# Решение\n## Итог\n", vec![]),
        ("Итог.", vec![]),
    ]);
    let project = synced_project(&provider);
    project.summarize(&provider).unwrap();

    project.draft(&provider);

    let materials = the_materials(&provider).content;
    assert_contains(&materials, "Обсуждения ещё не было.");
    assert!(!materials.contains("Сводка"), "{materials}");
}

/// The one source of the materials now holds the discussion: the report goes, and the summary
/// after the draft uploads it again.
#[test]
fn a_document_drafted_after_a_summary_with_a_report_replaces_the_report_in_the_materials() {
    let provider = Scripted::new(vec![
        summary_reply(),
        ("# Решение\n## Итог\n", vec![]),
        ("Итог.", vec![]),
    ]);
    let project = synced_project(&provider);
    write(
        &project.root,
        REPORT_JSON,
        &report("2026-11-08T03:46:00+02:00"),
    );
    project.summarize(&provider).unwrap();
    let report_materials = the_materials(&provider);

    project.draft(&provider);

    let added = materials_added(&provider);
    assert_eq!(added.len(), 2, "{added:?}");
    let discussion_materials = &added[1];
    assert_contains(&discussion_materials.content, "Обсуждения ещё не было.");
    assert!(
        !discussion_materials
            .content
            .contains("Последний отчёт о несоответствиях"),
        "{}",
        discussion_materials.content
    );
    assert_eq!(provider.deleted(), vec![report_materials.id]);
    let mut expected = project.package_sources();
    expected.push(discussion_materials.id.0.clone());
    expected.sort();
    let asked = provider.asked_sources();
    assert_eq!(asked.len(), 3, "{asked:?}");
    for sources in &asked[1..] {
        assert_eq!(sorted(sources.clone()), expected);
    }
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
             изменениях — дождитесь «Знания актуальны» в шапке чата и повторите"
                .to_string()
        ]
    );
}

/// The chat the project's discussion goes on in: the first one, made before anything is asked.
fn first_chat(root: &std::path::Path, data: &std::path::Path) -> String {
    livingdocs_core::discussion::create_chat(
        root,
        &FileDiscussionStore::new(data.join("discussions")),
        chrono::DateTime::parse_from_rfc3339("2026-11-27T11:00:00+02:00").unwrap(),
    )
    .unwrap()
    .id
}

const SUMMARY_FILE: &str = "docs/summaries/2026-11-27-1200.md";

impl Project {
    /// The remarks of the chat as the window reads them.
    fn remarks(&self) -> Vec<Remark> {
        read_discussion(&self.root, &self.discussions.chat(&self.chat))
            .unwrap()
            .remarks
    }
}

#[test]
fn the_summary_is_saved_in_docs_summaries_named_like_a_report() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);

    let summary = project.summarize(&provider).unwrap();

    assert_eq!(summary.path, SUMMARY_FILE);
    let saved = fs::read_to_string(project.root.join(SUMMARY_FILE)).unwrap();
    assert!(saved.starts_with("# Сводка проекта\n"), "{saved}");
    assert_contains(&saved, "2026-11-27 12:00 +02:00");
    assert_contains(&saved, "## Что просили\n\nДокумент по итогам обсуждения.");
    assert!(!saved.contains("[1]"), "{saved}");
}

#[test]
fn a_second_summary_of_the_same_minute_gets_a_name_of_its_own() {
    let provider = Scripted::new(vec![summary_reply(), summary_reply()]);
    let project = synced_project(&provider);

    project.summarize(&provider).unwrap();
    let second = project.summarize(&provider).unwrap();

    assert_eq!(second.path, "docs/summaries/2026-11-27-1200-2.md");
    assert!(project.root.join(SUMMARY_FILE).is_file());
}

#[test]
fn a_summary_that_cannot_be_saved_fails_saying_so() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    write(
        &project.root,
        "docs/summaries",
        "a file in place of the folder",
    );

    let error = project.summarize(&provider).unwrap_err();

    assert!(matches!(error, SyncError::SummaryNotSaved(_)), "{error:?}");
    assert!(
        error.to_string().starts_with("Сводка не сохранена: "),
        "{error}"
    );
}

#[test]
fn saved_summaries_are_not_sent_to_the_notebook_with_the_packages() {
    let provider = Scripted::new(vec![summary_reply()]);
    let project = synced_project(&provider);
    project.summarize(&provider).unwrap();

    project.sync(&provider);

    for added in provider.added() {
        assert!(
            !added.content.contains("# Сводка проекта"),
            "{}: {}",
            added.title,
            added.content
        );
    }
}
