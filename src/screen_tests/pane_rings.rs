//! A pane draws its keyboard ring only while it holds the keyboard, so the
//! ring always says where the keyboard is. A pane the keyboard leaves keeps
//! the row it picked and draws it plain; when the keyboard comes back, the
//! ring is on the same row again. A click keeps the row too but draws no
//! ring, as a click draws no focus ring; the next arrow goes on from that
//! row and draws the ring.

use rune::{Key, Runtime};

use super::{
    click, focus_message_box, keyboard_at, press_key, press_text, rect_of, settle, window_of,
};
use crate::holder::pane_key;
use crate::state::App;

/// The Focus page's board, Asks and chat panes, and the letters that give
/// the board and Asks the keyboard when the panes show their letters.
const BOARD: u64 = 2;
const CHAT: u64 = 4;
const ASKS: u64 = 7;
const BOARD_LETTER: &str = "s";
const ASKS_LETTER: &str = "r";

/// The Focus page, tall enough for Asks to draw its cards and not a strip.
fn focus_page() -> Runtime<App> {
    let mut rt = window_of((1728., 1080.));
    settle(&mut rt, 3);
    rt
}

/// The board's lanes drawn with the ring, by their title control's key. A
/// lane's card has the plain rule for its edge until the arrows reach it,
/// and then takes the group's accent.
fn ringed_lanes(rt: &Runtime<App>) -> Vec<String> {
    let rest = rt.state.palette.rule;
    lane_edges(rt)
        .into_iter()
        .filter(|(_, edge)| *edge != Some(rest))
        .map(|(key, _)| key)
        .collect()
}

/// Each of the board's lanes in sight, by its title control's key, with
/// the edge of its card.
fn lane_edges(rt: &Runtime<App>) -> Vec<(String, Option<rune::Color>)> {
    let elements = rt.elements();
    elements
        .iter()
        .filter_map(|e| {
            let key = e.key.as_deref()?;
            let card = &elements[e.parent?];
            key.starts_with(&format!("board-{BOARD}-lane-"))
                .then(|| (key.to_owned(), card.border_color))
        })
        .collect()
}

/// The ask cards drawn with the ring, by their keys.
fn ringed_asks(rt: &Runtime<App>) -> Vec<String> {
    let ring = rt.state.palette.picked_rule_strong;
    rt.elements()
        .into_iter()
        .filter(|e| e.border_color == Some(ring))
        .filter_map(|e| e.key.filter(|key| key.starts_with("ask-")))
        .collect()
}

/// Gives pane `pane` the keyboard the way a person does from anywhere but a
/// text field: `g` shows the panes' letters and the pane's letter picks it.
fn pick_pane(rt: &mut Runtime<App>, letter: &str, pane: u64) {
    press_text(rt, "g");
    press_text(rt, letter);
    settle(rt, 2);
    assert_eq!(keyboard_at(rt), Some(pane_key(pane)));
}

/// Types in the chat's message box, then leaves it for the chat pane with
/// Escape, as a person does before picking another pane.
fn type_in_the_chat(rt: &mut Runtime<App>) {
    focus_message_box(rt);
    press_text(rt, "x");
    settle(rt, 2);
    assert_eq!(*rt.state.windows.first().focused_pane, Some(CHAT));
}

fn leave_the_message_box(rt: &mut Runtime<App>) {
    press_key(rt, Key::Escape);
    settle(rt, 2);
    assert_eq!(keyboard_at(rt), Some(pane_key(CHAT)));
}

#[test]
fn the_boards_ring_leaves_with_the_keyboard_and_comes_back_on_the_same_lane() {
    let mut rt = focus_page();
    pick_pane(&mut rt, BOARD_LETTER, BOARD);
    assert!(ringed_lanes(&rt).is_empty(), "nothing is picked yet");
    press_key(&mut rt, Key::Down);
    press_key(&mut rt, Key::Down);
    settle(&mut rt, 2);
    let picked = ringed_lanes(&rt);
    assert_eq!(
        picked.len(),
        1,
        "the arrows ring one lane; the lanes' edges are {:?}, the rule {:?}, the keyboard in pane {:?}",
        lane_edges(&rt),
        rt.state.palette.rule,
        *rt.state.windows.first().focused_pane,
    );

    type_in_the_chat(&mut rt);
    assert_eq!(
        ringed_lanes(&rt),
        [] as [String; 0],
        "the board drew its ring while the chat's message box held the keyboard"
    );

    leave_the_message_box(&mut rt);
    assert!(ringed_lanes(&rt).is_empty());
    pick_pane(&mut rt, BOARD_LETTER, BOARD);
    assert_eq!(
        ringed_lanes(&rt),
        picked,
        "the ring came back on another lane"
    );
}

#[test]
fn an_asks_ring_shows_only_while_asks_holds_the_keyboard() {
    let mut rt = focus_page();
    pick_pane(&mut rt, BOARD_LETTER, BOARD);
    press_key(&mut rt, Key::Down);
    let lane = ringed_lanes(&rt);
    assert_eq!(lane.len(), 1, "the lanes' edges are {:?}", lane_edges(&rt));

    pick_pane(&mut rt, ASKS_LETTER, ASKS);
    assert!(ringed_asks(&rt).is_empty(), "no ask is picked yet");
    press_key(&mut rt, Key::End);
    settle(&mut rt, 2);
    let picked = ringed_asks(&rt);
    assert_eq!(picked.len(), 1, "the arrows ring one ask: {picked:?}");
    assert!(
        ringed_lanes(&rt).is_empty(),
        "the board kept its ring while Asks held the keyboard"
    );

    type_in_the_chat(&mut rt);
    assert_eq!(
        ringed_asks(&rt),
        [] as [String; 0],
        "Asks drew its ring while the chat's message box held the keyboard"
    );
    assert!(ringed_lanes(&rt).is_empty());

    leave_the_message_box(&mut rt);
    pick_pane(&mut rt, ASKS_LETTER, ASKS);
    // Now that the picked card is visible, its border can take a few frames
    // to reach the ring color again.
    for _ in 0..60 {
        if ringed_asks(&rt) == picked {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert_eq!(
        ringed_asks(&rt),
        picked,
        "the ring came back on another ask"
    );
    assert!(ringed_lanes(&rt).is_empty());

    pick_pane(&mut rt, BOARD_LETTER, BOARD);
    assert_eq!(ringed_lanes(&rt), lane, "the board's lane lost its pick");
    assert!(ringed_asks(&rt).is_empty());
}

#[test]
fn a_click_on_a_lane_hides_the_ring_and_down_draws_it_on_the_next_lane() {
    let mut rt = focus_page();
    pick_pane(&mut rt, BOARD_LETTER, BOARD);
    press_key(&mut rt, Key::Down);
    settle(&mut rt, 2);
    let reached = ringed_lanes(&rt);
    assert_eq!(
        reached.len(),
        1,
        "the arrows ring one lane; the lanes' edges are {:?}",
        lane_edges(&rt)
    );

    let at = rect_of(&rt, &reached[0]).expect("the ringed lane is drawn");
    click(&mut rt, at);
    assert_eq!(*rt.state.windows.first().focused_pane, Some(BOARD));
    // The lane under the pointer eases its edge back, as hovered colours do.
    for _ in 0..60 {
        if ringed_lanes(&rt).is_empty() {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert_eq!(
        ringed_lanes(&rt),
        [] as [String; 0],
        "a click on a lane left the ring drawn"
    );

    press_key(&mut rt, Key::Down);
    settle(&mut rt, 2);
    let order: Vec<String> = lane_edges(&rt).into_iter().map(|(key, _)| key).collect();
    let after = order
        .iter()
        .position(|key| *key == reached[0])
        .map(|at| order[at + 1].clone())
        .expect("a lane follows the clicked one");
    assert_eq!(
        ringed_lanes(&rt),
        [after],
        "↓ after the click rang another lane than the next one"
    );
}
