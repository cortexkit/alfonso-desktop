use alfonso_core::{notify::Opens, wire::user_notices::Notice};
use rune::Tx;

use super::Pressed;
use crate::state::App;

/// A notification belongs to no window. Raise the one used last, and leave
/// the destination for that same window's poll, not the next window to draw.
pub(super) fn activate(
    s: &mut App,
    opens: Opens,
    token: Option<String>,
    focus: impl FnOnce(Option<&rune::WindowHandle>, Option<String>),
) {
    let window = s.last_used_window();
    let handle = s.window_place.window_handle(s.windows.number(window));
    focus(handle.as_ref(), token);
    if !crate::module_health::takes_window(s) {
        s.windows.get_mut(window).notice_clicks.push(opens.into());
    }
}

/// A page can hide the workspace between activation and the next frame.
/// In that case discard the navigation rather than saving it for later.
pub(crate) fn run_clicks(s: &mut App, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).notice_clicks.is_empty() {
        return false;
    }
    let clicks = std::mem::take(&mut s.windows.get_mut(tx.window_key()).notice_clicks);
    let hidden = crate::module_health::takes_window(s);
    for Pressed { opens } in clicks {
        if !hidden {
            item(s, &opens, tx);
        }
    }
    true
}

pub(super) fn item(s: &mut App, opens: &Opens, tx: &mut Tx) {
    match opens {
        Opens::Ask(id) | Opens::Card(id) => {
            crate::panes::ask_dialog::open_from_outside(s, id, tx);
        }
        Opens::ComputerPermissions(feature) => {
            crate::panes::settings::computer_permissions::open_on(s, *feature, tx);
        }
        Opens::ComputerAdded(request) => {
            crate::source::computer_add::news::open(s, request, tx);
        }
        Opens::Notice(id) => {
            let held = s.data.notices.list();
            let said = held
                .iter()
                .find(|notice| notice.id == *id)
                .is_some_and(|notice| show_said(s, notice, tx));
            if !said {
                crate::notices_panel::reveal(s, *id, tx);
            }
        }
    }
}

fn show_said(s: &mut App, notice: &Notice, tx: &mut Tx) -> bool {
    let Some(place) = crate::notices_panel::said_place(s, notice) else {
        return false;
    };
    // A dialog open over the window stays open, since the person may be
    // writing in it. The chat shows beneath it.
    crate::notices_panel::show_said(s, place, tx);
    true
}
