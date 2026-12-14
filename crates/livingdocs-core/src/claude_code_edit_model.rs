//! The real edit model: a run of Claude Code in the mirror of the project, answering by the schema
//! of the edits.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::bounded_process::{BoundedRunner, Cancel};
use crate::claude_code::{self, AnswerSchema, ClaudeRunner};
use crate::edits::{EditModel, EditModelError, SuggestedEdit};

/// About ten times the longest live run (ticket 052: 11–17 s for a three-agreement discussion on
/// LivingDocs), so a larger discussion still fits and a hung run does not hold the window long.
const RUN_TIMEOUT: Duration = Duration::from_secs(3 * 60);

/// How the app runs `program` for edits.
pub fn claude_runner(program: impl Into<PathBuf>, cancel: Cancel) -> BoundedRunner {
    claude_code::runner(program, RUN_TIMEOUT, cancel)
}

pub struct ClaudeCodeEditModel<R> {
    runner: R,
}

impl<R: ClaudeRunner> ClaudeCodeEditModel<R> {
    pub fn new(runner: R) -> Self {
        Self { runner }
    }
}

impl<R: ClaudeRunner> EditModel for ClaudeCodeEditModel<R> {
    fn propose(&self, mirror: &Path, request: &str) -> Result<Vec<SuggestedEdit>, EditModelError> {
        let answer = AnswerSchema {
            schema: &edits_schema(),
            of: "правок",
        };
        let proposed: Proposed = claude_code::ask(&self.runner, mirror, request, &answer)?;
        Ok(proposed.edits)
    }
}

#[derive(Deserialize)]
struct Proposed {
    edits: Vec<SuggestedEdit>,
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
