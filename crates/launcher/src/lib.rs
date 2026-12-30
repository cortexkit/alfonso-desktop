//! What a person sees who opens Alfonso while it's already open: the open
//! copy's window comes forward, or, where that isn't possible, the system
//! says that Alfonso is open. The app uses this when another copy holds its
//! lock, and the launcher when the daemon answers that Alfonso is running.
//!
//! Only the window system is asked. Nothing is sent to the running copy: no
//! message, no file and no argument, because the app takes nothing from
//! another process.

use std::path::Path;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(any(windows, test))]
mod windows_match;

#[cfg(windows)]
pub use platform::{MB_ICONERROR, finish_setup, message_box};
#[cfg(target_os = "linux")]
pub use platform::{notify, post_and_wait};

/// The program the person opened again, as the running copy of it can be
/// found.
#[derive(Clone, Copy, Debug)]
pub struct OpenCopy<'a> {
    /// What the person knows it as: "Alfonso", or "Alfonso Setup".
    pub name: &'a str,
    /// The program's file. On Windows its windows are found by it.
    pub program: &'a Path,
    /// The bundle's identifier. On macOS the running copy is found by it.
    pub bundle_id: Option<&'a str>,
}

/// What the person saw of the copy that is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// Its window came forward.
    CameForward,
    /// No window came forward, so the system said that it's open.
    Told,
}

/// Brings the open copy's window forward, or tells the person that it's
/// open. On Windows it returns once the person has closed the message.
pub fn show_open_copy(copy: OpenCopy) -> Shown {
    show_with(
        copy.name,
        || platform::bring_forward(copy),
        |title, text| platform::tell(copy.name, title, text),
    )
}

/// Shows Alfonso after the service says it is already running. On Windows,
/// the service may be running a private copy rather than the installed file.
pub fn show_running_alfonso(copy: OpenCopy, pid: Option<u32>) -> Shown {
    #[cfg(windows)]
    {
        show_with(
            copy.name,
            || platform::bring_alfonso_forward(copy.program, pid),
            |title, text| platform::tell(copy.name, title, text),
        )
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        show_open_copy(copy)
    }
}

/// [`show_open_copy`] with the two things it asks of the system: `forward`
/// brings the window forward and says whether it came, `tell` shows a title
/// and a text.
pub fn show_with(
    name: &str,
    forward: impl FnOnce() -> bool,
    tell: impl FnOnce(&str, &str),
) -> Shown {
    if forward() {
        return Shown::CameForward;
    }
    tell(&title(name), &text(name));
    Shown::Told
}

/// The title of what the person is told about the program called `name`.
pub fn title(name: &str) -> String {
    format!("{name} is already open")
}

/// The text under that title.
pub fn text(name: &str) -> String {
    format!(
        "It's open or being updated right now. Look for its window, or open {name} again in a \
         moment."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_that_came_forward_needs_no_words() {
        let shown = show_with("Alfonso", || true, |_, _| panic!("told as well"));
        assert_eq!(shown, Shown::CameForward);
    }

    #[test]
    fn the_person_is_told_when_no_window_came_forward() {
        for (name, title, text) in [
            (
                "Alfonso",
                "Alfonso is already open",
                "It's open or being updated right now. Look for its window, or open Alfonso \
                 again in a moment.",
            ),
            (
                "Alfonso Setup",
                "Alfonso Setup is already open",
                "It's open or being updated right now. Look for its window, or open Alfonso \
                 Setup again in a moment.",
            ),
        ] {
            let mut told = Vec::new();
            let shown = show_with(
                name,
                || false,
                |title, text| told.push((title.to_owned(), text.to_owned())),
            );
            assert_eq!(shown, Shown::Told);
            assert_eq!(told, [(title.to_owned(), text.to_owned())]);
        }
    }

    /// These tests' own program has no window, so nothing may count as having
    /// come forward. On Windows this runs the search over the real windows.
    #[cfg(any(windows, target_os = "linux"))]
    #[test]
    fn a_program_without_a_window_does_not_come_forward() {
        let program = std::env::current_exe().unwrap();
        assert!(!platform::bring_forward(OpenCopy {
            name: "Alfonso",
            program: &program,
            bundle_id: None,
        }));
    }
}
