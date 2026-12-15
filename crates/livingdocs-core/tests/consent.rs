use std::fs;
use std::path::PathBuf;

use livingdocs_core::consent;

fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    fs::create_dir_all(&root).unwrap();
    (dir, root)
}

fn consent_json(root: &std::path::Path) -> serde_json::Value {
    let text = fs::read_to_string(root.join(".livingdocs.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn project_without_the_file_has_not_allowed_the_upload() {
    let (_dir, root) = project();

    assert!(!consent::read(&root).unwrap());
}

#[test]
fn project_never_asked_has_no_answer_yet() {
    let (_dir, root) = project();
    fs::write(root.join(".livingdocs.json"), r#"{ "language": "ru" }"#).unwrap();

    assert_eq!(consent::read_answer(&root).unwrap(), None);
    assert_eq!(consent::read_edit_model_answer(&root).unwrap(), None);
}

#[test]
fn written_refusal_is_an_answer() {
    let (_dir, root) = project();

    consent::write(&root, false).unwrap();
    consent::write_edit_model(&root, false).unwrap();

    assert_eq!(consent::read_answer(&root).unwrap(), Some(false));
    assert_eq!(consent::read_edit_model_answer(&root).unwrap(), Some(false));
}

#[test]
fn written_consent_is_an_answer() {
    let (_dir, root) = project();

    consent::write(&root, true).unwrap();

    assert_eq!(consent::read_answer(&root).unwrap(), Some(true));
    assert_eq!(consent::read_edit_model_answer(&root).unwrap(), None);
}

#[test]
fn damaged_file_is_an_error_rather_than_no_answer() {
    let (_dir, root) = project();
    fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();

    assert!(consent::read_answer(&root).is_err());
}

#[test]
fn file_without_the_mark_has_not_allowed_the_upload() {
    let (_dir, root) = project();
    fs::write(root.join(".livingdocs.json"), "{}").unwrap();

    assert!(!consent::read(&root).unwrap());
}

#[test]
fn allowing_writes_the_mark_into_the_project() {
    let (_dir, root) = project();

    consent::write(&root, true).unwrap();

    assert_eq!(
        consent_json(&root),
        serde_json::json!({ "notebook_upload": true })
    );
    assert!(consent::read(&root).unwrap());
}

#[test]
fn withdrawing_keeps_the_file_with_a_refusal() {
    let (_dir, root) = project();
    consent::write(&root, true).unwrap();

    consent::write(&root, false).unwrap();

    assert_eq!(
        consent_json(&root),
        serde_json::json!({ "notebook_upload": false })
    );
    assert!(!consent::read(&root).unwrap());
}

#[test]
fn other_keys_of_the_file_survive_a_change() {
    let (_dir, root) = project();
    fs::write(
        root.join(".livingdocs.json"),
        r#"{ "notebook_upload": false, "language": "ru" }"#,
    )
    .unwrap();

    consent::write(&root, true).unwrap();

    assert_eq!(
        consent_json(&root),
        serde_json::json!({ "notebook_upload": true, "language": "ru" })
    );
}

#[test]
fn damaged_file_is_an_error_that_names_it() {
    let (_dir, root) = project();
    fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();

    let error = consent::read(&root).unwrap_err();

    assert!(
        error.to_string().contains(".livingdocs.json"),
        "error does not name the file: {error}"
    );
}

#[test]
fn mark_that_is_not_yes_or_no_is_an_error_that_names_the_file() {
    let (_dir, root) = project();
    fs::write(
        root.join(".livingdocs.json"),
        r#"{ "notebook_upload": "yes" }"#,
    )
    .unwrap();

    let error = consent::read(&root).unwrap_err();

    assert!(
        error.to_string().contains(".livingdocs.json"),
        "error does not name the file: {error}"
    );
}

#[test]
fn allowing_over_a_damaged_file_is_refused_and_leaves_it_as_it_is() {
    let (_dir, root) = project();
    fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();

    let notebook = consent::write(&root, true);
    let edit_model = consent::write_edit_model(&root, true);

    assert!(
        matches!(notebook, Err(consent::WriteError::Damaged(_))),
        "{notebook:?}"
    );
    assert!(
        matches!(edit_model, Err(consent::WriteError::Damaged(_))),
        "{edit_model:?}"
    );
    assert_eq!(
        fs::read_to_string(root.join(".livingdocs.json")).unwrap(),
        "{ not json"
    );
    assert!(!root.join(".livingdocs.damaged.json").exists());
}

#[test]
fn allowing_over_a_damaged_file_once_agreed_keeps_the_old_one_beside() {
    let (_dir, root) = project();
    fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();

    consent::write_over_damaged(&root, true).unwrap();

    assert!(consent::read(&root).unwrap());
    assert_eq!(
        fs::read_to_string(root.join(".livingdocs.damaged.json")).unwrap(),
        "{ not json"
    );
}

#[test]
fn allowing_the_edit_model_over_a_damaged_file_once_agreed_keeps_the_old_one_beside() {
    let (_dir, root) = project();
    fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();

    consent::write_edit_model_over_damaged(&root, true).unwrap();

    assert!(consent::read_edit_model(&root).unwrap());
    assert_eq!(
        fs::read_to_string(root.join(".livingdocs.damaged.json")).unwrap(),
        "{ not json"
    );
}

#[test]
fn replacing_a_damaged_file_again_keeps_the_earlier_copy_and_takes_a_free_name() {
    let (_dir, root) = project();
    fs::write(root.join(".livingdocs.json"), "{ first").unwrap();
    consent::write_over_damaged(&root, true).unwrap();
    fs::write(root.join(".livingdocs.json"), "{ second").unwrap();
    consent::write_edit_model_over_damaged(&root, true).unwrap();
    fs::write(root.join(".livingdocs.json"), "{ third").unwrap();

    consent::write_over_damaged(&root, true).unwrap();

    assert!(consent::read(&root).unwrap());
    let kept = |name: &str| fs::read_to_string(root.join(name)).unwrap();
    assert_eq!(kept(".livingdocs.damaged.json"), "{ first");
    assert_eq!(kept(".livingdocs.damaged-2.json"), "{ second");
    assert_eq!(kept(".livingdocs.damaged-3.json"), "{ third");
}

#[test]
fn refusing_over_a_damaged_file_is_written_without_asking() {
    let (_dir, root) = project();
    fs::write(root.join(".livingdocs.json"), "{ not json").unwrap();

    consent::write(&root, false).unwrap();

    assert_eq!(consent::read_answer(&root).unwrap(), Some(false));
    assert_eq!(
        fs::read_to_string(root.join(".livingdocs.damaged.json")).unwrap(),
        "{ not json"
    );
}

#[test]
fn mark_written_twice_is_an_error_instead_of_the_last_one_winning() {
    let (_dir, root) = project();
    fs::write(
        root.join(".livingdocs.json"),
        r#"{ "notebook_upload": false, "notebook_upload": true }"#,
    )
    .unwrap();

    let error = consent::read(&root).unwrap_err();

    assert!(
        error.to_string().contains(".livingdocs.json"),
        "error does not name the file: {error}"
    );
}

#[test]
fn a_file_of_more_than_four_mebibytes_is_an_error() {
    let (_dir, root) = project();
    let padding = "x".repeat(4 * 1024 * 1024);
    fs::write(
        root.join(".livingdocs.json"),
        format!(r#"{{ "notebook_upload": true, "padding": "{padding}" }}"#),
    )
    .unwrap();

    assert!(consent::read(&root).is_err());
}

#[test]
fn file_saved_with_a_byte_order_mark_is_read() {
    let (_dir, root) = project();
    fs::write(
        root.join(".livingdocs.json"),
        "\u{feff}{ \"notebook_upload\": true }",
    )
    .unwrap();

    assert!(consent::read(&root).unwrap());
}

#[test]
fn something_that_is_not_a_file_is_an_error_and_is_left_alone() {
    let (_dir, root) = project();
    fs::create_dir(root.join(".livingdocs.json")).unwrap();

    assert!(consent::read(&root).is_err());
    assert!(consent::write(&root, true).is_err());
    assert!(root.join(".livingdocs.json").is_dir());
    assert!(!root.join(".livingdocs.json.tmp").exists());
}

fn symlink_file(target: &std::path::Path, link: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(target, link);
    #[cfg(unix)]
    return std::os::unix::fs::symlink(target, link);
}

/// Skipped where the OS does not let this user make links (Windows without developer mode).
#[test]
fn link_planted_where_the_temp_file_goes_is_not_written_through() {
    let (dir, root) = project();
    let victim = dir.path().join("victim.txt");
    fs::write(&victim, "untouched").unwrap();
    if symlink_file(&victim, &root.join(".livingdocs.json.tmp")).is_err() {
        eprintln!("skipped: links are not permitted here");
        return;
    }

    consent::write(&root, true).unwrap();

    assert_eq!(fs::read_to_string(&victim).unwrap(), "untouched");
    assert!(consent::read(&root).unwrap());
}

/// Skipped where the OS does not let this user make links (Windows without developer mode).
#[test]
fn consent_behind_a_link_is_an_error() {
    let (dir, root) = project();
    let elsewhere = dir.path().join("elsewhere.json");
    fs::write(&elsewhere, r#"{ "notebook_upload": true }"#).unwrap();
    if symlink_file(&elsewhere, &root.join(".livingdocs.json")).is_err() {
        eprintln!("skipped: links are not permitted here");
        return;
    }

    assert!(consent::read(&root).is_err());
}

#[test]
fn edit_model_consent_is_written_beside_the_notebook_one_and_leaves_it_alone() {
    let (_dir, root) = project();
    consent::write(&root, true).unwrap();

    consent::write_edit_model(&root, true).unwrap();

    assert_eq!(
        consent_json(&root),
        serde_json::json!({ "notebook_upload": true, "edit_model_upload": true })
    );
    assert!(consent::read(&root).unwrap());
    assert!(consent::read_edit_model(&root).unwrap());
}

#[test]
fn notebook_consent_does_not_allow_the_edit_model() {
    let (_dir, root) = project();

    consent::write(&root, true).unwrap();

    assert!(!consent::read_edit_model(&root).unwrap());
}

#[test]
fn edit_model_consent_does_not_allow_the_notebook() {
    let (_dir, root) = project();

    consent::write_edit_model(&root, true).unwrap();

    assert!(!consent::read(&root).unwrap());
    assert_eq!(
        consent_json(&root),
        serde_json::json!({ "edit_model_upload": true })
    );
}

#[test]
fn withdrawing_the_edit_model_consent_keeps_the_file_with_a_refusal() {
    let (_dir, root) = project();
    consent::write_edit_model(&root, true).unwrap();

    consent::write_edit_model(&root, false).unwrap();

    assert_eq!(
        consent_json(&root),
        serde_json::json!({ "edit_model_upload": false })
    );
    assert!(!consent::read_edit_model(&root).unwrap());
}

#[test]
fn edit_model_mark_written_twice_is_an_error_instead_of_the_last_one_winning() {
    let (_dir, root) = project();
    fs::write(
        root.join(".livingdocs.json"),
        r#"{ "edit_model_upload": false, "edit_model_upload": true }"#,
    )
    .unwrap();

    let error = consent::read_edit_model(&root).unwrap_err();

    assert!(
        error.to_string().contains(".livingdocs.json"),
        "error does not name the file: {error}"
    );
}

#[test]
fn edit_model_mark_that_is_not_yes_or_no_is_an_error() {
    let (_dir, root) = project();
    fs::write(
        root.join(".livingdocs.json"),
        r#"{ "notebook_upload": true, "edit_model_upload": 1 }"#,
    )
    .unwrap();

    assert!(consent::read_edit_model(&root).is_err());
    assert!(consent::read(&root).unwrap());
}

#[test]
fn edit_model_consent_in_something_that_is_not_a_file_is_an_error_and_is_left_alone() {
    let (_dir, root) = project();
    fs::create_dir(root.join(".livingdocs.json")).unwrap();

    assert!(consent::read_edit_model(&root).is_err());
    assert!(consent::write_edit_model(&root, true).is_err());
    assert!(root.join(".livingdocs.json").is_dir());
}

/// Skipped where the OS does not let this user make links (Windows without developer mode).
#[test]
fn edit_model_consent_behind_a_link_is_an_error() {
    let (dir, root) = project();
    let elsewhere = dir.path().join("elsewhere.json");
    fs::write(&elsewhere, r#"{ "edit_model_upload": true }"#).unwrap();
    if symlink_file(&elsewhere, &root.join(".livingdocs.json")).is_err() {
        eprintln!("skipped: links are not permitted here");
        return;
    }

    assert!(consent::read_edit_model(&root).is_err());
}
