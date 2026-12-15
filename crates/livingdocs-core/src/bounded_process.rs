//! A child process run with a time limit and a way to cancel it. On Windows the child is put in a
//! job right after it starts, so a timeout or a cancel ends whatever it started too. A process it
//! starts in the moment before, or any process elsewhere than Windows, escapes that; a timeout or
//! a cancel still returns at once, whatever such a process keeps open.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::job;
use crate::notebooklm_provider::CliOutput;

const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Set from anywhere to end the run that holds it.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// Whether `other` is this very cancel, or a copy of it, rather than another one.
    pub fn is(&self, other: &Cancel) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// Why a run gave no output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStop {
    /// The program is not there to start.
    NotFound,
    TimedOut,
    Cancelled,
    Failed(String),
}

/// Runs `program` with the arguments, folder and stdin of each call, within `timeout` and until
/// `cancel` is set; the variables in `removed_env` never reach it, those in `added_env` do.
pub struct BoundedRunner {
    program: PathBuf,
    timeout: Duration,
    cancel: Cancel,
    removed_env: Vec<&'static str>,
    added_env: Vec<(&'static str, &'static str)>,
}

impl BoundedRunner {
    pub fn new(program: impl Into<PathBuf>, timeout: Duration, cancel: Cancel) -> Self {
        Self {
            program: program.into(),
            timeout,
            cancel,
            removed_env: Vec::new(),
            added_env: Vec::new(),
        }
    }

    pub fn without_env(mut self, name: &'static str) -> Self {
        self.removed_env.push(name);
        self
    }

    pub fn with_env(mut self, name: &'static str, value: &'static str) -> Self {
        self.added_env.push((name, value));
        self
    }

    /// Stdin is written and stdout and stderr read on threads of their own, so neither a full
    /// pipe nor a child that never reads holds the timeout up. Once the child exits or is
    /// stopped, its job is ended, so every pipe closes and the readers finish; a stopped run
    /// does not wait for them, since a process outside the job may hold a pipe for long.
    pub fn run(&self, args: &[&str], cwd: &Path, stdin: &str) -> Result<CliOutput, RunStop> {
        if self.cancel.is_cancelled() {
            return Err(RunStop::Cancelled);
        }
        let mut child = self.spawn(args, cwd)?;
        let job = match job::contain(&child) {
            Ok(job) => job,
            Err(error) => {
                end(&mut child);
                return Err(RunStop::Failed(format!(
                    "{} не удалось запустить под присмотром: {error}",
                    self.name()
                )));
            }
        };
        let (input, text) = (child.stdin.take(), stdin.to_string());
        thread::spawn(move || input.map(|mut pipe| pipe.write_all(text.as_bytes())));
        let stdout = reader(child.stdout.take());
        let stderr = reader(child.stderr.take());
        let ended = self.wait(&mut child);
        job.terminate();
        let status = match ended {
            Ok(status) => status,
            Err(stop) => {
                end(&mut child);
                return Err(stop);
            }
        };
        Ok(CliOutput {
            exit_code: status.code(),
            stdout: joined(stdout.join()),
            stderr: joined(stderr.join()),
        })
    }

    fn spawn(&self, args: &[&str], cwd: &Path) -> Result<Child, RunStop> {
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for name in &self.removed_env {
            command.env_remove(name);
        }
        for (name, value) in &self.added_env {
            command.env(name, value);
        }
        job::hide_window(&mut command);
        command.spawn().map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => RunStop::NotFound,
            _ => RunStop::Failed(format!("не удалось запустить {}: {error}", self.name())),
        })
    }

    fn wait(&self, child: &mut Child) -> Result<ExitStatus, RunStop> {
        let deadline = Instant::now() + self.timeout;
        loop {
            if self.cancel.is_cancelled() {
                return Err(RunStop::Cancelled);
            }
            match child.try_wait() {
                Ok(Some(status)) => return Ok(status),
                Ok(None) if Instant::now() < deadline => thread::sleep(POLL_INTERVAL),
                Ok(None) => return Err(RunStop::TimedOut),
                Err(error) => {
                    return Err(RunStop::Failed(format!(
                        "{} прервался: {error}",
                        self.name()
                    )));
                }
            }
        }
    }

    fn name(&self) -> String {
        self.program.display().to_string()
    }
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn reader(pipe: Option<impl Read + Send + 'static>) -> JoinHandle<io::Result<Vec<u8>>> {
    thread::spawn(move || read_all(pipe))
}

fn read_all(pipe: Option<impl Read>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        pipe.read_to_end(&mut bytes)?;
    }
    Ok(bytes)
}

fn joined(read: thread::Result<io::Result<Vec<u8>>>) -> String {
    let bytes = read.ok().and_then(Result::ok).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}
