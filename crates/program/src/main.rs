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

fn main() {
    alfonso_desktop::run(&AREAS);
}
