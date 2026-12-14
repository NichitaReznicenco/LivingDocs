use std::cell::RefCell;
use std::path::Path;

use livingdocs_core::bounded_process::RunStop;
use livingdocs_core::claude_code::{ClaudeCodeError, ClaudeRunner};
use livingdocs_core::claude_code_layer_model::ClaudeCodeLayerModel;
use livingdocs_core::layer_marking::{LayerModel, LayerRule};
use livingdocs_core::layers::FileLayer;
use livingdocs_core::notebooklm_provider::CliOutput;
use serde_json::{Value, json};

/// Stands in for the `claude` process: keeps the arguments and stdin, prints `stdout`.
struct Printing {
    stdout: String,
    call: RefCell<Option<(Vec<String>, String)>>,
}

impl Printing {
    fn new(stdout: Value) -> Self {
        Self {
            stdout: stdout.to_string(),
            call: RefCell::default(),
        }
    }
}

impl ClaudeRunner for &Printing {
    fn run(&self, args: &[&str], _cwd: &Path, stdin: &str) -> Result<CliOutput, RunStop> {
        let args = args.iter().map(|arg| arg.to_string()).collect();
        *self.call.borrow_mut() = Some((args, stdin.to_string()));
        Ok(CliOutput {
            exit_code: Some(0),
            stdout: self.stdout.clone(),
            stderr: String::new(),
        })
    }
}

fn rules_from(stdout: Value) -> Result<Vec<LayerRule>, ClaudeCodeError> {
    let runner = Printing::new(stdout);
    let mirror = tempfile::tempdir().unwrap();
    ClaudeCodeLayerModel::new(&runner).rules(mirror.path(), "Задание")
}

#[test]
fn asks_read_only_for_rules_of_the_four_layers() {
    let runner = Printing::new(json!({ "structured_output": { "rules": [] } }));
    let mirror = tempfile::tempdir().unwrap();

    ClaudeCodeLayerModel::new(&runner)
        .rules(mirror.path(), "Определи слои")
        .unwrap();

    let (args, stdin) = runner.call.borrow().clone().unwrap();
    assert_eq!(stdin, "Определи слои");
    for flag in ["--safe-mode", "--restricted", "Read,Grep,Glob"] {
        assert!(args.contains(&flag.to_string()), "{flag}: {args:?}");
    }
    let schema = args.iter().position(|arg| arg == "--json-schema").unwrap() + 1;
    let schema: Value = serde_json::from_str(&args[schema]).unwrap();
    assert_eq!(
        schema,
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
    );
}

#[test]
fn the_rules_come_from_the_structured_output() {
    let rules = rules_from(json!({
        "subtype": "success",
        "is_error": false,
        "result": "Готово",
        "structured_output": { "rules": [
            { "path": "docs/tz.md", "layer": "client" },
            { "path": "LICENSE.md", "layer": "none" }
        ] }
    }))
    .unwrap();

    assert_eq!(
        rules,
        [
            LayerRule {
                path: "docs/tz.md".into(),
                layer: FileLayer::Client
            },
            LayerRule {
                path: "LICENSE.md".into(),
                layer: FileLayer::None
            },
        ]
    );
}

#[test]
fn an_unknown_layer_is_an_unreadable_answer_that_names_the_schema() {
    let error = rules_from(json!({
        "structured_output": { "rules": [{ "path": "docs", "layer": "customer" }] }
    }))
    .unwrap_err();

    let ClaudeCodeError::Unreadable(reason) = &error else {
        panic!("{error}");
    };
    assert!(reason.contains("схеме слоёв"), "{reason}");
}

#[test]
fn a_signed_out_claude_is_told_apart() {
    let error = rules_from(json!({
        "is_error": true,
        "result": "Not logged in · Please run /login"
    }))
    .unwrap_err();

    assert_eq!(error, ClaudeCodeError::NotSignedIn);
}
