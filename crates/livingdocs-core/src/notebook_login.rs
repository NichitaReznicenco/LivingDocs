//! The login to Gemini Notebook, asked of the server rather than read from saved cookies: check
//! it, restore it without a person through the saved browser profile, or let a person log in
//! through the browser. Each step runs `notebooklm` within a limit of its own.

use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use crate::bounded_process::{BoundedRunner, Cancel, RunStop};
use crate::notebooklm_provider::CliOutput;
use crate::provider::ProviderError;

/// A live check took about 4 s; the margin covers a slow network.
pub const CHECK_LIMIT: Duration = Duration::from_secs(30);

/// A failed headless re-auth took about 9 s, a plain refresh about 3 s.
pub const RESTORE_LIMIT: Duration = Duration::from_secs(60);

/// `login` waits 300 s for a person by default (`--browser-timeout`); the margin lets its own
/// answer arrive before the app gives up.
pub const LOG_IN_LIMIT: Duration = Duration::from_secs(320);

const CHECK_ARGS: [&str; 5] = ["auth", "check", "--test", "--passive", "--json"];

/// `-vv` is what makes the CLI say why a headless re-auth failed: without it the reason is only
/// "Layer-3 re-auth errored: Error". The log is only searched, never kept.
const RESTORE_ARGS: [&str; 6] = [
    "-vv",
    "auth",
    "refresh",
    "--allow-headless",
    "--verify",
    "--json",
];

const LOG_IN_ARGS: [&str; 3] = ["login", "--browser", "chrome"];

/// A live refresh took about 4 s; the margin covers a slow network.
pub const KEEPALIVE_LIMIT: Duration = Duration::from_secs(30);

/// `--verify` fetches a token with the refreshed cookies, so a refresh the server refuses is told
/// apart from one that only rotated the jar.
const KEEP_ALIVE_ARGS: [&str; 4] = ["auth", "refresh", "--verify", "--json"];

/// notebooklm-py 0.8.6 phrases of a token fetch the server turned away.
const SIGNED_OUT: [&str; 2] = ["signed-out page", "Authentication expired"];

/// notebooklm-py 0.8.6 log of a saved browser profile signed out of Google too.
const GOOGLE_SIGNED_OUT: &str = "browser's Google session is signed out";

/// Playwright's message when its headless browser was never downloaded.
const NO_BROWSER: &str = "Executable doesn't exist";

/// `--verify` fetches a token with the refreshed cookies; anything short of its `verified: true`
/// is no restored login, whatever the exit code.
const UNVERIFIED: &str = "переподключение не подтвердилось: сервер не принял обновлённый вход";

/// httpx phrases of a request that never reached the server, lowercased.
const NO_CONNECTION: [&str; 3] = ["connection", "network", "getaddrinfo"];

const EXCERPT_CHARS: usize = 300;

/// The process boundary: runs `notebooklm <args>` with no stdin.
pub trait LoginRunner {
    fn run(&self, args: &[&str]) -> Result<CliOutput, RunStop>;
}

impl LoginRunner for BoundedRunner {
    fn run(&self, args: &[&str]) -> Result<CliOutput, RunStop> {
        BoundedRunner::run(self, args, &std::env::temp_dir(), "")
    }
}

/// How the app runs `program` for one login step: within `limit`, until `cancel`, with Python
/// forced to UTF-8 as for every other `notebooklm` call.
pub fn login_runner(program: impl Into<PathBuf>, limit: Duration, cancel: Cancel) -> BoundedRunner {
    BoundedRunner::new(program, limit, cancel)
        .with_env("PYTHONUTF8", "1")
        .with_env("PYTHONIOENCODING", "utf-8")
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LoginCheck {
    SignedIn {
        email: Option<String>,
    },
    Expired,
    /// `notebooklm` is not where the settings say: no login can help, only the path.
    NotInstalled {
        reason: String,
    },
    Offline {
        reason: String,
    },
    Failed {
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Restore {
    Restored,
    /// The saved browser profile is signed out of Google too: only a person can log in.
    GoogleSignedOut,
    /// Playwright has no headless browser to open the saved profile with.
    NoBrowser,
    Offline {
        reason: String,
    },
    Failed {
        reason: String,
    },
}

/// What one keepalive tick found; only `Expired` asks for more than waiting for the next tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeepAlive {
    Kept,
    Expired,
    Offline { reason: String },
    NotInstalled { reason: String },
    Failed { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LogIn {
    Done,
    NotDone { reason: String },
}

/// What the CLI error envelope `{error: true, code, message}` says, when the reply is one.
enum Envelope {
    Auth(String),
    Network(String),
    Other(String),
}

pub struct NotebookLogin<R> {
    runner: R,
    program: PathBuf,
    limit: Duration,
}

impl<R: LoginRunner> NotebookLogin<R> {
    /// `program` and `limit` only word the failures: the runner already holds both.
    pub fn new(runner: R, program: impl Into<PathBuf>, limit: Duration) -> Self {
        Self {
            runner,
            program: program.into(),
            limit,
        }
    }

    /// `--passive` keeps the check read-only: it never rotates or writes the saved cookies.
    pub fn check(&self) -> LoginCheck {
        let output = match self.runner.run(&CHECK_ARGS) {
            Ok(output) => output,
            Err(RunStop::NotFound) => {
                return LoginCheck::NotInstalled {
                    reason: self.stopped(RunStop::NotFound),
                };
            }
            Err(stop) => {
                return LoginCheck::Failed {
                    reason: self.stopped(stop),
                };
            }
        };
        let Ok(reply) = serde_json::from_str::<Value>(&output.stdout) else {
            return LoginCheck::Failed {
                reason: unreadable(&output),
            };
        };
        if let Some(envelope) = envelope(&reply) {
            return match envelope {
                Envelope::Auth(_) => LoginCheck::Expired,
                Envelope::Network(reason) => LoginCheck::Offline { reason },
                Envelope::Other(reason) => LoginCheck::Failed { reason },
            };
        }
        if output.exit_code == Some(0) && reply["status"] == "ok" {
            return LoginCheck::SignedIn {
                email: reply["account"]["email"]
                    .as_str()
                    .map(str::trim)
                    .filter(|email| !email.is_empty())
                    .map(str::to_string),
            };
        }
        let reason = reply["details"]["error"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if SIGNED_OUT.iter().any(|phrase| reason.contains(phrase)) {
            LoginCheck::Expired
        } else if no_connection(&reason) {
            LoginCheck::Offline { reason }
        } else if reason.is_empty() {
            LoginCheck::Failed {
                reason: unreadable(&output),
            }
        } else {
            LoginCheck::Failed { reason }
        }
    }

    /// The CLI keeps the saved login when a refresh fails, so a failure needs no undoing.
    pub fn restore(&self) -> Restore {
        let output = match self.runner.run(&RESTORE_ARGS) {
            Ok(output) => output,
            Err(stop) => {
                return Restore::Failed {
                    reason: self.stopped(stop),
                };
            }
        };
        if output.exit_code == Some(0) {
            let verified = serde_json::from_str::<Value>(&output.stdout)
                .is_ok_and(|reply| reply["verified"] == Value::Bool(true));
            return if verified {
                Restore::Restored
            } else {
                Restore::Failed {
                    reason: UNVERIFIED.to_string(),
                }
            };
        }
        if output.stderr.contains(GOOGLE_SIGNED_OUT) {
            return Restore::GoogleSignedOut;
        }
        if output.stderr.contains(NO_BROWSER) {
            return Restore::NoBrowser;
        }
        let envelope = serde_json::from_str::<Value>(&output.stdout)
            .ok()
            .and_then(|reply| envelope(&reply));
        match envelope {
            Some(Envelope::Network(reason)) => Restore::Offline { reason },
            Some(Envelope::Auth(reason) | Envelope::Other(reason)) => Restore::Failed { reason },
            None => Restore::Failed {
                reason: unreadable(&output),
            },
        }
    }

    /// A plain refresh: never opens the browser profile, which only `restore` may do. Only an
    /// explicit `verified: false` or an `AUTH_*` envelope is an expired login; an unreadable reply
    /// is a failure, since a false expiry would start the browser repair.
    pub fn keep_alive(&self) -> KeepAlive {
        let output = match self.runner.run(&KEEP_ALIVE_ARGS) {
            Ok(output) => output,
            Err(RunStop::NotFound) => {
                return KeepAlive::NotInstalled {
                    reason: self.stopped(RunStop::NotFound),
                };
            }
            Err(stop) => {
                return KeepAlive::Failed {
                    reason: self.stopped(stop),
                };
            }
        };
        let reply = serde_json::from_str::<Value>(&output.stdout).ok();
        if output.exit_code == Some(0) {
            return match reply.as_ref().map(|reply| &reply["verified"]) {
                Some(Value::Bool(true)) => KeepAlive::Kept,
                Some(Value::Bool(false)) => KeepAlive::Expired,
                _ => KeepAlive::Failed {
                    reason: unreadable(&output),
                },
            };
        }
        match reply.as_ref().and_then(envelope) {
            Some(Envelope::Auth(_)) => KeepAlive::Expired,
            Some(Envelope::Network(reason)) => KeepAlive::Offline { reason },
            Some(Envelope::Other(reason)) => KeepAlive::Failed { reason },
            None => KeepAlive::Failed {
                reason: unreadable(&output),
            },
        }
    }

    /// Done only once a check confirms it: `login` may save cookies the server still refuses.
    pub fn log_in(&self) -> LogIn {
        let output = match self.runner.run(&LOG_IN_ARGS) {
            Ok(output) => output,
            Err(stop) => {
                return LogIn::NotDone {
                    reason: self.stopped(stop),
                };
            }
        };
        let unconfirmed = match self.check() {
            LoginCheck::SignedIn { .. } => return LogIn::Done,
            LoginCheck::Expired => "вход не подтвердился: сессия всё ещё истекла".to_string(),
            LoginCheck::Offline { reason } => format!("нет связи с Gemini Notebook ({reason})"),
            LoginCheck::NotInstalled { reason } | LoginCheck::Failed { reason } => reason,
        };
        let said = if output.exit_code == Some(0) {
            None
        } else {
            last_line(&output.stderr).or_else(|| last_line(&output.stdout))
        };
        LogIn::NotDone {
            reason: said.unwrap_or(unconfirmed),
        }
    }

    fn stopped(&self, stop: RunStop) -> String {
        match stop {
            RunStop::NotFound => ProviderError::NotInstalled {
                program: self.program.display().to_string(),
            }
            .to_string(),
            RunStop::TimedOut => format!("notebooklm не ответил за {} с", self.limit.as_secs()),
            RunStop::Cancelled => "notebooklm остановлен".to_string(),
            RunStop::Failed(reason) => reason,
        }
    }
}

fn envelope(reply: &Value) -> Option<Envelope> {
    if reply["error"] != Value::Bool(true) {
        return None;
    }
    let code = reply["code"].as_str().unwrap_or_default();
    let message = reply["message"].as_str().unwrap_or(code).to_string();
    Some(if code.starts_with("AUTH_") {
        Envelope::Auth(message)
    } else if code == "NETWORK_ERROR" {
        Envelope::Network(message)
    } else {
        Envelope::Other(message)
    })
}

fn no_connection(reason: &str) -> bool {
    let reason = reason.to_lowercase();
    NO_CONNECTION.iter().any(|phrase| reason.contains(phrase))
}

fn last_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .map(|line| line.chars().take(EXCERPT_CHARS).collect())
}

fn unreadable(output: &CliOutput) -> String {
    let code = output
        .exit_code
        .map_or_else(|| "без кода".to_string(), |code| code.to_string());
    let detail = last_line(&output.stderr)
        .or_else(|| last_line(&output.stdout))
        .unwrap_or_default();
    format!("notebooklm вернул неожиданный ответ (код выхода {code}): {detail}")
}
