use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use livingdocs_core::bounded_process::RunStop;
use livingdocs_core::claude_code::ClaudeRunner;
use livingdocs_core::claude_code_edit_model::ClaudeCodeEditModel;
use livingdocs_core::edits::{EditModel, EditModelError, SuggestedEdit};
use livingdocs_core::notebooklm_provider::CliOutput;
use serde_json::json;

/// One call as the adapter made it.
#[derive(Debug, Clone, PartialEq)]
struct Call {
    args: Vec<String>,
    cwd: PathBuf,
    stdin: String,
}

/// Stands in for the `claude` process: records each call and answers with what it was given.
struct FakeRunner {
    reply: Result<CliOutput, RunStop>,
    calls: Mutex<Vec<Call>>,
}

impl FakeRunner {
    fn answering(reply: Result<CliOutput, RunStop>) -> Self {
        Self {
            reply,
            calls: Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
}

impl ClaudeRunner for &FakeRunner {
    fn run(&self, args: &[&str], cwd: &Path, stdin: &str) -> Result<CliOutput, RunStop> {
        self.calls.lock().unwrap().push(Call {
            args: args.iter().map(|arg| arg.to_string()).collect(),
            cwd: cwd.to_path_buf(),
            stdin: stdin.to_string(),
        });
        self.reply.clone()
    }
}

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/claude_code")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn printed(stdout: &str, exit_code: i32) -> Result<CliOutput, RunStop> {
    Ok(CliOutput {
        exit_code: Some(exit_code),
        stdout: stdout.to_string(),
        stderr: String::new(),
    })
}

fn propose_with(reply: Result<CliOutput, RunStop>) -> Result<Vec<SuggestedEdit>, EditModelError> {
    let runner = FakeRunner::answering(reply);
    let mirror = tempfile::tempdir().unwrap();
    ClaudeCodeEditModel::new(&runner).propose(mirror.path(), "Задание")
}

#[test]
fn runs_claude_read_only_in_the_mirror_with_the_request_on_stdin() {
    let runner = FakeRunner::answering(printed(&fixture("no-edits.json"), 0));
    let mirror = tempfile::tempdir().unwrap();

    ClaudeCodeEditModel::new(&runner)
        .propose(mirror.path(), "Ниже — обсуждение проекта.\n\n[1] Вопрос")
        .unwrap();

    let calls = runner.calls();
    assert_eq!(calls.len(), 1, "{calls:?}");
    let call = &calls[0];
    assert_eq!(call.cwd, mirror.path());
    assert_eq!(call.stdin, "Ниже — обсуждение проекта.\n\n[1] Вопрос");
    assert_eq!(
        call.args[..10],
        [
            "-p",
            "--safe-mode",
            "--restricted",
            "--strict-mcp-config",
            "--tools",
            "Read,Grep,Glob",
            "--no-session-persistence",
            "--output-format",
            "json",
            "--json-schema",
        ]
    );
    let schema: serde_json::Value = serde_json::from_str(&call.args[10]).unwrap();
    assert_eq!(
        schema,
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
    );
    assert_eq!(call.args[11..], ["--model", "sonnet", "--effort", "medium"]);
}

#[test]
fn the_edits_come_from_the_structured_output() {
    let edits = propose_with(printed(&fixture("two-edits.json"), 0)).unwrap();

    assert_eq!(
        edits,
        [
            SuggestedEdit {
                path: "docs/specs/store.md".into(),
                old_text: "Черновик пишет блокнот.".into(),
                new_text: "Черновик пишет блокнот по тексту с диска.".into(),
                rationale: "Договорились, что черновик пишется по тексту с диска".into(),
                remark: 2,
            },
            SuggestedEdit {
                path: "CONTEXT.md".into(),
                old_text: "Пакет — единица компоновки.\n".into(),
                new_text: String::new(),
                rationale: "Решили убрать устаревшее определение".into(),
                remark: 4,
            },
        ]
    );
}

#[test]
fn no_agreements_come_as_an_empty_list() {
    assert_eq!(
        propose_with(printed(&fixture("no-edits.json"), 0)).unwrap(),
        []
    );
}

#[test]
fn a_reply_that_is_not_json_is_unreadable() {
    let error = propose_with(printed("Sorry, I cannot help with that.", 0)).unwrap_err();

    assert!(matches!(error, EditModelError::Unreadable(_)), "{error:?}");
}

#[test]
fn a_reply_without_the_structured_output_is_unreadable() {
    let error = propose_with(printed(&fixture("text-only.json"), 0)).unwrap_err();

    assert!(matches!(error, EditModelError::Unreadable(_)), "{error:?}");
}

#[test]
fn a_structured_output_of_another_shape_is_unreadable() {
    let error = propose_with(printed(&fixture("wrong-shape.json"), 0)).unwrap_err();

    assert!(matches!(error, EditModelError::Unreadable(_)), "{error:?}");
}

#[test]
fn a_model_that_gave_up_on_the_schema_is_unreadable() {
    let error = propose_with(printed(&fixture("max-structured-retries.json"), 1)).unwrap_err();

    assert!(matches!(error, EditModelError::Unreadable(_)), "{error:?}");
}

/// The live sample of claude 2.1.333 run with an empty config folder (ticket 052).
#[test]
fn signed_out_is_told_apart() {
    let error = propose_with(printed(&fixture("not-signed-in.json"), 1)).unwrap_err();

    assert_eq!(error, EditModelError::NotSignedIn);
}

#[test]
fn a_failure_that_merely_mentions_a_login_page_is_no_sign_in() {
    let reply = json!({
        "type": "result",
        "subtype": "success",
        "is_error": true,
        "result": "Не удалось дочитать docs/specs/auth.md: страница /login описана дважды",
    });

    let error = propose_with(printed(&reply.to_string(), 1)).unwrap_err();

    assert!(matches!(error, EditModelError::Failed(_)), "{error:?}");
}

#[test]
fn another_error_is_a_failure_with_its_text() {
    let error = propose_with(printed(&fixture("api-error.json"), 1)).unwrap_err();

    match error {
        EditModelError::Failed(text) => assert!(text.contains("Overloaded"), "{text}"),
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn a_failed_exit_without_json_is_a_failure_with_what_it_printed() {
    let reply = Ok(CliOutput {
        exit_code: Some(2),
        stdout: String::new(),
        stderr: "error: unknown option '--restricted'".into(),
    });

    let error = propose_with(reply).unwrap_err();

    match error {
        EditModelError::Failed(text) => assert!(text.contains("--restricted"), "{text}"),
        other => panic!("expected Failed, got {other:?}"),
    }
}

#[test]
fn how_the_process_stopped_names_the_error() {
    assert_eq!(
        propose_with(Err(RunStop::NotFound)).unwrap_err(),
        EditModelError::NotInstalled
    );
    assert_eq!(
        propose_with(Err(RunStop::TimedOut)).unwrap_err(),
        EditModelError::TimedOut
    );
    assert_eq!(
        propose_with(Err(RunStop::Cancelled)).unwrap_err(),
        EditModelError::Cancelled
    );
    assert_eq!(
        propose_with(Err(RunStop::Failed("доступ запрещён".into()))).unwrap_err(),
        EditModelError::Failed("доступ запрещён".into())
    );
}

/// Real processes: `cmd` starts `ping`, which inherits its stdout. Were only `cmd` ended, the
/// pipe would stay open until `ping` is done, about 29 s later.
#[cfg(windows)]
mod process {
    use std::path::Path;
    use std::thread;
    use std::time::{Duration, Instant};

    use livingdocs_core::bounded_process::{BoundedRunner, Cancel, RunStop};
    use livingdocs_core::claude_code_edit_model::claude_runner;

    const PING_FOR_29_S: [&str; 5] = ["/c", "ping", "-n", "30", "127.0.0.1"];
    const PROMPTLY: Duration = Duration::from_secs(10);

    fn here() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    #[test]
    fn a_run_past_its_timeout_ends_the_whole_tree() {
        let runner = BoundedRunner::new("cmd", Duration::from_secs(1), Cancel::new());
        let started = Instant::now();

        let stopped = runner.run(&PING_FOR_29_S, here(), "");

        assert!(
            matches!(stopped, Err(RunStop::TimedOut)),
            "expected TimedOut, got {stopped:?}"
        );
        assert!(started.elapsed() < PROMPTLY, "{:?}", started.elapsed());
    }

    #[test]
    fn a_cancelled_run_ends_the_whole_tree() {
        let cancel = Cancel::new();
        let runner = BoundedRunner::new("cmd", Duration::from_secs(120), cancel.clone());
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(500));
            cancel.cancel();
        });
        let started = Instant::now();

        let stopped = runner.run(&PING_FOR_29_S, here(), "");

        canceller.join().unwrap();
        assert!(
            matches!(stopped, Err(RunStop::Cancelled)),
            "expected Cancelled, got {stopped:?}"
        );
        assert!(started.elapsed() < PROMPTLY, "{:?}", started.elapsed());
    }

    #[test]
    fn a_run_cancelled_before_it_starts_starts_nothing() {
        let cancel = Cancel::new();
        cancel.cancel();
        let runner = BoundedRunner::new("cmd", Duration::from_secs(120), cancel);
        let started = Instant::now();

        let stopped = runner.run(&PING_FOR_29_S, here(), "");

        assert!(matches!(stopped, Err(RunStop::Cancelled)), "{stopped:?}");
        assert!(started.elapsed() < PROMPTLY, "{:?}", started.elapsed());
    }

    #[test]
    fn a_missing_program_is_not_found() {
        let runner = BoundedRunner::new(
            r"Z:\nowhere\claude.exe",
            Duration::from_secs(5),
            Cancel::new(),
        );

        let stopped = runner.run(&["-p"], here(), "");

        assert!(matches!(stopped, Err(RunStop::NotFound)), "{stopped:?}");
    }

    /// As `claude` is looked up when it is not installed: by bare name, on `PATH`.
    #[test]
    fn a_program_missing_from_path_is_not_found() {
        let runner = claude_runner("livingdocs-no-such-claude", Cancel::new());

        let stopped = runner.run(&["-p"], here(), "");

        assert!(matches!(stopped, Err(RunStop::NotFound)), "{stopped:?}");
    }

    #[test]
    fn stdin_reaches_the_program_and_its_output_comes_back() {
        let runner = BoundedRunner::new("findstr", Duration::from_secs(10), Cancel::new());

        let output = runner.run(&["^"], here(), "первая\nвторая\n").unwrap();

        assert_eq!(output.exit_code, Some(0));
        assert_eq!(output.stdout.replace("\r\n", "\n"), "первая\nвторая\n");
    }

    #[test]
    fn the_program_runs_in_the_folder_it_is_given() {
        let folder = tempfile::tempdir().unwrap();
        let runner = BoundedRunner::new("cmd", Duration::from_secs(10), Cancel::new());

        let output = runner.run(&["/c", "cd"], folder.path(), "").unwrap();

        let printed = Path::new(output.stdout.trim()).canonicalize().unwrap();
        assert_eq!(printed, folder.path().canonicalize().unwrap());
    }

    #[test]
    fn the_claude_runner_keeps_an_api_key_away_from_claude() {
        // SAFETY: no other test of this binary reads or writes this variable.
        unsafe { std::env::set_var("ANTHROPIC_API_KEY", "sk-ant-probe") };
        let runner = claude_runner("cmd", Cancel::new());

        let output = runner.run(&["/c", "set"], here(), "").unwrap();

        assert!(!output.stdout.contains("sk-ant-probe"), "{}", output.stdout);
        assert!(
            output.stdout.to_uppercase().contains("PATH="),
            "{}",
            output.stdout
        );
    }
}
