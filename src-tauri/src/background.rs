//! Syncs run without a window (the Claude Code `Stop` hook): exit codes and the record the
//! window reads to show what the last one did.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use livingdocs_core::package::hex_sha256;
use livingdocs_core::sync::SyncSummary;
use serde::{Deserialize, Serialize};

use crate::commands::CommandError;

/// Never 2: for a `Stop` hook that code keeps Claude from stopping and continues the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadlessExit {
    Synced,
    NotSynced,
    PartlySynced,
    Usage,
}

impl HeadlessExit {
    pub fn code(self) -> i32 {
        match self {
            Self::Synced => 0,
            Self::NotSynced => 1,
            Self::PartlySynced => 3,
            Self::Usage => 64,
        }
    }
}

/// What a headless sync tells its caller: the exit code and one line for stdout or stderr.
#[derive(Debug)]
pub struct BackgroundRun {
    pub exit: HeadlessExit,
    pub report: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundRecord {
    pub root: String,
    /// RFC 3339 with the local offset, as the window parses it.
    pub finished_at: String,
    #[serde(flatten)]
    pub outcome: BackgroundOutcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum BackgroundOutcome {
    Synced { summary: SyncSummary },
    Failed { error: CommandError },
}

/// One JSON file per project, named like its manifest: the SHA-256 of the canonical root.
pub struct BackgroundStore {
    dir: PathBuf,
}

impl BackgroundStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// A record is only news for the window: a missing or damaged one is simply none.
    pub fn load(&self, project_key: &Path) -> Option<BackgroundRecord> {
        let text = fs::read_to_string(self.path_for(project_key)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Temp file plus rename, so a poll from the window never reads half a record.
    pub fn save(&self, project_key: &Path, record: &BackgroundRecord) -> io::Result<()> {
        let json = serde_json::to_string_pretty(record).map_err(io::Error::other)?;
        let path = self.path_for(project_key);
        let temp = path.with_extension("json.tmp");
        fs::create_dir_all(&self.dir)?;
        fs::write(&temp, json)?;
        fs::rename(&temp, &path)
    }

    fn path_for(&self, project_key: &Path) -> PathBuf {
        let name = hex_sha256(project_key.as_os_str().as_encoded_bytes());
        self.dir.join(format!("{name}.json"))
    }
}
