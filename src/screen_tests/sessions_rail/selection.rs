//! What selecting a session row does, by pointer and keyboard: it takes
//! exactly the row pressed, by its computer and id, holds it through the
//! window's other computers, and changes nothing else in the window. A
//! row the engine no longer has can't be selected, and a held press can't
//! select the row that took its place.

use super::*;
use crate::state::FIRST;

/// A view of what window 1 shows besides its rail: its page, the saved
/// pages and its history.
fn page(rig: &Rig) -> (String, Vec<String>, String) {
    let s = &rig.rt.state;
    let window = s.windows.first();
    (
        window.view.id.clone(),
        s.views().iter().map(|view| view.id.clone()).collect(),
        format!("{:?}", window.pages.history),
    )
}

/// What window 1's consumer of computer `id` has selected in the engine.
fn engine_selection(rig: &Rig, id: &str) -> Option<RowKey> {
    let rail = rig.rail(1)?;
    let held = rail
        .owners
        .get(&crate::source::quick_sessions::tests::key(id))?;
    rig.host().engine().selection(held.consumer).cloned()
}

#[test]
fn a_press_selects_exactly_that_row_and_changes_nothing_else_in_the_window() {
    let (mut rig, a, b) = usual((1280., 800.));
    let before = page(&rig);
    let sent = (a.script.sent(), b.script.sent());
    // A's and B's rows share an id, and also the chat they name.
    click_row(&mut rig.rt, B, "same");
    assert_eq!(selection(&rig), Some(row_key_of(B, "same")));
    assert_eq!(item_selected(&rig.rt), [key_of(B, "same")]);
    assert_eq!(focused(&rig.rt), Some(key_of(B, "same")));
    assert_eq!(engine_selection(&rig, B), Some(row_key_of(B, "same")));
    assert_eq!(engine_selection(&rig, A), None);
    let engine = rig.host().engine();
    for (owner, label) in [(A, "Same on A"), (B, "Same on B")] {
        let scope = engine.chat_scope(&row_key_of(owner, "same")).unwrap();
        assert_eq!(scope.owner.as_str(), owner);
        assert_eq!(
            (scope.runner, scope.harness, scope.session),
            ("broca", "broca", "quick-session-chat")
        );
        let row = element(&rig.rt, &key_of(owner, "same")).unwrap();
        assert_eq!(row.label.as_deref(), Some(label));
    }
    // The page, the saved pages and the history stay; nothing is read.
    rig.settle();
    assert_eq!(page(&rig), before);
    assert_eq!((a.script.sent(), b.script.sent()), sent);
}

#[test]
fn the_arrows_move_the_keyboard_and_space_or_return_select() {
    let (mut rig, _, _) = usual((1280., 800.));
    let [a1, b1, a_same, b_same] = [
        key_of(A, "a1"),
        key_of(B, "b1"),
        key_of(A, "same"),
        key_of(B, "same"),
    ];
    focus(&mut rig.rt, &a1);
    press(&mut rig.rt, Key::Down);
    assert_eq!(focused(&rig.rt), Some(b1.clone()));
    assert!(item_selected(&rig.rt).is_empty(), "moving selects nothing");
    assert_eq!(selection(&rig), None);
    press(&mut rig.rt, Key::Text(" ".into()));
    assert_eq!(selection(&rig), Some(row_key_of(B, "b1")));
    assert_eq!(item_selected(&rig.rt), vec![b1.clone()]);
    press(&mut rig.rt, Key::Down);
    assert_eq!(focused(&rig.rt), Some(a_same.clone()));
    assert_eq!(
        item_selected(&rig.rt),
        vec![b1.clone()],
        "the selection stays"
    );
    press(&mut rig.rt, Key::Enter);
    assert_eq!(selection(&rig), Some(row_key_of(A, "same")));
    assert_eq!(item_selected(&rig.rt), vec![a_same.clone()]);
    press(&mut rig.rt, Key::End);
    assert_eq!(focused(&rig.rt), Some(b_same));
    press(&mut rig.rt, Key::Home);
    assert_eq!(focused(&rig.rt), Some(a1.clone()));
    press(&mut rig.rt, Key::Up);
    assert_eq!(focused(&rig.rt), Some(a1), "the first row stays");
    assert_eq!(item_selected(&rig.rt), [a_same]);
}

/// One window holds both computers: a second selection takes the first's
/// place, and both computers stay held.
#[test]
fn selecting_on_another_computer_leaves_one_selection_and_both_holds() {
    let (mut rig, a, b) = usual((1280., 800.));
    click_row(&mut rig.rt, A, "a1");
    click_row(&mut rig.rt, B, "b1");
    assert_eq!(selection(&rig), Some(row_key_of(B, "b1")));
    assert_eq!(item_selected(&rig.rt), [key_of(B, "b1")]);
    assert_eq!(engine_selection(&rig, A), None);
    assert_eq!(engine_selection(&rig, B), Some(row_key_of(B, "b1")));
    let rail = rig.rail(1).unwrap();
    for id in [A, B] {
        assert!(
            rail.owners
                .contains_key(&crate::source::quick_sessions::tests::key(id))
        );
    }
    assert_eq!((a.open_watches(), b.open_watches()), (1, 1));
}

/// A computer that can't be reached keeps its rows, out of date, and one
/// of them can still be selected.
#[test]
fn a_row_of_a_computer_out_of_reach_can_still_be_selected() {
    let (mut rig, _, _) = usual((1280., 800.));
    click_row(&mut rig.rt, A, "a1");
    rig.link("fb", None);
    rig.until("B out of date", |rig| {
        rig.status(1, B) == Some(alfonso_core::panes::quick_sessions::ScopeStatus::Stale)
    });
    click_row(&mut rig.rt, B, "b1");
    assert_eq!(selection(&rig), Some(row_key_of(B, "b1")));
    assert_eq!(item_selected(&rig.rt), [key_of(B, "b1")]);
    assert_eq!(engine_selection(&rig, A), None);
}

/// A press that goes down on B's row, which a watch then retires, lands
/// nowhere: A's row stays selected and keeps the keyboard, and the row now
/// under the pointer is not selected. Selecting the retired row is refused.
#[test]
fn a_row_retired_while_pressed_selects_nothing() {
    let (mut rig, _, b) = usual((1280., 800.));
    click_row(&mut rig.rt, A, "a1");
    let b1 = key_of(B, "b1");
    let [x, y, w, h] = element(&rig.rt, &b1).unwrap().visible;
    let (x, y) = (x + w / 2., y + h / 2.);
    rig.rt.pointer_move(x, y);
    rig.rt.pointer_down(x, y);
    rig.rt.frame(1. / 60.);
    b.script.set_rows(vec![session(
        &rig,
        (B, "Workshop"),
        "same",
        Some("Same on B"),
        "/w/notes",
        40,
    )]);
    b.notice(&json!({"version": 1, "deleted": ["b1"]}));
    rig.until("b1 retired", |rig| element(&rig.rt, &b1).is_none());
    // Another row now stands under the pointer.
    assert!(
        drawn_rows(&rig.rt)
            .iter()
            .any(|row| row.rect[1] <= y && y <= row.rect[1] + row.rect[3])
    );
    rig.rt.pointer_up(x, y);
    settle(&mut rig.rt, 4);
    assert_eq!(selection(&rig), Some(row_key_of(A, "a1")));
    assert_eq!(item_selected(&rig.rt), [key_of(A, "a1")]);
    assert_eq!(focused(&rig.rt), Some(key_of(A, "a1")));
    let mut taken = true;
    rig.rt.update(|s, _| {
        taken = crate::source::quick_sessions::select(s, FIRST, &row_key_of(B, "b1"));
    });
    assert!(!taken);
    settle(&mut rig.rt, 2);
    assert_eq!(selection(&rig), Some(row_key_of(A, "a1")));
    assert_eq!(engine_selection(&rig, A), Some(row_key_of(A, "a1")));
    assert_eq!(focused(&rig.rt), Some(key_of(A, "a1")));
}

/// A watch that retires the selected row clears the selection, which moves
/// to no other row. A read that fails retires nothing.
#[test]
fn a_retired_selection_goes_and_a_failed_read_keeps_it() {
    let (mut rig, a, b) = usual((1280., 800.));
    click_row(&mut rig.rt, B, "b1");
    b.script.set_rows(vec![session(
        &rig,
        (B, "Workshop"),
        "same",
        Some("Same on B"),
        "/w/notes",
        40,
    )]);
    b.notice(&json!({"version": 1, "deleted": ["b1"]}));
    rig.until("b1 retired", |rig| {
        element(&rig.rt, &key_of(B, "b1")).is_none()
    });
    assert_eq!(selection(&rig), None);
    assert!(item_selected(&rig.rt).is_empty());

    click_row(&mut rig.rt, A, "a1");
    // A's next page can't be read: nothing it held is taken as gone.
    a.script
        .queue_page(json!({"result": {"sessions": "not a list of sessions"}}));
    let lists = a.script.lists();
    a.notice(&json!({"version": 1, "changed": ["a1"]}));
    rig.until("A read again", |_| a.script.lists() > lists);
    rig.settle();
    assert_eq!(
        rig.status(1, A),
        Some(alfonso_core::panes::quick_sessions::ScopeStatus::IncompleteOrFailed)
    );
    assert_eq!(selection(&rig), Some(row_key_of(A, "a1")));
    assert_eq!(item_selected(&rig.rt), [key_of(A, "a1")]);
    assert!(element(&rig.rt, &key_of(A, "same")).is_some());
}

/// Collapsing the rail lets go of every computer; opening it again holds
/// them again, and the selection comes back through the engine.
#[test]
fn collapsing_and_opening_the_rail_restores_the_selection_through_the_engine() {
    let (mut rig, _, _) = usual((1280., 800.));
    click_row(&mut rig.rt, B, "b1");
    click_key(&mut rig.rt, "toggle-rail");
    rig.until("no hold", |rig| rig.consumers() == 0);
    assert!(
        element(&rig.rt, LIST).is_none(),
        "collapsed, the rail shows Fonsos"
    );
    assert_eq!(selection(&rig), Some(row_key_of(B, "b1")));
    click_key(&mut rig.rt, "toggle-rail");
    rig.until("held again", |rig| {
        engine_selection(rig, B) == Some(row_key_of(B, "b1"))
    });
    assert_eq!(engine_selection(&rig, A), None);
    rig.until("drawn again", |rig| {
        item_selected(&rig.rt) == [key_of(B, "b1")]
    });
    assert_eq!(selection(&rig), Some(row_key_of(B, "b1")));
}

/// A second window, which only the test reports on screen or not, keeps
/// its selection while hidden and gets it back from the engine when shown.
#[test]
fn hiding_and_showing_a_window_restores_its_selection_through_the_engine() {
    let (mut rig, _, _) = usual((1280., 800.));
    let second = open_second(&mut rig, "w2");
    assert!(select_in(&mut rig, "w2", &row_key_of(A, "a1")));
    rig.rt.update(|s, _| {
        let id = s.windows.id(Some("w2")).unwrap();
        s.windows.get_mut(id).on_screen = false;
    });
    rig.until("w2 let go", |rig| rig.rail(second).is_none());
    assert_eq!(window_selection(&rig, "w2"), Some(row_key_of(A, "a1")));
    rig.rt.update(|s, _| {
        let id = s.windows.id(Some("w2")).unwrap();
        s.windows.get_mut(id).on_screen = true;
    });
    rig.until("w2 holds A again", |rig| {
        let rail = rig.rail(second);
        rail.and_then(|rail| {
            let held = rail
                .owners
                .get(&crate::source::quick_sessions::tests::key(A))?;
            rig.host().engine().selection(held.consumer).cloned()
        }) == Some(row_key_of(A, "a1"))
    });
    assert_eq!(window_selection(&rig, "w2"), Some(row_key_of(A, "a1")));
}

/// Opens window `name`, reported on screen and showing Sessions, and waits
/// until it holds every computer window 1 holds. Gives its number.
pub(super) fn open_second(rig: &mut Rig, name: &'static str) -> u64 {
    rig.rt.update(|s, _| {
        s.open_test_window(name);
        let id = s.windows.id(Some(name)).unwrap();
        let window = s.windows.get_mut(id);
        window.on_screen = true;
        *window.quick_sessions = WindowChoice::offered();
        window.quick_sessions.sessions = true;
    });
    let number = rig
        .rt
        .state
        .windows
        .number(rig.rt.state.windows.id(Some(name)).unwrap());
    let count = rig.rail(1).unwrap().rows.len();
    rig.until("the second window's rows", |rig| {
        rig.rail(number)
            .is_some_and(|rail| rail.rows.len() == count)
    });
    number
}

/// Selects `key` in window `name`, as a press on its row there would.
pub(super) fn select_in(rig: &mut Rig, name: &'static str, key: &RowKey) -> bool {
    let key = key.clone();
    let mut taken = false;
    rig.rt.update(|s, _| {
        taken = crate::source::quick_sessions::select(s, Some(name), &key);
    });
    taken
}

/// Window `name`'s selection of record.
pub(super) fn window_selection(rig: &Rig, name: &str) -> Option<RowKey> {
    let windows = &rig.rt.state.windows;
    windows
        .get(windows.id(Some(name)).unwrap())
        .quick_sessions
        .selection
        .clone()
}
