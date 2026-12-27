mod common;

use std::path::PathBuf;

use chrono::{DateTime, FixedOffset};
use common::scripted_notebook::{Reply, Scripted};
use common::{built_at, write};
use livingdocs_core::chat::{AnswerSource, ChatAnswer, CitedLineSpan};
use livingdocs_core::discussion::{
    FileDiscussionStore, ask_in_discussion, create_chat, read_discussion,
};
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::package::PackageKind;
use livingdocs_core::sync::sync_project;

const GLOSSARY: &str = "Глоссарий домена";
const DECISIONS: &str = "Архитектурные решения";
const ADR: &str = "docs/adr/0001-core.md";
const CORE: &str = "Ядро на Rust, блокнот через notebooklm-py.";
const WINDOW: &str = "Окно на React.";
const PACKAGE: &str = "Пакет — единица компоновки.";

/// A synced project with a glossary and a decision of two quotable lines, and one chat.
struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
    manifests: FileManifestStore,
    discussions: FileDiscussionStore,
    chat: String,
}

fn at() -> DateTime<FixedOffset> {
    DateTime::parse_from_rfc3339("2026-12-09T12:00:00+02:00").unwrap()
}

fn synced_project(provider: &Scripted) -> Project {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    write(&root, "CONTEXT.md", &format!("# Глоссарий\n\n{PACKAGE}\n"));
    write(
        &root,
        ADR,
        &format!("# Ядро на Rust\n\n{CORE}\n\n{WINDOW}\n"),
    );
    let data = dir.path().join("data");
    let manifests = FileManifestStore::new(data.join("manifests"));
    sync_project(&root, provider, &manifests, built_at()).unwrap();
    let discussions = FileDiscussionStore::new(data.join("discussions"));
    let chat = create_chat(&root, &discussions, at()).unwrap().id;
    Project {
        _dir: dir,
        root,
        manifests,
        discussions,
        chat,
    }
}

impl Project {
    fn ask(&self, provider: &Scripted) -> ChatAnswer {
        ask_in_discussion(
            &self.root,
            "Почему ядро на Rust?",
            provider,
            &self.manifests,
            &self.discussions.chat(&self.chat),
            at(),
        )
        .unwrap()
    }
}

fn lines(from: usize, to: usize) -> CitedLineSpan {
    CitedLineSpan { from, to }
}

const FIVE_FOOTNOTES: &str = "Ядро на Rust [1], окно на React [2]. Пакет — единица [3]. Неизвестно [4]. Сводно [2, 3]. \
     Опять ядро [5].";

fn five_footnotes() -> Reply {
    (
        FIVE_FOOTNOTES,
        vec![
            (1, DECISIONS, CORE),
            (2, DECISIONS, WINDOW),
            (3, GLOSSARY, PACKAGE),
            (4, GLOSSARY, "Этой строки нет ни в одном файле."),
            (5, DECISIONS, CORE),
        ],
    )
}

#[test]
fn footnotes_of_one_file_share_one_number_in_the_text_the_citations_and_the_sources() {
    let provider = Scripted::new(vec![five_footnotes()]);
    let project = synced_project(&provider);

    let answer = project.ask(&provider);

    assert_eq!(
        answer.answer,
        "Ядро на Rust [1], окно на React [1]. Пакет — единица [2]. Неизвестно [3]. Сводно [1, 2]. \
         Опять ядро [1]."
    );
    assert_eq!(
        answer
            .citations
            .iter()
            .map(|citation| citation.number)
            .collect::<Vec<_>>(),
        vec![1, 1, 2, 3, 1]
    );
    assert_eq!(
        answer.sources,
        vec![
            AnswerSource {
                number: 1,
                path: Some(ADR.into()),
                package: Some(DECISIONS.into()),
                kind: Some(PackageKind::Docs),
                lines: vec![lines(3, 3), lines(5, 5)],
                footnotes: vec![1, 2, 5],
            },
            AnswerSource {
                number: 2,
                path: Some("CONTEXT.md".into()),
                package: Some(GLOSSARY.into()),
                kind: Some(PackageKind::Docs),
                lines: vec![lines(3, 3)],
                footnotes: vec![3],
            },
            AnswerSource {
                number: 3,
                path: None,
                package: Some(GLOSSARY.into()),
                kind: Some(PackageKind::Docs),
                lines: Vec::new(),
                footnotes: vec![4],
            },
        ]
    );
}

#[test]
fn the_sources_are_kept_in_the_answer_remark_and_read_back_as_they_were_found() {
    let provider = Scripted::new(vec![five_footnotes()]);
    let project = synced_project(&provider);
    let answer = project.ask(&provider);
    write(&project.root, ADR, "# Переписано\n\nДругой текст.\n");

    let restarted = FileDiscussionStore::new(project._dir.path().join("data").join("discussions"));
    let remarks = read_discussion(&project.root, &restarted.chat(&project.chat))
        .unwrap()
        .remarks;

    assert_eq!(remarks[1].text, answer.answer);
    assert_eq!(remarks[1].citations, answer.citations);
    assert_eq!(remarks[1].sources, answer.sources);
    assert_eq!(remarks[1].sources[0].path.as_deref(), Some(ADR));
}

#[test]
fn a_footnote_naming_no_citation_leaves_the_text_and_never_takes_a_sources_number() {
    let provider = Scripted::new(vec![(
        "Ядро [1]. Неизвестно [3]. Окно [5].",
        vec![
            (1, DECISIONS, CORE),
            (2, GLOSSARY, PACKAGE),
            (5, DECISIONS, WINDOW),
        ],
    )]);
    let project = synced_project(&provider);

    let answer = project.ask(&provider);

    assert_eq!(answer.answer, "Ядро [1]. Неизвестно. Окно [1].");
    assert_eq!(
        answer
            .sources
            .iter()
            .map(|source| (source.number, source.path.clone()))
            .collect::<Vec<_>>(),
        vec![
            (1, Some(ADR.to_string())),
            (2, Some("CONTEXT.md".to_string()))
        ]
    );
}

#[test]
fn an_answer_without_footnotes_has_no_sources() {
    let provider = Scripted::new(vec![("В источниках проекта нет ответа.", vec![])]);
    let project = synced_project(&provider);

    let answer = project.ask(&provider);

    assert_eq!(answer.answer, "В источниках проекта нет ответа.");
    assert_eq!(answer.sources, Vec::new());
}

#[test]
fn a_footnote_on_a_source_outside_the_project_is_a_source_without_a_path() {
    let provider = Scripted::new(vec![(
        "Это пришло из веб-версии [1].",
        vec![(1, "Добавлено вручную", "Чужой текст.")],
    )]);
    let project = synced_project(&provider);

    let answer = project.ask(&provider);

    assert_eq!(
        answer.sources,
        vec![AnswerSource {
            number: 1,
            path: None,
            package: None,
            kind: None,
            lines: Vec::new(),
            footnotes: vec![1],
        }]
    );
}

const SHOP_CODE: &str = "Код: src";
const TWO_SMALL_FILES: &str = "=== файл: src/discount.ts ===const REGULAR_DISCOUNT = 0.15;export function discountFor(sum: number) { return sum * REGULAR_DISCOUNT; }=== файл: src/menu.ts ===export const MENU = [ { id: \"espresso\", price: 150 }, { id: \"cappuccino\", price: 220 }, { id: \"latte\", price: 240 }, { id: \"cheesecake\", price: 280 }, ];";

#[test]
fn a_quote_of_several_files_leads_to_the_one_the_line_with_its_footnote_speaks_of() {
    let provider = Scripted::new(vec![(
        "* Цены лежат в `src/menu.ts` [1].\n* Скидка в коде (`src/discount.ts`) — 15% [2].",
        vec![
            (1, SHOP_CODE, TWO_SMALL_FILES),
            (2, SHOP_CODE, TWO_SMALL_FILES),
        ],
    )]);
    let project = synced_project(&provider);
    write(
        &project.root,
        "src/discount.ts",
        "const REGULAR_DISCOUNT = 0.15;\nexport function discountFor(sum: number) { return sum * REGULAR_DISCOUNT; }\n",
    );
    write(
        &project.root,
        "src/menu.ts",
        "export const MENU = [\n  { id: \"espresso\", price: 150 },\n  { id: \"cappuccino\", price: 220 },\n  { id: \"latte\", price: 240 },\n  { id: \"cheesecake\", price: 280 },\n];\n",
    );
    sync_project(&project.root, &provider, &project.manifests, built_at()).unwrap();

    let answer = project.ask(&provider);

    let paths: Vec<_> = answer.sources.iter().map(|s| s.path.as_deref()).collect();
    assert_eq!(paths, [Some("src/menu.ts"), Some("src/discount.ts")]);
    assert_eq!(answer.sources[1].lines, vec![lines(1, 2)]);
}

#[test]
fn the_page_of_a_footnote_is_the_one_its_line_quotes_as_its_source_is() {
    const CLIENT: &str = "Документация заказчика";
    let provider = Scripted::new(vec![(
        "В брифе сказано: «Отчёт о несоответствиях пишется на русском» [1].",
        vec![(
            1,
            CLIENT,
            "=== файл: docs/client/a.pdf, стр. 1 ===Первая страница брифа.Синхронизация занимает не больше минуты.=== файл: docs/client/b.pdf, стр. 2 ===Отчёт о несоответствиях пишется на русском",
        )],
    )]);
    let project = synced_project(&provider);
    std::fs::create_dir_all(project.root.join("docs/client")).unwrap();
    for name in ["a.pdf", "b.pdf"] {
        let pdf = common::pdf_fixture("cyrillic-two-pages.pdf");
        std::fs::write(project.root.join("docs/client").join(name), pdf).unwrap();
    }
    sync_project(&project.root, &provider, &project.manifests, built_at()).unwrap();

    let answer = project.ask(&provider);

    let page = answer.citations[0].page.as_ref().unwrap();
    assert_eq!((page.path.as_str(), page.page), ("docs/client/b.pdf", 2));
    assert_eq!(answer.sources[0].path.as_deref(), Some("docs/client/b.pdf"));
}
