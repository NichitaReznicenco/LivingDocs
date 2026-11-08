use livingdocs_core::fake_provider::{FakeNotebook, FakeProvider, WriteOp};
use livingdocs_core::provider::{NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo};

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
    let doomed = provider.add_source(&notebook, "Глоссарий домена", "1").unwrap();
    let kept = provider.add_source(&notebook, "Обзор проекта", "2").unwrap();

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
    let source = provider.add_source(&notebook, "Глоссарий домена", "1").unwrap();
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
            WriteOp::DeleteSource {
                notebook,
                source
            },
        ]
    );
}
