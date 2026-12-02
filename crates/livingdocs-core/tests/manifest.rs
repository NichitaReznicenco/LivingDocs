use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use livingdocs_core::manifest::{
    FileManifestStore, LastSync, Manifest, ManifestError, PackageEntry,
};
use livingdocs_core::provider::{NotebookId, SourceId};

fn synced_manifest() -> Manifest {
    Manifest {
        notebook: Some(NotebookId("fake-notebook-1".into())),
        account: Some("owner@example.com".into()),
        packages: BTreeMap::from([(
            "Глоссарий домена".to_string(),
            PackageEntry {
                content_hash: "50762a22".into(),
                source_id: SourceId("fake-source-2".into()),
                commit: Some("f27ae44".into()),
                built_at: Some("2026-11-08 03:46 +02:00".into()),
            },
        )]),
        last_sync: Some(LastSync {
            commit: Some("f27ae44".into()),
        }),
        materials: None,
    }
}

fn file_names(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn unknown_project_has_empty_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(dir.path().join("manifests"));

    assert_eq!(
        store.load(Path::new("D:\\LivingDocs")).unwrap(),
        Manifest::default()
    );
}

#[test]
fn saved_manifest_survives_a_new_store_on_the_same_folder() {
    let dir = tempfile::tempdir().unwrap();
    let key = Path::new("D:\\LivingDocs");
    FileManifestStore::new(dir.path().join("manifests"))
        .save(key, &synced_manifest())
        .unwrap();

    let restarted = FileManifestStore::new(dir.path().join("manifests"));

    assert_eq!(restarted.load(key).unwrap(), synced_manifest());
}

#[test]
fn projects_do_not_share_a_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(dir.path());
    store
        .save(Path::new("D:\\LivingDocs"), &synced_manifest())
        .unwrap();

    assert_eq!(
        store.load(Path::new("D:\\Other")).unwrap(),
        Manifest::default()
    );
    store
        .save(Path::new("D:\\Other"), &Manifest::default())
        .unwrap();
    assert_eq!(
        store.load(Path::new("D:\\LivingDocs")).unwrap(),
        synced_manifest()
    );
}

#[test]
fn save_leaves_exactly_one_json_file_per_project() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(dir.path());
    let key = Path::new("D:\\LivingDocs");

    store.save(key, &Manifest::default()).unwrap();
    store.save(key, &synced_manifest()).unwrap();

    let names = file_names(dir.path());
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].ends_with(".json"), "{names:?}");
    assert_eq!(names[0].len(), 64 + ".json".len(), "{names:?}");
}

#[test]
fn corrupt_manifest_is_an_error_naming_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(dir.path());
    let key = Path::new("D:\\LivingDocs");
    store.save(key, &Manifest::default()).unwrap();
    let file = dir.path().join(&file_names(dir.path())[0]);
    fs::write(&file, "{ not json").unwrap();

    let error = store.load(key).unwrap_err();

    assert!(
        matches!(&error, ManifestError::Corrupt { path, .. } if path == &file),
        "{error:?}"
    );
    assert!(
        error
            .to_string()
            .starts_with(&format!("манифест {} повреждён: ", file.display())),
        "{error}"
    );
}

#[test]
fn manifest_written_before_accounts_were_recorded_reads_without_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = FileManifestStore::new(dir.path());
    let key = Path::new("D:\\LivingDocs");
    store.save(key, &Manifest::default()).unwrap();
    let file = dir.path().join(&file_names(dir.path())[0]);
    fs::write(
        &file,
        r#"{"notebook":"fake-notebook-1","packages":{},"last_sync":null}"#,
    )
    .unwrap();

    let manifest = store.load(key).unwrap();

    assert_eq!(
        manifest.notebook,
        Some(NotebookId("fake-notebook-1".into()))
    );
    assert_eq!(manifest.account, None);
}
