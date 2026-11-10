use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use livingdocs_core::notebooklm_provider::{CliOutput, CliRunner};
use livingdocs_core::provider::ProviderError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub args: Vec<String>,
    pub stdin: Option<String>,
}

/// Replays canned CLI outputs in order and records every call it receives.
#[derive(Default)]
pub struct ScriptedRunner {
    replies: Mutex<VecDeque<CliOutput>>,
    calls: Mutex<Vec<Call>>,
}

impl ScriptedRunner {
    pub fn replying(replies: impl IntoIterator<Item = CliOutput>) -> Self {
        Self {
            replies: Mutex::new(replies.into_iter().collect()),
            calls: Mutex::default(),
        }
    }

    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl CliRunner for &ScriptedRunner {
    fn run(&self, args: &[&str], stdin: Option<&str>) -> Result<CliOutput, ProviderError> {
        self.calls.lock().unwrap().push(Call {
            args: args.iter().map(|a| a.to_string()).collect(),
            stdin: stdin.map(str::to_string),
        });
        Ok(self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("more CLI calls than scripted replies"))
    }
}

pub fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/notebooklm")
        .join(format!("{name}.json"));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

pub fn ok(name: &str) -> CliOutput {
    exit(0, name)
}

pub fn exit(code: i32, name: &str) -> CliOutput {
    CliOutput {
        exit_code: Some(code),
        stdout: fixture(name),
        stderr: String::new(),
    }
}

/// The same reply with diagnostics on stderr, as notebooklm-py logs retried server errors there.
pub fn with_stderr(reply: CliOutput, stderr: &str) -> CliOutput {
    CliOutput {
        stderr: stderr.to_string(),
        ..reply
    }
}

pub fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|a| a.to_string()).collect()
}
