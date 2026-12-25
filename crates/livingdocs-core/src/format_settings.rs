//! The settings of Prettier a project keeps for a file, read as data: the nearest ones on the way from
//! the file's folder up to the root of the project, as Prettier looks for them. Settings that are a
//! program, or are written in a language the app does not read, are never run and only named, so the
//! person knows the text was aligned without them.

use std::fs;
use std::path::Path;

use ignore::overrides::OverrideBuilder;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::composer::stays_inside;
use crate::draft_path;
use crate::sync::{SyncError, project_key};

/// Where Prettier keeps its settings, in the order it looks for them in one folder.
const SETTINGS_FILES: [&str; 20] = [
    PACKAGE,
    PACKAGE_YAML,
    ".prettierrc",
    ".prettierrc.json",
    ".prettierrc.yml",
    ".prettierrc.yaml",
    ".prettierrc.json5",
    ".prettierrc.js",
    "prettier.config.js",
    ".prettierrc.ts",
    "prettier.config.ts",
    ".prettierrc.mjs",
    "prettier.config.mjs",
    ".prettierrc.mts",
    "prettier.config.mts",
    ".prettierrc.cjs",
    "prettier.config.cjs",
    ".prettierrc.cts",
    "prettier.config.cts",
    ".prettierrc.toml",
];
/// These two are Prettier's only when they name it.
const PACKAGE: &str = "package.json";
const PACKAGE_YAML: &str = "package.yaml";
const PRETTIER: &str = "prettier";
/// The settings that may be JSON.
const READ: [&str; 3] = [PACKAGE, ".prettierrc", ".prettierrc.json"];

/// No settings are longer; a file named so by mistake is not read whole.
const MOST_BYTES: u64 = 1024 * 1024;

/// `options` hold for the file asked about, the overrides for it included, and are from `file`;
/// `unread` is the file found in its place that the app does not read. Both paths are from the root.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct FormatSettings {
    pub options: Map<String, Value>,
    pub file: Option<String>,
    pub unread: Option<String>,
}

/// What one of the settings files comes to.
enum Found {
    Settings(Map<String, Value>),
    Unread,
}

/// The settings of Prettier for the file at `path`, whether it is there or not.
pub fn format_settings(root: &Path, path: &str) -> Result<FormatSettings, SyncError> {
    project_key(root)?;
    let path = draft_path::plain_relative(path)
        .map_err(|problem| draft_path::refusal(path, &problem.reason()))?;
    for folder in Path::new(&path).ancestors().skip(1) {
        for name in SETTINGS_FILES {
            let file = joined(folder, name);
            let Some(found) = read(root, &file, name) else {
                continue;
            };
            return Ok(match found {
                Found::Settings(settings) => FormatSettings {
                    options: for_file(settings, folder, &path),
                    file: Some(file),
                    unread: None,
                },
                Found::Unread => FormatSettings {
                    unread: Some(file),
                    ..FormatSettings::default()
                },
            });
        }
    }
    Ok(FormatSettings::default())
}

/// `None` when there is no such file, or it has nothing to do with Prettier.
fn read(root: &Path, file: &str, name: &str) -> Option<Found> {
    let metadata = fs::symlink_metadata(root.join(file)).ok()?;
    if !metadata.is_file() || !stays_inside(root, file) || metadata.len() > MOST_BYTES {
        return None;
    }
    let text = || fs::read_to_string(root.join(file)).unwrap_or_default();
    if name == PACKAGE_YAML {
        let names_it = text().lines().any(|line| line.starts_with("prettier:"));
        return names_it.then_some(Found::Unread);
    }
    if !READ.contains(&name) {
        return Some(Found::Unread);
    }
    let read = serde_json::from_str::<Value>(text().trim_start_matches('\u{feff}'));
    if name == PACKAGE {
        return match read.ok()?.get_mut(PRETTIER)?.take() {
            Value::Object(settings) => Some(Found::Settings(settings)),
            _ => Some(Found::Unread),
        };
    }
    match read {
        Ok(Value::Object(settings)) => Some(Found::Settings(settings)),
        _ => Some(Found::Unread),
    }
}

/// The settings with those of `overrides` that name the file at `path` put over them.
fn for_file(mut settings: Map<String, Value>, folder: &Path, path: &str) -> Map<String, Value> {
    let overrides = settings.remove("overrides");
    settings.remove("$schema");
    let path = Path::new(path)
        .strip_prefix(folder)
        .unwrap_or(Path::new(path));
    for one in overrides
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let named = names(&one["files"], path) && !names(&one["excludeFiles"], path);
        if let (true, Some(options)) = (named, one["options"].as_object()) {
            settings.extend(options.clone());
        }
    }
    settings
}

/// Whether one of the patterns, a text or a list of them, names the file: one without a slash names
/// it in any folder, as in `.gitignore`, one with a slash by its whole path.
fn names(patterns: &Value, path: &Path) -> bool {
    let patterns: Vec<&str> = match patterns {
        Value::String(pattern) => vec![pattern],
        Value::Array(patterns) => patterns.iter().filter_map(Value::as_str).collect(),
        _ => return false,
    };
    let mut builder = OverrideBuilder::new("");
    for pattern in patterns {
        /* A pattern that cannot be read names nothing. */
        let _ = builder.add(pattern);
    }
    builder
        .build()
        .is_ok_and(|named| named.matched(path, false).is_whitelist())
}

fn joined(folder: &Path, name: &str) -> String {
    let folder = folder.to_string_lossy();
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}
