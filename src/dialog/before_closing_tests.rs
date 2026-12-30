//! Closing a window or quitting asks first where something would be lost, once
//! for everything, and never holds up the system's own end of the session.

use alfonso_core::app_update::{self as rules, Unfinished};
use rune::{CloseResponse, Env, Key, KeyEvent, Mods, QuitReason, QuitResponse, Runtime, Shell};

use super::before_closing::{CLOSE_ANYWAY, KEEP_OPEN};
use super::{Dialog, new_room};
use crate::placement::WindowFile;
use crate::screen_tests::{click, rect_of, settle, top_of};
use crate::state::{App, FIRST, OPTIONS, Options};
use crate::test_support::shortcut;

const FIELD: &str = "room-title";

/// The app as its start sets it up, with what runs when a window closes.
fn started() -> Runtime<App> {
    started_with(crate::app())
}

fn started_with(app: rune::App<App>) -> Runtime<App> {
    let _ = OPTIONS.set(Options {
        sample: true,
        ..Options::default()
    });
    crate::windows::let_tests_open_windows();
    let file = WindowFile::chosen(None, Vec::new());
    let app = crate::placement::start(app, file, &[], false);
    let mut rt = app.headless_runtime((1280., 800.), Env::new(false, 1.));
    rt.frame(0.);
    rt
}

fn press(rt: &mut Runtime<App>, control: &str) {
    let rect = rect_of(rt, control).unwrap_or_else(|| panic!("no {control}"));
    click(rt, rect);
    settle(rt, 3);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    let mods = Mods::default();
    rt.key(KeyEvent { key, mods });
    settle(rt, 3);
}

/// New room over the main window, with a title typed into it.
fn half_a_room(rt: &mut Runtime<App>) {
    rt.update(|s, _| new_room::open(s, FIRST));
    settle(rt, 3);
    press(rt, FIELD);
    key(rt, Key::Text("Harbour".into()));
}

fn asks(rt: &Runtime<App>, title: &str) -> bool {
    let named = top_of(rt, &Unfinished::Form.words()).is_some();
    let asked = top_of(rt, title).is_some();
    assert_eq!(asked, named, "{title}");
    asked
}

#[test]
fn dismissing_quit_in_the_active_window_leaves_chat_send_working() {
    for dismiss in [KEEP_OPEN, "Escape", super::CLOSE_BUTTON] {
        let mut rt = started();
        settle(&mut rt, 4);
        rt.update(|s, tx| crate::gate::focus(s, true, tx));
        let agent = crate::screen_tests::focus_message_box(&mut rt);
        key(&mut rt, Key::Text("Still here".into()));
        let mut pending = 0;
        rt.update(|s, _| {
            let files = s.composer_mut(&agent).unwrap().files_mut();
            pending = files.begin_reading(&["example.txt".into()])[0];
        });
        rt.frame(1.);
        assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
        settle(&mut rt, 3);
        assert!(top_of(&rt, rules::CLOSE_ALFONSO).is_some());
        if dismiss == "Escape" {
            key(&mut rt, Key::Escape);
        } else {
            press(&mut rt, dismiss);
        }
        assert!(rt.state.windows.first().dialog.is_none());
        rt.update(|s, _| {
            assert!(s.composer_mut(&agent).unwrap().files_mut().give_up(pending));
        });
        settle(&mut rt, 3);
        press(&mut rt, "send");
        assert!(
            rt.state.data.outbox.sent.is_empty(),
            "the dwell still applies"
        );
        rt.frame(1.);
        assert_eq!(rt.state.composer(&agent).unwrap().draft.text, "Still here");
        assert!(rt.state.data.outbox.sent.is_empty());
        press(&mut rt, "send");
        assert_eq!(
            rt.state.data.outbox.sent.len(),
            1,
            "Send stayed blocked after dismissing Quit"
        );
        assert!(rt.state.composer(&agent).unwrap().draft.text.is_empty());
    }
}

#[test]
fn dismissing_quit_cannot_activate_a_background_window() {
    let mut rt = started();
    settle(&mut rt, 4);
    let agent = crate::screen_tests::focus_message_box(&mut rt);
    key(&mut rt, Key::Text("Keep this draft".into()));
    let mut pending = 0;
    rt.update(|s, tx| {
        crate::gate::focus(s, false, tx);
        let files = s.composer_mut(&agent).unwrap().files_mut();
        pending = files.begin_reading(&["example.txt".into()])[0];
    });
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 3);
    key(&mut rt, Key::Escape);
    rt.update(|s, _| {
        assert!(s.composer_mut(&agent).unwrap().files_mut().give_up(pending));
    });
    rt.frame(1.);
    press(&mut rt, "send");
    assert!(rt.state.data.outbox.sent.is_empty());
    rt.update(|s, tx| crate::gate::focus(s, true, tx));
    rt.frame(1.);
    press(&mut rt, "send");
    assert_eq!(rt.state.data.outbox.sent.len(), 1);
}

#[test]
fn nothing_unfinished_closes_at_once() {
    let mut rt = started();
    // A form nobody changed holds nothing either.
    rt.update(|s, _| new_room::open(s, FIRST));
    settle(&mut rt, 3);
    assert_eq!(rt.request_close(), CloseResponse::Close);
}

#[test]
fn the_last_window_asks_and_closes_on_close_anyway() {
    let mut rt = started();
    half_a_room(&mut rt);
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    assert!(asks(&rt, rules::CLOSE_ALFONSO));
    // Escape and Keep open leave everything as it is, the keyboard too.
    key(&mut rt, Key::Escape);
    assert!(!asks(&rt, rules::CLOSE_ALFONSO));
    key(&mut rt, Key::Text("s".into()));
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    press(&mut rt, KEEP_OPEN);
    let open = |rt: &Runtime<App>| match &*rt.state.windows.first().dialog {
        Some(Dialog::NewRoom(opened)) => opened.holds_changes(),
        _ => false,
    };
    assert!(open(&rt), "the form is still there");
    assert!(top_of(&rt, "Harbours").is_some(), "with both words typed");
    assert_eq!(rt.shell_request, None);

    // The close button a second time doesn't stack a second question.
    for _ in 0..2 {
        assert_eq!(rt.request_close(), CloseResponse::Defer);
        settle(&mut rt, 3);
    }
    assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
    press(&mut rt, CLOSE_ANYWAY);
    assert_eq!(rt.shell_request, Some(Shell::Close));
}

#[test]
fn quit_asks_too_and_a_logout_never_waits() {
    let mut rt = started();
    half_a_room(&mut rt);
    assert_eq!(rt.request_quit(QuitReason::User), QuitResponse::Defer);
    settle(&mut rt, 3);
    assert!(asks(&rt, rules::CLOSE_ALFONSO));
    press(&mut rt, CLOSE_ANYWAY);
    assert_eq!(rt.shell_request, Some(Shell::Quit));

    for reason in [QuitReason::SessionEnd, QuitReason::Unknown] {
        let mut rt = started();
        half_a_room(&mut rt);
        assert_eq!(rt.request_quit(reason), QuitResponse::Quit, "{reason:?}");
    }
}

#[test]
#[cfg(target_os = "linux")]
fn ctrl_q_in_a_dialog_asks_once_while_held() {
    let mut rt = started();
    half_a_room(&mut rt);
    let quit = || shortcut('q');

    rt.repeat_key(quit());
    settle(&mut rt, 3);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::NewRoom(_))
    ));
    assert_eq!(rt.shell_request, None);

    rt.key(quit());
    settle(&mut rt, 3);
    assert!(asks(&rt, rules::CLOSE_ALFONSO));
    for _ in 0..3 {
        rt.repeat_key(quit());
        settle(&mut rt, 3);
        assert!(asks(&rt, rules::CLOSE_ALFONSO));
        assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
        assert_eq!(rt.shell_request, None);
    }

    rt.key(quit());
    settle(&mut rt, 3);
    assert_eq!(rt.state.windows.first().covered_dialogs.len(), 1);
    press(&mut rt, CLOSE_ANYWAY);
    assert_eq!(rt.shell_request, Some(Shell::Quit));
}

#[test]
fn ctrl_q_is_taken_only_on_linux() {
    type Capture = fn(&mut App, &KeyEvent, &mut rune::Tx) -> bool;
    let systems: [(&str, Capture); 3] = [
        ("linux", |s, ev, tx| {
            crate::windows::capture_key_on(s, ev, tx, "linux")
        }),
        ("windows", |s, ev, tx| {
            assert!(!crate::windows::capture_key_on(s, ev, tx, "windows"));
            false
        }),
        ("macos", |s, ev, tx| {
            assert!(!crate::windows::capture_key_on(s, ev, tx, "macos"));
            false
        }),
    ];
    for (system, capture) in systems {
        let mut rt = started_with(crate::app().on_key_capture(capture));
        let mut ev = shortcut('q');
        ev.mods.ctrl = true;
        if system == "macos" {
            ev.key = Key::Text("q".into());
            ev.mods.cmd = false;
        }
        rt.key(ev);
        rt.frame(0.);
        assert_eq!(rt.shell_request, (system == "linux").then_some(Shell::Quit));
    }
}

/// One of several windows asks only for what it alone holds.
#[test]
fn a_window_beside_another_asks_for_its_own() {
    let mut rt = started();
    rt.update(crate::windows::new_window);
    settle(&mut rt, 2);
    let other = rt.shared_window_keys()[0].to_owned();
    half_a_room(&mut rt);
    let lost = |rt: &Runtime<App>| {
        let ids = rt.state.windows.ids();
        ids.into_iter()
            .map(|id| crate::unfinished::before_closing(&rt.state, Some(id)))
            .collect::<Vec<_>>()
    };
    assert_eq!(lost(&rt), [vec![Unfinished::Form], vec![]]);
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    assert!(asks(&rt, rules::CLOSE_WINDOW));
    press(&mut rt, KEEP_OPEN);
    assert!(rt.request_close_window(&other), "the other one just closes");
    // Now the first is the last, and takes the app along.
    assert_eq!(rt.request_close(), CloseResponse::Defer);
    settle(&mut rt, 3);
    assert!(asks(&rt, rules::CLOSE_ALFONSO));
}
