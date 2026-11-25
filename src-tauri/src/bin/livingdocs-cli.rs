//! Console twin of `livingdocs.exe`, which is a GUI program in release that shells do not wait
//! for. Without `windows_subsystem` this binary keeps the console: `sync` output and exit code
//! reach PowerShell and cmd.

fn main() {
    livingdocs_lib::run_without_window()
}
