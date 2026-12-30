//! Which Windows process can own Alfonso's window, independently of how
//! Windows enumerates the windows and names their executables.

use std::{ffi::OsStr, path::Path};

/// All paths have had links followed. The service gives each copy its own
/// immediate subdirectory of `app_launch`; a matching name elsewhere does
/// not make a process Alfonso.
pub(crate) fn matches_program(
    running: &Path,
    installed: Option<&Path>,
    app_launch: Option<&Path>,
) -> bool {
    let same_path = |a: &Path, b: &Path| same_name(a.as_os_str(), b.as_os_str());
    installed.is_some_and(|path| same_path(running, path))
        || app_launch.is_some_and(|root| {
            running
                .file_name()
                .is_some_and(|name| same_name(name, OsStr::new("Alfonso.exe")))
                && running
                    .parent()
                    .and_then(Path::parent)
                    .is_some_and(|parent| same_path(parent, root))
        })
}

#[cfg(windows)]
fn same_name(a: &OsStr, b: &OsStr) -> bool {
    use std::os::windows::ffi::OsStrExt as _;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CompareStringOrdinal(
            first: *const u16,
            first_len: i32,
            second: *const u16,
            second_len: i32,
            ignore_case: i32,
        ) -> i32;
    }

    if a == b {
        return true;
    }
    let a: Vec<_> = a.encode_wide().collect();
    let b: Vec<_> = b.encode_wide().collect();
    let (Ok(a_len), Ok(b_len)) = (i32::try_from(a.len()), i32::try_from(b.len())) else {
        return false;
    };
    // SAFETY: both UTF-16 buffers are readable for the lengths passed.
    let order = unsafe { CompareStringOrdinal(a.as_ptr(), a_len, b.as_ptr(), b_len, 1) };
    const CSTR_EQUAL: i32 = 2;
    order == CSTR_EQUAL
}

// Non-Windows tests exercise the path shape using ASCII names; Windows tests
// use the same ordinal comparison as the launcher.
#[cfg(all(test, not(windows)))]
fn same_name(a: &OsStr, b: &OsStr) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// Windows enumerates from front to back. If the service gave us a process
/// number, no other process can stand in for it. Even that number must pass
/// the file check: Windows can give it to another process after Alfonso exits.
pub(crate) fn choose_window<W>(
    windows: impl IntoIterator<Item = (W, u32)>,
    pid: Option<u32>,
    mut matches: impl FnMut(u32) -> bool,
) -> Option<W> {
    windows
        .into_iter()
        .find(|&(_, owner)| pid.is_none_or(|pid| pid == owner) && matches(owner))
        .map(|(window, _)| window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installed_file_or_a_direct_service_copy_matches() {
        let base = if cfg!(windows) {
            Path::new(r"\\?\C:\")
        } else {
            Path::new("/")
        };
        let local = |user: &str| base.join("Users").join(user).join("Local");
        let app_launch = |user: &str| local(user).join("cortexkit").join("app-launch");
        let installed_dir = local("Me").join("Programs").join("Alfonso");
        let installed = installed_dir.join("Alfonso.exe");
        let root = app_launch("Me");
        let same_root_other_case = local("ME").join("CORTEXKIT").join("App-Launch");
        let copy = root.join("42");
        for (case, path, expected) in [
            ("installed", installed.clone(), true),
            (
                "installed in other case",
                installed_dir.join("ALFONSO.EXE"),
                true,
            ),
            ("service copy", copy.join("Alfonso.exe"), true),
            (
                "other case",
                same_root_other_case.join("42").join("alfonso.EXE"),
                true,
            ),
            ("no subfolder", root.join("Alfonso.exe"), false),
            ("deeper folder", copy.join("bin").join("Alfonso.exe"), false),
            ("other file name", copy.join("Alfonso Setup.exe"), false),
            (
                "another user",
                app_launch("Else").join("42").join("Alfonso.exe"),
                false,
            ),
            (
                "unrelated app-launch",
                local("Me")
                    .join("app-launch")
                    .join("42")
                    .join("Alfonso.exe"),
                false,
            ),
        ] {
            assert_eq!(
                matches_program(&path, Some(&installed), Some(&root)),
                expected,
                "{case}"
            );
        }
        assert!(matches_program(
            &copy.join("Alfonso.exe"),
            None,
            Some(&root)
        ));
        assert!(matches_program(&installed, Some(&installed), None));
        assert!(!matches_program(
            &copy.join("Alfonso.exe"),
            Some(&installed),
            None
        ));
    }

    #[test]
    fn a_named_process_takes_precedence_and_its_frontmost_window_wins() {
        let windows = [(10, 1), (20, 2), (21, 2), (11, 1)];
        assert_eq!(choose_window(windows, Some(2), |_| true), Some(20));
        assert_eq!(choose_window(windows, None, |_| true), Some(10));
    }

    #[test]
    fn a_reused_process_number_cannot_raise_a_foreign_window() {
        let windows = [(20, 2), (10, 1)];
        let runs_alfonso = |pid| pid == 1;
        assert_eq!(choose_window(windows, Some(2), runs_alfonso), None);
        assert_eq!(choose_window(windows, None, runs_alfonso), Some(10));
    }
}
