//! Scrolls a window's rail to the Fonso the window shows, once each time that
//! changes: a number key, the command list or a notification can pick one whose
//! row is out of sight. After that the list stays where the person scrolls it.

use rune::Tx;

use crate::state::App;

/// The rail's list of Fonsos.
pub(crate) const LIST: &str = "rail-alfonsos";
/// How far the list fades at an edge that has more beyond it. A row scrolled
/// to stops short of the fade.
pub(crate) const FADE: f32 = 18.;

/// The row of the Fonso `agent`.
pub(crate) fn row_key(agent: &str) -> String {
    format!("rail-{agent}")
}

/// The Fonso the list was last scrolled to, and whether the rail was open
/// then: its rows are higher than the collapsed ones.
#[derive(Default)]
pub(crate) struct Sight(Option<(String, bool)>);

pub(crate) fn poll(s: &mut App, tx: &mut Tx) {
    let here = s.windows.id_of(tx.window_key());
    let window = s.windows.get(here);
    let open = *window.rail_open;
    if open && window.quick_sessions.sessions {
        return;
    }
    // Until the fleet is known the rail has no row to scroll to.
    let Some(agent) = s.current_agent(here).filter(|id| s.agent(id).is_some()) else {
        return;
    };
    let held = window.rail_sight.0.as_ref();
    if held.is_some_and(|(at, was_open)| at == agent && *was_open == open) {
        return;
    }
    let agent = agent.to_owned();
    tx.scroll_into_view_in(LIST, row_key(&agent));
    s.windows.get_mut(here).rail_sight.0 = Some((agent, open));
}
