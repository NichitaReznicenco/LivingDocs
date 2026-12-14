//! The real layer model: a run of Claude Code in the mirror of the project, answering by the
//! schema of the rules.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::bounded_process::{BoundedRunner, Cancel};
use crate::claude_code::{self, AnswerSchema, ClaudeCodeError, ClaudeRunner};
use crate::layer_marking::{LayerModel, LayerRule};

/// About ten times the live runs on LivingDocs (29 and 33 s for its 301 files), so a larger project
/// still fits.
const RUN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// How the app runs `program` for the layers.
pub fn layers_runner(program: impl Into<PathBuf>, cancel: Cancel) -> BoundedRunner {
    claude_code::runner(program, RUN_TIMEOUT, cancel)
}

pub struct ClaudeCodeLayerModel<R> {
    runner: R,
}

impl<R: ClaudeRunner> ClaudeCodeLayerModel<R> {
    pub fn new(runner: R) -> Self {
        Self { runner }
    }
}

impl<R: ClaudeRunner> LayerModel for ClaudeCodeLayerModel<R> {
    fn rules(&self, mirror: &Path, request: &str) -> Result<Vec<LayerRule>, ClaudeCodeError> {
        let answer = AnswerSchema {
            schema: &rules_schema(),
            of: "слоёв",
        };
        let answered: Answered = claude_code::ask(&self.runner, mirror, request, &answer)?;
        Ok(answered.rules)
    }
}

#[derive(Deserialize)]
struct Answered {
    rules: Vec<LayerRule>,
}

/// The rules as `LayerRule` reads them, and nothing else.
fn rules_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "rules": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string" },
                        "layer": { "enum": ["client", "docs", "code", "none"] }
                    },
                    "required": ["path", "layer"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["rules"],
        "additionalProperties": false
    })
}
