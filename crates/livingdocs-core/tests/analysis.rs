mod common;

use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use common::{built_at, commit_all, git, init_repo, pdf_fixture, write};
use livingdocs_core::analysis::{
    AnalysisError, AnalysisStep, Item, Layer, MismatchKind, MismatchReport, PairState, Place,
    SavedReport, SyncWarning, analyze_project,
};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::mismatches::mismatches_of;
use livingdocs_core::provider::{
    Answer, CreationStage, NotebookId, NotebookProvider, ProviderError, Reference, SourceId,
    SourceInfo,
};
use livingdocs_core::report_files::latest_report;
use livingdocs_core::sync::SyncError;
use serde_json::json;

const CLIENT: &str = "Документация заказчика";
const GLOSSARY: &str = "Глоссарий домена";
const CODE: &str = "Код: src";
const OUTSIDE: &str = "источник вне проекта";

/// What the stub answers a question with: text and `(number, package title, cited text)`
/// references, or a provider failure.
enum Reply {
    Text(&'static str, Vec<(u32, &'static str, &'static str)>),
    Fail(ProviderError),
}

fn text(answer: &'static str, references: Vec<(u32, &'static str, &'static str)>) -> Reply {
    Reply::Text(answer, references)
}

/// One question as the stub got it: the titles of the sources it was narrowed to, and how many
/// notebook writes had happened by then.
#[derive(Debug, Clone)]
struct Asked {
    question: String,
    sources: BTreeSet<String>,
    writes_before: usize,
}

/// The fake notebook, synced for real, answering questions with prepared replies in order.
struct Scripted {
    fake: FakeProvider,
    replies: Mutex<VecDeque<Reply>>,
    asked: Mutex<Vec<Asked>>,
}

impl Scripted {
    fn new(replies: Vec<Reply>) -> Self {
        Self {
            fake: FakeProvider::new(),
            replies: Mutex::new(replies.into()),
            asked: Mutex::new(Vec::new()),
        }
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    fn titles(&self, notebook: &NotebookId) -> Vec<SourceInfo> {
        self.fake.list_sources(notebook).unwrap()
    }
}

impl NotebookProvider for Scripted {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        self.fake.create_notebook(title)
    }

    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        self.fake.add_source(notebook, title, content)
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        self.fake.list_sources(notebook)
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        self.fake.delete_source(notebook, source)
    }

    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        let known = self.titles(notebook);
        self.asked.lock().unwrap().push(Asked {
            question: question.to_string(),
            sources: known
                .iter()
                .filter(|source| sources.contains(&source.id))
                .map(|source| source.title.clone())
                .collect(),
            writes_before: self.fake.writes().len(),
        });
        let reply = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("asked more questions than replies were prepared");
        let (answer, references) = match reply {
            Reply::Fail(error) => return Err(error),
            Reply::Text(answer, references) => (answer, references),
        };
        let source_of = |title: &str| {
            known
                .iter()
                .find(|source| source.title == title)
                .map(|source| source.id.clone())
                .unwrap_or_else(|| SourceId(format!("{title}-id")))
        };
        Ok(Answer {
            text: answer.to_string(),
            references: references
                .into_iter()
                .map(|(number, title, cited)| Reference {
                    number,
                    source_id: source_of(title),
                    cited_text: cited.to_string(),
                })
                .collect(),
        })
    }
}

fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    fs::create_dir(&root).unwrap();
    write(
        &root,
        "CONTEXT.md",
        "# Глоссарий\n\nПакет — единица компоновки.\nОтчёт живёт только в окне.\n",
    );
    write(
        &root,
        "src/report.rs",
        "pub fn show(report: &str) {\n    println!(\"{report}\");\n}\n",
    );
    write(
        &root,
        "docs/journal/2026-11-14/session.md",
        "# Сессия\n\nОтчёт решили хранить в окне.\n",
    );
    (dir, root)
}

fn with_client_docs(root: &std::path::Path) {
    write(
        root,
        "docs/client/F-001.md",
        "# F-001: Анализ несоответствий\n\nREQ-001. Отчёт сохраняется в docs/mismatches.\nREQ-002. Отчёт показывает точные строки.\n",
    );
}

fn store() -> (tempfile::TempDir, FileManifestStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(dir.path().join("manifests"));
    (dir, store)
}

fn clean() -> Reply {
    text("Несоответствий нет", vec![])
}

fn analyze(root: &std::path::Path, provider: &Scripted) -> Result<MismatchReport, AnalysisError> {
    let (_app, store) = store();
    analyze_project(root, provider, &store, built_at(), &mut |_| {}).map(|saved| saved.report)
}

/// Every step the callback got, with how many questions had been asked by then.
fn analyze_noting_steps(
    root: &std::path::Path,
    provider: &Scripted,
) -> (Result<SavedReport, AnalysisError>, Vec<(String, usize)>) {
    let (_app, store) = store();
    let mut steps = Vec::new();
    let result = analyze_project(root, provider, &store, built_at(), &mut |step| {
        steps.push((step.to_string(), provider.asked().len()))
    });
    (result, steps)
}

fn step(words: &str, asked_before: usize) -> (String, usize) {
    (words.to_string(), asked_before)
}

fn titles(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn project_is_synced_before_the_first_question() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![clean(), clean(), clean()]);

    analyze(&root, &provider).unwrap();

    let asked = provider.asked();
    let writes = provider.fake.writes().len();
    assert!(writes > 0, "nothing was synced");
    assert_eq!(
        asked[0].writes_before, writes,
        "a question came before the sync ended"
    );
}

#[test]
fn three_questions_go_in_order_each_with_only_the_sources_of_its_pair() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![clean(), clean(), clean()]);

    let report = analyze(&root, &provider).unwrap();

    let sources: Vec<BTreeSet<String>> = provider.asked().into_iter().map(|a| a.sources).collect();
    assert_eq!(
        sources,
        vec![
            titles(&[CLIENT, GLOSSARY]),
            titles(&[CLIENT, CODE]),
            titles(&[GLOSSARY, CODE]),
        ]
    );
    let pairs: Vec<(Layer, Layer)> = report.pairs.iter().map(|p| (p.left, p.right)).collect();
    assert_eq!(
        pairs,
        vec![
            (Layer::Client, Layer::TechDocs),
            (Layer::Client, Layer::Code),
            (Layer::TechDocs, Layer::Code),
        ]
    );
}

#[test]
fn every_question_asks_for_a_numbered_list_and_the_exact_clean_answer() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![clean(), clean(), clean()]);

    analyze(&root, &provider).unwrap();

    for asked in provider.asked() {
        assert!(
            asked.question.contains("нумерованным списком"),
            "{}",
            asked.question
        );
        assert!(
            asked.question.contains("«Несоответствий нет»"),
            "{}",
            asked.question
        );
        assert!(
            asked.question.contains("ошибки в коде"),
            "{}",
            asked.question
        );
    }
}

#[test]
fn every_question_asks_for_russian_quotes_as_they_are_and_the_list_alone() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![clean(), clean(), clean()]);

    analyze(&root, &provider).unwrap();

    for asked in provider.asked() {
        for asks in [
            "на русском",
            "дословно и без перевода",
            "без вступления и заключения",
        ] {
            assert!(asked.question.contains(asks), "{}", asked.question);
        }
    }
}

#[test]
fn pairs_without_client_docs_are_not_asked_and_marked_not_checked() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![clean()]);

    let report = analyze(&root, &provider).unwrap();

    let sources: Vec<BTreeSet<String>> = provider.asked().into_iter().map(|a| a.sources).collect();
    assert_eq!(sources, vec![titles(&[GLOSSARY, CODE])]);
    let states: Vec<&PairState> = report.pairs.iter().map(|p| &p.state).collect();
    assert_eq!(
        states,
        vec![
            &PairState::NotChecked {
                missing: Layer::Client
            },
            &PairState::NotChecked {
                missing: Layer::Client
            },
            &PairState::NoMismatches,
        ]
    );
}

#[test]
fn steps_reach_the_callback_in_order_each_before_it_runs() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![clean(), clean(), clean()]);

    let (result, steps) = analyze_noting_steps(&root, &provider);

    result.unwrap();
    assert_eq!(
        steps,
        [
            step("синхронизация", 0),
            step(
                "вопрос 1 из 3: документация заказчика ↔ техническая документация",
                0
            ),
            step("вопрос 2 из 3: документация заказчика ↔ код", 1),
            step("вопрос 3 из 3: техническая документация ↔ код", 2),
            step("точные строки", 3),
            step("запись отчёта", 3),
        ]
    );
}

#[test]
fn questions_are_counted_among_the_pairs_really_asked() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![clean()]);

    let (result, steps) = analyze_noting_steps(&root, &provider);

    result.unwrap();
    assert_eq!(
        steps,
        [
            step("синхронизация", 0),
            step("вопрос 1 из 1: техническая документация ↔ код", 0),
            step("точные строки", 1),
            step("запись отчёта", 1),
        ]
    );
}

#[test]
fn analysis_steps_fold_into_the_three_stages_of_creation() {
    let asking = AnalysisStep::Asking {
        number: 2,
        of: 3,
        left: Layer::Client,
        right: Layer::Code,
    };

    assert_eq!(
        [
            AnalysisStep::Syncing,
            asking,
            AnalysisStep::Placing,
            AnalysisStep::Writing
        ]
        .map(|step| step.stage()),
        [
            CreationStage::Sending,
            CreationStage::Generating,
            CreationStage::Saving,
            CreationStage::Saving
        ]
    );
}

#[test]
fn failed_sync_names_the_sync_as_the_step_the_analysis_stopped_at() {
    let (project, _root) = project();
    let gone = project.path().join("нет такой папки");
    let provider = Scripted::new(vec![]);

    let error = analyze(&gone, &provider).unwrap_err();

    assert_eq!(error.step, AnalysisStep::Syncing);
    assert!(
        error
            .to_string()
            .starts_with("Анализ остановился на шаге «синхронизация»: Папка проекта не найдена: "),
        "{error}"
    );
}

#[test]
fn provider_failure_on_the_second_question_fails_the_analysis_with_its_step_and_reason() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![clean(), Reply::Fail(ProviderError::RateLimited)]);

    let error = analyze(&root, &provider).unwrap_err();

    assert_eq!(
        error.step,
        AnalysisStep::Asking {
            number: 2,
            of: 3,
            left: Layer::Client,
            right: Layer::Code
        }
    );
    assert_eq!(
        error.to_string(),
        "Анализ остановился на шаге «вопрос 2 из 3: документация заказчика ↔ код»: Блокнот недоступен: лимит Gemini Notebook исчерпан. Попробуйте снова через несколько часов"
    );
    assert_eq!(
        provider.asked().len(),
        2,
        "the third question was still asked"
    );
}

fn items(report: &MismatchReport, pair: usize) -> Vec<Item> {
    match &report.pairs[pair].state {
        PairState::Checked { items } => items.clone(),
        other => panic!("pair {pair} has no items: {other:?}"),
    }
}

fn place(
    layer: Layer,
    package: &str,
    path: &str,
    lines: (usize, usize),
    cited: &str,
    footnotes: &[u32],
) -> Place {
    Place {
        layer,
        package: package.into(),
        path: path.into(),
        line_from: lines.0,
        line_to: lines.1,
        page: None,
        cited_text: cited.into(),
        footnotes: footnotes.to_vec(),
    }
}

const REQ_SAVED: &str = "Отчёт сохраняется в docs/mismatches.";
const ONLY_IN_WINDOW: &str = "Отчёт живёт только в окне.";
const BOTH_REQUIREMENTS: &str =
    "REQ-001. Отчёт сохраняется в docs/mismatches. REQ-002. Отчёт показывает точные строки.";

#[test]
fn numbered_answer_becomes_items_with_exact_lines_of_both_sides() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![
        text(
            "Найдены несоответствия:\n\
             1. **Требование без реализации**: заказчик просит сохранять отчёт [1], а глоссарий \
             держит его только в окне [2].\n\
             2. Слои говорят разное — заказчик просит точные строки [3].\n",
            vec![
                (1, CLIENT, REQ_SAVED),
                (2, GLOSSARY, ONLY_IN_WINDOW),
                (3, CLIENT, BOTH_REQUIREMENTS),
            ],
        ),
        clean(),
        clean(),
    ]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 0);
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(items[0].number, 1);
    assert_eq!(items[0].kind, Some(MismatchKind::Unimplemented));
    assert_eq!(
        items[0].text,
        "**Требование без реализации**: заказчик просит сохранять отчёт [1], а глоссарий держит \
         его только в окне [2]."
    );
    assert_eq!(
        items[0].places,
        vec![
            place(
                Layer::Client,
                CLIENT,
                "docs/client/F-001.md",
                (3, 3),
                REQ_SAVED,
                &[1]
            ),
            place(
                Layer::TechDocs,
                GLOSSARY,
                "CONTEXT.md",
                (4, 4),
                ONLY_IN_WINDOW,
                &[2]
            ),
        ]
    );
    assert_eq!(items[1].number, 2);
    assert_eq!(items[1].kind, Some(MismatchKind::Contradiction));
    assert_eq!(
        items[1].places,
        vec![place(
            Layer::Client,
            CLIENT,
            "docs/client/F-001.md",
            (3, 4),
            BOTH_REQUIREMENTS,
            &[3]
        )]
    );
}

#[test]
fn items_numbered_in_bold_or_with_the_text_on_the_next_line_are_still_cut_apart() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "**1.** Требование без реализации: отчёт живёт только в окне [1].\n\
         **2)** Реализация без требования: код печатает отчёт.\n\
         3.\n\
         Слои говорят разное: глоссарий и код [1].",
        vec![(1, GLOSSARY, ONLY_IN_WINDOW)],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    let kinds: Vec<Option<MismatchKind>> = items.iter().map(|item| item.kind).collect();
    assert_eq!(
        kinds,
        vec![
            Some(MismatchKind::Unimplemented),
            Some(MismatchKind::Unrequested),
            Some(MismatchKind::Contradiction),
        ]
    );
    assert_eq!(items[2].text, "Слои говорят разное: глоссарий и код [1].");
}

const PRINTS: &str = "println!(\"{report}\");";

#[test]
fn closing_paragraph_after_the_list_is_not_part_of_the_last_item() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "1. Требование без реализации: отчёт живёт только в окне [1].\n\
         2. Реализация без требования: код печатает отчёт [2].\n\
         \n\
         Итого: глоссарий и код расходятся в двух местах [1][2].",
        vec![(1, GLOSSARY, ONLY_IN_WINDOW), (2, CODE, PRINTS)],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(
        items[1].text,
        "Реализация без требования: код печатает отчёт [2]."
    );
    assert_eq!(
        items[1].places,
        vec![place(
            Layer::Code,
            CODE,
            "src/report.rs",
            (2, 2),
            PRINTS,
            &[2]
        )]
    );
}

#[test]
fn nested_list_and_indented_continuation_stay_in_their_item() {
    let (_project, root) = project();
    let first = concat!(
        "Требование без реализации: отчёт нигде не сохраняется.\n",
        "   1. Глоссарий: «Отчёт живёт только в окне.» [1]\n",
        "   2. Код: только печатает отчёт [2].\n",
        "\n",
        "   Ни один слой не пишет его в docs/mismatches."
    );
    let provider = Scripted::new(vec![text(
        concat!(
            "1. Требование без реализации: отчёт нигде не сохраняется.\n",
            "   1. Глоссарий: «Отчёт живёт только в окне.» [1]\n",
            "   2. Код: только печатает отчёт [2].\n",
            "\n",
            "   Ни один слой не пишет его в docs/mismatches.\n",
            "2. Реализация без требования: код печатает отчёт."
        ),
        vec![(1, GLOSSARY, ONLY_IN_WINDOW), (2, CODE, PRINTS)],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(items[0].text, first);
    assert_eq!(
        items[0].places,
        vec![
            place(
                Layer::TechDocs,
                GLOSSARY,
                "CONTEXT.md",
                (4, 4),
                ONLY_IN_WINDOW,
                &[1]
            ),
            place(Layer::Code, CODE, "src/report.rs", (2, 2), PRINTS, &[2]),
        ]
    );
    assert_eq!(items[1].number, 2);
    assert_eq!(items[1].kind, Some(MismatchKind::Unrequested));
}

#[test]
fn lists_restarted_under_subheadings_continue_the_numbering() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "**Термины**\n\
         \n\
         1. Требование без реализации: отчёт живёт только в окне [1].\n\
         2. Слои говорят разное: глоссарий и журнал.\n\
         \n\
         **Код**\n\
         \n\
         1. Реализация без требования: код печатает отчёт [2].\n\
         2. Слои говорят разное: код не сохраняет отчёт.",
        vec![(1, GLOSSARY, ONLY_IN_WINDOW), (2, CODE, PRINTS)],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    let numbers: Vec<u32> = items.iter().map(|item| item.number).collect();
    assert_eq!(numbers, vec![1, 2, 3, 4], "{items:?}");
    let kinds: Vec<Option<MismatchKind>> = items.iter().map(|item| item.kind).collect();
    assert_eq!(
        kinds,
        vec![
            Some(MismatchKind::Unimplemented),
            Some(MismatchKind::Contradiction),
            Some(MismatchKind::Unrequested),
            Some(MismatchKind::Contradiction),
        ]
    );
    assert_eq!(items[1].text, "Слои говорят разное: глоссарий и журнал.");
    assert_eq!(
        items[2].places,
        vec![place(
            Layer::Code,
            CODE,
            "src/report.rs",
            (2, 2),
            PRINTS,
            &[2]
        )]
    );
}

#[test]
fn unindented_bullets_after_a_blank_line_stay_in_their_item() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "1. Слои говорят разное: где живёт отчёт.\n\
         \n\
         * Глоссарий: «Отчёт живёт только в окне.» [1]\n\
         * Код: печатает отчёт [2].\n\
         \n\
         2. Реализация без требования: код печатает отчёт.",
        vec![(1, GLOSSARY, ONLY_IN_WINDOW), (2, CODE, PRINTS)],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    assert_eq!(items.len(), 2, "{items:?}");
    assert_eq!(
        items[0].places,
        vec![
            place(
                Layer::TechDocs,
                GLOSSARY,
                "CONTEXT.md",
                (4, 4),
                ONLY_IN_WINDOW,
                &[1]
            ),
            place(Layer::Code, CODE, "src/report.rs", (2, 2), PRINTS, &[2]),
        ]
    );
}

#[test]
fn next_number_indented_by_a_space_is_still_the_next_item() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "1. Требование без реализации: отчёт живёт только в окне.\n \
         2. Реализация без требования: код печатает отчёт.",
        vec![],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let kinds: Vec<Option<MismatchKind>> = items(&report, 2).iter().map(|item| item.kind).collect();
    assert_eq!(
        kinds,
        vec![
            Some(MismatchKind::Unimplemented),
            Some(MismatchKind::Unrequested)
        ]
    );
}

#[test]
fn list_restarted_right_under_a_heading_continues_the_numbering() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "### Термины\n\
         1. Требование без реализации: отчёт живёт только в окне [1].\n\
         2. Слои говорят разное: глоссарий и журнал.\n\
         ### Код\n\
         1. Реализация без требования: код печатает отчёт [2].\n\
         2. Слои говорят разное: код не сохраняет отчёт.",
        vec![(1, GLOSSARY, ONLY_IN_WINDOW), (2, CODE, PRINTS)],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    let numbers: Vec<u32> = items.iter().map(|item| item.number).collect();
    assert_eq!(numbers, vec![1, 2, 3, 4], "{items:?}");
    assert_eq!(items[1].text, "Слои говорят разное: глоссарий и журнал.");
    assert_eq!(
        items[2].places,
        vec![place(
            Layer::Code,
            CODE,
            "src/report.rs",
            (2, 2),
            PRINTS,
            &[2]
        )]
    );
}

#[test]
fn bare_number_with_its_text_after_a_blank_line_keeps_the_text() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "1.\n\
         \n\
         Требование без реализации: отчёт живёт только в окне [1].",
        vec![(1, GLOSSARY, ONLY_IN_WINDOW)],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(
        items[0].text,
        "Требование без реализации: отчёт живёт только в окне [1]."
    );
    assert_eq!(items[0].kind, Some(MismatchKind::Unimplemented));
    assert_eq!(
        items[0].places,
        vec![place(
            Layer::TechDocs,
            GLOSSARY,
            "CONTEXT.md",
            (4, 4),
            ONLY_IN_WINDOW,
            &[1]
        )]
    );
}

#[test]
fn label_outside_the_known_kinds_leaves_the_kind_undetermined() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "1. Странность: код печатает отчёт [1].",
        vec![(1, CODE, "println!(\"{report}\");")],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    assert_eq!(items[0].kind, None);
    assert_eq!(
        items[0].places,
        vec![place(
            Layer::Code,
            CODE,
            "src/report.rs",
            (2, 2),
            "println!(\"{report}\");",
            &[1]
        )]
    );
}

#[test]
fn footnotes_that_cannot_be_tied_to_a_file_leave_the_item_without_exact_lines() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "1. Реализация без требования: код печатает отчёт [1][2], как сказано выше [9].",
        vec![
            (1, OUTSIDE, "println!(\"{report}\");"),
            (2, GLOSSARY, "Этой строки в файле нет."),
        ],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].kind, Some(MismatchKind::Unrequested));
    assert_eq!(items[0].places, vec![]);
}

/// Well over what a small project's analysis takes; far below walking four billion numbers.
const ANALYSIS_TAKES_LESS_THAN: std::time::Duration = std::time::Duration::from_secs(10);

#[test]
fn footnote_range_reaching_far_past_the_references_does_not_stall_the_analysis() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "1. Требование без реализации: отчёт живёт только в окне [1-4000000000].",
        vec![(1, GLOSSARY, ONLY_IN_WINDOW)],
    )]);
    let (finished, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let report = analyze(&root, &provider);
        let _ = finished.send(report.map(|report| items(&report, 2)[0].places.clone()));
    });

    let places = done
        .recv_timeout(ANALYSIS_TAKES_LESS_THAN)
        .expect("the analysis stalled on a footnote range from the answer")
        .unwrap();

    assert_eq!(
        places,
        vec![place(
            Layer::TechDocs,
            GLOSSARY,
            "CONTEXT.md",
            (4, 4),
            ONLY_IN_WINDOW,
            &[1]
        )]
    );
}

#[test]
fn answer_without_a_list_is_one_item_with_all_its_footnotes() {
    let (_project, root) = project();
    let answer = "Глоссарий держит отчёт в окне [1], а код его просто печатает [2].";
    let provider = Scripted::new(vec![text(
        answer,
        vec![
            (1, GLOSSARY, ONLY_IN_WINDOW),
            (2, CODE, "println!(\"{report}\");"),
        ],
    )]);

    let report = analyze(&root, &provider).unwrap();

    let items = items(&report, 2);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].number, 1);
    assert_eq!(items[0].kind, None);
    assert_eq!(items[0].text, answer);
    assert_eq!(
        items[0].places,
        vec![
            place(
                Layer::TechDocs,
                GLOSSARY,
                "CONTEXT.md",
                (4, 4),
                ONLY_IN_WINDOW,
                &[1]
            ),
            place(
                Layer::Code,
                CODE,
                "src/report.rs",
                (2, 2),
                "println!(\"{report}\");",
                &[2]
            ),
        ]
    );
}

#[test]
fn place_cited_by_two_footnotes_is_one_place_with_both_numbers() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "1. Требование без реализации: отчёт живёт только в окне [1], код его печатает [2], \
         а сохранять его негде [3].",
        vec![
            (1, GLOSSARY, ONLY_IN_WINDOW),
            (2, CODE, PRINTS),
            (3, GLOSSARY, ONLY_IN_WINDOW),
        ],
    )]);

    let saved = analyze_saving(&root, &provider);

    assert_eq!(
        items(&saved.report, 2)[0].places,
        vec![
            place(
                Layer::TechDocs,
                GLOSSARY,
                "CONTEXT.md",
                (4, 4),
                ONLY_IN_WINDOW,
                &[1, 3]
            ),
            place(Layer::Code, CODE, "src/report.rs", (2, 2), PRINTS, &[2]),
        ]
    );
    let markdown = fs::read_to_string(root.join(REPORT_MD)).unwrap();
    assert!(
        markdown.contains(
            "Точные строки:\n\
             - [1, 3] `CONTEXT.md:4-4` — техническая документация\n\
             - [2] `src/report.rs:2-2` — код\n"
        ),
        "{markdown}"
    );
}

const SHOWS: &str = "pub fn show(report: &str) {";
const PACKAGE_IS_A_UNIT: &str = "Пакет — единица компоновки.";

#[test]
fn places_of_an_item_go_left_layer_first_each_in_footnote_order() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text(
        "1. Слои говорят разное: код печатает отчёт [1], глоссарий держит его в окне [2], \
         код его показывает [3], а глоссарий зовёт пакетом [4].",
        vec![
            (1, CODE, PRINTS),
            (2, GLOSSARY, ONLY_IN_WINDOW),
            (3, CODE, SHOWS),
            (4, GLOSSARY, PACKAGE_IS_A_UNIT),
        ],
    )]);

    let saved = analyze_saving(&root, &provider);

    assert_eq!(
        items(&saved.report, 2)[0].places,
        vec![
            place(
                Layer::TechDocs,
                GLOSSARY,
                "CONTEXT.md",
                (4, 4),
                ONLY_IN_WINDOW,
                &[2]
            ),
            place(
                Layer::TechDocs,
                GLOSSARY,
                "CONTEXT.md",
                (3, 3),
                PACKAGE_IS_A_UNIT,
                &[4]
            ),
            place(Layer::Code, CODE, "src/report.rs", (2, 2), PRINTS, &[1]),
            place(Layer::Code, CODE, "src/report.rs", (1, 1), SHOWS, &[3]),
        ]
    );
    let markdown = fs::read_to_string(root.join(REPORT_MD)).unwrap();
    assert!(
        markdown.contains(
            "Точные строки:\n\
             - [2] `CONTEXT.md:4-4` — техническая документация\n\
             - [4] `CONTEXT.md:3-3` — техническая документация\n\
             - [1] `src/report.rs:2-2` — код\n\
             - [3] `src/report.rs:1-1` — код\n"
        ),
        "{markdown}"
    );
}

#[test]
fn clean_answer_with_punctuation_and_markup_is_a_pair_without_items() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![text("**Несоответствий нет.**", vec![])]);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(report.pairs[2].state, PairState::NoMismatches);
}

#[test]
fn report_names_its_start_and_the_head_commit() {
    let (_project, root) = project();
    init_repo(&root);
    commit_all(&root, "первый");
    let provider = Scripted::new(vec![clean()]);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(report.started_at, "2026-11-08T03:46:00+02:00");
    assert_eq!(report.commit, Some(git(&root, &["rev-parse", "HEAD"])));
    assert!(!report.uncommitted);
}

const REPORT_MD: &str = "docs/mismatches/2026-11-08-0346.md";
const REPORT_JSON: &str = "docs/mismatches/2026-11-08-0346.json";

fn names_in(dir: &std::path::Path) -> BTreeSet<String> {
    match fs::read_dir(dir) {
        Err(_) => BTreeSet::new(),
        Ok(entries) => entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect(),
    }
}

fn report_files(root: &std::path::Path) -> BTreeSet<String> {
    names_in(&root.join("docs/mismatches"))
}

fn analyze_saving(root: &std::path::Path, provider: &Scripted) -> SavedReport {
    let (_app, store) = store();
    analyze_project(root, provider, &store, built_at(), &mut |_| {}).unwrap()
}

#[test]
fn report_is_saved_as_markdown_for_people_and_json_for_the_window_named_by_its_start() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![
        text(
            "Найдены несоответствия:\n\
             1. **Требование без реализации**: заказчик просит сохранять отчёт [1], а глоссарий \
             держит его только в окне [2].\n\
             2. Слои говорят разное — заказчик просит точные строки [3].\n",
            vec![
                (1, CLIENT, REQ_SAVED),
                (2, GLOSSARY, ONLY_IN_WINDOW),
                (3, CLIENT, BOTH_REQUIREMENTS),
            ],
        ),
        clean(),
        text("Расхождение в именах [1].", vec![(1, OUTSIDE, "имена")]),
    ]);

    let saved = analyze_saving(&root, &provider);

    assert_eq!(saved.path, REPORT_MD);
    assert_eq!(
        report_files(&root),
        titles(&["2026-11-08-0346.json", "2026-11-08-0346.md"])
    );
    assert_eq!(
        fs::read_to_string(root.join(REPORT_MD)).unwrap(),
        "# Отчёт о несоответствиях\n\
         \n\
         - Запуск: 2026-11-08 03:46 +02:00\n\
         - Коммит: вне git\n\
         \n\
         ## Документация заказчика ↔ техническая документация\n\
         \n\
         ### 1. Требование без реализации\n\
         \n\
         Слои: документация заказчика ↔ техническая документация\n\
         \n\
         **Требование без реализации**: заказчик просит сохранять отчёт [1], а глоссарий держит \
         его только в окне [2].\n\
         \n\
         Точные строки:\n\
         - [1] `docs/client/F-001.md:3-3` — документация заказчика\n\
         - [2] `CONTEXT.md:4-4` — техническая документация\n\
         \n\
         ### 2. Слои говорят разное\n\
         \n\
         Слои: документация заказчика ↔ техническая документация\n\
         \n\
         Слои говорят разное — заказчик просит точные строки [3].\n\
         \n\
         Точные строки:\n\
         - [3] `docs/client/F-001.md:3-4` — документация заказчика\n\
         \n\
         ## Документация заказчика ↔ код\n\
         \n\
         Несоответствий нет.\n\
         \n\
         ## Техническая документация ↔ код\n\
         \n\
         ### 1. Вид не определён\n\
         \n\
         Слои: техническая документация ↔ код\n\
         \n\
         Расхождение в именах [1].\n\
         \n\
         Без точных строк.\n"
    );
    let json: MismatchReport =
        serde_json::from_str(&fs::read_to_string(root.join(REPORT_JSON)).unwrap()).unwrap();
    assert_eq!(json, saved.report);
}

const IN_RUSSIAN: &str = "Отчёт о несоответствиях пишется на русском";

#[test]
fn footnote_on_a_client_pdf_gives_its_file_and_page_in_the_report_and_its_files() {
    let (_project, root) = project();
    with_client_docs(&root);
    let brief = root.join("docs/client/originals/brief.pdf");
    fs::create_dir_all(brief.parent().unwrap()).unwrap();
    fs::write(&brief, pdf_fixture("cyrillic-two-pages.pdf")).unwrap();
    let provider = Scripted::new(vec![
        text(
            "1. **Требование без реализации**: язык отчёта задан в брифе [1], а глоссарий держит \
             отчёт только в окне [2].\n",
            vec![(1, CLIENT, IN_RUSSIAN), (2, GLOSSARY, ONLY_IN_WINDOW)],
        ),
        clean(),
        clean(),
    ]);

    let saved = analyze_saving(&root, &provider);

    assert_eq!(
        items(&saved.report, 0)[0].places,
        vec![
            Place {
                page: Some(2),
                ..place(
                    Layer::Client,
                    CLIENT,
                    "docs/client/originals/brief.pdf",
                    (3, 4),
                    IN_RUSSIAN,
                    &[1]
                )
            },
            place(
                Layer::TechDocs,
                GLOSSARY,
                "CONTEXT.md",
                (4, 4),
                ONLY_IN_WINDOW,
                &[2]
            ),
        ]
    );
    let markdown = fs::read_to_string(root.join(REPORT_MD)).unwrap();
    assert!(
        markdown.contains(
            "Точные строки:\n\
             - [1] `docs/client/originals/brief.pdf, стр. 2` — документация заказчика\n\
             - [2] `CONTEXT.md:4-4` — техническая документация\n"
        ),
        "{markdown}"
    );
    let json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(REPORT_JSON)).unwrap()).unwrap();
    let places = &json["pairs"][0]["items"][0]["places"];
    assert_eq!(places[0]["page"], 2);
    assert!(places[1].get("page").is_none(), "{places}");
}

#[test]
fn markdown_report_names_the_head_commit_and_the_pairs_not_checked() {
    let (_project, root) = project();
    init_repo(&root);
    commit_all(&root, "первый");
    let provider = Scripted::new(vec![clean()]);

    analyze_saving(&root, &provider);

    let sha = git(&root, &["rev-parse", "HEAD"]);
    assert_eq!(
        fs::read_to_string(root.join(REPORT_MD)).unwrap(),
        format!(
            "# Отчёт о несоответствиях\n\
             \n\
             - Запуск: 2026-11-08 03:46 +02:00\n\
             - Коммит: {sha}\n\
             \n\
             ## Документация заказчика ↔ техническая документация\n\
             \n\
             Не проверена: нет документации заказчика.\n\
             \n\
             ## Документация заказчика ↔ код\n\
             \n\
             Не проверена: нет документации заказчика.\n\
             \n\
             ## Техническая документация ↔ код\n\
             \n\
             Несоответствий нет.\n"
        )
    );
}

#[test]
fn report_on_uncommitted_edits_of_a_package_file_marks_its_commit_as_the_packages_do() {
    let (_project, root) = project();
    init_repo(&root);
    commit_all(&root, "первый");
    write(
        &root,
        "CONTEXT.md",
        "# Глоссарий\n\nПакет — единица компоновки.\nОтчёт сохраняется в проекте.\n",
    );
    let provider = Scripted::new(vec![clean()]);

    let saved = analyze_saving(&root, &provider);

    assert!(saved.report.uncommitted);
    let sha = git(&root, &["rev-parse", "HEAD"]);
    let markdown = fs::read_to_string(root.join(REPORT_MD)).unwrap();
    assert!(
        markdown.contains(&format!("- Коммит: {sha} + незакоммиченные правки\n")),
        "{markdown}"
    );
}

#[test]
fn second_report_started_in_the_same_minute_gets_a_suffix() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![clean(), clean()]);

    analyze_saving(&root, &provider);
    let second = analyze_saving(&root, &provider);

    assert_eq!(second.path, "docs/mismatches/2026-11-08-0346-2.md");
    assert_eq!(
        report_files(&root),
        titles(&[
            "2026-11-08-0346-2.json",
            "2026-11-08-0346-2.md",
            "2026-11-08-0346.json",
            "2026-11-08-0346.md",
        ])
    );
}

#[test]
fn failed_analysis_leaves_no_new_file_and_earlier_reports_untouched() {
    let (_project, root) = project();
    with_client_docs(&root);
    write(&root, "docs/mismatches/2026-11-01-1200.md", "прежний отчёт");
    write(&root, "docs/mismatches/2026-11-01-1200.json", "{}");
    let provider = Scripted::new(vec![clean(), Reply::Fail(ProviderError::RateLimited)]);

    analyze(&root, &provider).unwrap_err();

    assert_eq!(
        report_files(&root),
        titles(&["2026-11-01-1200.json", "2026-11-01-1200.md"])
    );
    assert_eq!(
        fs::read_to_string(root.join("docs/mismatches/2026-11-01-1200.md")).unwrap(),
        "прежний отчёт"
    );
}

#[test]
fn analysis_stopped_by_the_person_is_told_cancelled_and_saves_no_report() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![
        clean(),
        Reply::Fail(ProviderError::Cancelled { started: None }),
    ]);

    let error = analyze(&root, &provider).unwrap_err();

    assert!(
        matches!(
            error.error,
            SyncError::Provider(ProviderError::Cancelled { started: None })
        ),
        "{error:?}"
    );
    assert_eq!(report_files(&root), titles(&[]));
}

#[test]
fn report_that_cannot_be_written_fails_at_the_writing_step_and_leaves_nothing() {
    let (_project, root) = project();
    write(&root, "docs/mismatches", "не папка");
    let provider = Scripted::new(vec![clean()]);

    let error = analyze(&root, &provider).unwrap_err();

    assert_eq!(error.step, AnalysisStep::Writing);
    assert!(
        error
            .to_string()
            .starts_with("Анализ остановился на шаге «запись отчёта»: Отчёт не сохранён: "),
        "{error}"
    );
    assert_eq!(
        fs::read_to_string(root.join("docs/mismatches")).unwrap(),
        "не папка"
    );
    assert_eq!(
        names_in(&root.join("docs")),
        titles(&["journal", "mismatches"])
    );
}

#[test]
fn saved_reports_never_reach_the_notebook() {
    let (_project, root) = project();
    let (_app, store) = store();
    let provider = Scripted::new(vec![clean(), clean()]);

    analyze_project(&root, &provider, &store, built_at(), &mut |_| {}).unwrap();
    let writes = provider.fake.writes().len();
    analyze_project(&root, &provider, &store, built_at(), &mut |_| {}).unwrap();

    assert!(root.join(REPORT_MD).is_file(), "no report was saved");
    assert_eq!(
        provider.fake.writes().len(),
        writes,
        "the second sync sent something: the first report reached a package"
    );
}

#[test]
fn project_without_reports_has_no_latest_one() {
    let (_project, root) = project();

    assert_eq!(latest_report(&root).unwrap(), None);
}

#[test]
fn latest_report_is_the_newest_saved_with_its_suffix_counted_and_other_files_ignored() {
    let (_project, root) = project();
    write(
        &root,
        "docs/mismatches/2026-11-07-2359.json",
        "{ прежний и битый",
    );
    let provider = Scripted::new(vec![clean(), clean()]);
    analyze_saving(&root, &provider);
    let second = analyze_saving(&root, &provider);
    write(&root, "docs/mismatches/notes.json", "не отчёт");
    write(&root, "docs/mismatches/2026-11-09-0000.json.tmp", "обрывок");

    assert_eq!(latest_report(&root).unwrap(), Some(second));
}

fn minimal_report(started_at: &str) -> String {
    format!(
        r#"{{"started_at":"{started_at}","commit":null,"pairs":[{{"left":"tech_docs","right":"code","state":"no_mismatches"}}]}}"#
    )
}

#[test]
fn latest_report_counts_a_renamed_report_by_the_time_it_was_started() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![clean()]);
    analyze_saving(&root, &provider);
    let mismatches = root.join("docs/mismatches");
    fs::rename(
        mismatches.join("2026-11-08-0346.md"),
        mismatches.join("Аудит.md"),
    )
    .unwrap();
    fs::rename(
        mismatches.join("2026-11-08-0346.json"),
        mismatches.join("Аудит.json"),
    )
    .unwrap();
    write(&root, "docs/mismatches/2026-11-01-1000.md", "# Отчёт\n");
    write(
        &root,
        "docs/mismatches/2026-11-01-1000.json",
        &minimal_report("2026-11-01T10:00:00+02:00"),
    );
    write(
        &root,
        "docs/mismatches/Без пары.json",
        &minimal_report("2026-12-01T10:00:00+02:00"),
    );

    let latest = latest_report(&root).unwrap().unwrap();

    assert_eq!(latest.path, "docs/mismatches/Аудит.md");
    assert_eq!(latest.report.started_at, "2026-11-08T03:46:00+02:00");

    write(&root, "docs/mismatches/2026-11-09-1000.md", "# Отчёт\n");
    write(
        &root,
        "docs/mismatches/2026-11-09-1000.json",
        &minimal_report("2026-11-09T10:00:00+02:00"),
    );

    assert_eq!(
        latest_report(&root).unwrap().unwrap().path,
        "docs/mismatches/2026-11-09-1000.md"
    );
}

#[test]
fn a_report_renamed_within_a_minute_does_not_outrank_one_named_by_that_minute() {
    let (_project, root) = project();
    write(&root, "docs/mismatches/Аудит.md", "# Отчёт\n");
    write(
        &root,
        "docs/mismatches/Аудит.json",
        &minimal_report("2026-11-08T03:46:30+02:00"),
    );
    write(&root, "docs/mismatches/2026-11-08-0346.md", "# Отчёт\n");
    write(
        &root,
        "docs/mismatches/2026-11-08-0346.json",
        &minimal_report("2026-11-08T03:46:50+02:00"),
    );

    assert_eq!(
        latest_report(&root).unwrap().unwrap().path,
        "docs/mismatches/2026-11-08-0346.md"
    );
}

#[test]
fn corrupt_latest_report_is_an_error_naming_its_file() {
    let (_project, root) = project();
    let provider = Scripted::new(vec![clean()]);
    analyze_saving(&root, &provider);
    write(&root, "docs/mismatches/2026-11-08-0346-2.json", "{ обрыв");

    let error = latest_report(&root).unwrap_err();

    assert!(
        error
            .to_string()
            .starts_with("Отчёт docs/mismatches/2026-11-08-0346-2.json не прочитан: "),
        "{error}"
    );
}

const BROKEN_CLIENT_DOC: &str = "docs/client/F-002.md";

fn break_client_doc(root: &std::path::Path) {
    let path = root.join(BROKEN_CLIENT_DOC);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, [0x23, 0x20, 0xff, 0xfe, 0x0a]).unwrap();
}

fn client_failed() -> PairState {
    PairState::PackageFailed {
        layer: Layer::Client,
        package: CLIENT.to_string(),
        reason: format!("{BROKEN_CLIENT_DOC} не в кодировке UTF-8"),
    }
}

#[test]
fn pairs_whose_package_did_not_build_are_not_asked_and_name_the_package_and_why() {
    let (_project, root) = project();
    with_client_docs(&root);
    break_client_doc(&root);
    let provider = Scripted::new(vec![clean()]);

    let report = analyze(&root, &provider).unwrap();

    let sources: Vec<BTreeSet<String>> = provider.asked().into_iter().map(|a| a.sources).collect();
    assert_eq!(sources, vec![titles(&[GLOSSARY, CODE])]);
    let states: Vec<&PairState> = report.pairs.iter().map(|p| &p.state).collect();
    assert_eq!(
        states,
        vec![&client_failed(), &client_failed(), &PairState::NoMismatches]
    );
}

#[test]
fn package_that_stopped_building_is_not_asked_by_its_old_version_in_the_notebook() {
    let (_project, root) = project();
    with_client_docs(&root);
    let (_app, store) = store();
    let provider = Scripted::new(vec![clean(), clean(), clean(), clean()]);
    analyze_project(&root, &provider, &store, built_at(), &mut |_| {}).unwrap();
    break_client_doc(&root);

    let report = analyze_project(&root, &provider, &store, built_at(), &mut |_| {})
        .unwrap()
        .report;

    let second: Vec<BTreeSet<String>> = provider.asked()[3..]
        .iter()
        .map(|a| a.sources.clone())
        .collect();
    assert_eq!(second, vec![titles(&[GLOSSARY, CODE])]);
    assert_eq!(report.pairs[0].state, client_failed());
    assert_eq!(report.pairs[1].state, client_failed());
}

const SCAN_WARNING: &str = "docs/client/originals/scan.pdf — нет текстового слоя, файл пропущен";

fn with_client_scan_without_text(root: &std::path::Path) {
    let scan = root.join("docs/client/originals/scan.pdf");
    fs::create_dir_all(scan.parent().unwrap()).unwrap();
    fs::write(&scan, pdf_fixture("no-text-layer.pdf")).unwrap();
}

#[test]
fn report_names_the_files_its_sync_left_out() {
    let (_project, root) = project();
    with_client_docs(&root);
    with_client_scan_without_text(&root);
    let provider = Scripted::new(vec![clean(), clean(), clean()]);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        report.warnings,
        vec![SyncWarning {
            package: CLIENT.to_string(),
            text: SCAN_WARNING.to_string(),
        }]
    );
}

#[test]
fn markdown_report_lists_the_sync_warnings_and_the_package_that_did_not_build() {
    let (_project, root) = project();
    with_client_docs(&root);
    with_client_scan_without_text(&root);
    fs::write(root.join("CONTEXT.md"), [0x23, 0x20, 0xff, 0xfe, 0x0a]).unwrap();
    let provider = Scripted::new(vec![clean()]);

    analyze_saving(&root, &provider);

    assert_eq!(
        fs::read_to_string(root.join(REPORT_MD)).unwrap(),
        format!(
            "# Отчёт о несоответствиях\n\
             \n\
             - Запуск: 2026-11-08 03:46 +02:00\n\
             - Коммит: вне git\n\
             \n\
             ## Предупреждения синхронизации\n\
             \n\
             - «{CLIENT}»: {SCAN_WARNING}\n\
             \n\
             ## Документация заказчика ↔ техническая документация\n\
             \n\
             Не проверена: пакет «{GLOSSARY}» не собран — CONTEXT.md не в кодировке UTF-8.\n\
             \n\
             ## Документация заказчика ↔ код\n\
             \n\
             Несоответствий нет.\n\
             \n\
             ## Техническая документация ↔ код\n\
             \n\
             Не проверена: пакет «{GLOSSARY}» не собран — CONTEXT.md не в кодировке UTF-8.\n"
        )
    );
}

#[test]
fn report_saved_before_sync_warnings_were_kept_is_still_the_latest() {
    let (_project, root) = project();
    write(
        &root,
        "docs/mismatches/2026-11-16-1834.json",
        r#"{"started_at":"2026-11-16T18:34:00+02:00","commit":null,"pairs":[{"left":"tech_docs","right":"code","state":"no_mismatches"}]}"#,
    );

    let latest = latest_report(&root).unwrap().unwrap();

    assert_eq!(latest.report.warnings, vec![]);
    assert!(!latest.report.uncommitted);
    assert_eq!(latest.report.pairs[0].state, PairState::NoMismatches);
}

#[test]
fn report_saved_before_footnotes_were_kept_is_still_the_latest() {
    let (_project, root) = project();
    write(
        &root,
        "docs/mismatches/2026-11-16-1834.json",
        r#"{"started_at":"2026-11-16T18:34:00+02:00","commit":null,"pairs":[{"left":"tech_docs","right":"code","state":"checked","items":[{"number":1,"kind":null,"text":"Код печатает отчёт [1].","places":[{"layer":"code","package":"Код: src","path":"src/report.rs","line_from":2,"line_to":2,"cited_text":"println!(\"{report}\");"}]}]}]}"#,
    );

    let latest = latest_report(&root).unwrap().unwrap();

    assert_eq!(
        items(&latest.report, 0)[0].places,
        vec![place(
            Layer::Code,
            CODE,
            "src/report.rs",
            (2, 2),
            PRINTS,
            &[]
        )]
    );
}

#[test]
fn contradiction_label_names_no_code_and_is_still_recognised() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![
        text(
            "1. **Слои говорят разное**: заказчик хранит отчёт в проекте, глоссарий — в окне.\n",
            vec![],
        ),
        clean(),
        clean(),
    ]);

    let report = analyze(&root, &provider).unwrap();

    for asked in provider.asked() {
        assert!(
            asked.question.contains("«Слои говорят разное»"),
            "{}",
            asked.question
        );
        assert!(
            !asked.question.contains("Документация и код говорят разное"),
            "{}",
            asked.question
        );
    }
    assert_eq!(items(&report, 0)[0].kind, Some(MismatchKind::Contradiction));
}

const BACKGROUND_RS: &str = "//! Syncs run without a window (the Claude Code Stop hook): exit codes and the record the\n\
                             //! window reads to show what the last one did.\n\
                             \n\
                             use std::fs;\n\
                             use std::io;\n";
const CLI_RS: &str = "//! Command line: no arguments opens the window, sync <folder> syncs without one, and\n\
                      //! pdf-pages is the child the app reads one client PDF in.\n\
                      \n\
                      use std::ffi::OsString;\n\
                      use std::path::PathBuf;\n";
const STARTS_WITH_SEPARATOR: &str = "=== файл: src/background.rs ===//! Syncs run without a window (the Claude Code Stop hook): exit codes and the record the //! window reads to show what the last one did.use std::fs; use std::io;";
const SPANS_TWO_FILES: &str = "}=== файл: src/cli.rs ===//! Command line: no arguments opens the window, sync <folder> syncs without one, and //! pdf-pages is the child the app reads one client PDF in.use std::ffi::OsString;";

/// One client-to-code item citing `cited` on the code package, as the notebook quotes it.
fn code_item_citing(cited: &'static str) -> Scripted {
    Scripted::new(vec![
        clean(),
        text(
            "1. **Реализация без требования**: синхронизация без окна [1].\n",
            vec![(1, CODE, cited)],
        ),
        clean(),
    ])
}

#[test]
fn quote_opened_by_a_package_file_separator_is_placed_in_the_file_it_names() {
    let (_project, root) = project();
    with_client_docs(&root);
    write(&root, "src/background.rs", BACKGROUND_RS);
    let provider = code_item_citing(STARTS_WITH_SEPARATOR);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        items(&report, 1)[0].places,
        vec![place(
            Layer::Code,
            CODE,
            "src/background.rs",
            (1, 5),
            STARTS_WITH_SEPARATOR,
            &[1]
        )]
    );
}

#[test]
fn quote_running_from_one_package_file_into_the_next_is_placed_in_the_next() {
    let (_project, root) = project();
    with_client_docs(&root);
    write(&root, "src/background.rs", BACKGROUND_RS);
    write(&root, "src/cli.rs", CLI_RS);
    let provider = code_item_citing(SPANS_TWO_FILES);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        items(&report, 1)[0].places,
        vec![place(
            Layer::Code,
            CODE,
            "src/cli.rs",
            (1, 4),
            SPANS_TWO_FILES,
            &[1]
        )]
    );
}

const PDF_PAGE_WITH_SEPARATOR: &str = "=== файл: docs/client/originals/brief.pdf, стр. 2 ===Отчёт о несоответствиях пишется на русском";

#[test]
fn quote_opened_by_a_pdf_page_separator_is_placed_on_that_page() {
    let (_project, root) = project();
    with_client_docs(&root);
    let brief = root.join("docs/client/originals/brief.pdf");
    fs::create_dir_all(brief.parent().unwrap()).unwrap();
    fs::write(&brief, pdf_fixture("cyrillic-two-pages.pdf")).unwrap();
    let provider = Scripted::new(vec![
        text(
            "1. **Требование без реализации**: язык отчёта задан в брифе [1].\n",
            vec![(1, CLIENT, PDF_PAGE_WITH_SEPARATOR)],
        ),
        clean(),
        clean(),
    ]);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        items(&report, 0)[0].places,
        vec![Place {
            page: Some(2),
            ..place(
                Layer::Client,
                CLIENT,
                "docs/client/originals/brief.pdf",
                (3, 4),
                PDF_PAGE_WITH_SEPARATOR,
                &[1]
            )
        }]
    );
}

const COMPOSER_RS: &str = "fn separator(path: &str) -> String {\n    \
                               format!(\"=== файл: {path} ===\")\n\
                           }\n\
                           \n\
                           /// Every document of a marked package goes under its own separator, then a blank line.\n\
                           fn marked(documents: &[Document]) -> String {\n";
const QUOTES_A_SEPARATOR: &str = "format!(\"=== файл: {path} ===\") } /// Every document of a marked package goes under its own separator, then a blank line. fn marked(documents: &[Document]) -> String {";

#[test]
fn quote_of_code_that_writes_a_separator_is_placed_in_that_code() {
    let (_project, root) = project();
    with_client_docs(&root);
    write(&root, "src/composer.rs", COMPOSER_RS);
    let provider = code_item_citing(QUOTES_A_SEPARATOR);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        items(&report, 1)[0].places,
        vec![place(
            Layer::Code,
            CODE,
            "src/composer.rs",
            (2, 6),
            QUOTES_A_SEPARATOR,
            &[1]
        )]
    );
}

const NAMES_A_CHANGED_FILE: &str = "ok;=== файл: src/cli.rs ===//! Command line: this text was in the file before it changed and is gone now.";

#[test]
fn short_scrap_before_a_separator_does_not_stand_in_for_a_changed_file() {
    let (_project, root) = project();
    with_client_docs(&root);
    write(&root, "src/cli.rs", CLI_RS);
    write(&root, "src/status.rs", "pub const STATUS: &str = \"ok\";\n");
    let provider = code_item_citing(NAMES_A_CHANGED_FILE);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(items(&report, 1)[0].places, vec![]);
}

const NAMES_A_PATH_WITHOUT_UNDERSCORES: &str = "=== файл: src/syncview.rs ===//! Command line: no arguments opens the window, sync <folder> syncs without one, and //! pdf-pages is the child the app reads one client PDF in.";

#[test]
fn separator_naming_a_path_without_its_markup_characters_still_names_the_file() {
    let (_project, root) = project();
    with_client_docs(&root);
    write(&root, "src/sync_view.rs", CLI_RS);
    let provider = code_item_citing(NAMES_A_PATH_WITHOUT_UNDERSCORES);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        items(&report, 1)[0].places,
        vec![place(
            Layer::Code,
            CODE,
            "src/sync_view.rs",
            (1, 2),
            NAMES_A_PATH_WITHOUT_UNDERSCORES,
            &[1]
        )]
    );
}

const F001_WITH_HISTORY: &str = "# F-001. Анализ несоответствий\n\n\
                                 REQ-001. Отчёт сохраняется в docs/mismatches.\n\n\
                                 ## История\n\n\
                                 | Дата | Событие |\n\
                                 |---|---|\n\
                                 | 11.11.2026 | Заявка создана |\n";
const F002_WITH_LINKS: &str = "# F-002. Сводка и обсуждение\n\n\
                               - **Источник:** [бриф](../originals/2026-11-11-brief.pdf), п. 2.2\n\
                               - **Связано:** F-001 — см. [общие требования](../project.md)\n\n\
                               ## История\n\n\
                               | Дата | Событие |\n\
                               |---|---|\n\
                               | 11.11.2026 | Заявка создана |\n";
const QUOTES_LINK_TEXTS: &str = "Источник: бриф, п. 2.2 Связано: F-001 — см. общие требования";
const HISTORY_THEN_LINKED_HEADER: &str = "| 11.11.2026 | Заявка создана |=== файл: docs/client/F-002.md ===# F-002. Сводка и обсуждение - Источник: бриф, п. 2.2 - Связано: F-001 — см. общие требования";

fn client_docs_with_links(root: &std::path::Path) {
    write(root, "docs/client/F-001.md", F001_WITH_HISTORY);
    write(root, "docs/client/F-002.md", F002_WITH_LINKS);
}

/// One client-to-glossary item citing `cited` on the client's package, as the notebook quotes it.
fn client_item_citing(cited: &'static str) -> Scripted {
    Scripted::new(vec![
        text(
            "1. **Требование без реализации**: сводка заявлена в брифе [1].\n",
            vec![(1, CLIENT, cited)],
        ),
        clean(),
        clean(),
    ])
}

#[test]
fn quote_running_through_markdown_links_is_placed_by_their_texts() {
    let (_project, root) = project();
    client_docs_with_links(&root);
    let provider = client_item_citing(QUOTES_LINK_TEXTS);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        items(&report, 0)[0].places,
        vec![place(
            Layer::Client,
            CLIENT,
            "docs/client/F-002.md",
            (3, 4),
            QUOTES_LINK_TEXTS,
            &[1]
        )]
    );
}

#[test]
fn quote_whose_named_file_part_crosses_markdown_links_is_placed_in_that_file() {
    let (_project, root) = project();
    client_docs_with_links(&root);
    let provider = client_item_citing(HISTORY_THEN_LINKED_HEADER);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        items(&report, 0)[0].places,
        vec![place(
            Layer::Client,
            CLIENT,
            "docs/client/F-002.md",
            (1, 4),
            HISTORY_THEN_LINKED_HEADER,
            &[1]
        )]
    );
}

const F002_WITH_BADGE: &str = "# F-002. Сводка\n\n\
                               Статус сборки: [![CI](https://github.com/o/r/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/o/r/actions/workflows/ci.yml) — сборка проходит на каждом пулл-реквесте.\n";
const QUOTES_AROUND_BADGE: &str = "Статус сборки: CI — сборка проходит на каждом пулл-реквесте.";

#[test]
fn quote_running_through_a_badge_link_is_placed_by_its_caption() {
    let (_project, root) = project();
    write(&root, "docs/client/F-001.md", F001_WITH_HISTORY);
    write(&root, "docs/client/F-002.md", F002_WITH_BADGE);
    let provider = client_item_citing(QUOTES_AROUND_BADGE);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        items(&report, 0)[0].places,
        vec![place(
            Layer::Client,
            CLIENT,
            "docs/client/F-002.md",
            (3, 3),
            QUOTES_AROUND_BADGE,
            &[1]
        )]
    );
}

const PDF_PAGE_TOO_LARGE: &str = "=== файл: docs/client/originals/brief.pdf, стр. 99999999999 ===Отчёт о несоответствиях пишется на русском";

#[test]
fn pdf_page_separator_with_a_page_number_out_of_range_places_nothing() {
    let (_project, root) = project();
    with_client_docs(&root);
    let brief = root.join("docs/client/originals/brief.pdf");
    fs::create_dir_all(brief.parent().unwrap()).unwrap();
    fs::write(&brief, pdf_fixture("cyrillic-two-pages.pdf")).unwrap();
    let provider = Scripted::new(vec![
        text(
            "1. **Требование без реализации**: язык отчёта задан в брифе [1].\n",
            vec![(1, CLIENT, PDF_PAGE_TOO_LARGE)],
        ),
        clean(),
        clean(),
    ]);

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(items(&report, 0)[0].places, vec![]);
}

const PAYMENT_MD: &str =
    include_str!("../fixtures/test-project/docs/client/features/F-003-payment.md");
const DISCOUNT_TS: &str = include_str!("../fixtures/test-project/src/discount.ts");
const MENU_TS: &str = include_str!("../fixtures/test-project/src/menu.ts");
/// As the notebook quoted the request on 27.12.2026: the numbers of its list are gone.
const LIST_WITHOUT_NUMBERS: &str = "Как это будет выглядетьПрограмма показывает сумму заказа.Бариста выбирает «Наличные» или «Карта».За наличные программа считает сдачу, по карте — отправляет сумму на терминал.ТребованияIDТребованиеREQ-006Оплата наличными: программа считает сдачуREQ-007Оплата картой через терминал у стойкиКак я пойму, что готово[ ] ACC-05. Гость даёт 1000 ₽ за заказ на 500 ₽, программа показывает сдачу 500 ₽.[ ] ACC-06. Оплачиваю заказ картой, и заказ отмечается оплаченным.ИсторияДатаЧто изменилось02.11.2026Заявка записана по письму заказчика";
/// As the notebook quoted two small files of the code in one footnote on the same day.
const TWO_SMALL_FILES: &str = "=== файл: src/discount.ts ===// Discount for regular guests.const REGULAR_AFTER_ORDERS = 3; const REGULAR_DISCOUNT = 0.15;export function discountFor(previousOrders: number, sum: number): number { if (previousOrders < REGULAR_AFTER_ORDERS) return 0; return Math.round(sum * REGULAR_DISCOUNT); }=== файл: src/menu.ts ===// Menu items and their prices in roubles.export type MenuItem = { id: string; name: string; price: number; };export const MENU: MenuItem[] = [ { id: \"espresso\", name: \"Эспрессо\", price: 150 }, { id: \"cappuccino\", name: \"Капучино\", price: 220 }, { id: \"latte\", name: \"Латте\", price: 240 }, { id: \"cheesecake\", name: \"Чизкейк\", price: 280 }, ];";

fn client_to_code(
    answer: &'static str,
    references: Vec<(u32, &'static str, &'static str)>,
) -> Scripted {
    Scripted::new(vec![clean(), text(answer, references), clean()])
}

#[test]
fn quote_of_a_numbered_list_is_placed_though_the_notebook_drops_its_numbers() {
    let (_project, root) = project();
    write(&root, "docs/client/F-003.md", PAYMENT_MD);
    let provider = client_to_code(
        "1. «Требование без реализации» — оплаты картой нет в коде [1].\n",
        vec![(1, CLIENT, LIST_WITHOUT_NUMBERS)],
    );

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(
        items(&report, 1)[0].places,
        vec![place(
            Layer::Client,
            CLIENT,
            "docs/client/F-003.md",
            (10, 32),
            LIST_WITHOUT_NUMBERS,
            &[1]
        )]
    );
}

#[test]
fn quote_of_several_files_is_placed_in_the_one_its_item_speaks_of() {
    for (excerpt, file) in [
        ("`const REGULAR_DISCOUNT = 0.15;`", "src/discount.ts"),
        ("«const REGULAR_DISCOUNT = 0.15;»", "src/discount.ts"),
        ("функция в `src/discount.ts`", "src/discount.ts"),
        (
            "`{ id: \"latte\", name: \"Латте\", price: 240 }`",
            "src/menu.ts",
        ),
        ("без дословной выдержки", "src/menu.ts"),
    ] {
        let (_project, root) = project();
        with_client_docs(&root);
        write(&root, "src/discount.ts", DISCOUNT_TS);
        write(&root, "src/menu.ts", MENU_TS);
        let answer: &'static str =
            Box::leak(format!("1. «Слои говорят разное» — {excerpt} [1].\n").into_boxed_str());
        let provider = client_to_code(answer, vec![(1, CODE, TWO_SMALL_FILES)]);

        let report = analyze(&root, &provider).unwrap();

        let places = &items(&report, 1)[0].places;
        assert_eq!(places.len(), 1, "{excerpt}");
        assert_eq!(places[0].path, file, "{excerpt}");
    }
}

#[test]
fn a_layer_whose_quote_is_found_nowhere_is_not_taken_for_a_silent_one() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = client_to_code(
        "1. «Требование без реализации» — отчёт не сохраняется [1, 2].\n\
         2. «Реализация без требования» — отчёт печатается [2].\n",
        vec![
            (
                1,
                CLIENT,
                "Этих слов в документации заказчика нет ни в одном файле.",
            ),
            (2, CODE, "pub fn show(report: &str)"),
        ],
    );

    let report = analyze(&root, &provider).unwrap();

    let told: Vec<_> = mismatches_of(&report)
        .iter()
        .map(|mismatch| {
            let json = serde_json::to_value(mismatch).unwrap();
            (json["silent"].clone(), json["unplaced"].clone())
        })
        .collect();
    assert_eq!(
        told,
        vec![
            (json!([]), json!(["client"])),
            (json!(["client"]), serde_json::Value::Null),
        ]
    );
}

/// As the notebook quoted a package of one file on 27.12.2026: from the package's own header on.
const FROM_THE_PACKAGE_HEADER: &str = "\n--------------------------------------------------------------------------------\nпроект: ld-check-coffee содержимое: глоссарий предметной области (CONTEXT.md) коммит: 06fea38 дата сборки: 2026-12-27 03:29 +02:00Кофейня «Зерно»: глоссарийЗаказ: Набор позиций меню, который гость оплачивает одним чеком.Позиция меню: Напиток или десерт с ценой в рублях.Постоянный гость: Гость, у которого уже было пять заказов.Статус заказа: Принят → готовится → выдан.Очередь: Заказы в статусах «принят» и «готовится», старые первыми.";

#[test]
fn quote_opened_by_the_header_of_a_package_of_one_file_is_placed_in_that_file() {
    let (_project, root) = project();
    with_client_docs(&root);
    write(
        &root,
        "CONTEXT.md",
        include_str!("../fixtures/test-project/CONTEXT.md"),
    );
    let provider = Scripted::new(vec![
        clean(),
        clean(),
        text(
            "1. «Слои говорят разное» — постоянный гость в глоссарии и в коде разный [1].\n",
            vec![(1, GLOSSARY, FROM_THE_PACKAGE_HEADER)],
        ),
    ]);

    let report = analyze(&root, &provider).unwrap();

    let item = &items(&report, 2)[0];
    let at: Vec<_> = item
        .places
        .iter()
        .map(|place| (place.path.as_str(), place.line_from, place.line_to))
        .collect();
    assert_eq!(at, [("CONTEXT.md", 1, 16)]);
    assert_eq!(item.unplaced, []);
}

#[test]
fn quote_begun_inside_a_file_is_placed_in_it_when_the_item_names_it() {
    const BEGUN_INSIDE: &str = "export function discountFor(previousOrders: number, sum: number): number { if (previousOrders < REGULAR_AFTER_ORDERS) return 0;=== файл: src/menu.ts ===// Menu items and their prices in roubles.export type MenuItem = { id: string; name: string; price: number; };export const MENU: MenuItem[] = [ { id: \"espresso\", name: \"Эспрессо\", price: 150 }, { id: \"cappuccino\", name: \"Капучино\", price: 220 }, { id: \"latte\", name: \"Латте\", price: 240 }, { id: \"cheesecake\", name: \"Чизкейк\", price: 280 }, ];";
    for (answer, file) in [
        ("1. Скидка в `src/discount.ts` [1].\n", "src/discount.ts"),
        ("1. Скидка в **src/discount.ts** [1].\n", "src/discount.ts"),
        (
            "1. Скидка в файле discount.ts. Она другая [1].\n",
            "src/discount.ts",
        ),
        ("1. Цены другие [1].\n", "src/menu.ts"),
    ] {
        let (_project, root) = project();
        with_client_docs(&root);
        write(&root, "src/discount.ts", DISCOUNT_TS);
        write(&root, "src/menu.ts", MENU_TS);
        let provider = client_to_code(answer, vec![(1, CODE, BEGUN_INSIDE)]);

        let report = analyze(&root, &provider).unwrap();

        assert_eq!(items(&report, 1)[0].places[0].path, file, "{answer}");
    }
}

#[test]
fn quote_of_files_of_one_name_is_placed_by_the_path_the_item_names() {
    const TWO_OF_ONE_NAME: &str = "=== файл: src/a/index.ts ===export const longerNameOfTheFirstFile = \"first value of the two\";=== файл: src/b/index.ts ===export const secondFile = \"second value\";";
    let (_project, root) = project();
    with_client_docs(&root);
    write(
        &root,
        "src/a/index.ts",
        "export const longerNameOfTheFirstFile = \"first value of the two\";\n",
    );
    write(
        &root,
        "src/b/index.ts",
        "export const secondFile = \"second value\";\n",
    );
    let provider = client_to_code(
        "1. Лишнее в `src/b/index.ts` [1].\n",
        vec![(1, CODE, TWO_OF_ONE_NAME)],
    );

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(items(&report, 1)[0].places[0].path, "src/b/index.ts");
}

#[test]
fn a_file_holding_the_quote_as_it_is_goes_before_one_with_its_list_numbered() {
    let (_project, root) = project();
    write(
        &root,
        "docs/client/A.md",
        "1. Бариста выбирает напиток\n2. Программа считает сумму\n",
    );
    write(
        &root,
        "docs/client/B.md",
        "- Бариста выбирает напиток\n- Программа считает сумму\n",
    );
    let provider = client_to_code(
        "1. Нет суммы [1].\n",
        vec![(1, CLIENT, "Бариста выбирает напитокПрограмма считает сумму")],
    );

    let report = analyze(&root, &provider).unwrap();

    assert_eq!(items(&report, 1)[0].places[0].path, "docs/client/B.md");
}

#[test]
fn a_quoted_layer_without_a_place_is_named_in_the_report_file() {
    let (_project, root) = project();
    with_client_docs(&root);
    let lost = "Этих слов в документации заказчика нет ни в одном файле.";
    let provider = client_to_code(
        "1. Отчёт не сохраняется [1, 2].\n2. Отчёт не показывается [1].\n",
        vec![(1, CLIENT, lost), (2, CODE, "pub fn show(report: &str)")],
    );

    let saved = analyze_saving(&root, &provider);

    let file = fs::read_to_string(root.join(&saved.path)).unwrap();
    let told = "- документация заказчика: место цитаты не найдено\n";
    assert_eq!(file.matches(told).count(), 2, "{file}");
}
