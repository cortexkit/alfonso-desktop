//! The search field at the top of the sign-ins and keys tab, in a window.

use alfonso_core::sign_ins::uses::Section;
use rune::Key;

use super::{focused, key, rect_of, row_key, scene, text, wait, words};
use crate::holder::pane_key;
use crate::panes::sign_ins::search::FIELD;

const EVERY_ROW: [&str; 7] = [
    "claude", "chatgpt", "openai", "cf", "copy", "brave", "gmail",
];

/// Whether the scene's row `id` is drawn, under the one section its
/// category puts it in.
fn shown(rt: &rune::Runtime<crate::state::App>, id: &str) -> bool {
    let section = match id {
        "brave" => Section::Search,
        "gmail" => Section::Communication,
        _ => Section::AiModels,
    };
    rect_of(rt, &row_key(1, section, id)).is_some()
}

#[test]
fn sign_ins_search_narrows_the_rows_as_it_is_typed_and_esc_clears_then_leaves() {
    let mut rt = scene("01-rest", (1200., 1100.));
    wait(&mut rt, "every row is drawn", |rt| {
        EVERY_ROW.iter().all(|id| shown(rt, id))
    });
    text(&mut rt, "/");
    wait(&mut rt, "/ moved the keyboard into the search", |rt| {
        focused(rt).as_deref() == Some(FIELD)
    });
    assert_eq!(rt.state.panes.sign_ins.search.text, "", "/ was not typed");

    for letter in ["G", "M", "A"] {
        text(&mut rt, letter);
    }
    wait(&mut rt, "the search left only Gmail", |rt| {
        shown(rt, "gmail") && EVERY_ROW.iter().filter(|id| shown(rt, id)).count() == 1
    });
    assert!(rect_of(&rt, "sign-ins-1-group-AI models").is_none());
    assert!(rect_of(&rt, "sign-ins-1-group-Communication").is_some());

    // The words for how a row stands find it too, and its group comes back.
    for _ in 0..3 {
        key(&mut rt, Key::Backspace);
    }
    for letter in "key".chars() {
        text(&mut rt, &letter.to_string());
    }
    wait(&mut rt, "the search left the API keys", |rt| {
        ["openai", "cf", "brave"].iter().all(|id| shown(rt, id))
            && !shown(rt, "claude")
            && !shown(rt, "gmail")
    });
    assert!(rect_of(&rt, "sign-ins-1-group-Search").is_some());

    text(&mut rt, "z");
    wait(&mut rt, "a search that finds nothing says so", |rt| {
        words(rt, "Nothing matches “keyz”.")
    });
    assert!(EVERY_ROW.iter().all(|id| !shown(&rt, id)));

    key(&mut rt, Key::Escape);
    wait(&mut rt, "Esc cleared the search", |rt| {
        EVERY_ROW.iter().all(|id| shown(rt, id))
    });
    assert_eq!(rt.state.panes.sign_ins.search.text, "");
    assert_eq!(focused(&rt).as_deref(), Some(FIELD), "Esc cleared it first");
    key(&mut rt, Key::Escape);
    wait(
        &mut rt,
        "Esc on the empty search went back to the list",
        |rt| focused(rt) == Some(pane_key(1)),
    );
}

/// Where the search field and its clear button are drawn in a window
/// `width` wide, beside the rail: the pane's, the field's and the button's
/// rects.
fn search_rects(width: f32) -> [[f32; 4]; 3] {
    let mut rt = scene("sign-ins-search", (width, 900.));
    wait(&mut rt, "the search and its clear button are drawn", |rt| {
        rect_of(rt, FIELD).is_some() && rect_of(rt, "sign-ins-clear-search").is_some()
    });
    assert!(shown(&rt, "brave") && !shown(&rt, "gmail"));
    [pane_key(1).as_str(), FIELD, "sign-ins-clear-search"].map(|key| rect_of(&rt, key).unwrap())
}

fn inside(outer: [f32; 4], inner: [f32; 4]) -> bool {
    inner[0] >= outer[0] && inner[0] + inner[2] <= outer[0] + outer[2]
}

#[test]
fn sign_ins_search_and_its_clear_button_fit_a_narrow_pane() {
    // A pane about 426 pt wide holds the field and its button side by side.
    let [pane, field, clear] = search_rects(680.);
    assert!(
        (400. ..=450.).contains(&pane[2]),
        "the pane is about 426 pt wide: {pane:?}"
    );
    assert!(field[2] >= 180., "the field keeps room to type: {field:?}");
    assert!(
        clear[0] >= field[0] + field[2] && inside(pane, clear),
        "the clear button sits beside the field, inside the pane: {pane:?} {field:?} {clear:?}"
    );

    // Narrower still, the button goes under the field rather than squeezing
    // what was typed.
    let [pane, field, clear] = search_rects(426.);
    assert!(
        pane[2] < 300.,
        "the pane is too narrow for the field and its button side by side: {pane:?}"
    );
    assert!(field[2] >= 100., "the field keeps room to type: {field:?}");
    assert!(
        clear[1] >= field[1] + field[3] && inside(pane, clear),
        "the clear button sits under the field, inside the pane: {pane:?} {field:?} {clear:?}"
    );
}

/// The window hands `g` to an opened row with a condition before the
/// focused control, for the row's "Open the provider's page" button; in the
/// search field it is a letter like any other.
#[test]
fn sign_ins_search_types_the_letter_a_row_would_take_as_its_shortcut() {
    let mut rt = scene("04-verify", (1760., 1356.));
    text(&mut rt, "/");
    wait(&mut rt, "/ moved the keyboard into the search", |rt| {
        focused(rt).as_deref() == Some(FIELD)
    });
    for letter in ["g", "o"] {
        text(&mut rt, letter);
    }
    assert_eq!(rt.state.panes.sign_ins.search.text, "go");
    wait(&mut rt, "the search found the Google row", |rt| {
        shown(rt, "antigravity") && !shown(rt, "gmail")
    });
}
