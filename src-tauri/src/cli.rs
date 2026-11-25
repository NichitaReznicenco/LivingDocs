//! Command line: no arguments opens the window, `sync <folder>` syncs without one, and
//! `pdf-pages` is the child the app reads one client PDF in. The console binary takes the same
//! commands but prints the usage where the window would open.

use std::ffi::OsString;
use std::path::PathBuf;

use livingdocs_core::pdf::CHILD_COMMAND;

pub const USAGE: &str = "использование: livingdocs-cli sync <папка проекта>";

#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    Window,
    Sync {
        root: PathBuf,
    },
    /// Reads one PDF from stdin and writes its pages to stdout: the child the app reads client
    /// PDFs in, so a PDF that exhausts memory or the stack kills only it.
    PdfPages,
    Usage,
}

/// `args` excludes the program name and may hold any OS string, so no launch panics on a
/// non-Unicode path. Anything that is not `sync` or a lone `pdf-pages` opens the window as before.
pub fn parse(args: &[OsString]) -> Launch {
    match args {
        [command] if command.to_str() == Some(CHILD_COMMAND) => Launch::PdfPages,
        [command, rest @ ..] if command.to_str() == Some("sync") => match rest {
            [root] => Launch::Sync {
                root: PathBuf::from(root),
            },
            _ => Launch::Usage,
        },
        _ => Launch::Window,
    }
}

/// The console binary cannot open the window: what would open it there prints the usage.
pub fn parse_without_window(args: &[OsString]) -> Launch {
    match parse(args) {
        Launch::Window => Launch::Usage,
        launch => launch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn sync_with_a_folder_runs_without_a_window() {
        assert_eq!(
            parse(&args(&["sync", r"D:\LivingDocs"])),
            Launch::Sync {
                root: PathBuf::from(r"D:\LivingDocs")
            }
        );
    }

    #[test]
    fn pdf_pages_reads_one_pdf_without_a_window() {
        assert_eq!(parse(&args(&["pdf-pages"])), Launch::PdfPages);
    }

    #[test]
    fn no_arguments_open_the_window() {
        assert_eq!(parse(&args(&[])), Launch::Window);
    }

    #[test]
    fn sync_without_exactly_one_folder_is_a_usage_error() {
        assert_eq!(parse(&args(&["sync"])), Launch::Usage);
        assert_eq!(parse(&args(&["sync", "a", "b"])), Launch::Usage);
    }

    #[test]
    fn console_binary_without_arguments_prints_usage() {
        assert_eq!(parse_without_window(&args(&[])), Launch::Usage);
        assert_eq!(parse_without_window(&args(&["--help"])), Launch::Usage);
    }

    #[test]
    fn console_binary_syncs_and_reads_pdfs_as_the_window_binary_does() {
        assert_eq!(
            parse_without_window(&args(&["sync", r"D:\LivingDocs"])),
            Launch::Sync {
                root: PathBuf::from(r"D:\LivingDocs")
            }
        );
        assert_eq!(
            parse_without_window(&args(&["pdf-pages"])),
            Launch::PdfPages
        );
        assert_eq!(parse_without_window(&args(&["sync"])), Launch::Usage);
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_that_is_not_unicode_is_kept_as_is() {
        use std::os::windows::ffi::OsStringExt;
        let lone_surrogate = OsString::from_wide(&[u16::from(b'D'), 0xD800]);

        assert_eq!(
            parse(&[OsString::from("sync"), lone_surrogate.clone()]),
            Launch::Sync {
                root: PathBuf::from(lone_surrogate)
            }
        );
    }
}
