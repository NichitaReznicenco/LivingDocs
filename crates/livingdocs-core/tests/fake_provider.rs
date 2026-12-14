use std::fs;

use livingdocs_core::fake_provider::{FakeNotebook, FakeProvider, WriteOp};
use livingdocs_core::provider::{
    Account, Answer, MediaKind, NotebookId, NotebookProvider, ProviderError, Reference, SourceId,
    SourceInfo,
};

#[test]
fn remembers_added_sources_per_notebook() {
    let provider = FakeProvider::new();
    let notebook = provider.create_notebook("LivingDocs").unwrap();
    let other = provider.create_notebook("Другой проект").unwrap();

    let id = provider
        .add_source(&notebook, "Глоссарий домена", "текст пакета")
        .unwrap();

    assert_eq!(
        provider.list_sources(&notebook).unwrap(),
        vec![SourceInfo {
            id: id.clone(),
            title: "Глоссарий домена".into()
        }]
    );
    assert_eq!(provider.list_sources(&other).unwrap(), vec![]);
    assert_eq!(
        provider.source_content(&notebook, &id).as_deref(),
        Some("текст пакета")
    );
    assert_eq!(
        provider.notebooks(),
        vec![
            FakeNotebook {
                id: notebook,
                title: "LivingDocs".into()
            },
            FakeNotebook {
                id: other,
                title: "Другой проект".into()
            },
        ]
    );
}

#[test]
fn issues_distinct_ids() {
    let provider = FakeProvider::new();
    let first = provider.create_notebook("A").unwrap();
    let second = provider.create_notebook("B").unwrap();
    let a = provider.add_source(&first, "x", "1").unwrap();
    let b = provider.add_source(&first, "x", "1").unwrap();

    assert_ne!(first, second);
    assert_ne!(a, b);
}

#[test]
fn unknown_notebook_is_an_error() {
    let provider = FakeProvider::new();
    let missing = NotebookId("nope".into());

    assert_eq!(
        provider.add_source(&missing, "x", "1"),
        Err(ProviderError::NotebookNotFound(missing.clone()))
    );
    assert_eq!(
        provider.list_sources(&missing),
        Err(ProviderError::NotebookNotFound(missing.clone()))
    );
}

#[test]
fn deletes_only_the_given_source() {
    let provider = FakeProvider::new();
    let notebook = provider.create_notebook("LivingDocs").unwrap();
    let doomed = provider
        .add_source(&notebook, "Глоссарий домена", "1")
        .unwrap();
    let kept = provider
        .add_source(&notebook, "Обзор проекта", "2")
        .unwrap();

    provider.delete_source(&notebook, &doomed).unwrap();

    assert_eq!(
        provider.list_sources(&notebook).unwrap(),
        vec![SourceInfo {
            id: kept,
            title: "Обзор проекта".into()
        }]
    );
    assert_eq!(provider.source_content(&notebook, &doomed), None);
}

#[test]
fn deleting_unknown_source_is_an_error() {
    let provider = FakeProvider::new();
    let notebook = provider.create_notebook("LivingDocs").unwrap();
    let missing = SourceId("nope".into());

    assert_eq!(
        provider.delete_source(&notebook, &missing),
        Err(ProviderError::SourceNotFound {
            notebook: notebook.clone(),
            source_id: missing
        })
    );
}

#[test]
fn logs_writes_in_call_order_but_not_reads() {
    let provider = FakeProvider::new();
    let notebook = provider.create_notebook("LivingDocs").unwrap();
    let source = provider
        .add_source(&notebook, "Глоссарий домена", "1")
        .unwrap();
    provider.list_sources(&notebook).unwrap();
    provider.delete_source(&notebook, &source).unwrap();

    assert_eq!(
        provider.writes(),
        vec![
            WriteOp::CreateNotebook {
                title: "LivingDocs".into()
            },
            WriteOp::AddSource {
                notebook: notebook.clone(),
                title: "Глоссарий домена".into()
            },
            WriteOp::DeleteSource { notebook, source },
        ]
    );
}

fn notebook_with_glossary_and_decisions(
    provider: &FakeProvider,
) -> (NotebookId, SourceId, SourceId) {
    let notebook = provider.create_notebook("LivingDocs").unwrap();
    let glossary = provider
        .add_source(
            &notebook,
            "Глоссарий домена",
            "# LivingDocs\nПакет — единица компоновки.\nМанифест — запись о последней синхронизации.",
        )
        .unwrap();
    let decisions = provider
        .add_source(
            &notebook,
            "Архитектурные решения",
            "# ADR-0001\nЯдро на Rust, блокнот через notebooklm-py.\nСтатус: принято.",
        )
        .unwrap();
    (notebook, glossary, decisions)
}

#[test]
fn ask_cites_the_line_of_the_source_that_mentions_the_question() {
    let provider = FakeProvider::new();
    let (notebook, _, decisions) = notebook_with_glossary_and_decisions(&provider);

    let answer = provider
        .ask(&notebook, "Почему ядро на Rust?", &[])
        .unwrap();

    assert_eq!(
        answer,
        Answer {
            text: "Фейковый блокнот: ответ найден в «Архитектурные решения» [1].".into(),
            references: vec![Reference {
                number: 1,
                source_id: decisions,
                cited_text: "Ядро на Rust, блокнот через notebooklm-py.".into(),
            }],
        }
    );
}

#[test]
fn ask_puts_the_source_matching_more_question_words_first() {
    let provider = FakeProvider::new();
    let (notebook, glossary, decisions) = notebook_with_glossary_and_decisions(&provider);

    let answer = provider
        .ask(
            &notebook,
            "Что такое манифест последней синхронизации и ядро?",
            &[],
        )
        .unwrap();

    let cited: Vec<(u32, SourceId)> = answer
        .references
        .into_iter()
        .map(|r| (r.number, r.source_id))
        .collect();
    assert_eq!(cited, vec![(1, glossary), (2, decisions)]);
    assert_eq!(
        answer.text,
        "Фейковый блокнот: ответ найден в «Глоссарий домена» [1], «Архитектурные решения» [2]."
    );
}

#[test]
fn ask_limited_to_sources_cites_none_outside_the_list() {
    let provider = FakeProvider::new();
    let (notebook, glossary, decisions) = notebook_with_glossary_and_decisions(&provider);

    let answer = provider
        .ask(
            &notebook,
            "Что такое манифест последней синхронизации и ядро?",
            std::slice::from_ref(&decisions),
        )
        .unwrap();

    assert_eq!(
        answer,
        Answer {
            text: "Фейковый блокнот: ответ найден в «Архитектурные решения» [1].".into(),
            references: vec![Reference {
                number: 1,
                source_id: decisions,
                cited_text: "Ядро на Rust, блокнот через notebooklm-py.".into(),
            }],
        }
    );
    assert_ne!(glossary, answer.references[0].source_id);
}

#[test]
fn ask_limited_to_sources_that_do_not_mention_the_question_has_no_references() {
    let provider = FakeProvider::new();
    let (notebook, glossary, _) = notebook_with_glossary_and_decisions(&provider);

    let answer = provider
        .ask(&notebook, "Почему ядро на Rust?", &[glossary])
        .unwrap();

    assert_eq!(
        answer,
        Answer {
            text: "В источниках проекта нет ответа на этот вопрос.".into(),
            references: vec![],
        }
    );
}

#[test]
fn ask_limited_to_a_source_the_notebook_lacks_has_no_references() {
    let provider = FakeProvider::new();
    let (notebook, _, _) = notebook_with_glossary_and_decisions(&provider);

    let answer = provider
        .ask(
            &notebook,
            "Почему ядро на Rust?",
            &[SourceId("fake-source-404".into())],
        )
        .unwrap();

    assert_eq!(answer.references, vec![]);
}

#[test]
fn ask_without_matching_sources_has_no_references() {
    let provider = FakeProvider::new();
    let (notebook, _, _) = notebook_with_glossary_and_decisions(&provider);

    let answer = provider
        .ask(&notebook, "Какая погода в Кишинёве?", &[])
        .unwrap();

    assert_eq!(
        answer,
        Answer {
            text: "В источниках проекта нет ответа на этот вопрос.".into(),
            references: vec![],
        }
    );
}

#[test]
fn ask_in_an_unknown_notebook_reports_it_not_found() {
    let provider = FakeProvider::new();
    let missing = NotebookId("fake-notebook-404".into());

    assert_eq!(
        provider.ask(&missing, "Почему ядро на Rust?", &[]),
        Err(ProviderError::NotebookNotFound(missing))
    );
}

#[test]
fn ask_cites_at_most_three_sources() {
    let provider = FakeProvider::new();
    let notebook = provider.create_notebook("LivingDocs").unwrap();
    for title in [
        "Обзор проекта",
        "Глоссарий домена",
        "Архитектурные решения",
        "Спеки и тикеты",
    ] {
        provider
            .add_source(&notebook, title, "Манифест хранит отметку сборки.")
            .unwrap();
    }

    let answer = provider
        .ask(&notebook, "Что хранит манифест?", &[])
        .unwrap();

    let numbers: Vec<u32> = answer.references.iter().map(|r| r.number).collect();
    assert_eq!(numbers, vec![1, 2, 3]);
    assert_eq!(
        answer.text,
        "Фейковый блокнот: ответ найден в «Обзор проекта» [1], «Глоссарий домена» [2], «Архитектурные решения» [3]."
    );
}

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

#[test]
fn infographic_is_a_prepared_png_written_to_the_destination() {
    let provider = FakeProvider::new();
    let notebook = provider.create_notebook("LivingDocs").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("infographic.png");

    let media = provider.media().expect("the fake provider generates media");
    media
        .generate(MediaKind::Infographic, &notebook, &destination, &mut |_| {})
        .unwrap();

    let image = fs::read(&destination).unwrap();
    assert!(
        image.starts_with(PNG_SIGNATURE),
        "{:?}",
        &image[..8.min(image.len())]
    );
}

#[test]
fn podcast_is_a_prepared_m4a_written_to_the_destination() {
    let provider = FakeProvider::new();
    let notebook = provider.create_notebook("LivingDocs").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("podcast.m4a");

    let media = provider.media().expect("the fake provider generates media");
    media
        .generate(MediaKind::Podcast, &notebook, &destination, &mut |_| {})
        .unwrap();

    let audio = fs::read(&destination).unwrap();
    assert_eq!(&audio[4..8], b"ftyp", "{:?}", &audio[..8.min(audio.len())]);
}

#[test]
fn infographic_of_an_unknown_notebook_is_not_found_and_writes_nothing() {
    let provider = FakeProvider::new();
    let dir = tempfile::tempdir().unwrap();
    let destination = dir.path().join("infographic.png");
    let unknown = NotebookId("fake-notebook-404".into());

    let result = provider.media().unwrap().generate(
        MediaKind::Infographic,
        &unknown,
        &destination,
        &mut |_| {},
    );

    assert_eq!(result, Err(ProviderError::NotebookNotFound(unknown)));
    assert!(!destination.exists());
}

#[test]
fn fake_provider_has_no_account_to_report() {
    assert_eq!(FakeProvider::new().account(), Account::NotSupported);
}
