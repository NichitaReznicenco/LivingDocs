//! Syncs run without a window (the Claude Code `Stop` hook): exit codes and the record the
//! window reads to show what the last one did.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use livingdocs_core::store_file::{project_key_name, write_json_atomically};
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

    /// Replaced whole, so a poll from the window never reads half a record.
    pub fn save(&self, project_key: &Path, record: &BackgroundRecord) -> io::Result<()> {
        write_json_atomically(&self.path_for(project_key), record)
    }

    fn path_for(&self, project_key: &Path) -> PathBuf {
        self.dir
            .join(format!("{}.json", project_key_name(project_key)))
    }
}
