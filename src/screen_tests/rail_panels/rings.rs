//! Focus rings in the rail's header and its panels: a pointer that opens a
//! panel, or closes one, draws no ring anywhere, not even round the search
//! field's box, which draws its own ring; the keyboard rings each control
//! it reaches.

use rune::{Key, Mods, Runtime};

use super::{click_on, element, focused, keyboard, placed, press, press_with, rail_window};
use crate::rail::panel::filter::{FIND_BOX, SEARCH};
use crate::rail::panel::{FILTER_BUTTON, FIRST_LINE, NEW_BUTTON};
use crate::screen_tests::field_rings::ring_band;
use crate::screen_tests::gpu::Pictures;
use crate::screen_tests::{click, settle};
use crate::state::App;

/// The size [`rail_window`] opens at, which the pictures are drawn at.
const SIZE: (u32, u32) = (1280, 800);

/// The band where a ring round the search field's box is drawn, as the
/// window draws it now.
fn round_the_search(rt: &mut Runtime<App>, pictures: &mut Pictures) -> Vec<u8> {
    let rect = element(rt, FIND_BOX).expect("the search's box").rect;
    ring_band(&pictures.capture(rt), SIZE.0 as usize, rect)
}

/// Whether the element holding the keyboard is keyed `key` and shows its
/// ring.
fn holds(rt: &Runtime<App>, key: &str) -> bool {
    let held = focused(rt).unwrap_or_else(|| panic!("{key} holds the keyboard"));
    assert_eq!(held.key.as_deref(), Some(key));
    held.focus_visible
}

/// A click opens Filter and sort with the keyboard in its search and no
/// ring round the search's box. The box is drawn the same once the
/// keyboard has gone into the tree, and differs when Shift-Tab brings the
/// keyboard back, which rings it.
#[test]
fn a_click_opens_filter_and_sort_with_no_ring_round_its_search() {
    let mut rt = rail_window(true, placed);
    let mut pictures = Pictures::sized(SIZE.0, SIZE.1);
    click_on(&mut rt, FILTER_BUTTON);
    assert!(
        !holds(&rt, SEARCH),
        "the click made the search's focus visible"
    );
    let opened = round_the_search(&mut rt, &mut pictures);

    press(&mut rt, Key::Down);
    assert_ne!(
        keyboard(&rt).as_deref(),
        Some(SEARCH),
        "↓ went into the tree"
    );
    let left = round_the_search(&mut rt, &mut pictures);
    assert!(
        opened == left,
        "the click that opened the panel drew a ring round its search"
    );

    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    press_with(&mut rt, Key::Tab, shift);
    assert!(holds(&rt, SEARCH), "Shift-Tab rings the search");
    assert!(
        left != round_the_search(&mut rt, &mut pictures),
        "the keyboard drew no ring round the search's box"
    );
}

/// The New menu opened by a click highlights its first line with no ring;
/// Escape gives the keyboard back to New, ringed, as keys do. Opened again
/// by a click and closed by a press outside, it gives the keyboard back to
/// New with no ring.
#[test]
fn the_keyboard_rings_new_and_a_pointer_leaves_it_unringed() {
    let mut rt = rail_window(true, placed);
    click_on(&mut rt, NEW_BUTTON);
    assert!(
        !holds(&rt, FIRST_LINE),
        "the click rang the menu's first line"
    );
    press(&mut rt, Key::Escape);
    assert!(
        holds(&rt, NEW_BUTTON),
        "Escape gave New the keyboard unringed"
    );

    click_on(&mut rt, NEW_BUTTON);
    assert!(
        !holds(&rt, FIRST_LINE),
        "the click rang the menu's first line"
    );
    // A press on the body, well clear of the rail and the menu.
    click(&mut rt, [900., 600., 10., 10.]);
    settle(&mut rt, 2);
    assert!(!super::panel_open(&rt), "the press outside closed the menu");
    assert!(
        !holds(&rt, NEW_BUTTON),
        "the press outside rang New when it gave it the keyboard back"
    );
}
