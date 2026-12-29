//! A stand-in for the system that opens files and folders, and what the app
//! copied, for the tests of the places that say when nothing opens.

use alfonso_core::sign_ins::passkey_file::Step;

use crate::state::App;
use crate::ui::open_failure::TestOpener;

pub use crate::panes::document::outside::{finish_recording_copies, start_recording_copies};

/// Has `opener` answer in place of the system, on the thread that asks it.
pub fn set_opener(s: &mut App, opener: TestOpener) {
    s.open_failures.test_opener = Some(opener);
}

/// How many presses still wait for the opener's answer.
pub fn opens_under_way(s: &App) -> usize {
    s.open_failures.in_flight()
}

/// Opens the dialog of a file for a passkey on `step`.
pub fn show_passkey_file(s: &mut App, step: Step) {
    let window = s.windows.first_id();
    crate::dialog::passkey_file::open_on(s, window, step, None);
}

/// Clears what the first window keeps of its page, as going to another does.
pub fn leave_page(s: &mut App) {
    let window = s.windows.first_id();
    s.windows.get_mut(window).leave_view();
}
