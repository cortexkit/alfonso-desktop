//! The permission dialog's own setup controls, drawn by the app's real
//! view, for the registration and answer drivers' input tests. A press goes
//! through the footer as painted: its pointer handler, its number key, Tab
//! and Return, or a screen reader's press on the control.

use super::*;

/// The keys of the footer's setup controls: whichever stands first (Set up
/// approvals, Set up again, Check again or Confirm), and Cancel.
const ACTION: &str = "permission-setup-action";
const CANCEL: &str = "permission-setup-cancel";

pub(super) fn window() -> Window {
    Window::new()
}

/// The key of the control the review's footer painted for `action` (none
/// for Cancel) under the setup binding the driver draws now, while a frame
/// painted it.
pub(super) fn button_key(s: &App, action: Option<RowAction>) -> Option<String> {
    paint(s, action)?;
    Some(if action.is_some() { ACTION } else { CANCEL }.to_owned())
}

/// The revision under which the footer painted that control. A control
/// drawn again, even under the same binding and key, has another.
pub(super) fn paint(s: &App, action: Option<RowAction>) -> Option<u64> {
    let binding = drawn(s)?.setup_binding?;
    crate::panes::ask_dialog::setup_paint(s, s.windows.first_id(), binding, action)
}

/// Whether the footer painted Confirm with the whole typed confirmation
/// above it.
pub(super) fn confirm_painted(s: &App) -> bool {
    waiting(s) && paint(s, Some(RowAction::Confirm)).is_some()
}
