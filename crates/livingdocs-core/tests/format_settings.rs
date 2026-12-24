mod common;

use std::fs;
use std::path::Path;

use common::write;
use livingdocs_core::format_settings::{FormatSettings, format_settings};
use serde_json::{Value, json};

const CODE: &str = "web/src/app.ts";

fn settings(root: &Path, path: &str) -> FormatSettings {
    format_settings(root, path).unwrap()
}

/// The options found and the file they are from.
fn found(root: &Path, path: &str) -> (Value, Option<String>) {
    let settings = settings(root, path);
    assert_eq!(settings.unread, None);
    (Value::Object(settings.options), settings.file)
}

#[test]
fn a_project_without_settings_has_none() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "package.json", r#"{ "name": "cafe" }"#);
    write(root.path(), "package.yaml", "name: cafe\n");

    assert_eq!(settings(root.path(), CODE), FormatSettings::default());
}

#[test]
fn the_settings_nearest_to_the_file_hold_and_the_farther_ones_do_not_add_to_them() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    write(
        root,
        "package.json",
        r#"{ "prettier": { "semi": false, "tabWidth": 8 } }"#,
    );

    assert_eq!(
        found(root, CODE),
        (
            json!({ "semi": false, "tabWidth": 8 }),
            Some("package.json".to_string())
        )
    );

    write(
        root,
        "web/.prettierrc.json",
        r#"{ "tabWidth": 4, "$schema": "x" }"#,
    );
    assert_eq!(
        found(root, CODE),
        (
            json!({ "tabWidth": 4 }),
            Some("web/.prettierrc.json".to_string())
        )
    );

    write(root, "web/.prettierrc", "\u{feff}{ \"tabWidth\": 3 }\n");
    assert_eq!(
        found(root, CODE),
        (
            json!({ "tabWidth": 3 }),
            Some("web/.prettierrc".to_string())
        )
    );
    assert_eq!(found(root, "docs/a.md").1, Some("package.json".to_string()));
    assert_eq!(found(root, "README.md").1, Some("package.json".to_string()));
}

#[test]
fn an_override_holds_for_the_files_it_names_from_the_folder_of_the_settings() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let given = json!({
        "semi": true,
        "overrides": [
            { "files": "*.{ts,tsx}", "options": { "semi": false } },
            { "files": ["src/legacy/**/*.ts", "*.css"], "excludeFiles": "*.min.ts", "options": { "tabWidth": 8 } },
            { "files": "legacy/*.ts", "options": { "useTabs": true } },
            { "options": { "singleQuote": true } },
        ],
    });
    write(root, "web/.prettierrc", &given.to_string());

    for (path, options) in [
        ("web/src/app.ts", json!({ "semi": false })),
        (
            "web/src/legacy/old/a.ts",
            json!({ "semi": false, "tabWidth": 8 }),
        ),
        ("web/src/legacy/old/a.min.ts", json!({ "semi": false })),
        ("web/src/app.css", json!({ "semi": true, "tabWidth": 8 })),
        ("web/legacy/a.ts", json!({ "semi": false, "useTabs": true })),
        ("web/src/app.js", json!({ "semi": true })),
    ] {
        assert_eq!(found(root, path).0, options, "{path}");
    }
}

#[test]
fn settings_that_are_a_program_or_in_another_language_are_named_and_not_read() {
    for (file, text) in [
        ("web/prettier.config.js", "throw new Error('run');"),
        ("web/.prettierrc.mjs", "export default {};"),
        ("web/.prettierrc.toml", "tabWidth = 4\n"),
        ("web/.prettierrc.yaml", "tabWidth: 4\n"),
        ("web/.prettierrc.json5", "{ tabWidth: 4 }"),
        ("web/.prettierrc", "tabWidth: 4\n"),
        ("web/.prettierrc.json", "{ \"tabWidth\": "),
        (
            "web/package.json",
            r#"{ "prettier": "@cafe/prettier-config" }"#,
        ),
        ("web/package.yaml", "name: cafe\nprettier:\n  semi: false\n"),
    ] {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "package.json",
            r#"{ "prettier": { "semi": false } }"#,
        );
        write(root.path(), file, text);

        let expected = FormatSettings {
            unread: Some(file.to_string()),
            ..FormatSettings::default()
        };
        assert_eq!(settings(root.path(), CODE), expected, "{file}");
    }
}

#[test]
fn settings_outside_the_project_are_not_looked_for() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("cafe");
    fs::create_dir_all(&root).unwrap();
    write(dir.path(), ".prettierrc", r#"{ "semi": false }"#);

    assert_eq!(settings(&root, CODE), FormatSettings::default());
    assert!(format_settings(&root, "../app.ts").is_err());
}
