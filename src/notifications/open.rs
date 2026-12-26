use alfonso_core::{notify::Opens, wire::user_notices::Notice};
use rune::Tx;

use super::Pressed;
use crate::state::App;

/// A click on one of the app's notifications, left for the window the
/// person used last ([`App::last_used_window`]). A notification belongs to
/// no window, so what it names opens there, by that window's own poll
/// ([`run_clicks`]), never in whichever window's frame heard the click.
pub(super) fn clicked(s: &mut App, pressed: Pressed) {
    let window = s.last_used_window();
    s.windows.get_mut(window).notice_clicks.push(pressed);
}

/// Brings the app forward and opens what each click left for the window
/// `tx` runs in names. While a page takes the whole window and hides the
/// workspace, a click only brings the app forward, and
/// opens nothing later either. Returns whether there were any.
pub(crate) fn run_clicks(s: &mut App, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).notice_clicks.is_empty() {
        return false;
    }
    let clicks = std::mem::take(&mut s.windows.get_mut(tx.window_key()).notice_clicks);
    // This window is the one the person used last; the window file holds
    // its native handle.
    let number = s.windows.number(tx.window_key());
    let window = s.window_place.window_handle(number);
    let hidden = crate::module_health::takes_window(s);
    for Pressed { opens, token } in clicks {
        super::platform::focus(window.as_ref(), token);
        if !hidden {
            item(s, &opens, tx);
        }
    }
    true
}

pub(super) fn item(s: &mut App, opens: &Opens, tx: &mut Tx) {
    match opens {
        Opens::Ask(id) | Opens::Card(id) => {
            crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), id);
        }
        Opens::ComputerPermissions(feature) => {
            crate::panes::settings::computer_permissions::open_on(s, *feature, tx);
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
