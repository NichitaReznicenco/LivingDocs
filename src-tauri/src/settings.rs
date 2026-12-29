//! App settings: the mode, which tells the notebook provider and the edit model, kept as JSON in
//! the app data folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use livingdocs_core::store_file::write_json_atomically;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderChoice {
    #[default]
    #[serde(rename = "fake")]
    Fake,
    #[serde(rename = "notebooklm")]
    NotebookLm,
}

/// Normal: the person's own projects, the real notebook and Claude Code. Test: the built-in test
/// project only, the fake notebook and the fake edit model; nothing leaves the machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Normal,
    #[default]
    Test,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredSettings")]
pub struct Settings {
    pub mode: Mode,
    /// Path to the `notebooklm` executable; `None` looks it up on `PATH`.
    pub notebooklm_path: Option<String>,
    pub theme: Theme,
}

/// Settings as any version wrote them: before the mode there was only the provider, and the fake
/// one is what the test mode is now.
#[derive(Default, Deserialize)]
#[serde(default)]
struct StoredSettings {
    mode: Option<Mode>,
    provider: Option<ProviderChoice>,
    notebooklm_path: Option<String>,
    theme: Theme,
}

impl From<StoredSettings> for Settings {
    fn from(stored: StoredSettings) -> Self {
        let mode = stored.mode.unwrap_or(match stored.provider {
            Some(ProviderChoice::NotebookLm) => Mode::Normal,
            Some(ProviderChoice::Fake) | None => Mode::Test,
        });
        Self {
            mode,
            notebooklm_path: stored.notebooklm_path,
            theme: stored.theme,
        }
    }
}

/// A new provider breaks this match, right next to `ProviderChoice::ALL`, until it is listed there.
const _: fn(ProviderChoice) = |choice| match choice {
    ProviderChoice::Fake | ProviderChoice::NotebookLm => {}
};

impl ProviderChoice {
    /// Every provider: the project's files are theirs alike, so what names a file in one names it
    /// in all.
    pub const ALL: [ProviderChoice; 2] = [ProviderChoice::Fake, ProviderChoice::NotebookLm];

    /// Stable name for per-provider folders; kept equal to the serde name by a test.
    pub fn key(self) -> &'static str {
        match self {
            Self::Fake => "fake",
            Self::NotebookLm => "notebooklm",
        }
    }
}

const NOTEBOOKLM_ON_PATH: &str = "notebooklm";

impl Settings {
    pub fn provider(&self) -> ProviderChoice {
        match self.mode {
            Mode::Normal => ProviderChoice::NotebookLm,
            Mode::Test => ProviderChoice::Fake,
        }
    }

    /// A blank path means `PATH`; quotes from Explorer's "Copy as path" are dropped.
    pub fn notebooklm_program(&self) -> &str {
        self.notebooklm_path
            .as_deref()
            .map(|path| path.trim().trim_matches('"').trim())
            .filter(|path| !path.is_empty())
            .unwrap_or(NOTEBOOKLM_ON_PATH)
    }
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Settings are a convenience, not data: a missing or damaged file means the defaults.
    pub fn load(&self) -> Settings {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Replaced whole, so a crash mid-write leaves the previous settings intact.
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        write_json_atomically(&self.path, settings)
    }
}

/// The own folder opened last, in a file of its own: the window saves the settings whole as it
/// read them, and would bring an older folder back.
pub struct LastProjectStore {
    path: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct LastProject {
    root: PathBuf,
}

impl LastProjectStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// A convenience as well: a missing or damaged file, or a folder no longer there, is none.
    pub fn load(&self) -> Option<PathBuf> {
        self.recorded().filter(|root| root.is_dir())
    }

    pub fn keep(&self, root: &Path) -> io::Result<()> {
        if self.recorded().as_deref() == Some(root) {
            return Ok(());
        }
        write_json_atomically(
            &self.path,
            &LastProject {
                root: root.to_path_buf(),
            },
        )
    }

    fn recorded(&self) -> Option<PathBuf> {
        let text = fs::read_to_string(&self.path).ok()?;
        let last: LastProject = serde_json::from_str(&text).ok()?;
        Some(last.root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, SettingsStore) {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path().join("settings.json"));
        (dir, store)
    }

    #[test]
    fn first_launch_is_in_the_test_mode_with_the_fake_provider() {
        let (_dir, store) = store();

        assert_eq!(store.load().mode, Mode::Test);
        assert_eq!(store.load().provider(), ProviderChoice::Fake);
    }

    #[test]
    fn the_normal_mode_works_through_the_real_notebook() {
        let normal = Settings {
            mode: Mode::Normal,
            ..Settings::default()
        };

        assert_eq!(normal.provider(), ProviderChoice::NotebookLm);
    }

    #[test]
    fn settings_saved_with_a_provider_open_in_its_mode() {
        let (dir, store) = store();
        let saved = |provider: &str| {
            fs::write(
                dir.path().join("settings.json"),
                format!(r#"{{ "provider": "{provider}", "notebooklm_path": "C:\\nb.exe", "theme": "dark" }}"#),
            )
            .unwrap();
            store.load()
        };

        let fake = saved("fake");
        let real = saved("notebooklm");

        assert_eq!(fake.mode, Mode::Test);
        assert_eq!(real.mode, Mode::Normal);
        assert_eq!(real.notebooklm_path.as_deref(), Some("C:\\nb.exe"));
        assert_eq!(real.theme, Theme::Dark);
    }

    #[test]
    fn mode_is_saved_by_its_name() {
        let saved = |mode| {
            serde_json::to_value(Settings {
                mode,
                ..Settings::default()
            })
            .unwrap()
        };

        assert_eq!(saved(Mode::Test)["mode"], "test");
        assert_eq!(saved(Mode::Normal)["mode"], "normal");
    }

    #[test]
    fn folder_key_matches_the_saved_name() {
        for choice in [ProviderChoice::Fake, ProviderChoice::NotebookLm] {
            assert_eq!(serde_json::to_value(choice).unwrap(), choice.key());
        }
    }

    #[test]
    fn saved_settings_survive_a_restart() {
        let (dir, store) = store();
        let chosen = Settings {
            mode: Mode::Normal,
            notebooklm_path: Some("C:\\venv\\Scripts\\notebooklm.exe".into()),
            theme: Theme::System,
        };

        store.save(&chosen).unwrap();

        assert_eq!(
            SettingsStore::new(dir.path().join("settings.json")).load(),
            chosen
        );
    }

    #[test]
    fn blank_or_quoted_cli_path_is_normalised() {
        let with_path = |path: &str| Settings {
            mode: Mode::Normal,
            notebooklm_path: Some(path.into()),
            ..Settings::default()
        };

        assert_eq!(Settings::default().notebooklm_program(), "notebooklm");
        assert_eq!(with_path("  ").notebooklm_program(), "notebooklm");
        assert_eq!(
            with_path(r#""C:\venv\notebooklm.exe" "#).notebooklm_program(),
            r"C:\venv\notebooklm.exe"
        );
    }

    #[test]
    fn first_launch_follows_the_system_theme() {
        let (_dir, store) = store();

        assert_eq!(store.load().theme, Theme::System);
    }

    #[test]
    fn chosen_theme_survives_a_restart() {
        let (dir, store) = store();
        let chosen = Settings {
            theme: Theme::Dark,
            ..Settings::default()
        };

        store.save(&chosen).unwrap();

        assert_eq!(
            SettingsStore::new(dir.path().join("settings.json"))
                .load()
                .theme,
            Theme::Dark
        );
    }

    #[test]
    fn settings_saved_before_themes_keep_their_provider_and_follow_the_system() {
        let (dir, store) = store();
        fs::write(
            dir.path().join("settings.json"),
            r#"{ "provider": "notebooklm", "notebooklm_path": null }"#,
        )
        .unwrap();

        let loaded = store.load();

        assert_eq!(loaded.mode, Mode::Normal);
        assert_eq!(loaded.theme, Theme::System);
    }

    #[test]
    fn theme_is_saved_by_its_name() {
        assert_eq!(
            serde_json::to_value(Settings {
                theme: Theme::Light,
                ..Settings::default()
            })
            .unwrap()["theme"],
            "light"
        );
    }

    #[test]
    fn damaged_settings_fall_back_to_defaults() {
        let (dir, store) = store();
        fs::write(dir.path().join("settings.json"), "{ provider: ").unwrap();

        assert_eq!(store.load(), Settings::default());
    }
}
