mod common;

use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

use common::{built_at, commit_all, git, init_repo, write};
use livingdocs_core::analysis::{
    Item, Layer, MismatchKind, MismatchReport, PairState, Place, analyze_project,
};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::provider::{
    Answer, NotebookId, NotebookProvider, ProviderError, Reference, SourceId, SourceInfo,
};
use livingdocs_core::sync::SyncError;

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

fn analyze(root: &std::path::Path, provider: &Scripted) -> Result<MismatchReport, SyncError> {
    let (_app, store) = store();
    analyze_project(root, provider, &store, built_at())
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
fn provider_failure_on_the_second_question_fails_the_analysis_with_its_reason() {
    let (_project, root) = project();
    with_client_docs(&root);
    let provider = Scripted::new(vec![clean(), Reply::Fail(ProviderError::RateLimited)]);

    let error = analyze(&root, &provider).unwrap_err();

    assert_eq!(
        error.to_string(),
        "Блокнот недоступен: Gemini Notebook исчерпал лимит генерации. Попробуйте снова через несколько часов"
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

fn place(layer: Layer, package: &str, path: &str, lines: (usize, usize), cited: &str) -> Place {
    Place {
        layer,
        package: package.into(),
        path: path.into(),
        line_from: lines.0,
        line_to: lines.1,
        cited_text: cited.into(),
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
             2. Документация и код говорят разное — заказчик просит точные строки [3].\n",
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
                REQ_SAVED
            ),
            place(
                Layer::TechDocs,
                GLOSSARY,
                "CONTEXT.md",
                (4, 4),
                ONLY_IN_WINDOW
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
            BOTH_REQUIREMENTS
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
         Документация и код говорят разное: глоссарий и код [1].",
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
    assert_eq!(
        items[2].text,
        "Документация и код говорят разное: глоссарий и код [1]."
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
            "println!(\"{report}\");"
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
            ONLY_IN_WINDOW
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
                ONLY_IN_WINDOW
            ),
            place(
                Layer::Code,
                CODE,
                "src/report.rs",
                (2, 2),
                "println!(\"{report}\");"
            ),
        ]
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
}
