//! App settings: which notebook provider syncs go through, kept as JSON in the app data folder.

use std::fs;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderChoice {
    #[default]
    #[serde(rename = "fake")]
    Fake,
    #[serde(rename = "notebooklm")]
    NotebookLm,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub provider: ProviderChoice,
    /// Path to the `notebooklm` executable; `None` looks it up on `PATH`.
    pub notebooklm_path: Option<String>,
}

impl ProviderChoice {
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

    /// Temp file plus rename, so a crash mid-write leaves the previous settings intact.
    pub fn save(&self, settings: &Settings) -> io::Result<()> {
        let json = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temp = self.path.with_extension("json.tmp");
        fs::write(&temp, json)?;
        fs::rename(&temp, &self.path)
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
    fn first_launch_uses_the_fake_provider() {
        let (_dir, store) = store();

        assert_eq!(store.load().provider, ProviderChoice::Fake);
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
            provider: ProviderChoice::NotebookLm,
            notebooklm_path: Some("C:\\venv\\Scripts\\notebooklm.exe".into()),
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
            provider: ProviderChoice::NotebookLm,
            notebooklm_path: Some(path.into()),
        };

        assert_eq!(Settings::default().notebooklm_program(), "notebooklm");
        assert_eq!(with_path("  ").notebooklm_program(), "notebooklm");
        assert_eq!(
            with_path(r#""C:\venv\notebooklm.exe" "#).notebooklm_program(),
            r"C:\venv\notebooklm.exe"
        );
    }

    #[test]
    fn damaged_settings_fall_back_to_defaults() {
        let (dir, store) = store();
        fs::write(dir.path().join("settings.json"), "{ provider: ").unwrap();

        assert_eq!(store.load(), Settings::default());
    }
}
