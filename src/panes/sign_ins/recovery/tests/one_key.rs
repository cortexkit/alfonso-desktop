//! A new recovery key on a computer whose other computers share one: the
//! step that offers theirs comes before any words, sends nothing, and comes
//! once. Played back with the vault's recorded replies.

use alfonso_core::sign_ins::recovery::one_key as step_words;
use alfonso_core::sign_ins::recovery_choice::{Way, words as choice_words};

use super::*;
use crate::dialog::recovery_choice::{FIRST, PAPER, PASSKEY, PASSWORD};
use crate::dialog::recovery_one_key::{MAKE_SECOND, USE_THEIRS, opened as step_opened};
use crate::system_passkey::{Scripted, System};

const SAMPLES: &str =
    include_str!("../../../../../fixtures/recovery-create-fleet-key-v1/samples.json");
/// The other computers' key in the recording.
const THEIRS: &str = "cccccccccccccccccccccccccccccccc";
/// When the recorded new key ends.
const ENDS: i64 = 1_800_000_600_000;

fn recorded(name: &str) -> String {
    let samples: Value = serde_json::from_str(SAMPLES).unwrap();
    samples[name]["reply"].to_string()
}

/// The step stands in the window, with no word of a key in sight.
fn asked(rt: &mut Runtime<App>) {
    wait(rt, "the step is drawn", |rt| {
        shows(rt, step_words::TITLE) && shows(rt, &step_words::text(THEIRS))
    });
    assert!(rect_of(rt, GRID).is_none());
    assert!(!words_held(rt));
    let first = public_words().remove(0);
    assert!(!shows(rt, &first), "a word of the new key is in sight");
}

/// Create recovery key… pressed while no reply has named the other computers'
/// key, `way` picked and Continue answered with the recorded reply, which
/// does.
fn prepared(way: &str) -> Runtime<App> {
    let mut rt = place(NO_KEY);
    rt.update(|s, _| {
        s.panes.sign_ins.recovery.passkey = System::scripted(Scripted::new([]));
    });
    press(&mut rt, STRIP_ACTION);
    wait(&mut rt, "the choice opens at once", |rt| {
        shows(rt, choice_words::CHOOSE_TITLE)
    });
    press(&mut rt, way);
    press(&mut rt, CONTINUE);
    answer_prepare(&mut rt);
    asked(&mut rt);
    rt
}

/// Answers the vault's one prepare with the recorded reply, and the read of
/// the key's state that follows.
fn answer_prepare(rt: &mut Runtime<App>) {
    let message = answer(
        rt,
        "recovery.key_create_prepare",
        with_words(&recorded("prepare")),
    );
    assert_eq!(message["params"], serde_json::json!({ "replace": false }));
    answer_status(rt, recorded("status_after_it").into_bytes());
}

/// The state names the key, and the person asks for one from another page, as
/// Backup & Restore's card does.
fn from_another_page() -> Runtime<App> {
    let mut rt = place(&recorded("status_after_it"));
    rt.update(open_new_key);
    asked(&mut rt);
    rt
}

fn at(rt: &mut Runtime<App>, now: i64) {
    rt.update(move |s, _| s.panes.sign_ins.recovery.driver.test_now = Some(now));
    rt.frame(0.);
}

#[test]
fn a_key_the_state_names_is_offered_before_the_vault_is_asked_for_one() {
    let mut rt = from_another_page();
    assert!(take().is_empty(), "opening the step sends nothing");
    press(&mut rt, MAKE_SECOND);
    wait(
        &mut rt,
        "the second key goes on as without the step",
        |rt| shows(rt, choice_words::CHOOSE_TITLE),
    );
    assert!(take().is_empty());
    assert!(crate::gate::take_authorized().is_empty());

    // The vault's answer names the key too: the person has already chosen.
    press(&mut rt, PAPER);
    press_later(&mut rt, CONTINUE);
    answer_prepare(&mut rt);
    wait(&mut rt, "the words are shown", |rt| {
        rect_of(rt, GRID).is_some()
    });
    assert!(step_opened(&rt.state, window_id(&rt)).is_none());
}

#[test]
fn use_the_same_key_opens_the_dialog_that_takes_it_and_sends_nothing() {
    for mut rt in [from_another_page(), prepared(PAPER)] {
        crate::gate::take_authorized();
        press(&mut rt, USE_THEIRS);
        wait(&mut rt, "the dialog that takes a key opens", |rt| {
            shows(rt, alfonso_core::sign_ins::key_import::words::TITLE)
        });
        let window = window_id(&rt);
        let import = crate::dialog::recovery_import::opened_in(&rt.state, window).unwrap();
        assert_eq!(import.target.expect_id, THEIRS);
        assert!(import.target.joining);
        assert!(!words_held(&rt));
        assert!(take().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }
}

#[test]
fn a_second_key_goes_on_with_the_words_that_were_prepared() {
    let mut rt = prepared(PAPER);
    crate::gate::take_authorized();
    press_later(&mut rt, MAKE_SECOND);
    wait(&mut rt, "the words are shown", |rt| {
        rect_of(rt, GRID).is_some()
    });
    for word in public_words() {
        assert!(shows(&rt, &word));
    }
    assert!(take().is_empty(), "no other key is prepared");
    let (_, purpose) = written(&mut rt);
    let kept = CONFIRMED.as_bytes().to_vec();
    land(&mut rt, purpose, Answer::Vault(Ok(kept)));
    wait(&mut rt, "the key is kept", |rt| {
        shows(rt, rules::words::KEPT_BODY)
    });
}

/// A password file goes on at its password, and a passkey file with the
/// vault's next step, which the press passes the gate for.
#[test]
fn a_second_key_goes_on_by_the_way_that_was_picked() {
    let mut rt = prepared(PASSWORD);
    crate::gate::take_authorized();
    press_later(&mut rt, MAKE_SECOND);
    wait(&mut rt, "the password's fields are shown", |rt| {
        rect_of(rt, FIRST).is_some()
    });
    assert!(take().is_empty());

    let mut rt = prepared(PASSKEY);
    crate::gate::take_authorized();
    press_later(&mut rt, MAKE_SECOND);
    let mut calls = take();
    assert_eq!(calls.len(), 1, "{calls:?}");
    let (Sent::Vault(sent), _) = calls.remove(0) else {
        panic!("the vault is asked");
    };
    assert_eq!(sent["method"], "recovery.passkey_prepare");
    assert_eq!(
        crate::gate::take_authorized(),
        [Way::Passkey.prepare_operation()]
    );
}

/// The prepared key ends by itself after ten minutes, and its words go with
/// it. A second key is then prepared anew, with a press the gate lets through.
#[test]
fn a_second_key_after_ten_minutes_is_prepared_anew() {
    let mut rt = prepared(PAPER);
    crate::gate::take_authorized();
    at(&mut rt, ENDS);
    asked(&mut rt);
    press_later(&mut rt, MAKE_SECOND);
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::prepare_operation(false)]
    );
    assert!(rect_of(&rt, GRID).is_none(), "the old words never show");
    at(&mut rt, SENT_AT);
    answer_prepare(&mut rt);
    wait(&mut rt, "the new words are shown", |rt| {
        rect_of(rt, GRID).is_some()
    });
}

#[test]
fn leaving_the_step_does_nothing_and_the_next_time_it_is_asked_again() {
    for mut rt in [from_another_page(), prepared(PAPER)] {
        crate::gate::take_authorized();
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        wait(&mut rt, "the step closes", |rt| {
            rt.state.windows.first().dialog.is_none()
        });
        assert!(!words_held(&rt));
        assert!(take().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
        rt.update(open_new_key);
        asked(&mut rt);
    }
    // One who chose a second key and left is asked again as well.
    let mut rt = from_another_page();
    press(&mut rt, MAKE_SECOND);
    wait(&mut rt, "the choice opens", |rt| {
        shows(rt, choice_words::CHOOSE_TITLE)
    });
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    wait(&mut rt, "the choice closes", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    rt.update(open_new_key);
    asked(&mut rt);
}

/// A key the vault can't read is replaced: its answer can name the shared key
/// as well.
#[test]
fn a_key_that_replaces_an_unreadable_one_asks_too() {
    let mut rt = place(UNREADABLE);
    continue_from_strip(&mut rt, rules::words::REPLACE_TITLE);
    let mut reply: Value = serde_json::from_str(UNREADABLE_PREPARED).unwrap();
    reply["result"]["fleet_recovery_key_id"] = THEIRS.into();
    answer(
        &mut rt,
        "recovery.key_create_prepare",
        with_words(&reply.to_string()),
    );
    answer_status(&mut rt, UNREADABLE.as_bytes().to_vec());
    asked(&mut rt);
    crate::gate::take_authorized();
    press_later(&mut rt, MAKE_SECOND);
    wait(&mut rt, "the words are shown", |rt| {
        rect_of(rt, GRID).is_some()
    });
    assert!(take().is_empty());
}

/// Tab reaches both buttons, and Return presses the one that has the
/// keyboard.
#[test]
fn the_step_is_answered_by_the_keyboard_alone() {
    let key = |rt: &mut Runtime<App>, key: Key| {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.);
    };
    let focused = |rt: &Runtime<App>, control: &str| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.focused && e.key.as_deref() == Some(control))
    };
    for (control, title) in [
        (USE_THEIRS, alfonso_core::sign_ins::key_import::words::TITLE),
        (MAKE_SECOND, choice_words::CHOOSE_TITLE),
    ] {
        let mut rt = from_another_page();
        for _ in 0..8 {
            if focused(&rt, control) {
                break;
            }
            key(&mut rt, Key::Tab);
        }
        assert!(focused(&rt, control), "Tab reaches {control}");
        key(&mut rt, Key::Enter);
        wait(&mut rt, title, |rt| shows(rt, title));
        assert!(take().is_empty());
    }
}
