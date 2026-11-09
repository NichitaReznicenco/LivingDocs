//! Command line: no arguments opens the window, `sync <folder>` syncs without one.

use std::ffi::OsString;
use std::path::PathBuf;

pub const USAGE: &str = "использование: livingdocs sync <папка проекта>";

#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    Window,
    Sync { root: PathBuf },
    Usage,
}

/// `args` excludes the program name and may hold any OS string, so no launch panics on a
/// non-Unicode path. Anything that is not `sync` opens the window as before.
pub fn parse(args: &[OsString]) -> Launch {
    match args {
        [command, rest @ ..] if command.to_str() == Some("sync") => match rest {
            [root] => Launch::Sync {
                root: PathBuf::from(root),
            },
            _ => Launch::Usage,
        },
        _ => Launch::Window,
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
    fn no_arguments_open_the_window() {
        assert_eq!(parse(&args(&[])), Launch::Window);
    }

    #[test]
    fn sync_without_exactly_one_folder_is_a_usage_error() {
        assert_eq!(parse(&args(&["sync"])), Launch::Usage);
        assert_eq!(parse(&args(&["sync", "a", "b"])), Launch::Usage);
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
