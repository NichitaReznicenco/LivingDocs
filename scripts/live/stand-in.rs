//! Stands in for `claude.exe` and `notebooklm.exe`: hands its own name and its arguments to
//! `stand-in.mjs` beside it. Built by `run.mjs` with `rustc`, so no program lies in the repository.

use std::process::Command;

fn main() {
    let exe = std::env::current_exe().unwrap();
    let name = exe.file_stem().unwrap().to_owned();
    let status = Command::new("node")
        .arg(exe.with_file_name("stand-in.mjs"))
        .arg(name)
        .args(std::env::args_os().skip(1))
        .status()
        .unwrap();
    std::process::exit(status.code().unwrap_or(1));
}
