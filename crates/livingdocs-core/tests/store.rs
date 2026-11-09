use std::path::Path;

use livingdocs_core::store::artifact_store;

#[test]
fn store_is_under_claude_workspace_named_by_the_encoded_project_path() {
    let home = Path::new("C:\\Users\\dev");

    assert_eq!(
        artifact_store(home, Path::new("D:\\LivingDocs")),
        home.join(".claude-workspace").join("D--LivingDocs")
    );
}

#[test]
fn trailing_separator_does_not_change_the_store() {
    let home = Path::new("C:\\Users\\dev");

    assert_eq!(
        artifact_store(home, Path::new("D:\\LivingDocs\\")),
        home.join(".claude-workspace").join("D--LivingDocs")
    );
}

#[test]
fn every_character_outside_latin_digits_and_dash_becomes_a_dash() {
    let home = Path::new("C:\\Users\\dev");

    assert_eq!(
        artifact_store(home, Path::new("D:\\my app\\Доки_v2")),
        home.join(".claude-workspace").join("D--my-app------v2")
    );
}

#[cfg(windows)]
#[test]
fn differently_cased_spellings_of_one_folder_share_a_store() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir(tmp.path().join("Proj")).unwrap();
    let home = Path::new("C:\\Users\\dev");

    assert_eq!(
        artifact_store(home, &tmp.path().join("proj")),
        artifact_store(home, &tmp.path().join("Proj"))
    );
}
