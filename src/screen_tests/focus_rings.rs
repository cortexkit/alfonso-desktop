//! A focus ring shows only when the keyboard moved focus, as on macOS,
//! Windows and the web (`:focus-visible`): a click that focuses a control
//! draws none, nor does focus a click hands on, and the next key that moves
//! focus (Tab, an arrow) brings the ring back.

use rune::{Key, Runtime};

use super::{click, press_key, rect_of, settle, window_of};
use crate::holder::pane_key;
use crate::state::App;

/// The Focus page's board pane.
const BOARD: u64 = 2;

/// The Focus page, tall enough for the board to draw its lanes as cards.
fn focus_page() -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    settle(&mut rt, 3);
    rt
}

/// The element that holds the keyboard, by its key, and whether it shows
/// its ring.
fn focused(rt: &Runtime<App>) -> (Option<String>, bool) {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .map(|e| (e.key, e.focus_visible))
        .expect("something holds the keyboard")
}

/// The key of the board's first lane title, the control a click on the
/// lane presses.
fn first_lane(rt: &Runtime<App>) -> String {
    let prefix = format!("board-{BOARD}-lane-");
    rt.elements()
        .into_iter()
        .filter_map(|e| e.key)
        .find(|key| key.starts_with(&prefix))
        .expect("the board draws a lane")
}

#[test]
fn a_click_on_a_lane_draws_no_ring_and_an_arrow_then_does() {
    let mut rt = focus_page();
    let lane = first_lane(&rt);
    let at = rect_of(&rt, &lane).expect("the lane is drawn");
    click(&mut rt, at);
    let (at, ring) = focused(&rt);
    assert_eq!(at.as_deref(), Some(lane.as_str()));
    assert!(!ring, "a click on a lane drew a ring");

    press_key(&mut rt, Key::Down);
    settle(&mut rt, 2);
    let (at, ring) = focused(&rt);
    assert_eq!(at, Some(pane_key(BOARD)), "↓ gave the board the keyboard");
    assert!(ring, "↓ after the click drew no ring");
}

#[test]
fn a_click_on_a_panes_header_draws_no_ring_and_tab_then_does() {
    let mut rt = focus_page();
    let grip = rect_of(&rt, &format!("grip-{BOARD}")).expect("the board's header is drawn");
    click(&mut rt, grip);
    settle(&mut rt, 2);
    let (at, ring) = focused(&rt);
    assert_eq!(at, Some(pane_key(BOARD)));
    assert!(!ring, "a click on the board's header drew a ring");

    press_key(&mut rt, Key::Tab);
    settle(&mut rt, 2);
    let (at, ring) = focused(&rt);
    assert_ne!(at, Some(pane_key(BOARD)), "Tab left the board");
    assert!(ring, "Tab after the click drew no ring");
}
