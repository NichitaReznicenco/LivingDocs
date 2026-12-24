mod common;

use std::fs;
use std::path::PathBuf;

use livingdocs_core::auto_sync::WatchScope;
use livingdocs_core::discussion::{DiffBlock, DiffKind};
use livingdocs_core::document_edit::{SaveOutcome, read_source, restore_version, save_document};
use livingdocs_core::fake_provider::FakeProvider;
use livingdocs_core::layers::candidates;
use livingdocs_core::manifest::FileManifestStore;
use livingdocs_core::original_versions::{
    OriginalVersion, VersionKind, original_versions, version_changes,
};
use livingdocs_core::project_files::project_files;
use livingdocs_core::sync::sync_project;
use sha2::{Digest, Sha256};

const LETTER: &str = "docs/client/originals/brief.md";
const VERSIONS: &str = "docs/client/originals/.versions/brief.md";
const CAME: &str = "\u{feff}# Письмо\r\n\r\nДесять столиков.\nСкидка 10%.\r\n";
const TWELVE: &str = "# Письмо\n\nДвенадцать столиков.\nСкидка 10%.\n";
const DISCOUNT: &str = "# Письмо\n\nДвенадцать столиков.\nСкидка 12%.\n";

struct Cafe {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Cafe {
    /// A project with a letter of the client in it, its line ends mixed and with a byte order mark.
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Cafe");
        common::write(&root, LETTER, CAME);
        Self { _dir: dir, root }
    }

    fn save(&self, text: &str) -> SaveOutcome {
        let base = read_source(&self.root, LETTER).unwrap().sha256;
        save_document(&self.root, LETTER, text, &base).unwrap()
    }

    fn restore(&self, version: &str) -> SaveOutcome {
        let base = read_source(&self.root, LETTER).unwrap().sha256;
        restore_version(&self.root, LETTER, version, &base).unwrap()
    }

    fn letter(&self) -> String {
        fs::read_to_string(self.root.join(LETTER)).unwrap()
    }

    /// The names of the files kept, in order; none while there is no folder of them.
    fn kept(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(self.root.join(VERSIONS))
            .map(|entries| {
                entries
                    .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn kept_text(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(VERSIONS).join(name)).unwrap()
    }

    fn list(&self) -> Vec<OriginalVersion> {
        original_versions(&self.root, LETTER).unwrap()
    }

    fn kinds(&self) -> Vec<(VersionKind, usize, usize)> {
        let told = |version: OriginalVersion| (version.kind, version.added, version.removed);
        self.list().into_iter().map(told).collect()
    }
}

fn is_saved(outcome: &SaveOutcome) -> bool {
    matches!(outcome, SaveOutcome::Saved { .. })
}

fn hash_of(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn the_first_edit_of_a_letter_keeps_it_as_it_came_byte_for_byte_and_the_edit_beside_it() {
    let cafe = Cafe::new();

    let outcome = cafe.save(TWELVE);

    let edited = "\u{feff}# Письмо\r\n\r\nДвенадцать столиков.\nСкидка 10%.\r\n";
    assert_eq!(cafe.letter(), edited);
    assert_eq!(
        outcome,
        SaveOutcome::Saved {
            sha256: hash_of(edited.as_bytes())
        }
    );
    let kept = cafe.kept();
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert_eq!(kept[1], "as-came.md");
    assert_eq!(cafe.kept_text("as-came.md"), CAME);
    assert_eq!(cafe.kept_text(&kept[0]), edited);
    let at = kept[0].strip_suffix(".md").unwrap();
    assert!(
        chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%dT%H-%M-%S-%3fZ").is_ok(),
        "{at}"
    );
}

#[test]
fn each_save_that_changes_the_words_is_a_version_and_no_other_is() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    cafe.save(DISCOUNT);
    assert_eq!(cafe.kept().len(), 3);

    assert!(is_saved(&cafe.save(DISCOUNT)));

    assert_eq!(cafe.kept().len(), 3);
}

#[test]
fn a_letter_changed_outside_the_app_becomes_a_version_before_it_is_edited() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    let outside = "# Письмо\r\n\r\nДвадцать столиков.\r\n";
    common::write(&cafe.root, LETTER, outside);
    assert_eq!(cafe.kept().len(), 2);

    cafe.save(DISCOUNT);

    let kept = cafe.kept();
    assert_eq!(kept.len(), 4, "{kept:?}");
    assert_eq!(cafe.kept_text(&kept[1]), outside);
    assert!(cafe.kept_text(&kept[2]).contains("Скидка 12%."));
}

#[test]
fn line_ends_changed_by_git_make_no_version() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    common::write(&cafe.root, LETTER, TWELVE);

    cafe.save(DISCOUNT);

    assert_eq!(cafe.kept().len(), 3);
}

#[test]
fn a_version_is_always_later_than_the_last_one_though_the_clock_went_back() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    let future = "2099-12-31T23-59-59-999Z.md";
    common::write(&cafe.root, &format!("{VERSIONS}/{future}"), TWELVE);

    cafe.save(DISCOUNT);

    let kept = cafe.kept();
    assert_eq!(kept[2], "2100-01-01T00-00-00-000Z.md");
    assert!(cafe.kept_text(&kept[2]).contains("Скидка 12%."));
}

#[test]
fn a_letter_whose_version_cannot_be_kept_is_not_changed() {
    let cafe = Cafe::new();
    common::write(&cafe.root, "docs/client/originals/.versions", "не папка");
    let base = read_source(&cafe.root, LETTER).unwrap().sha256;

    let refused = save_document(&cafe.root, LETTER, TWELVE, &base).unwrap_err();

    let told = refused.to_string();
    assert!(told.contains("версия не сохранена"), "{told}");
    assert!(told.contains("письмо не изменено"), "{told}");
    assert_eq!(cafe.letter(), CAME);
}

/// A folder of versions that leads elsewhere would put the client's words out of the project.
#[cfg(windows)]
#[test]
fn a_folder_of_versions_that_is_a_link_is_refused() {
    let cafe = Cafe::new();
    let elsewhere = cafe.root.parent().unwrap().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let link = cafe.root.join("docs/client/originals/.versions");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link.to_string_lossy().replace('/', "\\"))
        .arg(&elsewhere)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    let base = read_source(&cafe.root, LETTER).unwrap().sha256;

    let refused = save_document(&cafe.root, LETTER, TWELVE, &base).unwrap_err();

    assert!(refused.to_string().contains("ссылка"), "{refused}");
    assert_eq!(cafe.letter(), CAME);
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    assert!(original_versions(&cafe.root, LETTER).is_err());
}

/// Another program may hold the letter so that it is read but not replaced.
#[cfg(windows)]
#[test]
fn a_letter_that_cannot_be_written_leaves_no_version_of_what_was_not_saved() {
    use std::os::windows::fs::OpenOptionsExt;

    const SHARE_READ: u32 = 1;
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    let kept = cafe.kept();
    let base = read_source(&cafe.root, LETTER).unwrap().sha256;
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(SHARE_READ)
        .open(cafe.root.join(LETTER))
        .unwrap();

    let refused = save_document(&cafe.root, LETTER, DISCOUNT, &base);

    assert!(refused.is_err(), "{refused:?}");
    drop(held);
    assert!(cafe.letter().contains("Скидка 10%."));
    assert_eq!(cafe.kept(), kept);
}

#[test]
fn a_letter_changed_since_it_was_read_keeps_nothing_and_is_not_overwritten() {
    let cafe = Cafe::new();
    let base = read_source(&cafe.root, LETTER).unwrap().sha256;
    common::write(&cafe.root, LETTER, "# Чужое\n");

    let outcome = save_document(&cafe.root, LETTER, TWELVE, &base).unwrap();

    assert!(matches!(outcome, SaveOutcome::Changed { .. }));
    assert_eq!(cafe.letter(), "# Чужое\n");
    assert!(cafe.kept().is_empty());
}

#[test]
fn an_original_in_a_pdf_is_refused_with_a_reason_and_a_deleted_letter_told_as_missing() {
    let cafe = Cafe::new();
    let pdf = "docs/client/originals/scan.pdf";
    common::write(&cafe.root, pdf, "%PDF-1.7\n");
    let base = read_source(&cafe.root, LETTER).unwrap().sha256;

    let refused = read_source(&cafe.root, pdf).unwrap_err().to_string();
    fs::remove_file(cafe.root.join(LETTER)).unwrap();
    let missing = save_document(&cafe.root, LETTER, TWELVE, &base).unwrap();

    assert!(refused.contains("PDF"), "{refused}");
    assert_eq!(missing, SaveOutcome::Missing);
    assert!(!cafe.root.join(LETTER).exists());
}

#[test]
fn a_letter_never_edited_and_a_file_that_is_no_original_have_no_versions() {
    let cafe = Cafe::new();
    common::write(&cafe.root, "docs/decision.md", "# Решение\n");

    assert!(cafe.list().is_empty());
    assert!(
        original_versions(&cafe.root, "docs/decision.md")
            .unwrap()
            .is_empty()
    );
    let base = read_source(&cafe.root, "docs/decision.md").unwrap().sha256;
    save_document(&cafe.root, "docs/decision.md", "# Другое\n", &base).unwrap();
    assert!(!cafe.root.join("docs/.versions").exists());
}

#[test]
fn the_list_begins_with_the_letter_as_it_is_and_ends_with_it_as_it_came() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    cafe.save(DISCOUNT);

    assert_eq!(
        cafe.kinds(),
        [
            (VersionKind::Now, 2, 2),
            (VersionKind::Edit { number: 1 }, 1, 1),
            (VersionKind::AsCame, 0, 0),
        ]
    );
    let list = cafe.list();
    assert_eq!(list[2].name, "as-came");
    assert_eq!(list[2].saved_at, None);
    for version in &list[..2] {
        let at = version.saved_at.as_deref().unwrap();
        let at = chrono::DateTime::parse_from_rfc3339(at).unwrap();
        let ago = chrono::Utc::now() - at.to_utc();
        assert!(ago.num_seconds().abs() < 60, "{version:?}");
    }
    let folder = serde_json::to_value(&list[1]).unwrap();
    assert_eq!(folder["kind"], "edit");
    assert_eq!(folder["number"], 1);
}

#[test]
fn a_letter_changed_outside_is_now_without_a_time_and_every_edit_keeps_its_number() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    cafe.save(DISCOUNT);
    common::write(&cafe.root, LETTER, "# Письмо\n");

    let list = cafe.list();

    let kinds: Vec<VersionKind> = list.iter().map(|version| version.kind).collect();
    assert_eq!(
        kinds,
        [
            VersionKind::Now,
            VersionKind::Edit { number: 2 },
            VersionKind::Edit { number: 1 },
            VersionKind::AsCame,
        ]
    );
    assert_eq!(list[0].saved_at, None);
}

fn changed(blocks: &[DiffBlock]) -> Vec<(DiffKind, &str)> {
    blocks
        .iter()
        .filter(|block| block.kind != DiffKind::Unchanged)
        .flat_map(|block| block.lines.iter().map(|line| (block.kind, line.as_str())))
        .collect()
}

#[test]
fn a_version_is_compared_with_the_letter_as_it_came() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    cafe.save(DISCOUNT);
    let list = cafe.list();
    let of =
        |version: &OriginalVersion| version_changes(&cafe.root, LETTER, &version.name).unwrap();

    assert_eq!(
        changed(&of(&list[1])),
        [
            (DiffKind::Removed, "Десять столиков."),
            (DiffKind::Added, "Двенадцать столиков."),
        ]
    );
    assert!(changed(&of(&list[0])).contains(&(DiffKind::Added, "Скидка 12%.")));
    assert!(changed(&of(&list[2])).is_empty());
}

#[test]
fn secrets_are_cut_out_of_the_comparison_line_by_line() {
    let cafe = Cafe::new();
    cafe.save("# Письмо\n\nДесять столиков.\npassword: hunter2!\nСкидка 10%.\n");
    cafe.save("# Письмо\n\nДесять столиков.\npassword: hunter3!\nСкидка 10%.\n");
    let list = cafe.list();

    for version in &list {
        let blocks = version_changes(&cafe.root, LETTER, &version.name).unwrap();
        assert!(!format!("{blocks:?}").contains("hunter"), "{blocks:?}");
    }
    let now = version_changes(&cafe.root, LETTER, &list[0].name).unwrap();
    assert_eq!(
        changed(&now),
        [(DiffKind::Added, "[строка вырезана: похожа на секрет]")]
    );
    assert_eq!((list[0].added, list[0].removed), (1, 0));
}

/// The body of a key is known for a secret by the line it begins with, so an edit that takes that
/// line away leaves the body an ordinary text.
#[test]
fn a_line_secret_in_either_text_is_cut_out_of_the_comparison() {
    let cafe = Cafe::new();
    let begin = format!("-----BEGIN RSA {} KEY-----", "PRIVATE");
    let end = format!("-----END RSA {} KEY-----", "PRIVATE");
    common::write(
        &cafe.root,
        LETTER,
        &format!("# Письмо\n{begin}\nMIIEowIBAAKCAQEA\n{end}\nСкидка 10%.\n"),
    );
    cafe.save(&format!("# Письмо\nMIIEowIBAAKCAQEA\n{end}\nСкидка 10%.\n"));

    let without_begin = version_changes(&cafe.root, LETTER, "now").unwrap();
    assert!(!format!("{without_begin:?}").contains("MIIEow"));
    assert!(format!("{without_begin:?}").contains("Скидка 10%."));

    cafe.restore("as-came");
    let as_came = version_changes(&cafe.root, LETTER, "now").unwrap();
    assert!(!format!("{as_came:?}").contains("MIIEow"));
}

/// A colleague who did not commit the letter as it came leaves only the edits of it: none of them may
/// be taken for what the client wrote.
#[test]
fn versions_without_the_letter_as_it_came_are_told_so_and_still_kept() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    fs::remove_file(cafe.root.join(VERSIONS).join("as-came.md")).unwrap();
    let edit = cafe.kept().remove(0);
    let name = edit.strip_suffix(".md").unwrap();

    let listed = original_versions(&cafe.root, LETTER).unwrap_err();
    let compared = version_changes(&cafe.root, LETTER, name).unwrap_err();

    for refused in [listed, compared] {
        let told = refused.to_string();
        assert!(told.contains("нет письма, как оно пришло"), "{told}");
        assert!(told.contains("as-came.md"), "{told}");
    }
    assert!(is_saved(&cafe.save(DISCOUNT)));
    let kept = cafe.kept();
    assert_eq!(kept.len(), 2, "{kept:?}");
    assert!(!kept.contains(&"as-came.md".to_string()), "{kept:?}");
}

#[test]
fn a_restored_version_is_a_new_one_and_the_others_stay() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    cafe.save(DISCOUNT);
    let before = cafe.kept();

    let outcome = cafe.restore("as-came");

    assert_eq!(
        outcome,
        SaveOutcome::Saved {
            sha256: hash_of(CAME.as_bytes())
        }
    );
    assert_eq!(cafe.letter(), CAME);
    let after = cafe.kept();
    assert_eq!(after.len(), before.len() + 1);
    assert!(before.iter().all(|name| after.contains(name)));
    assert_eq!(
        cafe.kinds(),
        [
            (VersionKind::Now, 0, 0),
            (VersionKind::Edit { number: 2 }, 2, 2),
            (VersionKind::Edit { number: 1 }, 1, 1),
            (VersionKind::AsCame, 0, 0),
        ]
    );
    let first = cafe.list()[2].name.clone();
    cafe.restore(&first);
    assert!(cafe.letter().contains("Двенадцать") && cafe.letter().contains("10%"));
}

#[test]
fn a_letter_as_it_came_is_restored_byte_for_byte_though_only_its_line_ends_differ() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    cafe.restore("as-came");
    common::write(
        &cafe.root,
        LETTER,
        &CAME.trim_start_matches('\u{feff}').replace("\r\n", "\n"),
    );
    let kept = cafe.kept();

    cafe.restore("as-came");

    assert_eq!(cafe.letter(), CAME);
    assert_eq!(cafe.kept(), kept);
}

#[test]
fn a_version_is_not_restored_over_a_letter_changed_since() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    let base = read_source(&cafe.root, LETTER).unwrap().sha256;
    common::write(&cafe.root, LETTER, "# Чужое\n");

    let outcome = restore_version(&cafe.root, LETTER, "as-came", &base).unwrap();

    assert!(matches!(outcome, SaveOutcome::Changed { .. }));
    assert_eq!(cafe.letter(), "# Чужое\n");
}

#[test]
fn a_name_that_is_no_version_is_refused_and_leads_nowhere() {
    let cafe = Cafe::new();
    cafe.save(TWELVE);
    common::write(
        &cafe.root,
        "docs/client/originals/.versions/secret.md",
        "тайна\n",
    );
    common::write(&cafe.root, &format!("{VERSIONS}/note.md"), "заметка\n");
    common::write(
        &cafe.root,
        &format!("{VERSIONS}/2026-1-1T0-0-0-000Z.md"),
        "x\n",
    );
    let base = read_source(&cafe.root, LETTER).unwrap().sha256;

    for name in [
        "../secret",
        "..\\secret",
        "note",
        "2026-1-1T0-0-0-000Z",
        "2020-01-01T00-00-00-000Z",
        "as-came.md",
        "",
        "C:\\windows\\win",
    ] {
        assert!(version_changes(&cafe.root, LETTER, name).is_err(), "{name}");
        assert!(
            restore_version(&cafe.root, LETTER, name, &base).is_err(),
            "{name}"
        );
    }
    assert_eq!(cafe.list().len(), 2);
    assert!(restore_version(&cafe.root, "README.md", "as-came", &base).is_err());
}

#[test]
fn a_version_is_itself_no_file_to_edit() {
    let cafe = Cafe::new();
    let version = format!("{VERSIONS}/as-came.md");
    common::write(&cafe.root, &version, CAME);

    assert!(read_source(&cafe.root, &version).is_err());
    assert!(save_document(&cafe.root, &version, "x\n", &hash_of(CAME.as_bytes())).is_err());
    assert_eq!(cafe.kept_text("as-came.md"), CAME);
}

/// The letter written beside it does; a version alone changes nothing the notebook knows.
#[test]
fn a_version_starts_no_sync() {
    let cafe = Cafe::new();
    let scope = WatchScope::new(&cafe.root);
    let version = format!("{VERSIONS}/as-came.md");

    assert!(scope.is_watched(&cafe.root.join(LETTER)));
    assert!(!scope.is_watched(&cafe.root.join(version)));
}

#[test]
fn versions_go_to_no_package_no_list_of_files_and_no_layer() {
    let cafe = Cafe::new();
    common::write(&cafe.root, &format!("{VERSIONS}/as-came.md"), CAME);
    let manifests = FileManifestStore::new(cafe.root.parent().unwrap().join("manifests"));
    let is_version = |path: &String| path.contains(".versions");

    sync_project(
        &cafe.root,
        &FakeProvider::new(),
        &manifests,
        common::built_at(),
    )
    .unwrap();
    let packages = project_files(&cafe.root, &manifests).unwrap();
    let packaged: Vec<&String> = packages.iter().flat_map(|package| &package.files).collect();
    let layers = candidates(&cafe.root);

    assert_eq!(packaged, [LETTER]);
    assert!(layers.contains(LETTER));
    assert!(!layers.iter().any(is_version), "{layers:?}");
}
