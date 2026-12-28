//! Where the app keeps its data: the OS data folder plus the identifier from `tauri.conf.json`,
//! or the folder `LIVINGDOCS_DATA_DIR` names for one launch, so the very build a person uses can
//! be checked without touching their data.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use glob::Pattern;
use tauri::Config;
use tauri::utils::config::FsScope;

const VARIABLE: &str = "LIVINGDOCS_DATA_DIR";
/// How `tauri.conf.json` names the data folder in the access rules.
const CONFIGURED: &str = "$APPDATA";
const NO_SYSTEM_FOLDER: &str = "Папка данных приложения не найдена";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    path: PathBuf,
    chosen: bool,
}

impl DataDir {
    pub fn of_launch(identifier: &str) -> Result<Self, String> {
        locate(std::env::var_os(VARIABLE), identifier)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where the window keeps its WebView2 profile when that is not the usual place: beside the
    /// data in a chosen folder, so a check shares no `localStorage` with the person's window.
    pub fn window_profile(&self) -> Option<&Path> {
        self.chosen.then_some(&self.path)
    }

    /// Tauri knows only the folder named after the identifier. For a chosen one the media rules
    /// are pointed there, and the windows are left for the app to open in `window_profile`.
    pub fn apply_to(&self, config: &mut Config) {
        if !self.chosen {
            return;
        }
        let folder = as_pattern(&self.path);
        let rules: Vec<&mut PathBuf> = match &mut config.app.security.asset_protocol.scope {
            FsScope::AllowedPaths(allow) => allow.iter_mut().collect(),
            FsScope::Scope { allow, deny, .. } => allow.iter_mut().chain(deny).collect(),
        };
        for rule in rules {
            if let Ok(inside) = rule.strip_prefix(CONFIGURED) {
                *rule = folder.join(inside);
            }
        }
        for window in &mut config.app.windows {
            window.create = false;
        }
    }
}

/// The folder as an access rule matches it. Links and short names are resolved, as Tauri resolves
/// them in the path it is asked for, and a bracket in a name is a letter, not a pattern.
fn as_pattern(folder: &Path) -> PathBuf {
    let resolved = fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let resolved = resolved.to_string_lossy();
    match resolved.strip_prefix(r"\\?\") {
        Some(on_a_drive) if !on_a_drive.starts_with(r"UNC\") => Pattern::escape(on_a_drive),
        _ => Pattern::escape(&folder.to_string_lossy()),
    }
    .into()
}

/// A chosen folder is created and kept without `..`: Tauri refuses the window media whose path
/// has it.
fn locate(chosen: Option<OsString>, identifier: &str) -> Result<DataDir, String> {
    let Some(chosen) = chosen else {
        return dirs::data_dir()
            .map(|dir| DataDir {
                path: dir.join(identifier),
                chosen: false,
            })
            .ok_or_else(|| NO_SYSTEM_FOLDER.to_string());
    };
    let path = PathBuf::from(chosen);
    if path.as_os_str().is_empty() {
        return Err(format!(
            "{VARIABLE}: значение пустое — задайте полный путь к папке данных или уберите \
             переменную"
        ));
    }
    if !path.is_absolute() {
        return Err(format!(
            "{VARIABLE}: нужен полный путь к папке данных, а задано «{}»",
            path.display()
        ));
    }
    let path = std::path::absolute(&path).unwrap_or(path);
    fs::create_dir_all(&path)
        .map_err(|error| format!("{VARIABLE}: папку «{}» не создать: {error}", path.display()))?;
    Ok(DataDir { path, chosen: true })
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTIFIER: &str = "dev.livingdocs.desktop";

    fn config() -> Config {
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap()
    }

    fn media_patterns(config: &Config) -> Vec<PathBuf> {
        match &config.app.security.asset_protocol.scope {
            FsScope::AllowedPaths(allow) => allow.clone(),
            other => panic!("the media access is no longer a plain list: {other:?}"),
        }
    }

    #[cfg(windows)]
    #[test]
    fn without_the_variable_the_data_stays_in_the_system_folder() {
        let roaming = PathBuf::from(std::env::var_os("APPDATA").unwrap());

        let found = locate(None, IDENTIFIER).unwrap();

        assert_eq!(found.path(), roaming.join("dev.livingdocs.desktop"));
    }

    #[test]
    fn a_folder_that_is_not_there_yet_is_created_and_used_as_it_is() {
        let temp = tempfile::tempdir().unwrap();
        let asked = temp.path().join("проверка").join("данные");

        let found = locate(Some(asked.clone().into()), IDENTIFIER).unwrap();

        assert_eq!(found.path(), asked);
        assert!(asked.is_dir());
    }

    /// Tauri refuses the window any file whose path has `..` in it, so media would not open.
    #[cfg(windows)]
    #[test]
    fn a_step_up_in_the_path_is_resolved() {
        let temp = tempfile::tempdir().unwrap();
        let asked = temp.path().join("app").join("..").join("check-data");

        let found = locate(Some(asked.into()), IDENTIFIER).unwrap();

        assert_eq!(found.path(), temp.path().join("check-data"));
        assert!(temp.path().join("check-data").is_dir());
    }

    #[test]
    fn an_empty_value_is_refused_by_the_name_of_the_variable() {
        let refusal = locate(Some(OsString::new()), IDENTIFIER).unwrap_err();

        assert_eq!(
            refusal,
            "LIVINGDOCS_DATA_DIR: значение пустое — задайте полный путь к папке данных или \
             уберите переменную"
        );
    }

    #[test]
    fn a_relative_path_is_refused() {
        let refusal = locate(Some(OsString::from("check-data")), IDENTIFIER).unwrap_err();

        assert_eq!(
            refusal,
            "LIVINGDOCS_DATA_DIR: нужен полный путь к папке данных, а задано «check-data»"
        );
    }

    #[test]
    fn a_folder_that_cannot_be_created_is_refused() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("notes.txt");
        fs::write(&file, "заметки").unwrap();
        let through_a_file = file.join("data");

        for asked in [&file, &through_a_file] {
            let refusal = locate(Some(asked.clone().into()), IDENTIFIER).unwrap_err();

            let expected = format!(
                "LIVINGDOCS_DATA_DIR: папку «{}» не создать: ",
                asked.display()
            );
            assert!(refusal.starts_with(&expected), "{refusal}");
        }
        assert_eq!(fs::read_to_string(&file).unwrap(), "заметки");
    }

    #[test]
    fn without_the_variable_the_window_is_set_up_as_configured() {
        let mut set_up = config();

        locate(None, IDENTIFIER).unwrap().apply_to(&mut set_up);

        assert_eq!(set_up, config());
        assert_eq!(locate(None, IDENTIFIER).unwrap().window_profile(), None);
    }

    /// The rules of the configuration move as they are, so a check sees a kind of media whose
    /// extension was forgotten there. A bracket in the folder's name is a letter, not a pattern.
    #[cfg(windows)]
    #[test]
    fn a_chosen_folder_opens_its_media_and_nothing_else_to_the_window() {
        let temp = tempfile::tempdir().unwrap();
        let resolved = fs::canonicalize(temp.path()).unwrap();
        let resolved = resolved.to_str().unwrap().trim_start_matches(r"\\?\");
        let asked = temp.path().join("check [1]");
        let mut set_up = config();

        locate(Some(asked.into()), IDENTIFIER)
            .unwrap()
            .apply_to(&mut set_up);

        assert_eq!(
            media_patterns(&set_up),
            [
                format!(r"{resolved}\check [[]1[]]\media\**\*.m4a"),
                format!(r"{resolved}\check [[]1[]]\media\**\*.mp4"),
                format!(r"{resolved}\check [[]1[]]\media\**\*.png"),
            ]
            .map(PathBuf::from)
        );
    }

    /// Tauri opens the configured windows itself, always in the profile named after the
    /// identifier: with a chosen folder they are left for the app to open in its own.
    #[test]
    fn a_chosen_folder_keeps_the_profile_of_the_window_too() {
        let temp = tempfile::tempdir().unwrap();
        let mut set_up = config();

        let chosen = locate(Some(temp.path().into()), IDENTIFIER).unwrap();
        chosen.apply_to(&mut set_up);

        assert_eq!(chosen.window_profile(), Some(temp.path()));
        assert!(!set_up.app.windows.is_empty());
        assert!(set_up.app.windows.iter().all(|window| !window.create));
    }
}
