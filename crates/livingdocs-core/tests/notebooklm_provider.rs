use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use livingdocs_core::notebooklm_provider::{
    CliOutput, CliRunner, NotebookLmProvider, ProcessRunner,
};
use livingdocs_core::provider::{
    NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo,
};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Call {
    args: Vec<String>,
    stdin: Option<String>,
}

/// Replays canned CLI outputs in order and records every call it receives.
#[derive(Default)]
struct ScriptedRunner {
    replies: Mutex<VecDeque<CliOutput>>,
    calls: Mutex<Vec<Call>>,
}

impl ScriptedRunner {
    fn replying(replies: impl IntoIterator<Item = CliOutput>) -> Self {
        Self {
            replies: Mutex::new(replies.into_iter().collect()),
            calls: Mutex::default(),
        }
    }

    fn calls(&self) -> Vec<Call> {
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

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/notebooklm")
        .join(format!("{name}.json"));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn ok(name: &str) -> CliOutput {
    exit(0, name)
}

fn exit(code: i32, name: &str) -> CliOutput {
    CliOutput {
        exit_code: Some(code),
        stdout: fixture(name),
        stderr: String::new(),
    }
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|a| a.to_string()).collect()
}

#[test]
fn create_notebook_returns_the_id_the_cli_reports() {
    let runner = ScriptedRunner::replying([ok("02-create")]);
    let provider = NotebookLmProvider::new(&runner);

    let id = provider.create_notebook("LivingDocs");

    assert_eq!(
        id,
        Ok(NotebookId("25a31d2e-134e-4403-a2df-b511450d4ee7".into()))
    );
    assert_eq!(
        runner.calls(),
        vec![Call {
            args: args(&["create", "LivingDocs", "--json"]),
            stdin: None
        }]
    );
}

const NOTEBOOK: &str = "25a31d2e-134e-4403-a2df-b511450d4ee7";

fn notebook() -> NotebookId {
    NotebookId(NOTEBOOK.into())
}

#[test]
fn add_source_sends_the_text_on_stdin_and_waits_until_the_source_is_ready() {
    let runner =
        ScriptedRunner::replying([ok("03-add-text-03-tickets"), ok("04-wait-01-glossary")]);
    let provider = NotebookLmProvider::new(&runner);

    let id = provider.add_source(
        &notebook(),
        "Тикеты",
        "---\nпроект: LivingDocs\n---\n\nтекст",
    );

    let added = "761defb2-c025-4eab-bae7-92cde6d7ec42";
    assert_eq!(id, Ok(SourceId(added.into())));
    assert_eq!(
        runner.calls(),
        vec![
            Call {
                args: args(&[
                    "source",
                    "add",
                    "-",
                    "--type",
                    "text",
                    "--title",
                    "Тикеты",
                    "-n",
                    NOTEBOOK,
                    "--json"
                ]),
                stdin: Some("---\nпроект: LivingDocs\n---\n\nтекст".into()),
            },
            Call {
                args: args(&[
                    "source",
                    "wait",
                    added,
                    "-n",
                    NOTEBOOK,
                    "--timeout",
                    "300",
                    "--json"
                ]),
                stdin: None,
            },
        ]
    );
}

#[test]
fn list_sources_reports_id_and_title_of_every_source() {
    let runner = ScriptedRunner::replying([ok("05-list-before-delete")]);
    let provider = NotebookLmProvider::new(&runner);

    let sources = provider.list_sources(&notebook());

    let source = |id: &str, title: &str| SourceInfo {
        id: SourceId(id.into()),
        title: title.into(),
    };
    assert_eq!(
        sources,
        Ok(vec![
            source("2737cbdc-8fdc-465a-8f01-b5b63585e7a9", "01-glossary.md"),
            source("ecf1f2ab-07be-4162-a939-646210cf0296", "02-adr.md"),
            source("761defb2-c025-4eab-bae7-92cde6d7ec42", "03-tickets.md"),
        ])
    );
    assert_eq!(
        runner.calls()[0].args,
        args(&["source", "list", "-n", NOTEBOOK, "--json"])
    );
}

#[test]
fn delete_source_confirms_without_prompting() {
    let runner = ScriptedRunner::replying([ok("07-delete-source")]);
    let provider = NotebookLmProvider::new(&runner);
    let source = SourceId("761defb2-c025-4eab-bae7-92cde6d7ec42".into());

    assert_eq!(provider.delete_source(&notebook(), &source), Ok(()));
    assert_eq!(
        runner.calls()[0].args,
        args(&[
            "source", "delete", &source.0, "-n", NOTEBOOK, "-y", "--json"
        ])
    );
}

#[test]
fn source_that_never_becomes_ready_fails_naming_the_package() {
    let runner =
        ScriptedRunner::replying([ok("03-add-text-03-tickets"), exit(2, "04-wait-timeout")]);
    let provider = NotebookLmProvider::new(&runner);

    let error = provider
        .add_source(&notebook(), "Тикеты", "текст")
        .unwrap_err()
        .to_string();

    assert!(error.contains("«Тикеты»"), "{error}");
    assert!(error.contains("not ready after 300.0s"), "{error}");
}

#[test]
fn source_gone_while_waiting_fails_naming_the_package_not_the_notebook() {
    let runner = ScriptedRunner::replying([
        ok("03-add-text-03-tickets"),
        exit(1, "16-delete-missing-source"),
    ]);
    let provider = NotebookLmProvider::new(&runner);

    let error = provider
        .add_source(&notebook(), "Тикеты", "текст")
        .unwrap_err();

    assert!(
        matches!(&error, ProviderError::Failed(message) if message.contains("«Тикеты»")),
        "{error:?}"
    );
}

fn listing_fails_with(reply: CliOutput) -> ProviderError {
    let runner = ScriptedRunner::replying([reply]);
    NotebookLmProvider::new(&runner)
        .list_sources(&notebook())
        .unwrap_err()
}

#[test]
fn missing_login_asks_to_log_in_through_the_browser() {
    let error = listing_fails_with(exit(1, "00-auth-required"));

    assert_eq!(error, ProviderError::AuthRequired);
    assert!(
        error
            .to_string()
            .contains("notebooklm login --browser chrome")
    );
}

#[test]
fn expired_login_asks_to_log_in_again() {
    assert_eq!(
        listing_fails_with(exit(1, "14-auth-expired")),
        ProviderError::AuthRequired
    );
}

#[test]
fn any_auth_code_asks_to_log_in() {
    let error = listing_fails_with(CliOutput {
        exit_code: Some(1),
        stdout: r#"{"error": true, "code": "AUTH_EXPIRED", "message": "Session expired"}"#.into(),
        stderr: String::new(),
    });

    assert_eq!(error, ProviderError::AuthRequired);
}

/// Live sample: a missing notebook is a generic `NOTEBOOKLM_ERROR`, not `NOT_FOUND`.
#[test]
fn listing_a_missing_notebook_reports_it_not_found() {
    assert_eq!(
        listing_fails_with(exit(1, "15-list-missing-notebook")),
        ProviderError::NotebookNotFound(notebook())
    );
}

/// Mistaking any server error for a lost notebook would reset the manifest and create a
/// second real notebook, so only the server's "not found" rejection counts.
#[test]
fn other_server_errors_do_not_count_as_a_lost_notebook() {
    let error = listing_fails_with(CliOutput {
        exit_code: Some(1),
        stdout:
            r#"{"error": true, "code": "NOTEBOOKLM_ERROR", "message": "Error: RPC LIST failed"}"#
                .into(),
        stderr: String::new(),
    });

    assert_eq!(
        error,
        ProviderError::Failed("Error: RPC LIST failed".into())
    );
}

#[test]
fn deleting_a_missing_source_reports_it_not_found() {
    let runner = ScriptedRunner::replying([exit(1, "16-delete-missing-source")]);
    let source = SourceId("00000000".into());

    assert_eq!(
        NotebookLmProvider::new(&runner).delete_source(&notebook(), &source),
        Err(ProviderError::SourceNotFound {
            notebook: notebook(),
            source_id: source.clone()
        })
    );
}

#[test]
fn network_failure_suggests_checking_the_connection() {
    let error = listing_fails_with(exit(1, "17-network-error"));

    assert_eq!(
        error,
        ProviderError::Network(
            "Network error: Connection failed: [Errno 11001] getaddrinfo failed".into()
        )
    );
    assert!(error.to_string().contains("Проверьте подключение"));
}

#[test]
fn crash_without_json_reports_the_start_of_stderr() {
    let error = listing_fails_with(CliOutput {
        exit_code: Some(2),
        stdout: String::new(),
        stderr: "Traceback (most recent call last):\n  ImportError: no module".into(),
    });

    let ProviderError::Failed(message) = error else {
        panic!("expected Failed, got {error:?}");
    };
    assert!(
        message.contains("Traceback (most recent call last)"),
        "{message}"
    );
}

#[test]
fn missing_cli_explains_how_to_install_it() {
    let runner = ProcessRunner::new(r"Z:\nowhere\notebooklm-missing.exe");

    let error = runner.run(&["--version"], None).unwrap_err();

    assert_eq!(
        error,
        ProviderError::NotInstalled {
            program: r"Z:\nowhere\notebooklm-missing.exe".into()
        }
    );
    assert!(error.to_string().contains("notebooklm-py[browser]==0.8.6"));
}

#[test]
fn path_that_cannot_be_run_points_to_the_settings() {
    let folder = env!("CARGO_MANIFEST_DIR");

    let error = ProcessRunner::new(folder)
        .run(&["--version"], None)
        .unwrap_err()
        .to_string();

    assert!(error.contains("настройках"), "{error}");
}
