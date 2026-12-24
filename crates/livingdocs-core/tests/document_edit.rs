mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Instant;

use common::write;
use livingdocs_core::discussion::DiffKind;
use livingdocs_core::document_edit::{document_changes, read_source, save_document};
use sha2::{Digest, Sha256};

const DECISION: &str = "docs/decision.md";
const SECRET_LINE: &str = "API_KEY = \"abcd1234abcd1234abcd1234\"";

fn project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("LivingDocs");
    fs::create_dir_all(&root).unwrap();
    (dir, root)
}

fn hash_of(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn write_bytes(root: &Path, relative: &str, bytes: &[u8]) {
    let target = root.join(relative);
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(target, bytes).unwrap();
}

#[test]
fn a_document_is_read_whole_as_it_lies_with_the_hash_of_its_bytes() {
    let (_dir, root) = project();
    let bytes = format!("\u{feff}# Решение\r\n\r\n{SECRET_LINE}\r\nЯдро на Rust.\r\n");
    write_bytes(&root, DECISION, bytes.as_bytes());

    let source = read_source(&root, DECISION).unwrap();

    assert_eq!(source.path, DECISION);
    assert_eq!(
        source.text,
        format!("# Решение\n\n{SECRET_LINE}\nЯдро на Rust.\n")
    );
    assert_eq!(source.sha256, hash_of(bytes.as_bytes()));
}

#[test]
fn a_missing_document_is_refused_as_not_found() {
    let (_dir, root) = project();

    let error = read_source(&root, DECISION).unwrap_err();

    assert_eq!(error.to_string(), "docs/decision.md: файл не найден");
}

#[test]
fn a_path_outside_the_documentation_is_refused_for_reading() {
    let (_dir, root) = project();
    write(&root, "src/app.md", "# Код\n");

    assert!(read_source(&root, "src/app.md").is_err());
    assert!(read_source(&root, "../outside.md").is_err());
}

#[test]
fn a_save_writes_the_text_and_tells_the_new_hash() {
    let (_dir, root) = project();
    write(&root, DECISION, "# Решение\nСтарый текст.\n");
    let base = read_source(&root, DECISION).unwrap().sha256;

    let outcome = save_document(&root, DECISION, "# Решение\nНовый текст.\n", &base).unwrap();

    let written = fs::read(root.join(DECISION)).unwrap();
    assert_eq!(written, "# Решение\nНовый текст.\n".as_bytes());
    assert_eq!(
        serde_json::to_value(&outcome).unwrap(),
        serde_json::json!({ "state": "saved", "sha256": hash_of(&written) })
    );
}

#[test]
fn a_file_changed_since_it_was_read_is_not_overwritten() {
    let (_dir, root) = project();
    write(&root, DECISION, "# Решение\nСтарый текст.\n");
    let base = read_source(&root, DECISION).unwrap().sha256;
    write(&root, DECISION, "# Решение\nПравка Claude Code.\n");

    let outcome = save_document(&root, DECISION, "# Решение\nМоя правка.\n", &base).unwrap();

    let on_disk = fs::read(root.join(DECISION)).unwrap();
    assert_eq!(on_disk, "# Решение\nПравка Claude Code.\n".as_bytes());
    assert_eq!(
        serde_json::to_value(&outcome).unwrap(),
        serde_json::json!({ "state": "changed", "sha256": hash_of(&on_disk) })
    );
}

#[test]
fn a_save_made_anyway_with_the_hash_of_the_changed_file_writes_it() {
    let (_dir, root) = project();
    write(&root, DECISION, "# Решение\nПравка Claude Code.\n");
    let now = hash_of("# Решение\nПравка Claude Code.\n".as_bytes());

    save_document(&root, DECISION, "# Решение\nМоя правка.\n", &now).unwrap();

    assert_eq!(
        fs::read_to_string(root.join(DECISION)).unwrap(),
        "# Решение\nМоя правка.\n"
    );
}

#[test]
fn a_file_deleted_since_it_was_read_is_missing_and_not_made_again() {
    let (_dir, root) = project();
    write(&root, DECISION, "# Решение\n");
    let base = read_source(&root, DECISION).unwrap().sha256;
    fs::remove_file(root.join(DECISION)).unwrap();

    let outcome = save_document(&root, DECISION, "# Решение\nМоя правка.\n", &base).unwrap();

    assert_eq!(
        serde_json::to_value(&outcome).unwrap(),
        serde_json::json!({ "state": "missing" })
    );
    assert!(!root.join(DECISION).exists());
}

#[test]
fn a_crlf_file_with_a_byte_order_mark_keeps_both_after_a_save() {
    let (_dir, root) = project();
    write_bytes(
        &root,
        DECISION,
        "\u{feff}# Решение\r\nСтарый текст.\r\n".as_bytes(),
    );
    let base = read_source(&root, DECISION).unwrap().sha256;

    save_document(
        &root,
        DECISION,
        "# Решение\nНовый текст.\nЕщё строка.\n",
        &base,
    )
    .unwrap();

    assert_eq!(
        fs::read(root.join(DECISION)).unwrap(),
        "\u{feff}# Решение\r\nНовый текст.\r\nЕщё строка.\r\n".as_bytes()
    );
}

#[test]
fn a_save_outside_the_documentation_is_refused_and_writes_nothing() {
    let (_dir, root) = project();
    write(&root, "docs/client/originals/brief.md", "# Бриф\n");
    write(&root, "docs/notes.txt", "заметки\n");
    let base = hash_of("# Бриф\n".as_bytes());

    for path in [
        "../outside.md",
        "docs/client/originals/brief.md",
        "docs/notes.txt",
        "src/app.md",
    ] {
        assert!(
            save_document(&root, path, "# Чужое\n", &base).is_err(),
            "{path} was not refused"
        );
    }
    assert_eq!(
        fs::read_to_string(root.join("docs/client/originals/brief.md")).unwrap(),
        "# Бриф\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("docs/notes.txt")).unwrap(),
        "заметки\n"
    );
    assert!(!root.join("src/app.md").exists());
    assert!(!root.parent().unwrap().join("outside.md").exists());
}

#[test]
fn a_crlf_file_and_the_same_text_with_lf_have_no_changes() {
    let (_dir, root) = project();
    write_bytes(&root, DECISION, "# Решение\r\nЯдро на Rust.\r\n".as_bytes());

    let blocks = document_changes(&root, DECISION, "# Решение\nЯдро на Rust.\n").unwrap();

    assert!(
        blocks.iter().all(|block| block.kind == DiffKind::Unchanged),
        "{blocks:?}"
    );
}

#[test]
fn a_changed_line_is_told_as_removed_then_added() {
    let (_dir, root) = project();
    write(&root, DECISION, "# Решение\nЯдро на Rust.\nКонец.\n");

    let blocks = document_changes(&root, DECISION, "# Решение\nЯдро на Go.\nКонец.\n").unwrap();

    let changed: Vec<(DiffKind, Vec<String>)> = blocks
        .into_iter()
        .filter(|block| block.kind != DiffKind::Unchanged)
        .map(|block| (block.kind, block.lines))
        .collect();
    assert_eq!(
        changed,
        vec![
            (DiffKind::Removed, vec!["Ядро на Rust.".to_string()]),
            (DiffKind::Added, vec!["Ядро на Go.".to_string()]),
        ]
    );
}

#[cfg(windows)]
fn link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(target, link)
}

#[cfg(unix)]
fn link(target: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[test]
fn a_linked_document_is_refused_and_its_target_left_alone() {
    let (dir, root) = project();
    let outside = dir.path().join("outside.md");
    fs::write(&outside, "# Чужой файл\n").unwrap();
    fs::create_dir_all(root.join("docs")).unwrap();
    if let Err(error) = link(&outside, &root.join("docs/linked.md")) {
        eprintln!("SKIPPED a_linked_document_is_refused_and_its_target_left_alone: {error}");
        return;
    }
    let base = hash_of("# Чужой файл\n".as_bytes());

    assert!(read_source(&root, "docs/linked.md").is_err());
    assert!(save_document(&root, "docs/linked.md", "# Подмена\n", &base).is_err());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "# Чужой файл\n");
}

const CODE: &str = "src/discount.ts";

#[test]
fn a_code_file_is_read_compared_and_saved_with_its_line_ends_and_byte_order_mark() {
    let (_dir, root) = project();
    let before = "\u{feff}// Discount.\r\nconst DISCOUNT = 0.15;\r\n";
    write_bytes(&root, CODE, before.as_bytes());

    let source = read_source(&root, CODE).unwrap();
    assert_eq!(source.path, CODE);
    assert_eq!(source.text, "// Discount.\nconst DISCOUNT = 0.15;\n");
    assert_eq!(source.sha256, hash_of(before.as_bytes()));

    let edited = "// Discount.\nconst DISCOUNT = 0.10;\n";
    let changed: Vec<Vec<String>> = document_changes(&root, CODE, edited)
        .unwrap()
        .into_iter()
        .filter(|block| block.kind != DiffKind::Unchanged)
        .map(|block| block.lines)
        .collect();
    assert_eq!(
        changed,
        [["const DISCOUNT = 0.15;"], ["const DISCOUNT = 0.10;"]]
    );

    let outcome = save_document(&root, CODE, edited, &source.sha256).unwrap();

    let written = fs::read(root.join(CODE)).unwrap();
    assert_eq!(
        written,
        "\u{feff}// Discount.\r\nconst DISCOUNT = 0.10;\r\n".as_bytes()
    );
    assert_eq!(
        serde_json::to_value(&outcome).unwrap(),
        serde_json::json!({ "state": "saved", "sha256": hash_of(&written) })
    );
}

#[test]
fn a_file_packaged_from_outside_the_documentation_folders_is_edited_too() {
    let (_dir, root) = project();
    let journal = "docs/journal/2026-12-24/session.md";
    for path in ["README.md", journal, "package.json"] {
        write(&root, path, "{}\n");
        let base = read_source(&root, path).unwrap().sha256;

        save_document(&root, path, "{ }\n", &base).unwrap();

        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "{ }\n");
    }
}

#[test]
fn a_code_file_changed_or_deleted_since_it_was_read_is_left_as_it_is() {
    let (_dir, root) = project();
    write(&root, CODE, "const DISCOUNT = 0.15;\n");
    let base = read_source(&root, CODE).unwrap().sha256;

    write(&root, CODE, "const DISCOUNT = 0.2;\n");
    let changed = save_document(&root, CODE, "const DISCOUNT = 0.1;\n", &base).unwrap();
    assert_eq!(
        serde_json::to_value(&changed).unwrap(),
        serde_json::json!({ "state": "changed", "sha256": hash_of(b"const DISCOUNT = 0.2;\n") })
    );
    assert_eq!(
        fs::read_to_string(root.join(CODE)).unwrap(),
        "const DISCOUNT = 0.2;\n"
    );

    fs::remove_file(root.join(CODE)).unwrap();
    let missing = save_document(&root, CODE, "const DISCOUNT = 0.1;\n", &base).unwrap();
    assert_eq!(
        serde_json::to_value(&missing).unwrap(),
        serde_json::json!({ "state": "missing" })
    );
    assert!(!root.join(CODE).exists());
}

#[test]
fn what_is_not_edited_by_hand_is_refused_with_its_reason_and_left_alone() {
    let (_dir, root) = project();
    write(&root, CODE, "const DISCOUNT = 0.15;\n");
    let text = "# Текст\n";
    let base = hash_of(text.as_bytes());
    for (path, reason) in [
        ("docs/client/originals/brief.md", "верси"),
        ("docs/client/Originals/letter.md", "верси"),
        ("docs/client/brief.pdf", "PDF"),
        ("docs/mismatches/2026-12-12-1200.md", "«Файлов проекта»"),
        ("docs/summaries/2026-12-12-1200.md", "«Файлов проекта»"),
        ("docs/notes.txt", "«Файлов проекта»"),
        ("package-lock.json", "«Файлов проекта»"),
        ("node_modules/a/index.js", "«Файлов проекта»"),
        (".livingdocs.json", "точка в начале"),
        ("../outside.ts", "нужен путь от корня проекта"),
    ] {
        write(&root, path, text);

        let read = read_source(&root, path).unwrap_err().to_string();
        let saved = save_document(&root, path, "# Подмена\n", &base).unwrap_err();

        assert!(read.contains(reason), "{path}: {read}");
        assert_eq!(saved.to_string(), read);
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), text);
    }
}

#[test]
fn a_linked_code_file_is_refused_and_its_target_left_alone() {
    let (dir, root) = project();
    let outside = dir.path().join("outside.ts");
    fs::write(&outside, "const OUTSIDE = 1;\n").unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    if let Err(error) = link(&outside, &root.join("src/linked.ts")) {
        eprintln!("SKIPPED a_linked_code_file_is_refused_and_its_target_left_alone: {error}");
        return;
    }
    let base = hash_of(b"const OUTSIDE = 1;\n");

    let refused = read_source(&root, "src/linked.ts").unwrap_err().to_string();

    assert!(refused.contains("ссылка"), "{refused}");
    assert!(save_document(&root, "src/linked.ts", "const OUTSIDE = 2;\n", &base).is_err());
    assert_eq!(
        fs::read_to_string(&outside).unwrap(),
        "const OUTSIDE = 1;\n"
    );
}

#[test]
fn of_a_project_with_marked_layers_every_file_of_a_layer_is_edited_wherever_it_lies() {
    let (_dir, root) = project();
    write(
        &root,
        ".livingdocs.json",
        r#"{ "layers": { "claude_code": { "client": ["letters/2026/call.md"], "none": ["LICENSE.md"] } } }"#,
    );
    for path in ["letters/2026/call.md", "LICENSE.md", "notes/new.md"] {
        write(&root, path, "# Созвон\n");
    }

    assert!(read_source(&root, "letters/2026/call.md").is_ok());
    assert!(read_source(&root, "notes/new.md").is_ok());
    let refused = read_source(&root, "LICENSE.md").unwrap_err().to_string();
    assert!(refused.contains("«Файлов проекта»"), "{refused}");
}

#[test]
fn a_save_that_changes_a_word_leaves_every_other_line_its_own_line_end() {
    let (_dir, root) = project();
    let line = |number: usize, end: &str| format!("const LINE_{number} = {number};{end}");
    let crlf: String = (1..=60).map(|number| line(number, "\r\n")).collect();
    let lf: String = (61..=99).map(|number| line(number, "\n")).collect();
    let before = format!("{crlf}{lf}const LAST = 0;");
    for (word, new) in [
        ("LINE_10 ", "TENTH "),
        ("LINE_70 ", "SEVENTIETH "),
        ("LAST ", "END "),
    ] {
        write_bytes(&root, CODE, before.as_bytes());
        let source = read_source(&root, CODE).unwrap();
        let edited = source.text.replace(word, new);
        assert_ne!(edited, source.text);

        save_document(&root, CODE, &edited, &source.sha256).unwrap();

        assert_eq!(
            fs::read_to_string(root.join(CODE)).unwrap(),
            before.replace(word, new)
        );
    }
}

#[test]
fn a_new_line_ends_as_the_line_beside_it() {
    let (_dir, root) = project();
    for (before, edited, after) in [
        (
            "a\r\nb\r\nc\nd\ne\n",
            "a\nb\nnew\nc\nd\ne\n",
            "a\r\nb\r\nnew\r\nc\nd\ne\n",
        ),
        (
            "a\r\nb\r\nc\nd\ne\n",
            "a\nb\nc\nnew\nd\ne\n",
            "a\r\nb\r\nc\nnew\nd\ne\n",
        ),
        (
            "a\r\nb\nc\nd\n",
            "new\na\nb\nc\nd\n",
            "new\r\na\r\nb\nc\nd\n",
        ),
        ("a\r\nb\r\nc", "a\nb\nc\nnew\n", "a\r\nb\r\nc\r\nnew\r\n"),
        ("a\r\nb\r\nc\n", "a\nb\nc", "a\r\nb\r\nc"),
        ("a\r\nb\r\nc\n", "x\ny\n", "x\r\ny\r\n"),
        ("", "a\nb\n", "a\nb\n"),
    ] {
        write(&root, CODE, before);
        let base = hash_of(before.as_bytes());

        save_document(&root, CODE, edited, &base).unwrap();

        assert_eq!(
            fs::read_to_string(root.join(CODE)).unwrap(),
            after,
            "{before:?} edited to {edited:?}"
        );
    }
}

/// Listing the project tells whether a file may be edited; what is written over has to be read
/// after that, or a change made meanwhile is lost without a word.
#[test]
fn a_file_changed_while_the_project_is_listed_is_not_overwritten() {
    let (_dir, root) = project();
    for number in 0..1_500 {
        write(
            &root,
            &format!("src/part{}/file{number}.ts", number % 30),
            "",
        );
    }
    let given = "const DISCOUNT = 0.15;\n";
    write(&root, CODE, given);
    let base = hash_of(given.as_bytes());
    let started = Instant::now();
    read_source(&root, CODE).unwrap();
    let listing = started.elapsed();

    let target = root.join(CODE);
    let other = thread::spawn(move || {
        thread::sleep(listing / 4);
        fs::write(target, "const DISCOUNT = 0.2;\n").unwrap();
    });
    let outcome = save_document(&root, CODE, "const DISCOUNT = 0.1;\n", &base).unwrap();
    other.join().unwrap();

    assert_eq!(
        fs::read_to_string(root.join(CODE)).unwrap(),
        "const DISCOUNT = 0.2;\n",
        "listing took {listing:?}, the save ended as {outcome:?}"
    );
}

#[test]
fn a_file_deleted_outside_is_told_as_not_found_wherever_it_lay() {
    let (_dir, root) = project();
    for path in ["README.md", "CONTEXT.md"] {
        write(&root, path, "# Обзор\n");
        let base = read_source(&root, path).unwrap().sha256;
        fs::remove_file(root.join(path)).unwrap();

        let outcome = save_document(&root, path, "# Другой\n", &base).unwrap();

        assert_eq!(
            serde_json::to_value(&outcome).unwrap(),
            serde_json::json!({ "state": "missing" })
        );
    }
    let journal = "docs/journal/2026-12-24/session.md";
    write(&root, journal, "# Сессия\n");
    let base = read_source(&root, journal).unwrap().sha256;
    fs::remove_file(root.join(journal)).unwrap();

    let refused = save_document(&root, journal, "# Другая\n", &base).unwrap_err();

    assert_eq!(refused.to_string(), format!("{journal}: файл не найден"));
}

/// Windows finds a folder by its short name too, unless the volume keeps none.
#[cfg(windows)]
#[test]
fn the_originals_called_by_their_short_name_are_still_not_edited() {
    let (_dir, root) = project();
    write(&root, "docs/client/originals/letter.md", "# Письмо\n");
    write(&root, "docs/client/originals/2026/letter.md", "# Письмо\n");
    if !root.join("docs/client/ORIGIN~1").exists() {
        eprintln!(
            "SKIPPED the_originals_called_by_their_short_name: no short names on this volume"
        );
        return;
    }
    let base = hash_of("# Письмо\n".as_bytes());
    for path in [
        "docs/client/ORIGIN~1/letter.md",
        "docs/client/ORIGIN~1/2026/letter.md",
    ] {
        let refused = save_document(&root, path, "# Подмена\n", &base).unwrap_err();

        assert!(refused.to_string().contains("верси"), "{refused}");
        assert_eq!(fs::read_to_string(root.join(path)).unwrap(), "# Письмо\n");
    }
}
