//! The console twin `livingdocs-cli.exe`: shells wait for it and get its output and exit code,
//! and it never opens the window, whatever the arguments.

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use livingdocs_core::pdf::{ChildReader, Page};

const CONSOLE_EXE: &str = env!("CARGO_BIN_EXE_livingdocs-cli");
const WINDOW_EXE: &str = env!("CARGO_BIN_EXE_livingdocs");
const USAGE_EXIT: i32 = 64;
const USAGE_LINE: &str = "использование: livingdocs-cli sync <папка проекта>\n";
const CHILD_MEMORY_LIMIT_BYTES: usize = 64 * 1024 * 1024;
const CHILD_TIMEOUT: Duration = Duration::from_secs(60);

fn run(exe: &str, args: &[&str]) -> Output {
    Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|error| panic!("{exe}: {error}"))
}

#[test]
fn console_binary_without_arguments_prints_usage_instead_of_the_window() {
    let output = run(CONSOLE_EXE, &[]);

    assert_eq!(output.status.code(), Some(USAGE_EXIT));
    assert_eq!(String::from_utf8_lossy(&output.stderr), USAGE_LINE);
    assert!(output.stdout.is_empty());
}

#[test]
fn console_binary_answers_bad_sync_arguments_as_the_window_binary_does() {
    for args in [&["sync"][..], &["sync", "a", "b"][..]] {
        let console = run(CONSOLE_EXE, args);
        let window = run(WINDOW_EXE, args);

        assert_eq!(console.status.code(), Some(USAGE_EXIT), "{args:?}");
        assert_eq!(console.status.code(), window.status.code(), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&console.stderr),
            USAGE_LINE,
            "{args:?}"
        );
        assert_eq!(console.stderr, window.stderr, "{args:?}");
    }
}

/// Sync from the console reads client PDFs in a child of the console binary itself.
#[test]
fn console_binary_reads_client_pdfs_in_its_own_child() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../crates/livingdocs-core/tests/fixtures/pdf/cyrillic-two-pages.pdf");
    let brief = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let reader = ChildReader::new(CONSOLE_EXE).with_limits(CHILD_MEMORY_LIMIT_BYTES, CHILD_TIMEOUT);

    assert_eq!(
        reader.read(&brief),
        Ok(vec![
            Page {
                number: 1,
                text: "Первая страница брифа.\n\nСинхронизация занимает не больше минуты.".into(),
            },
            Page {
                number: 2,
                text: "Вторая страница брифа.\n\nОтчёт о несоответствиях пишется на\nрусском."
                    .into(),
            },
        ])
    );
}
