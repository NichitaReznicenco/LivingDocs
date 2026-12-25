//! Real provider: drives the `notebooklm` CLI (notebooklm-py) as a child process, JSON in and out.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::bounded_process::{BoundedRunner, Cancel, RunStop};

use crate::provider::{
    Account, Answer, CreationStage, MediaGenerator, MediaKind, NotebookId, NotebookProvider,
    ProviderError, Reference, SourceId, SourceInfo, StartedArtifact,
};

/// `source wait` budget; the prototype saw sources ready within 7–9 s.
const SOURCE_READY_TIMEOUT_SECS: u32 = 300;

/// notebooklm-py 0.8.7 reports a missing notebook as `NOTEBOOKLM_ERROR` with this phrase.
const SERVER_NOT_FOUND: &str = "rejected this request (not found)";

/// notebooklm-py 0.8.7 reports a notebook of another Google account (`rpc_code=7`) this way.
const SERVER_PERMISSION_DENIED: &str = "rejected this request (permission denied)";

const EXCERPT_CHARS: usize = 300;

/// `artifact wait` budget; the prototype's infographic took 130 s.
const INFOGRAPHIC_READY_TIMEOUT_SECS: u32 = 900;

/// `artifact wait` budget for an audio overview, which takes tens of minutes.
const PODCAST_READY_TIMEOUT_SECS: u32 = 2700;

/// `artifact wait` budget for a brief video overview; the live probe was ready in about 9 minutes.
const VIDEO_READY_TIMEOUT_SECS: u32 = 1800;

const SECS_PER_MINUTE: u32 = 60;

const MEDIA_LANGUAGE: &str = "ru";

/// What the infographic should show; the notebook already holds only this project's sources.
const INFOGRAPHIC_BRIEF: &str = "Ключевые понятия, архитектура и решения проекта";

/// What the hosts should talk about; the notebook already holds only this project's sources.
const PODCAST_BRIEF: &str = "Расскажи о проекте слушателю, который видит его впервые: какую задачу он решает, \
                             как он устроен, какие решения в нём приняты и почему";

/// What the video should show; whiteboard slides suit the modules and the data path.
const VIDEO_BRIEF: &str = "Покажи проект зрителю, который видит его впервые: какую задачу он решает, \
                           как он устроен — модули и путь данных от документации до блокнота — \
                           и какие решения в нём приняты и почему";

/// notebooklm-py reports an `artifact wait` that ran out of budget with this status, exit code 1.
const TIMED_OUT_STATUS: &str = "timeout";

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
    cancel: Cancel,
}

impl ProcessRunner {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
            cancel: Cancel::new(),
        }
    }

    /// Calls end at once when `cancel` is set, the processes the CLI started with them.
    pub fn with_cancel(mut self, cancel: Cancel) -> Self {
        self.cancel = cancel;
        self
    }
}

/// No call of the CLI waits longer on its own: `artifact wait` holds the longest budget, 45 min.
const CALL_LIMIT: Duration = Duration::from_secs(24 * 60 * 60);

const START_FAILED: &str = "не удалось запустить";

impl CliRunner for ProcessRunner {
    /// UTF-8 forced for Python. Run in a job, as Claude Code is: `notebooklm.exe` is a launcher,
    /// and the Python under it would outlive the launcher ended alone.
    fn run(&self, args: &[&str], stdin: Option<&str>) -> Result<CliOutput, ProviderError> {
        let runner = BoundedRunner::new(&self.program, CALL_LIMIT, self.cancel.clone())
            .with_env("PYTHONUTF8", "1")
            .with_env("PYTHONIOENCODING", "utf-8");
        runner
            .run(args, Path::new("."), stdin.unwrap_or_default())
            .map_err(|stop| match stop {
                RunStop::NotFound => ProviderError::NotInstalled {
                    program: self.program.display().to_string(),
                },
                RunStop::Cancelled => ProviderError::Cancelled { started: None },
                RunStop::TimedOut => ProviderError::Failed(format!(
                    "notebooklm не ответил за {} ч",
                    CALL_LIMIT.as_secs() / 3600
                )),
                RunStop::Failed(reason) if reason.starts_with(START_FAILED) => {
                    ProviderError::Failed(format!(
                        "{reason}. Укажите в настройках путь к notebooklm.exe"
                    ))
                }
                RunStop::Failed(reason) => ProviderError::Failed(reason),
            })
    }
}

pub struct NotebookLmProvider<R> {
    runner: R,
}

impl<R: CliRunner> NotebookLmProvider<R> {
    pub fn new(runner: R) -> Self {
        Self { runner }
    }

    fn call<T: DeserializeOwned>(
        &self,
        args: &[&str],
        stdin: Option<&str>,
        missing: Option<ProviderError>,
    ) -> Result<T, ProviderError> {
        let output = self.runner.run(args, stdin)?;
        read_reply(args, &output, missing)
    }
}

/// JSON on stdout whatever the exit code; `missing` is what "not found" means for this call.
fn read_reply<T: DeserializeOwned>(
    args: &[&str],
    output: &CliOutput,
    missing: Option<ProviderError>,
) -> Result<T, ProviderError> {
    let reply = json_reply(args, output)?;
    if reply.get("error") == Some(&serde_json::Value::Bool(true)) {
        return Err(classify(&reply, missing));
    }
    if output.exit_code != Some(0) {
        return Err(
            match reply.get("error").and_then(serde_json::Value::as_str) {
                Some(reason) => ProviderError::Failed(reason.to_string()),
                None => unreadable_reply(args, output),
            },
        );
    }
    serde_json::from_value(reply).map_err(|_| unreadable_reply(args, output))
}

fn json_reply(args: &[&str], output: &CliOutput) -> Result<serde_json::Value, ProviderError> {
    serde_json::from_str(&output.stdout).map_err(|_| unreadable_reply(args, output))
}

/// A failed `wait` whose reply says it ran out of time rather than that the generation failed.
fn timed_out(args: &[&str], output: &CliOutput) -> bool {
    output.exit_code != Some(0)
        && json_reply(args, output).is_ok_and(|reply| reply["status"] == TIMED_OUT_STATUS)
}

fn not_ready(title: &str, error: ProviderError) -> ProviderError {
    match error {
        ProviderError::Failed(reason) => ProviderError::Failed(format!(
            "источник «{title}» не обработан блокнотом: {reason}"
        )),
        other => other,
    }
}

/// Maps the CLI error envelope `{error: true, code, message}` onto the provider's errors.
/// A refused notebook is told apart only where "not found" already means the notebook.
fn classify(reply: &serde_json::Value, missing: Option<ProviderError>) -> ProviderError {
    let code = reply["code"].as_str().unwrap_or_default();
    let message = reply["message"].as_str().unwrap_or(code).to_string();
    let server_says = |phrase| code == "NOTEBOOKLM_ERROR" && message.contains(phrase);
    let is_missing = code == "NOT_FOUND" || server_says(SERVER_NOT_FOUND);
    let is_denied = server_says(SERVER_PERMISSION_DENIED);
    match missing {
        _ if code.starts_with("AUTH_") => ProviderError::AuthRequired,
        _ if code == "NETWORK_ERROR" => ProviderError::Network(message),
        _ if code == "RATE_LIMITED" => ProviderError::RateLimited,
        Some(missing) if is_missing => missing,
        Some(ProviderError::NotebookNotFound(notebook)) if is_denied => {
            ProviderError::NotebookAccessDenied(notebook)
        }
        _ => ProviderError::Failed(message),
    }
}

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

/// `artifact delete --json`: `{"id": …, "deleted": true}`.
#[derive(Deserialize)]
struct Deleted {
    deleted: bool,
}

#[derive(Deserialize)]
struct Started {
    task_id: String,
}

#[derive(Deserialize)]
struct Asked {
    answer: String,
    #[serde(default)]
    references: Vec<AskedReference>,
}

#[derive(Deserialize)]
struct AuthChecked {
    account: Option<SignedIn>,
}

#[derive(Deserialize)]
struct SignedIn {
    email: Option<String>,
}

#[derive(Deserialize)]
struct AskedReference {
    citation_number: u32,
    source_id: String,
    /// Null for a fragment without text blocks, such as a table: the reference keeps its source
    /// with no quote, so it leads to its package without exact lines.
    #[serde(default)]
    cited_text: Option<String>,
}

impl<R: CliRunner> NotebookProvider for NotebookLmProvider<R> {
    fn create_notebook(&self, title: &str) -> Result<NotebookId, ProviderError> {
        let created: Created = self.call(&["create", title, "--json"], None, None)?;
        Ok(NotebookId(created.notebook.id))
    }

    /// Text goes over stdin (too long for argv); returns only once the source is ready.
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
        let timeout = SOURCE_READY_TIMEOUT_SECS.to_string();
        let _: Ignored = self
            .call(
                &[
                    "source",
                    "wait",
                    &source,
                    "-n",
                    notebook,
                    "--timeout",
                    &timeout,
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

    /// The question goes over stdin, so one starting with `-` is not taken for an option.
    /// Without `--new` the notebook's server-side conversation simply continues.
    /// Each of `sources` becomes its own `-s`; with none the CLI searches the whole notebook.
    fn ask(
        &self,
        notebook: &NotebookId,
        question: &str,
        sources: &[SourceId],
    ) -> Result<Answer, ProviderError> {
        let mut args = vec!["ask", "--prompt-file", "-", "-n", &notebook.0];
        for source in sources {
            args.extend(["-s", source.0.as_str()]);
        }
        args.push("--json");
        let asked: Asked = self.call(
            &args,
            Some(question),
            Some(ProviderError::NotebookNotFound(notebook.clone())),
        )?;
        Ok(Answer {
            text: asked.answer,
            references: asked
                .references
                .into_iter()
                .map(|r| Reference {
                    number: r.citation_number,
                    source_id: SourceId(r.source_id),
                    cited_text: r.cited_text.unwrap_or_default(),
                })
                .collect(),
        })
    }

    fn media(&self) -> Option<&dyn MediaGenerator> {
        Some(self)
    }

    /// Read from the saved login, without a network call; any failure leaves it unknown.
    fn account(&self) -> Account {
        self.call::<AuthChecked>(&["auth", "check", "--json"], None, None)
            .ok()
            .and_then(|checked| checked.account?.email)
            .map(|email| email.trim().to_string())
            .filter(|email| !email.is_empty())
            .map_or(Account::Unknown, Account::Known)
    }
}

impl<R: CliRunner> MediaGenerator for NotebookLmProvider<R> {
    /// Started without `--wait` and awaited by `artifact wait`, so no single call hangs for minutes
    /// without a budget of its own; `task_id` doubles as the artifact id.
    fn generate(
        &self,
        kind: MediaKind,
        notebook: &NotebookId,
        destination: &Path,
        on_stage: &mut dyn FnMut(CreationStage),
    ) -> Result<(), ProviderError> {
        let recipe = MediaRecipe::of(kind);
        on_stage(CreationStage::Sending);
        let artifact = self.start_generation(&recipe, notebook)?;
        on_stage(CreationStage::Generating);
        self.wait_for_artifact(&recipe, &notebook.0, &artifact)
            .map_err(|error| begun(error, &artifact, false))?;
        on_stage(CreationStage::Saving);
        self.download(&recipe, &notebook.0, &artifact, destination)
            .map_err(|error| begun(error, &artifact, true))
    }

    /// `--yes`: in JSON mode the CLI refuses to ask, and nobody would answer.
    fn discard(&self, notebook: &NotebookId, artifact: &str) -> Result<(), ProviderError> {
        let deleted: Deleted = self.call(
            &[
                "artifact",
                "delete",
                artifact,
                "-n",
                &notebook.0,
                "-y",
                "--json",
            ],
            None,
            None,
        )?;
        if deleted.deleted {
            Ok(())
        } else {
            Err(ProviderError::Failed(format!(
                "артефакт {artifact} не удалён из блокнота"
            )))
        }
    }
}

/// How one kind of media is asked for, awaited and named in errors; `command` is the CLI's word
/// for the kind in both `generate` and `download`.
struct MediaRecipe {
    kind: MediaKind,
    command: &'static str,
    brief: &'static str,
    options: &'static [&'static str],
    ready_timeout_secs: u32,
    not_generated: &'static str,
}

impl MediaRecipe {
    fn of(kind: MediaKind) -> Self {
        match kind {
            MediaKind::Infographic => Self {
                kind,
                command: "infographic",
                brief: INFOGRAPHIC_BRIEF,
                options: &[],
                ready_timeout_secs: INFOGRAPHIC_READY_TIMEOUT_SECS,
                not_generated: "инфографика не сгенерирована",
            },
            MediaKind::Podcast => Self {
                kind,
                command: "audio",
                brief: PODCAST_BRIEF,
                options: &["--format", "deep-dive", "--length", "default"],
                ready_timeout_secs: PODCAST_READY_TIMEOUT_SECS,
                not_generated: "подкаст не сгенерирован",
            },
            MediaKind::Video => Self {
                kind,
                command: "video",
                brief: VIDEO_BRIEF,
                options: &["--format", "brief", "--style", "whiteboard"],
                ready_timeout_secs: VIDEO_READY_TIMEOUT_SECS,
                not_generated: "видео не сгенерировано",
            },
        }
    }
}

/// The steps of one generation; a failure after the start names the media not generated.
impl<R: CliRunner> NotebookLmProvider<R> {
    fn start_generation(
        &self,
        recipe: &MediaRecipe,
        notebook: &NotebookId,
    ) -> Result<String, ProviderError> {
        let mut args = vec!["generate", recipe.command, recipe.brief];
        args.extend_from_slice(recipe.options);
        args.extend_from_slice(&["--language", MEDIA_LANGUAGE, "-n", &notebook.0, "--json"]);
        let started: Started = self.call(
            &args,
            None,
            Some(ProviderError::NotebookNotFound(notebook.clone())),
        )?;
        Ok(started.task_id)
    }

    fn wait_for_artifact(
        &self,
        recipe: &MediaRecipe,
        notebook: &str,
        artifact: &str,
    ) -> Result<(), ProviderError> {
        let timeout = recipe.ready_timeout_secs.to_string();
        let args = [
            "artifact",
            "wait",
            artifact,
            "-n",
            notebook,
            "--timeout",
            &timeout,
            "--json",
        ];
        let output = self.runner.run(&args, None)?;
        if timed_out(&args, &output) {
            return Err(ProviderError::MediaTimedOut {
                kind: recipe.kind,
                minutes: recipe.ready_timeout_secs / SECS_PER_MINUTE,
            });
        }
        let _: Ignored =
            read_reply(&args, &output, None).map_err(|error| not_generated(recipe, error))?;
        Ok(())
    }

    fn download(
        &self,
        recipe: &MediaRecipe,
        notebook: &str,
        artifact: &str,
        destination: &Path,
    ) -> Result<(), ProviderError> {
        let destination = destination.display().to_string();
        self.media_step(
            recipe,
            &[
                "download",
                recipe.command,
                &destination,
                "-a",
                artifact,
                "--force",
                "-n",
                notebook,
                "--json",
            ],
        )
    }

    fn media_step(&self, recipe: &MediaRecipe, args: &[&str]) -> Result<(), ProviderError> {
        let _: Ignored = self
            .call(args, None, None)
            .map_err(|error| not_generated(recipe, error))?;
        Ok(())
    }
}

/// A cancel names the artifact the notebook had begun, and whether it was generated whole by then.
fn begun(error: ProviderError, artifact: &str, ready: bool) -> ProviderError {
    match error {
        ProviderError::Cancelled { .. } => ProviderError::Cancelled {
            started: Some(StartedArtifact {
                id: artifact.to_string(),
                ready,
            }),
        },
        other => other,
    }
}

fn not_generated(recipe: &MediaRecipe, error: ProviderError) -> ProviderError {
    match error {
        ProviderError::Failed(reason) => {
            ProviderError::Failed(format!("{}: {reason}", recipe.not_generated))
        }
        other => other,
    }
}
