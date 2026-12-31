//! Starts Alfonso. Everything it does is in the library, `src/lib.rs` at the
//! root of the repository. This only says of which areas the window is made.

// On Windows a program is a console program unless it says otherwise, and
// Windows opens a console window beside every console program started from
// Explorer or by the launcher. The shipped app is a window program. A debug
// build stays a console program, so its output shows in a terminal. A release
// build's `--scene` and `--snap` runs still write to a file or a pipe they are
// given, as the build jobs do; started by hand in a terminal on Windows they
// print nothing there.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

// Named so that the linker takes its functions into the program.
#[cfg(target_os = "linux")]
use alfonso_older_glibc as _;

mod areas;
use areas::AREAS;

#[cfg(test)]
mod whole_window;

// The Mac release packager changes this marker in Setup's copy after linking.
#[cfg(target_os = "macos")]
#[used]
static PROGRAM_KIND: [u8; 31] = *b"alfonso-program-kind:app       ";

fn main() {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: PROGRAM_KIND is an initialized static of the same size in both
        // copies. Read it at runtime, since the packager can change its bytes.
        let kind = unsafe { std::ptr::read_volatile(&raw const PROGRAM_KIND) };
        // Setup must not start the regular app with the installer's identity.
        if kind == *b"alfonso-program-kind:setup     " && !alfonso_desktop::is_setup_program() {
            std::process::exit(1);
        }
    }
    alfonso_desktop::run(&AREAS);
}
