//! Real provider: drives the `notebooklm` CLI (notebooklm-py) as a child process, JSON in and out.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::provider::{NotebookId, NotebookProvider, ProviderError, SourceId, SourceInfo};

/// What one CLI call left behind; `exit_code` is `None` when the process was killed by a signal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliOutput {
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// The process boundary: runs `notebooklm <args>` with optional stdin text.
pub trait CliRunner: Send + Sync {
    fn run(&self, args: &[&str], stdin: Option<&str>) -> Result<CliOutput, ProviderError>;
}

/// Runs the real `notebooklm` executable: a bare name is looked up on `PATH`.
pub struct ProcessRunner {
    program: PathBuf,
}

impl ProcessRunner {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
        }
    }
}

impl CliRunner for ProcessRunner {
    /// Forces UTF-8 on the Python side: on a cp1251 console Cyrillic and emoji break otherwise.
    /// Stdin is written from its own thread while stdout is drained, so a large package cannot
    /// deadlock on a full pipe.
    fn run(&self, args: &[&str], stdin: Option<&str>) -> Result<CliOutput, ProviderError> {
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(if stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        hide_console_window(&mut command);

        let mut child = command.spawn().map_err(|error| self.spawn_error(&error))?;
        let pipe = child.stdin.take();
        let output = thread::scope(|scope| {
            if let (Some(mut pipe), Some(text)) = (pipe, stdin) {
                // A write error means the CLI quit early; its own output says why.
                scope.spawn(move || pipe.write_all(text.as_bytes()));
            }
            child.wait_with_output()
        })
        .map_err(|error| ProviderError::Failed(format!("notebooklm прервался: {error}")))?;

        Ok(CliOutput {
            exit_code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

impl ProcessRunner {
    fn spawn_error(&self, error: &io::Error) -> ProviderError {
        let program = self.program.display().to_string();
        if error.kind() == io::ErrorKind::NotFound {
            ProviderError::NotInstalled { program }
        } else {
            ProviderError::Failed(format!(
                "не удалось запустить {program}: {error}. Укажите в настройках путь к notebooklm.exe"
            ))
        }
    }
}

/// A GUI app spawning a console program would otherwise flash a console window per call.
#[cfg(windows)]
fn hide_console_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_console_window(_command: &mut Command) {}

pub struct NotebookLmProvider<R> {
    runner: R,
}

impl<R: CliRunner> NotebookLmProvider<R> {
    pub fn new(runner: R) -> Self {
        Self { runner }
    }

    /// The CLI answers in JSON on stdout whatever its exit code; an error carries `error: true`.
    /// `missing` is what `NOT_FOUND` means for this call: which of the notebook or source is gone.
    fn call<T: DeserializeOwned>(
        &self,
        args: &[&str],
        stdin: Option<&str>,
        missing: Option<ProviderError>,
    ) -> Result<T, ProviderError> {
        let output = self.runner.run(args, stdin)?;
        let reply: serde_json::Value =
            serde_json::from_str(&output.stdout).map_err(|_| unreadable_reply(args, &output))?;
        if reply.get("error") == Some(&serde_json::Value::Bool(true)) {
            return Err(classify(&reply, missing));
        }
        if output.exit_code != Some(0) {
            return Err(
                match reply.get("error").and_then(serde_json::Value::as_str) {
                    Some(reason) => ProviderError::Failed(reason.to_string()),
                    None => unreadable_reply(args, &output),
                },
            );
        }
        serde_json::from_value(reply).map_err(|_| unreadable_reply(args, &output))
    }
}

fn not_ready(title: &str, error: ProviderError) -> ProviderError {
    match error {
        ProviderError::Failed(reason) => ProviderError::Failed(format!(
            "источник «{title}» не обработан блокнотом: {reason}"
        )),
        other => other,
    }
}

/// How notebooklm-py 0.8.6 reports a missing notebook: not as `NOT_FOUND` but as a generic
/// `NOTEBOOKLM_ERROR` wrapping the server's gRPC not-found rejection (checked live).
const SERVER_NOT_FOUND: &str = "rejected this request (not found)";

/// Maps the CLI error envelope `{error: true, code, message}` onto the provider's errors.
fn classify(reply: &serde_json::Value, missing: Option<ProviderError>) -> ProviderError {
    let code = reply["code"].as_str().unwrap_or_default();
    let message = reply["message"].as_str().unwrap_or(code).to_string();
    let is_missing =
        code == "NOT_FOUND" || (code == "NOTEBOOKLM_ERROR" && message.contains(SERVER_NOT_FOUND));
    match missing {
        _ if code.starts_with("AUTH_") => ProviderError::AuthRequired,
        _ if code == "NETWORK_ERROR" => ProviderError::Network(message),
        Some(missing) if is_missing => missing,
        _ => ProviderError::Failed(message),
    }
}

const EXCERPT_CHARS: usize = 300;

fn unreadable_reply(args: &[&str], output: &CliOutput) -> ProviderError {
    let command = args.first().copied().unwrap_or_default();
    let detail = [&output.stderr, &output.stdout]
        .into_iter()
        .map(|text| text.trim())
        .find(|text| !text.is_empty())
        .map(|text| text.chars().take(EXCERPT_CHARS).collect::<String>())
        .unwrap_or_default();
    let code = output
        .exit_code
        .map_or_else(|| "без кода".to_string(), |code| code.to_string());
    ProviderError::Failed(format!(
        "notebooklm {command} вернул неожиданный ответ (код выхода {code}): {detail}"
    ))
}

#[derive(Deserialize)]
struct Created {
    notebook: IdOnly,
}

#[derive(Deserialize)]
struct IdOnly {
    id: String,
}

#[derive(Deserialize)]
struct Added {
    source: IdOnly,
}

#[derive(Deserialize)]
struct Listed {
    sources: Vec<ListedSource>,
}

#[derive(Deserialize)]
struct ListedSource {
    id: String,
    title: String,
}

#[derive(Deserialize)]
struct Ignored {}

/// `source wait` budget; the prototype saw sources ready within 7–9 s.
const SOURCE_READY_TIMEOUT_SECS: &str = "300";

impl<R: CliRunner> NotebookProvider for NotebookLmProvider<R> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        let created: Created = self.call(&["create", title, "--json"], None, None)?;
        Ok(NotebookId(created.notebook.id))
    }

    /// Text goes over stdin: a package can be far longer than the Windows command line allows.
    /// Returns only once the source is ready, so a replaced package is never deleted too early.
    fn add_source(
        &self,
        notebook: &NotebookId,
        title: &str,
        content: &str,
    ) -> Result<SourceId, ProviderError> {
        let missing_notebook = Some(ProviderError::NotebookNotFound(notebook.clone()));
        let notebook = notebook.0.as_str();
        let added: Added = self.call(
            &[
                "source", "add", "-", "--type", "text", "--title", title, "-n", notebook, "--json",
            ],
            Some(content),
            missing_notebook,
        )?;
        let source = added.source.id;
        let _: Ignored = self
            .call(
                &[
                    "source",
                    "wait",
                    &source,
                    "-n",
                    notebook,
                    "--timeout",
                    SOURCE_READY_TIMEOUT_SECS,
                    "--json",
                ],
                None,
                None,
            )
            .map_err(|error| not_ready(title, error))?;
        Ok(SourceId(source))
    }

    fn list_sources(&self, notebook: &NotebookId) -> Result<Vec<SourceInfo>, ProviderError> {
        let listed: Listed = self.call(
            &["source", "list", "-n", &notebook.0, "--json"],
            None,
            Some(ProviderError::NotebookNotFound(notebook.clone())),
        )?;
        Ok(listed
            .sources
            .into_iter()
            .map(|s| SourceInfo {
                id: SourceId(s.id),
                title: s.title,
            })
            .collect())
    }

    fn delete_source(&self, notebook: &NotebookId, source: &SourceId) -> Result<(), ProviderError> {
        let _: Ignored = self.call(
            &[
                "source",
                "delete",
                &source.0,
                "-n",
                &notebook.0,
                "-y",
                "--json",
            ],
            None,
            Some(ProviderError::SourceNotFound {
                notebook: notebook.clone(),
                source_id: source.clone(),
            }),
        )?;
        Ok(())
    }
}
