//! A computer check asked from a second window: the connection's wake
//! reaches it through the main window, shown or hidden, and only the
//! window that was pressed takes the answer, speaks or writes.

use std::sync::atomic::Ordering;

use alfonso_core::gate::Gate;
use rune::Runtime;
use rune::accesskit::Action;

use super::checks::{
    UNAVAILABLE, answer, asks, checked_window, confirmed, recorder, spoken, uninstalled,
};
use super::{Folder, Recorded, settle};
use crate::screen_tests::window_draws::in_window;
use crate::shown::Shown;
use crate::state::App;
use crate::state::window::MAIN;
use crate::views::Component;

/// Opens a second window on the same page, active and settled, and gives
/// its key.
pub(super) fn second_window(rt: &mut Runtime<App>) -> String {
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(rt, 2);
    let keys = rt.shared_window_keys();
    assert_eq!(keys.len(), 1);
    let key = keys[0].to_owned();
    in_window(rt, &key, |s, tx| {
        crate::gate::focus(s, true, tx);
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
    });
    rt.with_window(&key, |window| settle(window, 2));
    key
}

/// A screen reader's press on the Uninstall button of the window `key`.
fn press_in(rt: &mut Runtime<App>, key: &str) {
    let pane = rt
        .state
        .shown_panes(Some(key))
        .into_iter()
        .find(|(_, kind)| *kind == Component::FlowDetails)
        .unwrap()
        .0;
    let button = format!("flow-{pane}-uninstall");
    rt.with_window(key, |window| {
        assert!(window.accessibility_action(&button, Action::Click, None));
        window.frame(0.);
    });
}

/// The main window's poll, run now: whether it asked every window to poll.
fn main_poll(rt: &mut Runtime<App>) -> bool {
    let mut woke = false;
    rt.update(|s, tx| woke = crate::windows::poll(s, 0., tx));
    woke
}

/// The wake the connection's task gives the app when an answer arrives:
/// noted for a hidden main window, and addressed to the main window.
fn connection_wake(rt: &Runtime<App>) {
    Shown::peek(&rt.state.window_place)
        .wake_flag()
        .store(true, Ordering::Release);
}

/// Has the window `key` lose the keyboard to the computer check.
fn away_in(rt: &mut Runtime<App>, key: &str) {
    in_window(rt, key, |s, tx| {
        s.windows.get_mut(tx.window_key()).gate.unsettle();
        crate::gate::focus(s, false, tx);
    });
}

// The main window, shown and at rest or hidden, passes the answer's wake
// on once, writes nothing itself, and the second window then writes.
#[test]
fn the_answers_wake_reaches_a_second_window_through_a_quiet_main_window() {
    for hidden in [false, true] {
        let folder = Folder::new();
        let calls = Recorded::default();
        let mut rt = checked_window(&folder, &calls);
        let second = second_window(&mut rt);
        press_in(&mut rt, &second);
        press_in(&mut rt, &second);
        assert_eq!(asks(&mut rt).len(), 1, "hidden: {hidden}");
        if hidden {
            rt.update(crate::placement::close_or_quit);
            rt.set_window_key(Some(MAIN));
        }
        main_poll(&mut rt);
        assert!(!main_poll(&mut rt), "the main window is not at rest");
        assert!(answer(&mut rt, 0, confirmed()));
        connection_wake(&rt);
        assert!(
            main_poll(&mut rt),
            "hidden: {hidden}: the main window kept the wake"
        );
        assert!(
            !main_poll(&mut rt),
            "hidden: {hidden}: the main window passed the wake on again"
        );
        assert!(calls.requests().is_empty(), "the main window wrote");
        if hidden {
            rt.set_window_key(None);
        }
        rt.with_window(&second, |window| window.frame(0.));
        assert_eq!(calls.requests(), uninstalled(), "hidden: {hidden}");
        assert_eq!(
            crate::gate::take_authorized(),
            [alfonso_core::panes::flows::uninstall_operation(super::FLOW)]
        );
        assert_eq!(spoken(&mut rt), []);
    }
}

// A second window away at the computer check takes the answer when woken,
// is not woken again, and sets no dwell timer until it is back.
#[test]
fn a_second_window_away_at_the_check_is_woken_once_and_waits_without_a_timer() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    let second = second_window(&mut rt);
    press_in(&mut rt, &second);
    press_in(&mut rt, &second);
    away_in(&mut rt, &second);
    main_poll(&mut rt);
    assert!(answer(&mut rt, 0, confirmed()));
    connection_wake(&rt);
    assert!(main_poll(&mut rt));
    rt.with_window(&second, |window| window.frame(0.1));
    assert!(
        !main_poll(&mut rt),
        "woken again after the answer was taken"
    );
    rt.with_window(&second, |window| {
        window.frame(0.5);
        window.frame(0.5);
    });
    assert_eq!(recorder(&mut rt).dwell_wakes, 0, "a dwell timer while away");
    assert!(calls.requests().is_empty(), "sent while away");
    in_window(&mut rt, &second, |s, tx| crate::gate::focus(s, true, tx));
    assert_eq!(recorder(&mut rt).dwell_wakes, 1);
    rt.with_window(&second, |window| window.frame(0.6));
    assert_eq!(calls.requests(), uninstalled());
    assert_eq!(spoken(&mut rt), []);
}

// The main window's poll sees the check run out of time first and ends it
// without a word; the window that was pressed says so on its next poll,
// once.
#[test]
fn a_check_that_ran_out_in_another_windows_poll_is_said_by_its_own_window() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    let second = second_window(&mut rt);
    press_in(&mut rt, &second);
    press_in(&mut rt, &second);
    away_in(&mut rt, &second);
    rt.frame(291.);
    assert!(
        asks(&mut rt)[0].closed(),
        "the main window left the check open"
    );
    assert_eq!(spoken(&mut rt), [], "the main window spoke");
    rt.with_window(&second, |window| window.frame(0.));
    let pressed = rt.state.windows.id_of(Some(second.as_str()));
    assert_eq!(spoken(&mut rt), [(pressed, UNAVAILABLE)]);
    rt.with_window(&second, |window| settle(window, 4));
    rt.frame(1.);
    assert_eq!(spoken(&mut rt).len(), 1, "said again");
    assert!(calls.requests().is_empty());
}

// The window that was pressed closes while its check waits: the check ends
// with it, and nothing is said in any window or sent when the answer comes.
#[test]
fn a_check_ends_silently_with_the_window_that_was_pressed() {
    let folder = Folder::new();
    let calls = Recorded::default();
    let mut rt = checked_window(&folder, &calls);
    let second = second_window(&mut rt);
    press_in(&mut rt, &second);
    press_in(&mut rt, &second);
    assert!(rt.request_close_window(&second));
    settle(&mut rt, 2);
    assert!(asks(&mut rt)[0].closed(), "the check outlived its window");
    assert!(!answer(&mut rt, 0, confirmed()));
    settle(&mut rt, 4);
    assert!(calls.requests().is_empty());
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(spoken(&mut rt), []);
}
