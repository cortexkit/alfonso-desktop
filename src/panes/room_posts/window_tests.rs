//! A room's unposted draft in two windows: both hold the same words, and
//! each edits them through editors of its own, so one window's caret and
//! undo never move with the other's typing.

use rune::{Runtime, TextEdit, Tx};

use super::send;
use crate::screen_tests::settle;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::state::App;

/// The main window, as a handler running in a headless main window names
/// it.
const A: Option<&str> = None;

const ROOM: &str = "rm_two_windows";

/// Writes `words` at the caret of the room's message box in the window
/// `window`, as typing does, and passes them on as the box's change
/// handler does.
fn write(rt: &mut Runtime<App>, window: Option<&str>, words: &'static str) {
    let act = move |s: &mut App, tx: &mut Tx| {
        send::editor(s, tx.window_key(), ROOM).after.insert(words);
        send::keep_draft(s, tx.window_key(), ROOM);
    };
    match window {
        None => rt.update(act),
        Some(key) => in_window(rt, key, act),
    }
}

/// The room's message box as the window `window` edits it.
fn field<'a>(rt: &'a Runtime<App>, window: Option<&str>) -> &'a TextEdit {
    &rt.state
        .windows
        .find(window)
        .and_then(|held| held.boxes.room(ROOM))
        .expect("the window's editors over the room's draft")
        .draft
        .after
}

#[test]
fn a_room_draft_typed_in_one_window_reaches_the_other_whose_caret_and_undo_stay_its_own() {
    let (mut rt, b) = two_windows();
    let in_b = Some(b.as_str());
    write(&mut rt, in_b, "Hello");
    in_window(&mut rt, &b, |s, tx| {
        send::editor(s, tx.window_key(), ROOM)
            .after
            .set_selection(1, 1);
    });
    assert!(field(&rt, in_b).has_history(), "B typed");

    rt.update(|s, tx| {
        let field = &mut send::editor(s, tx.window_key(), ROOM).after;
        let end = field.text.len();
        field.set_selection(end, end);
    });
    write(&mut rt, A, " all");
    rt.with_window(&b, |window| settle(window, 3))
        .expect("the second window is open");
    let words = "Hello all";
    assert_eq!(
        rt.state.panes.room_posts.drafts.draft(ROOM).unwrap().text,
        words
    );
    let b_field = field(&rt, in_b);
    assert_eq!(b_field.text, words, "B holds A's words");
    assert_eq!((b_field.anchor, b_field.focus), (1, 1), "B's caret is B's");
    assert!(!b_field.has_history(), "A's edit cleared B's undo");
    let a_field = field(&rt, A);
    assert_eq!((a_field.anchor, a_field.focus), (words.len(), words.len()));
    assert!(a_field.has_history(), "A keeps the undo of what A typed");
}
