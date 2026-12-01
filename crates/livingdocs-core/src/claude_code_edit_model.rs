//! The real edit model: the Claude Code CLI, run on the person's own subscription, with read-only
//! tools and none of their customisations, in the mirror of the project. It answers with JSON by
//! the schema of the edits (`structured_output` of `--output-format json`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::bounded_process::{BoundedRunner, Cancel, RunStop};
use crate::edits::{EditModel, EditModelError, SuggestedEdit};
use crate::notebooklm_provider::CliOutput;

/// Looked up on `PATH`; there is no setting for it.
pub const CLAUDE_ON_PATH: &str = "claude";
/// About ten times the longest live run (ticket 052: 11–17 s for a three-agreement discussion on
/// LivingDocs), so a larger discussion still fits and a hung run does not hold the window long.
const RUN_TIMEOUT: Duration = Duration::from_secs(3 * 60);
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

/// The process boundary: runs `claude <args>` in `cwd` with `stdin`.
pub trait EditRunner {
    fn run(&self, args: &[&str], cwd: &Path, stdin: &str) -> Result<CliOutput, RunStop>;
}

impl EditRunner for BoundedRunner {
    fn run(&self, args: &[&str], cwd: &Path, stdin: &str) -> Result<CliOutput, RunStop> {
        BoundedRunner::run(self, args, cwd, stdin)
    }
}

/// How the app runs `program`: within the run's time limit, until `cancel`, without an API key.
pub fn claude_runner(program: impl Into<PathBuf>, cancel: Cancel) -> BoundedRunner {
    BoundedRunner::new(program, RUN_TIMEOUT, cancel).without_env(API_KEY_VARIABLE)
}

pub struct ClaudeCodeEditModel<R> {
    runner: R,
}

impl<R: EditRunner> ClaudeCodeEditModel<R> {
    pub fn new(runner: R) -> Self {
        Self { runner }
    }
}

impl<R: EditRunner> EditModel for ClaudeCodeEditModel<R> {
    /// The request goes over stdin: it is far too long for a command line.
    fn propose(&self, mirror: &Path, request: &str) -> Result<Vec<SuggestedEdit>, EditModelError> {
        let schema = edits_schema().to_string();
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
        let output = self
            .runner
            .run(&args, mirror, request)
            .map_err(|stop| match stop {
                RunStop::NotFound => EditModelError::NotInstalled,
                RunStop::TimedOut => EditModelError::TimedOut,
                RunStop::Cancelled => EditModelError::Cancelled,
                RunStop::Failed(reason) => EditModelError::Failed(reason),
            })?;
        read_reply(&output)
    }
}

/// The edits as `SuggestedEdit` reads them, and nothing else.
fn edits_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "edits": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "old_text": { "type": "string" },
                        "new_text": { "type": "string" },
                        "rationale": { "type": "string" },
                        "remark": { "type": "integer", "minimum": 1 }
                    },
                    "required": ["path", "old_text", "new_text", "rationale", "remark"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["edits"],
        "additionalProperties": false
    })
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

#[derive(Deserialize)]
struct Proposed {
    edits: Vec<SuggestedEdit>,
}

fn read_reply(output: &CliOutput) -> Result<Vec<SuggestedEdit>, EditModelError> {
    let Ok(reply) = serde_json::from_str::<Reply>(output.stdout.trim()) else {
        return Err(without_reply(output));
    };
    let text = reply.result.unwrap_or_default();
    if reply.is_error {
        return Err(match () {
            _ if text.contains(SIGN_IN_HINT) => EditModelError::NotSignedIn,
            _ if reply.subtype == GAVE_UP_ON_SCHEMA => EditModelError::Unreadable(
                "модель так и не уложила ответ в схему правок".to_string(),
            ),
            _ if text.trim().is_empty() => EditModelError::Failed(reply.subtype),
            _ => EditModelError::Failed(excerpt(&text)),
        });
    }
    let Some(structured) = reply.structured_output else {
        return Err(EditModelError::Unreadable(format!(
            "ответа по схеме правок нет, только текст: {}",
            excerpt(&text)
        )));
    };
    serde_json::from_value::<Proposed>(structured)
        .map(|proposed| proposed.edits)
        .map_err(|error| EditModelError::Unreadable(format!("ответ не по схеме правок: {error}")))
}

/// What the CLI printed when it printed no result object.
fn without_reply(output: &CliOutput) -> EditModelError {
    let printed = [&output.stderr, &output.stdout]
        .into_iter()
        .map(|text| text.trim())
        .find(|text| !text.is_empty())
        .map(excerpt)
        .unwrap_or_default();
    match output.exit_code {
        _ if printed.contains(SIGN_IN_HINT) => EditModelError::NotSignedIn,
        Some(0) => EditModelError::Unreadable(printed),
        code => EditModelError::Failed(format!(
            "claude завершился {}: {printed}",
            code.map_or_else(|| "без кода".to_string(), |code| format!("с кодом {code}"))
        )),
    }
}

fn excerpt(text: &str) -> String {
    text.chars().take(EXCERPT_CHARS).collect()
}
