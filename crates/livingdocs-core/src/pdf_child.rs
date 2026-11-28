//! Reading one PDF in a child process: the app's own executable run with `CHILD_COMMAND`, which
//! takes the PDF on stdin and answers with its pages as JSON on stdout.
//!
//! On Windows the child runs in a job that caps its memory and dies with this process. It reads
//! nothing before its stdin is written, and stdin is written only once the cap holds. A child
//! that dies, overflows its stack or answers garbage fails only the PDF it was reading.

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::job;
use crate::pdf::{CHILD_COMMAND, MAX_PAGES, Page, PdfProblem};
use crate::pdf_refusals::{Refusals, key_of};

/// Far above what reading a 20 MB PDF of text takes, far below what the machine has.
const DEFAULT_MEMORY_LIMIT_BYTES: usize = 512 * 1024 * 1024;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// Sixteen packages' worth of text; the pages of a PDF within the other limits stay below it.
const MAX_ANSWER_BYTES: u64 = 16 * 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(20);

#[derive(Debug, Clone)]
pub struct ChildReader {
    exe: PathBuf,
    memory_limit_bytes: usize,
    timeout: Duration,
    refusals: Option<Refusals>,
}

impl ChildReader {
    pub fn new(exe: impl Into<PathBuf>) -> Self {
        Self {
            exe: exe.into(),
            memory_limit_bytes: DEFAULT_MEMORY_LIMIT_BYTES,
            timeout: DEFAULT_TIMEOUT,
            refusals: None,
        }
    }

    /// PDFs refused for what they are, remembered in `file` by their content, start no child
    /// again until they change.
    pub fn with_refusals(self, file: impl Into<PathBuf>) -> Self {
        Self {
            refusals: Some(Refusals::new(file.into())),
            ..self
        }
    }

    pub fn with_limits(self, memory_limit_bytes: usize, timeout: Duration) -> Self {
        Self {
            memory_limit_bytes,
            timeout,
            ..self
        }
    }

    pub fn read(&self, bytes: &[u8]) -> Result<Vec<Page>, PdfProblem> {
        self.read_within(bytes, self.timeout)
    }

    /// A PDF refused for what it is before gets the same problem without a child.
    pub(crate) fn read_within(
        &self,
        bytes: &[u8],
        left: Duration,
    ) -> Result<Vec<Page>, PdfProblem> {
        let Some(refusals) = &self.refusals else {
            return self.read_in_child(bytes, left);
        };
        let key = key_of(&self.signature(), bytes);
        if let Some(problem) = refusals.known(&key) {
            return Err(problem);
        }
        let read = self.read_in_child(bytes, left);
        if let Err(problem) = read
            && problem.is_the_files_fault()
        {
            refusals.remember(&key, problem);
        }
        read
    }

    /// What a refusal depends on besides the PDF: the reading code and the limits it ran under.
    fn signature(&self) -> String {
        format!(
            "{}:{}:{}",
            env!("CARGO_PKG_VERSION"),
            self.memory_limit_bytes,
            self.timeout.as_millis()
        )
    }

    /// The PDF goes in and the answer comes out on threads of their own, so the timeout holds
    /// even for a child that never reads its stdin. It is the shorter of `left` and the
    /// reader's own; cut short by `left`, it is the build's time that ran out, not the PDF's.
    fn read_in_child(&self, bytes: &[u8], left: Duration) -> Result<Vec<Page>, PdfProblem> {
        let timeout = self.timeout.min(left);
        let timed_out = if timeout < self.timeout {
            PdfProblem::OutOfTime
        } else {
            PdfProblem::TimedOut
        };
        let mut child = self.spawn().map_err(|_| PdfProblem::Unreadable)?;
        let job = match job::limit_memory(&child, self.memory_limit_bytes) {
            Ok(job) => job,
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(PdfProblem::Unreadable);
            }
        };
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        thread::scope(|scope| {
            // A child killed while reading closes the pipe; its exit tells what happened.
            scope.spawn(move || stdin.map(|mut stdin| stdin.write_all(bytes)));
            let answer = scope.spawn(move || read_answer(stdout));
            let status = wait(&mut child, timeout);
            // Whatever is left in the job, nothing may keep the answer's pipe open.
            job.terminate();
            let Some(status) = status else {
                let _ = child.kill();
                let _ = child.wait();
                return Err(timed_out);
            };
            parse(status, answer.join().ok().and_then(Result::ok))
        })
    }

    fn spawn(&self) -> io::Result<Child> {
        let mut command = Command::new(&self.exe);
        command
            .arg(CHILD_COMMAND)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        job::hide_window(&mut command);
        command.spawn()
    }
}

fn read_answer(stdout: Option<ChildStdout>) -> io::Result<Vec<u8>> {
    let mut answer = Vec::new();
    if let Some(stdout) = stdout {
        stdout.take(MAX_ANSWER_BYTES + 1).read_to_end(&mut answer)?;
    }
    Ok(answer)
}

fn wait(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if started.elapsed() < timeout => thread::sleep(POLL_INTERVAL),
            Ok(None) | Err(_) => return None,
        }
    }
}

fn parse(status: ExitStatus, answer: Option<Vec<u8>>) -> Result<Vec<Page>, PdfProblem> {
    let Some(answer) =
        answer.filter(|answer| status.success() && answer.len() as u64 <= MAX_ANSWER_BYTES)
    else {
        return Err(PdfProblem::Exhausted);
    };
    let answer: Result<Vec<Page>, PdfProblem> =
        serde_json::from_slice(&answer).map_err(|_| PdfProblem::Exhausted)?;
    match answer {
        Ok(pages) if !could_be_read(&pages) => Err(PdfProblem::Exhausted),
        answer => answer,
    }
}

/// What the reader in the child can give: pages with text, numbered upwards from 1 within the
/// page limit. Anything else came from a child that did not read the PDF as this code does.
fn could_be_read(pages: &[Page]) -> bool {
    let numbers_rise = pages.windows(2).all(|pair| pair[0].number < pair[1].number);
    let in_range = pages
        .iter()
        .all(|page| (1..=MAX_PAGES as u32).contains(&page.number) && !page.text.is_empty());
    !pages.is_empty() && numbers_rise && in_range
}
