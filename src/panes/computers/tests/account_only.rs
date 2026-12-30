use super::{
    App, Component, Key, Runtime, click, labelled, pane_id, pane_key, press, top_of, window_of,
};
use crate::dialog::Dialog;
use crate::panes::computers::account_only::{CLOSE, COPY, scenes};
use crate::screen_tests::{keyboard_at, rect_of};
use crate::source::account_login::devices::{self, Script};
use alfonso_core::panes::computers::account_only::SUMMARY;

const EMPTY: &str = "No other computer is connected yet.";
const TITLE: &str = "Connect ubuntu-26-04";
const COMMAND: &str = "ck account login --pair";

fn window(connected: bool, on_page: bool) -> Runtime<App> {
    let mut rt = window_of((1280., 860.));
    rt.update(|s, _| {
        scenes::page(s, connected);
        s.model.source = alfonso_core::model::Source::Live;
        s.panes.computers.account_computers.script = Some(Script::default());
        if !on_page {
            leave(s);
        }
    });
    until(&mut rt, |rt| reads(rt) == 1);
    rt
}

fn leave(s: &mut App) {
    crate::pane_alone(s, Component::Stats);
}

fn return_to_page(s: &mut App) {
    crate::pane_alone(s, Component::Computers);
}

fn reads(rt: &Runtime<App>) -> usize {
    devices::script(&rt.state).reads
}

fn until(rt: &mut Runtime<App>, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if done(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(done(rt), "the window did not reach the expected state");
}

fn reply(rt: &mut Runtime<App>, connected: bool) {
    let list = serde_json::json!({"v": 1, "account": "one", "computers": [{
        "key_id": scenes::KEY,
        "name": scenes::NAME,
        "this_computer": false,
        "added_at_ms": 10,
        "last_used_at_ms": 20,
        "connected": connected,
        "pairing_fingerprint": connected.then_some("remote"),
    }]});
    rt.update(|s, _| devices::reply(s, 0, &serde_json::to_vec(&list).unwrap()));
}

fn show(rt: &mut Runtime<App>) {
    rt.update(|s, _| return_to_page(s));
}

fn dialog(rt: &Runtime<App>) -> bool {
    matches!(
        &*rt.state.windows.get(crate::state::FIRST).dialog,
        Some(Dialog::ConnectComputer(_))
    )
}

#[test]
fn computers_first_visit_shows_a_known_answer_and_the_quiet_button_opens_copyable_instructions() {
    let mut rt = window(true, false);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    reply(&mut rt, false);
    until(&mut rt, |rt| {
        rt.state.panes.computers.account_computers.rows.len() == 1
    });
    show(&mut rt);
    until(&mut rt, |rt| labelled(rt, TITLE).is_some());
    assert!(top_of(&rt, "Test VM").unwrap() < top_of(&rt, scenes::NAME).unwrap());
    assert!(top_of(&rt, SUMMARY).is_some());
    assert_eq!(
        reads(&rt),
        1,
        "opening with a fresh answer does not reread it"
    );
    let connect = labelled(&rt, TITLE).unwrap();
    click(&mut rt, connect);
    until(&mut rt, |rt| dialog(rt) && rect_of(rt, COPY).is_some());
    assert!(top_of(&rt, TITLE).is_some());
    assert!(top_of(&rt, "On ubuntu-26-04, run this:").is_some());
    assert!(top_of(&rt, COMMAND).is_some());
    let copy = labelled(&rt, "Copy command").unwrap();
    click(&mut rt, copy);
    until(&mut rt, |_| clipboard.content().is_some());
    assert_eq!(clipboard.content().unwrap().text(), COMMAND);
    let close = rect_of(&rt, CLOSE).unwrap();
    click(&mut rt, close);
    until(&mut rt, |rt| !dialog(rt));
}

#[test]
fn computers_first_visit_does_not_wait_for_an_unknown_list_and_a_reply_survives_leaving_the_page() {
    let mut rt = window(false, false);
    show(&mut rt);
    until(&mut rt, |rt| top_of(rt, EMPTY).is_some());
    assert!(labelled(&rt, TITLE).is_none());
    rt.update(|s, _| leave(s));
    rt.frame(61.);
    assert_eq!(reads(&rt), 1, "no second read while Computers is closed");
    show(&mut rt);
    until(&mut rt, |rt| top_of(rt, EMPTY).is_some());
    assert_eq!(reads(&rt), 1, "the first read is still under way");
    reply(&mut rt, false);
    until(&mut rt, |rt| labelled(rt, TITLE).is_some());
    assert!(top_of(&rt, EMPTY).is_none());
}

#[test]
fn computers_refresh_retains_the_row_until_the_same_computer_connects() {
    let mut rt = window(false, true);
    reply(&mut rt, false);
    until(&mut rt, |rt| labelled(rt, TITLE).is_some());
    let before = labelled(&rt, TITLE);
    rt.update(|s, _| leave(s));
    rt.frame(61.);
    assert_eq!(reads(&rt), 1);
    show(&mut rt);
    until(&mut rt, |rt| {
        reads(rt) == 2 && labelled(rt, TITLE).is_some()
    });
    assert_eq!(
        labelled(&rt, TITLE),
        before,
        "the refresh did not move the row"
    );
    reply(&mut rt, true);
    until(&mut rt, |rt| labelled(rt, TITLE).is_none());
    assert!(rt.state.panes.computers.account_computers.rows.is_empty());
}

#[test]
fn computers_old_program_and_repeated_error_never_add_rows_or_repeat_a_reason() {
    let mut rt = window(false, true);
    rt.update(|s, _| devices::reply(s, 2, b"unknown argument"));
    until(&mut rt, |rt| devices::script(&rt.state).replies == 1);
    assert!(top_of(&rt, EMPTY).is_some());
    let vault = include_bytes!("../../../../fixtures/devices-list-json-v1/vault-locked.json");
    for next in [2, 3] {
        rt.frame(61.);
        until(&mut rt, |rt| reads(rt) == next);
        rt.update(|s, _| devices::reply(s, 1, vault));
        until(&mut rt, |rt| devices::script(&rt.state).replies == next);
        assert!(top_of(&rt, EMPTY).is_some());
        assert!(labelled(&rt, TITLE).is_none());
    }
    assert_eq!(
        devices::script(&rt.state).logs,
        ["unsupported option", "vault_error"]
    );
}

#[test]
fn computers_a_read_that_fails_for_the_moment_keeps_the_row_and_signing_out_drops_it() {
    let mut rt = window(false, true);
    reply(&mut rt, false);
    until(&mut rt, |rt| labelled(rt, TITLE).is_some());
    let unreachable = include_bytes!("../../../../fixtures/devices-list-json-v1/unreachable.json");
    let signed_out = include_bytes!("../../../../fixtures/devices-list-json-v1/not-signed-in.json");
    for (next, exit, answer, stays) in [
        (2, 1, unreachable.as_slice(), true),
        (3, 0, signed_out.as_slice(), false),
    ] {
        rt.frame(61.);
        until(&mut rt, |rt| reads(rt) == next);
        rt.update(|s, _| devices::reply(s, exit, answer));
        until(&mut rt, |rt| devices::script(&rt.state).replies == next);
        rt.frame(1. / 60.);
        assert_eq!(
            rt.state.panes.computers.account_computers.rows.len(),
            usize::from(stays)
        );
        assert_eq!(labelled(&rt, TITLE).is_some(), stays);
    }
}

#[test]
fn computers_account_only_actions_have_spoken_names_and_work_from_the_keyboard() {
    let mut rt = window(false, true);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    reply(&mut rt, false);
    until(&mut rt, |rt| labelled(rt, TITLE).is_some());
    let pane = pane_id(&rt);
    let key = format!("computers-{pane}-connect-{}", scenes::KEY);
    let spoken = |rt: &Runtime<App>, label: &str| {
        rt.elements()
            .iter()
            .any(|el| el.role == "button" && el.label.as_deref() == Some(label) && !el.exiting)
    };
    assert!(spoken(&rt, TITLE));
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    press(&mut rt, Key::Tab);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(key.as_str()));
    press(&mut rt, Key::Enter);
    until(&mut rt, |rt| dialog(rt) && rect_of(rt, COPY).is_some());
    assert!(spoken(&rt, "Copy command"));
    assert!(spoken(&rt, "Close"));
    for _ in 0..6 {
        if keyboard_at(&rt).as_deref() == Some(COPY) {
            break;
        }
        press(&mut rt, Key::Tab);
    }
    assert_eq!(keyboard_at(&rt).as_deref(), Some(COPY));
    press(&mut rt, Key::Enter);
    until(&mut rt, |_| clipboard.content().is_some());
    assert_eq!(clipboard.content().unwrap().text(), COMMAND);
    press(&mut rt, Key::Escape);
    until(&mut rt, |rt| !dialog(rt));
    assert_eq!(keyboard_at(&rt).as_deref(), Some(key.as_str()));
}
