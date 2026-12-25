//! The Sessions list's header and rows against the Fonso rail's at the same
//! window size: the same rail width, header, controls and New menu, rows as
//! tall as a Fonso's with a title the size of a Fonso's name, and nothing
//! cut short.

use alfonso_core::panes::rail::Choice;

use super::*;
use crate::rail::head::{HEAD, TAG};
use crate::rail::panel::{FILTER_BUTTON, NEW_BUTTON, PANEL};
use crate::ui::scale::{RAIL_HEAD, RAIL_HEAD_TAGGED};

/// The three window sizes the rail is checked at.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// Where the rail, its header and the header's controls stand.
fn header(rt: &Runtime<App>) -> Vec<(&'static str, [f32; 4])> {
    [
        "rail",
        HEAD,
        "rail-tools",
        "rail-list-switch",
        FILTER_BUTTON,
        NEW_BUTTON,
    ]
    .into_iter()
    .map(|key| {
        (
            key,
            rect_of(rt, key).unwrap_or_else(|| panic!("{key} drawn")),
        )
    })
    .collect()
}

/// One row of the open rail and the words at its head: their size and
/// whether they were cut short.
struct Row {
    rect: [f32; 4],
    name_size: f32,
}

/// The first Fonso in the rail.
fn fonso_row(rt: &Runtime<App>) -> Row {
    let elements = rt.elements();
    let row = elements
        .iter()
        .find(|e| {
            !e.exiting
                && e.role == "option"
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("rail-") && !key.starts_with(ROW))
        })
        .expect("a Fonso row");
    let name = elements
        .iter()
        .find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("rail-name-"))
                && e.path.starts_with(&row.path)
        })
        .expect("the Fonso's name");
    Row {
        rect: row.rect,
        name_size: name.text_style.as_ref().unwrap().size,
    }
}

/// The session row keyed `key`, and every line of words in it, which must
/// all be shown whole.
fn session_row(rt: &Runtime<App>, key: &str, title: &str) -> Row {
    let elements = rt.elements();
    let row = elements
        .iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .expect("the session row");
    let inside = format!("{}/", row.path);
    let words: Vec<_> = elements
        .iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside) && e.text.is_some())
        .collect();
    for line in &words {
        assert!(!line.text_cut, "{:?} is cut short", line.text);
    }
    let title = words
        .iter()
        .find(|e| e.text.as_deref() == Some(title))
        .expect("the row's title");
    Row {
        rect: row.rect,
        name_size: title.text_style.as_ref().unwrap().size,
    }
}

/// The Sessions list's window and a plain window on the design sample, the
/// same size, whose rail lists its Fonsos.
#[test]
fn the_sessions_rail_measures_as_the_fonso_rail_does_at_every_size() {
    for size in SIZES {
        let (mut rig, _, _) = usual(size);
        let sessions = header(&rig.rt);
        let row = session_row(&rig.rt, &key_of(A, "a1"), "Plan the release");
        press_switch(&mut rig, FONSOS);
        assert!(element(&rig.rt, LIST).is_none(), "the Fonsos are back");
        assert_eq!(header(&rig.rt), sessions, "{size:?}");
        let mut sample = crate::screen_tests::window_of(size);
        settle(&mut sample, 3);
        let fonsos = header(&sample);
        let fonso = fonso_row(&sample);
        assert_eq!(sessions, fonsos, "{size:?}");
        assert_eq!(fonsos[0].1[2], crate::shell::RAIL_OPEN);
        assert_eq!(sessions[1].1[3], RAIL_HEAD);
        assert_eq!(row.rect[3], fonso.rect[3], "{size:?}: row height");
        assert_eq!(row.rect[2], fonso.rect[2], "{size:?}: row width");
        assert_eq!(row.rect[0], fonso.rect[0], "{size:?}: row inset");
        assert_eq!(row.name_size, fonso.name_size, "{size:?}: title size");
    }
}

/// The New button stays as it is on the Fonsos: its name, its help and the
/// menu it opens, line for line.
#[test]
fn new_keeps_its_button_and_its_menu_on_the_sessions_list() {
    let (mut rig, _, _) = usual((1280., 800.));
    let mut seen = Vec::new();
    for list in [SESSIONS, FONSOS] {
        press_switch(&mut rig, list);
        let new = element(&rig.rt, NEW_BUTTON).expect("New");
        click_key(&mut rig.rt, NEW_BUTTON);
        let mut lines: Vec<_> = rig
            .rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.role == "menuitem" && e.path.contains(PANEL))
            .collect();
        lines.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
        let lines: Vec<_> = lines.into_iter().map(|e| (e.label, e.rect)).collect();
        assert_eq!(lines.len(), 3, "{list}");
        press(&mut rig.rt, Key::Escape);
        assert!(!rig.rt.state.windows.first().rail_panel.is_open());
        seen.push((new.label, new.help, new.rect, lines));
    }
    assert_eq!(seen[0], seen[1]);
    assert_eq!(seen[0].0.as_deref(), Some("New"));
}

/// On the Sessions list, Filter and sort becomes Sort sessions by, and the
/// Fonso filter's tag goes from the header while the filter itself stays,
/// coming back with the Fonsos.
#[test]
fn the_sessions_header_sorts_and_leaves_the_fonso_filter_alone() {
    let (mut rig, _, _) = usual((1280., 800.));
    let filter = element(&rig.rt, FILTER_BUTTON).unwrap();
    assert_eq!(filter.label.as_deref(), Some("Sort sessions by"));
    assert_eq!(filter.help.as_deref(), Some("Sort sessions by"));
    rig.rt.update(|s, _| {
        s.windows.first_mut().rail_list.choices = vec![Choice::NoWorkspace];
    });
    settle(&mut rig.rt, 2);
    assert_eq!(rect_of(&rig.rt, HEAD).unwrap()[3], RAIL_HEAD);
    assert!(element(&rig.rt, TAG).is_none());
    assert!(element(&rig.rt, "rail-no-matches").is_none());
    assert_eq!(drawn(&rig).len(), 4, "the filter leaves the sessions alone");
    press_switch(&mut rig, FONSOS);
    assert_eq!(rect_of(&rig.rt, HEAD).unwrap()[3], RAIL_HEAD_TAGGED);
    assert!(element(&rig.rt, TAG).is_some());
    let filter = element(&rig.rt, FILTER_BUTTON).unwrap();
    assert_eq!(filter.label.as_deref(), Some("Filter and sort"));
    press_switch(&mut rig, SESSIONS);
    assert_eq!(
        rig.rt.state.windows.first().rail_list.choices,
        [Choice::NoWorkspace]
    );
}

/// In a window that doesn't offer Sessions, as every window of an ordinary build
/// is, the switch is as it was: Sessions disabled with its reason, no choice a
/// keyboard stop, and a press on Sessions changes nothing. A `sessions-preview`
/// build offers Sessions in every window, so it has no such window.
#[test]
#[cfg_attr(
    feature = "sessions-preview",
    ignore = "a sessions-preview build offers Sessions in every window"
)]
fn a_window_that_does_not_offer_sessions_keeps_the_switch_as_it_was() {
    let mut rig = Rig::sized((1280., 800.));
    let sessions = element(&rig.rt, SESSIONS).unwrap();
    assert!(sessions.disabled);
    assert_eq!(sessions.help.as_deref(), Some(UNAVAILABLE));
    for key in [SESSIONS, FONSOS] {
        assert!(!element(&rig.rt, key).unwrap().focusable, "{key}");
    }
    press_switch(&mut rig, SESSIONS);
    rig.settle();
    assert!(!rig.rt.state.windows.first().quick_sessions.sessions);
    assert!(element(&rig.rt, LIST).is_none());
    assert!(rig.rail(1).is_none(), "nothing held for a list never shown");
}

/// What the switch says of Sessions where it isn't offered.
const UNAVAILABLE: &str = "Sessions aren\u{2019}t available yet.";

/// In a window offering Sessions, both choices are controls the keyboard
/// reaches and presses.
#[test]
fn the_keyboard_switches_the_list_where_sessions_are_offered() {
    let mut rig = Rig::sized((1280., 800.));
    offer(&mut rig);
    for key in [SESSIONS, FONSOS] {
        assert!(element(&rig.rt, key).unwrap().focusable, "{key}");
    }
    focus(&mut rig.rt, SESSIONS);
    press(&mut rig.rt, Key::Text(" ".into()));
    assert!(rig.rt.state.windows.first().quick_sessions.sessions);
    assert!(element(&rig.rt, LIST).is_some());
    assert_eq!(focused(&rig.rt).as_deref(), Some(SESSIONS));
    focus(&mut rig.rt, FONSOS);
    press(&mut rig.rt, Key::Text(" ".into()));
    assert!(!rig.rt.state.windows.first().quick_sessions.sessions);
    assert!(element(&rig.rt, LIST).is_none());
}
