//! A run of the Claude Code CLI on the person's own subscription, with read-only tools and none
//! of their customisations, in a mirror of the project. It answers with JSON by a schema
//! (`structured_output` of `--output-format json`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use thiserror::Error;

use crate::bounded_process::{BoundedRunner, Cancel, RunStop};
use crate::notebooklm_provider::CliOutput;

/// Looked up on `PATH`; there is no setting for it.
pub const CLAUDE_ON_PATH: &str = "claude";
const MODEL: &str = "sonnet";
const EFFORT: &str = "medium";
const READ_ONLY_TOOLS: &str = "Read,Grep,Glob";
/// With a key in the environment the CLI bills the key, not the subscription, even when signed in
/// (live check, ticket 052).
const API_KEY_VARIABLE: &str = "ANTHROPIC_API_KEY";
/// What a signed-out CLI tells, whole, so that a failure merely naming a `/login` page is not taken
/// for it. Live: "Not logged in · Please run /login"; a bad key says "Fix external API key" instead.
const SIGN_IN_HINT: &str = "Please run /login";
/// The result's subtype when the model never fitted its answer to the schema.
const GAVE_UP_ON_SCHEMA: &str = "error_max_structured_output_retries";
const EXCERPT_CHARS: usize = 300;

/// Why a run gave no answer.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ClaudeCodeError {
    /// Only `claude.exe` is looked for: an npm install leaves a `claude.cmd`, and the schema
    /// passed as an argument would go through cmd.exe's parsing.
    #[error(
        "Нужен Claude Code: установите и войдите. Ставили через npm — выполните «claude install»"
    )]
    NotInstalled,
    #[error("Войдите в Claude Code")]
    NotSignedIn,
    #[error("Claude Code не ответил вовремя")]
    TimedOut,
    #[error("Прогон Claude Code отменён")]
    Cancelled,
    #[error("Claude Code вернул неразборчивый ответ: {0}")]
    Unreadable(String),
    #[error("Claude Code не сработал: {0}")]
    Failed(String),
}

/// The process boundary: runs `claude <args>` in `cwd` with `stdin`.
pub trait ClaudeRunner {
    fn run(&self, args: &[&str], cwd: &Path, stdin: &str) -> Result<CliOutput, RunStop>;
}

impl ClaudeRunner for BoundedRunner {
    fn run(&self, args: &[&str], cwd: &Path, stdin: &str) -> Result<CliOutput, RunStop> {
        BoundedRunner::run(self, args, cwd, stdin)
    }
}

/// How the app runs `program`: within `timeout`, until `cancel`, without an API key.
pub(crate) fn runner(
    program: impl Into<PathBuf>,
    timeout: Duration,
    cancel: Cancel,
) -> BoundedRunner {
    BoundedRunner::new(program, timeout, cancel).without_env(API_KEY_VARIABLE)
}

/// What an answer must look like: its JSON schema, and what its errors call that schema, as in
/// «схему правок».
pub(crate) struct AnswerSchema<'a> {
    pub(crate) schema: &'a Value,
    pub(crate) of: &'a str,
}

/// Asks Claude Code `request` about the files of `mirror`. The request goes over stdin: it is far
/// too long for a command line.
pub(crate) fn ask<T: DeserializeOwned>(
    runner: &impl ClaudeRunner,
    mirror: &Path,
    request: &str,
    answer: &AnswerSchema,
) -> Result<T, ClaudeCodeError> {
    let schema = answer.schema.to_string();
    let args = [
        "-p",
        "--safe-mode",
        "--restricted",
        "--strict-mcp-config",
        "--tools",
        READ_ONLY_TOOLS,
        "--no-session-persistence",
        "--output-format",
        "json",
        "--json-schema",
        &schema,
        "--model",
        MODEL,
        "--effort",
        EFFORT,
    ];
    let output = runner
        .run(&args, mirror, request)
        .map_err(|stop| match stop {
            RunStop::NotFound => ClaudeCodeError::NotInstalled,
            RunStop::TimedOut => ClaudeCodeError::TimedOut,
            RunStop::Cancelled => ClaudeCodeError::Cancelled,
            RunStop::Failed(reason) => ClaudeCodeError::Failed(reason),
        })?;
    read_reply(&output, answer.of)
}

/// The result object `--output-format json` prints.
#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    is_error: bool,
    #[serde(default)]
    subtype: String,
    result: Option<String>,
    structured_output: Option<Value>,
}

fn read_reply<T: DeserializeOwned>(output: &CliOutput, of: &str) -> Result<T, ClaudeCodeError> {
    let Ok(reply) = serde_json::from_str::<Reply>(output.stdout.trim()) else {
        return Err(without_reply(output));
    };
    let text = reply.result.unwrap_or_default();
    if reply.is_error {
        return Err(match () {
            _ if text.contains(SIGN_IN_HINT) => ClaudeCodeError::NotSignedIn,
            _ if reply.subtype == GAVE_UP_ON_SCHEMA => {
                ClaudeCodeError::Unreadable(format!("модель так и не уложила ответ в схему {of}"))
            }
            _ if text.trim().is_empty() => ClaudeCodeError::Failed(reply.subtype),
            _ => ClaudeCodeError::Failed(excerpt(&text)),
        });
    }
    let Some(structured) = reply.structured_output else {
        return Err(ClaudeCodeError::Unreadable(format!(
            "ответа по схеме {of} нет, только текст: {}",
            excerpt(&text)
        )));
    };
    serde_json::from_value(structured)
        .map_err(|error| ClaudeCodeError::Unreadable(format!("ответ не по схеме {of}: {error}")))
}

/// What the CLI printed when it printed no result object.
fn without_reply(output: &CliOutput) -> ClaudeCodeError {
    let printed = [&output.stderr, &output.stdout]
        .into_iter()
        .map(|text| text.trim())
        .find(|text| !text.is_empty())
        .map(excerpt)
        .unwrap_or_default();
    match output.exit_code {
        _ if printed.contains(SIGN_IN_HINT) => ClaudeCodeError::NotSignedIn,
        Some(0) => ClaudeCodeError::Unreadable(printed),
        code => ClaudeCodeError::Failed(format!(
            "claude завершился {}: {printed}",
            code.map_or_else(|| "без кода".to_string(), |code| format!("с кодом {code}"))
        )),
    }
}

fn excerpt(text: &str) -> String {
    text.chars().take(EXCERPT_CHARS).collect()
}
