mod common;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::time::Duration;

use common::scripted_cli::{args, exit, ok};
use livingdocs_core::bounded_process::RunStop;
use livingdocs_core::notebook_login::{
    KeepAlive, LogIn, LoginCheck, LoginRunner, NotebookLogin, Restore,
};
use livingdocs_core::notebooklm_provider::CliOutput;

const PROGRAM: &str = r"C:\tools\notebooklm.exe";

/// Replays canned runs in order and records the arguments of each.
struct ScriptedLogin {
    replies: RefCell<VecDeque<Result<CliOutput, RunStop>>>,
    calls: RefCell<Vec<Vec<String>>>,
}

impl ScriptedLogin {
    fn replying(replies: impl IntoIterator<Item = Result<CliOutput, RunStop>>) -> Self {
        Self {
            replies: RefCell::new(replies.into_iter().collect()),
            calls: RefCell::default(),
        }
    }

    fn calls(&self) -> Vec<Vec<String>> {
        self.calls.borrow().clone()
    }
}

impl LoginRunner for &ScriptedLogin {
    fn run(&self, args: &[&str]) -> Result<CliOutput, RunStop> {
        self.calls
            .borrow_mut()
            .push(args.iter().map(|a| a.to_string()).collect());
        self.replies
            .borrow_mut()
            .pop_front()
            .expect("more CLI calls than scripted replies")
    }
}

fn login(runner: &ScriptedLogin, limit_secs: u64) -> NotebookLogin<&ScriptedLogin> {
    NotebookLogin::new(runner, PROGRAM, Duration::from_secs(limit_secs))
}

fn with_stderr_fixture(reply: CliOutput, name: &str) -> CliOutput {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/notebooklm")
        .join(format!("{name}.stderr.txt"));
    CliOutput {
        stderr: fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
        ..reply
    }
}

fn check_args() -> Vec<String> {
    args(&["auth", "check", "--test", "--passive", "--json"])
}

#[test]
fn a_live_login_is_signed_in_with_its_account() {
    let runner = ScriptedLogin::replying([Ok(ok("32-auth-check-test-ok"))]);

    let checked = login(&runner, 30).check();

    assert_eq!(
        checked,
        LoginCheck::SignedIn {
            email: Some("owner@example.com".into())
        }
    );
    assert_eq!(runner.calls(), vec![check_args()]);
}

#[test]
fn a_signed_out_page_is_an_expired_session() {
    let runner = ScriptedLogin::replying([Ok(exit(1, "33-auth-check-test-expired"))]);

    assert_eq!(login(&runner, 30).check(), LoginCheck::Expired);
}

#[test]
fn failed_connections_are_no_network_rather_than_an_expired_session() {
    let runner = ScriptedLogin::replying([Ok(exit(1, "34-auth-check-test-offline"))]);

    assert_eq!(
        login(&runner, 30).check(),
        LoginCheck::Offline {
            reason: "Token fetch failed: All connection attempts failed".into()
        }
    );
}

#[test]
fn the_cli_error_envelope_tells_an_expired_session_and_no_network() {
    let expired = ScriptedLogin::replying([Ok(exit(1, "14-auth-expired"))]);
    let offline = ScriptedLogin::replying([Ok(exit(1, "17-network-error"))]);

    assert_eq!(login(&expired, 30).check(), LoginCheck::Expired);
    assert_eq!(
        login(&offline, 30).check(),
        LoginCheck::Offline {
            reason: "Network error: Connection failed: [Errno 11001] getaddrinfo failed".into()
        }
    );
}

#[test]
fn a_missing_cli_is_told_apart_with_the_install_hint() {
    let runner = ScriptedLogin::replying([Err(RunStop::NotFound)]);

    let LoginCheck::NotInstalled { reason } = login(&runner, 30).check() else {
        panic!("a missing CLI is not installed, not just a failed check");
    };

    assert!(
        reason.starts_with(&format!("программа notebooklm не найдена ({PROGRAM})")),
        "{reason}"
    );
}

#[test]
fn a_check_past_its_limit_fails_naming_the_limit() {
    let runner = ScriptedLogin::replying([Err(RunStop::TimedOut)]);

    assert_eq!(
        login(&runner, 30).check(),
        LoginCheck::Failed {
            reason: "notebooklm не ответил за 30 с".into()
        }
    );
}

#[test]
fn an_unreadable_check_reply_fails_with_an_excerpt() {
    let runner = ScriptedLogin::replying([Ok(CliOutput {
        exit_code: Some(2),
        stdout: String::new(),
        stderr: "Usage: notebooklm auth check [OPTIONS]\nError: No such option: --passive".into(),
    })]);

    let LoginCheck::Failed { reason } = login(&runner, 30).check() else {
        panic!("an unreadable reply is a failed check");
    };

    assert!(reason.contains("No such option: --passive"), "{reason}");
}

fn refresh_args() -> Vec<String> {
    args(&[
        "-vv",
        "auth",
        "refresh",
        "--allow-headless",
        "--verify",
        "--json",
    ])
}

#[test]
fn a_verified_refresh_restores_the_login() {
    let runner = ScriptedLogin::replying([Ok(ok("35-auth-refresh-ok"))]);

    assert_eq!(login(&runner, 60).restore(), Restore::Restored);
    assert_eq!(runner.calls(), vec![refresh_args()]);
}

#[test]
fn a_refresh_the_server_did_not_verify_is_not_restored() {
    let runner = ScriptedLogin::replying([Ok(CliOutput {
        exit_code: Some(0),
        stdout: r#"{"status": "ok", "storage_path": "storage_state.json", "verified": false}"#
            .into(),
        stderr: String::new(),
    })]);

    assert_eq!(
        login(&runner, 60).restore(),
        Restore::Failed {
            reason: "переподключение не подтвердилось: сервер не принял обновлённый вход".into()
        }
    );
}

#[test]
fn a_signed_out_browser_profile_cannot_restore_the_login() {
    let reply = with_stderr_fixture(
        exit(1, "36-auth-refresh-google-signed-out"),
        "36-auth-refresh-google-signed-out",
    );
    let runner = ScriptedLogin::replying([Ok(reply)]);

    assert_eq!(login(&runner, 60).restore(), Restore::GoogleSignedOut);
}

#[test]
fn a_missing_headless_browser_is_told_apart() {
    let reply = with_stderr_fixture(
        exit(1, "37-auth-refresh-no-browser"),
        "37-auth-refresh-no-browser",
    );
    let runner = ScriptedLogin::replying([Ok(reply)]);

    assert_eq!(login(&runner, 60).restore(), Restore::NoBrowser);
}

#[test]
fn a_refresh_without_network_is_no_network() {
    let runner = ScriptedLogin::replying([Ok(exit(1, "17-network-error"))]);

    assert_eq!(
        login(&runner, 60).restore(),
        Restore::Offline {
            reason: "Network error: Connection failed: [Errno 11001] getaddrinfo failed".into()
        }
    );
}

#[test]
fn a_refresh_past_its_limit_fails() {
    let runner = ScriptedLogin::replying([Err(RunStop::TimedOut)]);

    assert_eq!(
        login(&runner, 60).restore(),
        Restore::Failed {
            reason: "notebooklm не ответил за 60 с".into()
        }
    );
}

const LOG_IN: [&str; 3] = ["login", "--browser", "chrome"];

#[test]
fn a_browser_login_is_done_once_the_check_confirms_it() {
    let runner = ScriptedLogin::replying([
        Ok(CliOutput {
            exit_code: Some(0),
            stdout: "Authentication saved to: storage_state.json".into(),
            stderr: String::new(),
        }),
        Ok(ok("32-auth-check-test-ok")),
    ]);

    assert_eq!(login(&runner, 320).log_in(), LogIn::Done);
    assert_eq!(runner.calls(), vec![args(&LOG_IN), check_args()]);
}

#[test]
fn a_login_the_check_does_not_confirm_is_not_done() {
    let runner = ScriptedLogin::replying([
        Ok(CliOutput {
            exit_code: Some(1),
            stdout: String::new(),
            stderr: "Error: Browser closed before login was detected".into(),
        }),
        Ok(exit(1, "33-auth-check-test-expired")),
    ]);

    let LogIn::NotDone { reason } = login(&runner, 320).log_in() else {
        panic!("an unconfirmed login is not done");
    };

    assert!(
        reason.contains("Browser closed before login was detected"),
        "{reason}"
    );
}

#[test]
fn a_login_past_its_limit_is_not_done() {
    let runner = ScriptedLogin::replying([Err(RunStop::TimedOut)]);

    assert_eq!(
        login(&runner, 320).log_in(),
        LogIn::NotDone {
            reason: "notebooklm не ответил за 320 с".into()
        }
    );
    assert_eq!(runner.calls(), vec![args(&LOG_IN)]);
}

fn keep_alive_args() -> Vec<String> {
    args(&["auth", "refresh", "--verify", "--json"])
}

#[test]
fn a_verified_refresh_keeps_the_login_without_a_browser() {
    let runner = ScriptedLogin::replying([Ok(ok("38-auth-refresh-verify-ok"))]);

    assert_eq!(login(&runner, 30).keep_alive(), KeepAlive::Kept);
    assert_eq!(runner.calls(), vec![keep_alive_args()]);
}

#[test]
fn a_refresh_of_an_expired_login_says_it_expired() {
    let runner = ScriptedLogin::replying([Ok(exit(1, "39-auth-refresh-verify-expired"))]);

    assert_eq!(login(&runner, 30).keep_alive(), KeepAlive::Expired);
}

#[test]
fn a_refresh_the_server_did_not_verify_is_an_expired_login() {
    let runner = ScriptedLogin::replying([Ok(CliOutput {
        exit_code: Some(0),
        stdout: r#"{"status": "ok", "storage_path": "storage_state.json", "verified": false}"#
            .into(),
        stderr: String::new(),
    })]);

    assert_eq!(login(&runner, 30).keep_alive(), KeepAlive::Expired);
}

fn refreshed(stdout: &str) -> CliOutput {
    CliOutput {
        exit_code: Some(0),
        stdout: stdout.into(),
        stderr: String::new(),
    }
}

#[test]
fn a_refresh_reply_that_is_not_json_is_a_failure_not_an_expired_login() {
    let runner = ScriptedLogin::replying([Ok(refreshed("Refreshed OK\n"))]);

    assert_eq!(
        login(&runner, 30).keep_alive(),
        KeepAlive::Failed {
            reason: "notebooklm вернул неожиданный ответ (код выхода 0): Refreshed OK".into()
        }
    );
}

#[test]
fn a_refresh_reply_with_a_warning_before_its_json_is_a_failure() {
    let runner = ScriptedLogin::replying([Ok(refreshed(
        "Warning: cookies are old\n{\"status\": \"ok\", \"verified\": true}\n",
    ))]);

    assert_eq!(
        login(&runner, 30).keep_alive(),
        KeepAlive::Failed {
            reason: r#"notebooklm вернул неожиданный ответ (код выхода 0): {"status": "ok", "verified": true}"#
                .into()
        }
    );
}

#[test]
fn a_refresh_reply_without_verified_is_a_failure() {
    let runner = ScriptedLogin::replying([Ok(refreshed(
        r#"{"status": "ok", "storage_path": "storage_state.json"}"#,
    ))]);

    assert_eq!(
        login(&runner, 30).keep_alive(),
        KeepAlive::Failed {
            reason: r#"notebooklm вернул неожиданный ответ (код выхода 0): {"status": "ok", "storage_path": "storage_state.json"}"#
                .into()
        }
    );
}

#[test]
fn a_refresh_without_network_waits_for_the_next_tick() {
    let runner = ScriptedLogin::replying([Ok(exit(1, "17-network-error"))]);

    assert_eq!(
        login(&runner, 30).keep_alive(),
        KeepAlive::Offline {
            reason: "Network error: Connection failed: [Errno 11001] getaddrinfo failed".into()
        }
    );
}

#[test]
fn a_refresh_without_the_cli_is_not_installed() {
    let runner = ScriptedLogin::replying([Err(RunStop::NotFound)]);

    assert!(matches!(
        login(&runner, 30).keep_alive(),
        KeepAlive::NotInstalled { .. }
    ));
}

#[test]
fn a_keepalive_past_its_limit_fails() {
    let runner = ScriptedLogin::replying([Err(RunStop::TimedOut)]);

    assert_eq!(
        login(&runner, 30).keep_alive(),
        KeepAlive::Failed {
            reason: "notebooklm не ответил за 30 с".into()
        }
    );
}

#[cfg(windows)]
mod process {
    use std::time::Duration;

    use livingdocs_core::bounded_process::Cancel;
    use livingdocs_core::notebook_login::{LoginRunner, login_runner};

    #[test]
    fn the_cli_runs_with_python_forced_to_utf8() {
        let runner = login_runner("cmd", Duration::from_secs(10), Cancel::new());

        let output =
            LoginRunner::run(&runner, &["/c", "echo", "%PYTHONUTF8%/%PYTHONIOENCODING%"]).unwrap();

        assert_eq!(output.stdout.trim(), "1/utf-8");
    }
}
