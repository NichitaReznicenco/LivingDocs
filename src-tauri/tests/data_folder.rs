//! `LIVINGDOCS_DATA_DIR` in the built executable: a launch keeps its data in the folder named
//! there, and a value that cannot be one ends the launch instead of falling back to the person's
//! own data.

use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

const CONSOLE_EXE: &str = env!("CARGO_BIN_EXE_livingdocs-cli");
const WINDOW_EXE: &str = env!("CARGO_BIN_EXE_livingdocs");
const NOT_SYNCED_EXIT: i32 = 1;

fn sync(exe: &str, data_dir: &OsStr, started_in: &Path) -> Output {
    Command::new(exe)
        .args(["sync", "."])
        .env("LIVINGDOCS_DATA_DIR", data_dir)
        .current_dir(started_in)
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|error| panic!("{exe}: {error}"))
}

/// A new data folder starts in the test mode, where a sync without the window is refused; the
/// refusal is recorded for the window, which tells whose folder the launch used.
#[test]
fn both_executables_keep_the_record_of_a_sync_in_the_chosen_folder() {
    for exe in [CONSOLE_EXE, WINDOW_EXE] {
        let temp = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        let chosen = temp.path().join("данные [1]");

        let output = sync(exe, chosen.as_os_str(), project.path());

        let told = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(NOT_SYNCED_EXIT), "{exe}: {told}");
        assert!(
            told.contains("Фейковый провайдер работает только в окне"),
            "{exe}: {told}"
        );
        let records = fs::read_dir(chosen.join("background").join("fake"))
            .unwrap_or_else(|error| panic!("{exe}: no record in the chosen folder: {error}"))
            .count();
        assert_eq!(records, 1, "{exe}");
    }
}

#[test]
fn a_value_that_is_not_a_folder_ends_the_launch_and_leaves_nothing_behind() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("notes.txt");
    fs::write(&file, "заметки").unwrap();

    for value in [OsStr::new(""), OsStr::new("check-data"), file.as_os_str()] {
        for exe in [CONSOLE_EXE, WINDOW_EXE] {
            let started_in = tempfile::tempdir().unwrap();

            let output = sync(exe, value, started_in.path());

            let told = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(NOT_SYNCED_EXIT), "{exe}: {told}");
            assert!(told.starts_with("LIVINGDOCS_DATA_DIR: "), "{exe}: {told}");
            assert_eq!(
                fs::read_dir(started_in.path()).unwrap().count(),
                0,
                "{exe}: {value:?} left something in the folder it was started in"
            );
        }
    }
}
