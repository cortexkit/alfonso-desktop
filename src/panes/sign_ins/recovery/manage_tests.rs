//! Manage, behind a plainly kept recovery key's row on Sign-ins & keys, in a
//! window whose calls to the vault are recorded instead of sent and answered
//! with the vault's pinned samples. Manage itself sends nothing and
//! authorises nothing: each press through it is checked for that, by the
//! pointer and by the keyboard, on the way to the dialogs that do.

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::one_holder::Activation;
use alfonso_core::sign_ins::recovery::{Intent, Step, words};
use alfonso_core::sign_ins::recovery_choice::{Scope, Step as ChoiceStep, words as choice_words};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::Value;
use subc_client_rs::CallError;

use super::driver::{Answer, receive};
use super::passkey::PASSKEY_STRIP;
use super::*;
use crate::dialog::Dialog;
use crate::dialog::one_holder::{Held, answer_raises, take_raised};
use crate::dialog::recovery_manage::{COPY, DONE, FILES, NOTICE, REPLACE};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, rect_of, window_of};
use crate::system_passkey::{Scripted, System};

macro_rules! status_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/recovery-status-desktop-v1/",
            $name
        ))
    };
}

/// A key the other computers agree on, with no file made for it yet.
const KEPT: &str = status_sample!("status.kept-agreeing.json");
const OLDER: &str = status_sample!("status.passkey-file-older-key.json");
const NO_KEY: &str = status_sample!("status.no-key.json");
const PENDING: &str = status_sample!("status.pending.json");
const UNREADABLE: &str = status_sample!("status.unreadable.json");
const CONFLICT: &str = status_sample!("status.fleet-conflict.json");
/// This computer keeps another key than its other computers.
const DIFFERS: &str = status_sample!("status.kept.json");
/// The key the kept samples keep.
const KEY: &str = "34113bfccacd07804a40390223604c55";
const NOW: i64 = 1_800_000_000_000;

thread_local! {
    static CALLS: RefCell<Vec<(Value, Purpose)>> = const { RefCell::new(Vec::new()) };
}

fn record(_: &mut App, call: Call, purpose: Purpose, _: &mut Tx) {
    let body = match call {
        Call::Vault((_, _, body)) => serde_json::from_slice(&body).unwrap(),
        Call::Secret((_, _, body)) => serde_json::from_slice(body.as_ref()).unwrap(),
        Call::Restart => panic!("Manage never restarts the vault"),
    };
    CALLS.with_borrow_mut(|calls| calls.push((body, purpose)));
}

fn take() -> Vec<(Value, Purpose)> {
    CALLS.with_borrow_mut(std::mem::take)
}

/// Nothing went to the vault and no press was authorised to change it.
fn nothing_sent(why: &str) {
    assert!(take().is_empty(), "nothing is sent: {why}");
    assert!(
        crate::gate::take_authorized().is_empty(),
        "nothing is authorised: {why}"
    );
}

/// The kept sample with a passkey file and a password file made as
/// `passkey` and `password` say, edited in memory.
fn kept(passkey: bool, password: bool) -> Vec<u8> {
    let mut body: Value = serde_json::from_str(KEPT).unwrap();
    let made = |made: bool| if made { Value::from(NOW) } else { Value::Null };
    body["result"]["passkey_file_made_at_ms"] = made(passkey);
    body["result"]["password_file_made_at_ms"] = made(password);
    body.to_string().into_bytes()
}

/// The kept sample with another key kept, which the other computers agree
/// on.
fn another_key() -> Vec<u8> {
    let mut body: Value = serde_json::from_str(KEPT).unwrap();
    let other = "00000000000000000000000000000002";
    body["result"]["recovery_key_id"] = other.into();
    body["result"]["fleet_recovery_key_id"] = other.into();
    body.to_string().into_bytes()
}

fn wait(rt: &mut Runtime<App>, reason: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "{reason}");
}

/// Lets time pass, longer than a run of clicks lasts, so a later press on
/// the same control is a press of its own.
fn idle(rt: &mut Runtime<App>) {
    for _ in 0..45 {
        rt.frame(1. / 60.);
    }
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn shows_starting(rt: &Runtime<App>, start: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.starts_with(start))
    })
}

/// A press of `control` by the pointer.
fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    click(rt, rect_of(rt, control).unwrap());
}

/// A press of `control` by the keyboard: it takes the keyboard, then Space,
/// which presses every button.
fn key_press(rt: &mut Runtime<App>, control: &'static str) {
    focus(rt, control);
    key(rt, Key::Text(" ".into()));
}

/// Return on `control`, which presses the dialog's own buttons.
fn return_press(rt: &mut Runtime<App>, control: &'static str) {
    focus(rt, control);
    key(rt, Key::Enter);
}

fn focus(rt: &mut Runtime<App>, control: &'static str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    rt.update(move |_, tx| tx.focus(control, true));
    rt.frame(0.);
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// Which recovery dialog the window shows.
#[derive(Debug, PartialEq, Eq)]
enum Shown {
    Manage,
    Choice,
    PasskeyFile,
    Key,
    Other,
}

fn shown(rt: &Runtime<App>) -> Option<Shown> {
    Some(match rt.state.windows.first().dialog.as_ref()? {
        Dialog::RecoveryManage(_) => Shown::Manage,
        Dialog::RecoveryChoice(_) => Shown::Choice,
        Dialog::PasskeyFile(_) => Shown::PasskeyFile,
        Dialog::RecoveryKey(_) => Shown::Key,
        _ => Shown::Other,
    })
}

fn choice_step(rt: &Runtime<App>) -> Option<(&Scope, &ChoiceStep)> {
    crate::dialog::recovery_choice::opened(&rt.state, rt.state.windows.first_id())
        .map(|opened| (&opened.flow.scope, &opened.flow.step))
}

/// Answers the one call waiting, a read of the key's state, with `reply`.
fn answer_read(rt: &mut Runtime<App>, reply: Result<Vec<u8>, CallError>) {
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one read is waiting, got {calls:?}");
    let (message, purpose) = calls.pop().unwrap();
    assert_eq!(message["method"], "recovery.status");
    rt.update(move |s, tx| receive(s, purpose, Answer::Vault(reply), tx));
    rt.frame(0.);
}

/// The page reads the key's state again, as it does when the daemon's
/// connection opens again, and the vault answers `reply`.
fn read_again(rt: &mut Runtime<App>, reply: Result<Vec<u8>, CallError>) {
    rt.update(super::read);
    answer_read(rt, reply);
}

/// Sign-ins & keys at 1728 × 1080 with the system passkey `system`,
/// its calls recorded, its first read of the key's state answered with
/// `reply`.
fn place(reply: Result<Vec<u8>, CallError>, system: System) -> Runtime<App> {
    take();
    let mut rt = window_of((1728., 1080.));
    rt.update(move |s, _| {
        s.show_view_keyed(super::super::TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let page = &mut s.panes.sign_ins.recovery;
        page.driver.run = Some(record);
        page.driver.test_now = Some(NOW);
        page.passkey = system;
    });
    wait(&mut rt, "the page reads the key's state", |_| {
        CALLS.with_borrow(|calls| !calls.is_empty())
    });
    answer_read(&mut rt, reply);
    wait(&mut rt, "the recovery key's strip is drawn", |rt| {
        rect_of(rt, STRIP).is_some()
    });
    crate::gate::take_authorized();
    rt
}

fn passkey() -> System {
    System::scripted(Scripted::new([]))
}

/// Manage opened from the row by the pointer.
fn managing(reply: Vec<u8>, system: System) -> Runtime<App> {
    let mut rt = place(Ok(reply), system);
    press(&mut rt, STRIP_ACTION);
    wait(&mut rt, "Manage opens", |rt| {
        shown(rt) == Some(Shown::Manage)
    });
    nothing_sent("opening Manage");
    rt
}

#[test]
fn manage_row_stands_for_a_plainly_kept_key_in_place_of_the_file_strips() {
    let rt = place(Ok(kept(true, false)), passkey());
    assert!(rect_of(&rt, KEPT_TICK).is_some(), "a kept key has its tick");
    assert!(rect_of(&rt, KEPT_WARNING).is_none());
    assert!(shows_starting(&rt, "Set up "), "the day it was set up");
    assert!(shows(&rt, words::PASSKEY_FILE_LINE));
    assert!(shows(&rt, words::MANAGE_ACTION));
    assert!(
        rect_of(&rt, PASSKEY_STRIP).is_none(),
        "no passkey file strip"
    );
    assert!(
        rect_of(&rt, PASSWORD_STRIP).is_none(),
        "no password file strip"
    );
    for prompt in [
        "Make a passkey file…",
        "Make a password file…",
        "Make another…",
        "None for this key yet",
    ] {
        assert!(
            !shows(&rt, prompt),
            "no prompt for a missing file: {prompt}"
        );
    }

    let older = place(Ok(OLDER.into()), passkey());
    assert!(
        rect_of(&older, KEPT_WARNING).is_some(),
        "an earlier key's passkey file is warned of"
    );
    assert!(rect_of(&older, KEPT_TICK).is_none(), "and not ticked");
    assert!(shows(&older, words::OLDER_FILE_LINE));
    assert!(shows(&older, words::MANAGE_ACTION));

    let mut body: Value = serde_json::from_str(KEPT).unwrap();
    body["result"]["kept_at_ms"] = Value::Null;
    let undated = place(Ok(body.to_string().into_bytes()), passkey());
    assert!(
        shows(&undated, words::SET_UP_STATUS),
        "set up, with no day the vault didn't send"
    );
    assert!(shows(&undated, words::NO_FILE_LINE));
    nothing_sent("drawing the row");
}

#[test]
fn manage_every_other_state_keeps_its_warning_and_fix_and_no_tick() {
    for (reply, status, fix) in [
        (Ok(NO_KEY.into()), "None yet", Some("Create recovery key…")),
        (
            Ok(PENDING.into()),
            "Change not finished",
            Some("Finish the change…"),
        ),
        (Ok(UNREADABLE.into()), "Can’t be read", Some("Replace…")),
        (Ok(CONFLICT.into()), "Your computers differ", None),
        (
            Ok(DIFFERS.into()),
            "Differs from your other computers",
            Some("Use their key…"),
        ),
        (
            Err(CallError::OutcomeUnknown("no answer".into())),
            "Unknown",
            None,
        ),
    ] {
        let rt = place(reply, passkey());
        assert!(shows(&rt, status), "{status} shows");
        if let Some(fix) = fix {
            assert!(shows(&rt, fix), "{status} keeps {fix}");
        }
        assert!(rect_of(&rt, KEPT_TICK).is_none(), "{status} has no tick");
        assert!(!shows(&rt, words::MANAGE_ACTION), "{status} has no Manage");
    }
    // Where the other computers keep another key, the file strips stay.
    let rt = place(Ok(DIFFERS.into()), passkey());
    assert!(rect_of(&rt, PASSKEY_STRIP).is_some());
    assert!(rect_of(&rt, PASSWORD_STRIP).is_some());
    nothing_sent("drawing the strips");
}

#[test]
fn manage_opens_by_pointer_and_keyboard_lists_only_made_files_and_closes() {
    let mut rt = managing(kept(true, true), passkey());
    for line in [
        words::MANAGE_HEADLINE,
        words::MANAGE_BODY,
        words::PASSKEY_FILE,
        words::PASSWORD_FILE,
        words::COPY_TITLE,
        words::COPY_LINE,
        words::REPLACE_TITLE,
        words::REPLACE_LINE,
    ] {
        assert!(shows(&rt, line), "Manage says {line}");
    }
    assert!(rect_of(&rt, FILES).is_some());
    assert!(
        shows_starting(&rt, "Made "),
        "each file says when it was made"
    );
    assert!(rect_of(&rt, NOTICE).is_none());
    press(&mut rt, DONE);
    wait(&mut rt, "Done closes Manage", |rt| shown(rt).is_none());

    idle(&mut rt);
    key_press(&mut rt, STRIP_ACTION);
    wait(&mut rt, "Space opens Manage", |rt| {
        shown(rt) == Some(Shown::Manage)
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closes Manage", |rt| shown(rt).is_none());
    idle(&mut rt);
    key_press(&mut rt, STRIP_ACTION);
    wait(&mut rt, "Manage opens again", |rt| {
        shown(rt) == Some(Shown::Manage)
    });
    key_press(&mut rt, DONE);
    wait(&mut rt, "Done by the keyboard closes Manage", |rt| {
        shown(rt).is_none()
    });
    idle(&mut rt);
    press(&mut rt, STRIP_ACTION);
    press(&mut rt, crate::dialog::CLOSE_BUTTON);
    wait(&mut rt, "its close button closes Manage", |rt| {
        shown(rt).is_none()
    });
    nothing_sent("opening and closing Manage");

    let rt = managing(kept(false, false), passkey());
    assert!(rect_of(&rt, FILES).is_none(), "no file, no list");
    assert!(!shows(&rt, words::PASSKEY_FILE));
    assert!(!shows(&rt, words::PASSWORD_FILE));
    assert!(!shows_starting(&rt, "Made"));
}

#[test]
fn manage_make_a_copy_chooses_a_file_and_opens_its_flow_with_nothing_sent() {
    let mut rt = managing(kept(true, false), passkey());
    press(&mut rt, COPY);
    wait(&mut rt, "the choice of file opens", |rt| {
        shows(rt, choice_words::COPY_TITLE)
    });
    assert_eq!(shown(&rt), Some(Shown::Choice));
    assert!(shows(&rt, choice_words::COPY_BODY));
    assert!(rect_of(&rt, crate::dialog::recovery_choice::PASSKEY).is_some());
    assert!(rect_of(&rt, crate::dialog::recovery_choice::PASSWORD).is_some());
    assert!(
        rect_of(&rt, crate::dialog::recovery_choice::PAPER).is_none(),
        "a kept key's words are never shown again"
    );
    nothing_sent("Make a copy…");
    press(&mut rt, crate::dialog::recovery_key::CONTINUE);
    wait(&mut rt, "the passkey file's dialog opens", |rt| {
        shown(rt) == Some(Shown::PasskeyFile)
    });
    assert!(shows(
        &rt,
        alfonso_core::sign_ins::passkey_file::words::INTRO[0]
    ));
    nothing_sent("choosing a passkey file");

    // The same by the keyboard, to the password file's step.
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closes it", |rt| shown(rt).is_none());
    idle(&mut rt);
    key_press(&mut rt, STRIP_ACTION);
    key_press(&mut rt, COPY);
    wait(&mut rt, "the choice of file opens", |rt| {
        shown(rt) == Some(Shown::Choice)
    });
    key_press(&mut rt, crate::dialog::recovery_choice::PASSWORD);
    return_press(&mut rt, crate::dialog::recovery_key::CONTINUE);
    wait(&mut rt, "the password file's step", |rt| {
        shows(rt, choice_words::PASSWORD_TITLE)
    });
    assert_eq!(
        choice_step(&rt),
        Some((
            &Scope::Kept(KEY.into()),
            &ChoiceStep::Password {
                checking: false,
                notice: None,
            }
        )),
        "the password file is for the key Manage opened for"
    );
    nothing_sent("choosing a password file");

    // Cancelling the choice sends nothing either.
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closes it", |rt| shown(rt).is_none());
    idle(&mut rt);
    press(&mut rt, STRIP_ACTION);
    press(&mut rt, COPY);
    wait(&mut rt, "the choice of file opens", |rt| {
        shown(rt) == Some(Shown::Choice)
    });
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape cancels the choice", |rt| {
        shown(rt).is_none()
    });
    idle(&mut rt);
    nothing_sent("a cancelled choice");
}

#[test]
fn manage_make_a_copy_goes_straight_to_the_password_where_no_passkey_is_made() {
    let mut rt = managing(kept(false, true), System::none());
    assert!(shows(&rt, words::COPY_PASSWORD_LINE));
    assert!(!shows(&rt, words::COPY_LINE));
    // A held Return repeats; a repeat presses nothing.
    focus(&mut rt, COPY);
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    idle(&mut rt);
    assert_eq!(shown(&rt), Some(Shown::Manage), "a repeat opens nothing");
    return_press(&mut rt, COPY);
    wait(&mut rt, "the password file's step", |rt| {
        shows(rt, choice_words::PASSWORD_TITLE)
    });
    assert!(rect_of(&rt, crate::dialog::recovery_choice::PASSKEY).is_none());
    assert!(matches!(
        choice_step(&rt),
        Some((Scope::Kept(key), ChoiceStep::Password { .. })) if key == KEY
    ));
    nothing_sent("Make a copy… on a computer without passkeys");
}

#[test]
fn manage_replace_opens_the_replacement_review_by_pointer_and_keyboard() {
    let mut rt = managing(kept(false, false), passkey());
    let review = |rt: &Runtime<App>| match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::RecoveryKey(opened)) => Some(opened.step.clone()),
        _ => None,
    };
    press(&mut rt, REPLACE);
    wait(&mut rt, "the review opens", |rt| {
        shows(rt, words::REPLACE_BODY[0])
    });
    assert_eq!(review(&rt), Some(Step::intro(Intent::Replace)));
    nothing_sent("Replace…");
    key(&mut rt, Key::Escape);
    wait(&mut rt, "Escape closes it", |rt| shown(rt).is_none());
    idle(&mut rt);
    key_press(&mut rt, STRIP_ACTION);
    return_press(&mut rt, REPLACE);
    wait(&mut rt, "the review opens by the keyboard", |rt| {
        shown(rt) == Some(Shown::Key)
    });
    assert_eq!(review(&rt), Some(Step::intro(Intent::Replace)));
    nothing_sent("Replace… by the keyboard");
}

/// Make a copy… and Replace… are compact commands beside their choices'
/// words, in the Ask dialog's outlined face, and so is Manage… on the row.
/// Replace… keeps its words in the colour of a change that can't be taken
/// back.
#[test]
fn manage_buttons_are_compact_commands_and_replace_keeps_its_danger_words() {
    let rt = managing(kept(false, false), passkey());
    let p = *rt.state.palette;
    let elements = rt.elements();
    for (control, ink) in [(COPY, p.ink), (REPLACE, p.danger), (STRIP_ACTION, p.ink)] {
        let button = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(control))
            .unwrap_or_else(|| panic!("{control} is drawn"));
        assert_eq!(button.rect[3], crate::ui::scale::CONTROL_SMALL, "{control}");
        assert_eq!(button.border_color, Some(p.action_rule), "{control}");
        assert!(!button.disabled, "{control} acts");
        let inside = format!("{}/", button.path);
        let words = elements
            .iter()
            .find(|e| !e.exiting && e.path.starts_with(&inside) && e.text.is_some())
            .unwrap_or_else(|| panic!("{control} draws its words"));
        assert_eq!(words.text, button.label, "{control}");
        assert_eq!(words.text_color, Some(ink), "{control}");
        assert!(!words.text_cut, "{control}");
    }
}

/// Presses both of Manage's buttons, which are off, and checks that neither
/// leaves Manage. An off button can't take the keyboard, so only the
/// pointer can try.
fn both_buttons_do_nothing(rt: &mut Runtime<App>) {
    for control in [COPY, REPLACE] {
        press(rt, control);
        idle(rt);
        assert_eq!(shown(rt), Some(Shown::Manage), "{control} did nothing");
    }
}

#[test]
fn manage_a_read_showing_another_state_stops_it_until_it_opens_again() {
    for reply in [
        another_key(),
        NO_KEY.into(),
        PENDING.into(),
        UNREADABLE.into(),
        CONFLICT.into(),
        DIFFERS.into(),
    ] {
        let mut rt = managing(kept(true, false), passkey());
        assert!(rect_of(&rt, FILES).is_some());
        read_again(&mut rt, Ok(reply));
        wait(&mut rt, "Manage says the key changed", |rt| {
            shows(rt, words::CHANGED)
        });
        assert!(
            !shows(&rt, words::MANAGE_HEADLINE),
            "do not claim a recovery key is set up after its status changed"
        );
        assert!(
            rect_of(&rt, FILES).is_none(),
            "files of a key no longer kept aren't listed"
        );
        both_buttons_do_nothing(&mut rt);
        nothing_sent("pressing a stale Manage");
    }

    // The key coming back doesn't bring Manage back on its own.
    let mut rt = managing(kept(true, false), passkey());
    read_again(&mut rt, Ok(another_key()));
    read_again(&mut rt, Ok(kept(true, false)));
    wait(&mut rt, "the page shows the key again", |rt| {
        shows(rt, words::PASSKEY_FILE_LINE)
    });
    assert!(shows(&rt, words::CHANGED), "Manage still says it changed");
    both_buttons_do_nothing(&mut rt);
    nothing_sent("pressing a stale Manage after the key came back");
    press(&mut rt, DONE);
    wait(&mut rt, "Done stays on", |rt| shown(rt).is_none());
    idle(&mut rt);
    press(&mut rt, STRIP_ACTION);
    press(&mut rt, COPY);
    wait(&mut rt, "Manage opened afresh acts", |rt| {
        shown(rt) == Some(Shown::Choice)
    });
    nothing_sent("Manage opened afresh");
}

#[test]
fn manage_a_failed_read_stops_it_without_claiming_a_change() {
    let mut rt = managing(kept(true, false), passkey());
    read_again(&mut rt, Err(CallError::OutcomeUnknown("lost".into())));
    wait(&mut rt, "Manage says the vault couldn't confirm", |rt| {
        shows(rt, words::UNCONFIRMED)
    });
    assert!(!shows(&rt, words::CHANGED), "no change is claimed");
    assert!(
        !shows(&rt, words::MANAGE_HEADLINE),
        "do not claim a recovery key is set up after a failed read"
    );
    assert!(rect_of(&rt, FILES).is_none());
    both_buttons_do_nothing(&mut rt);
    read_again(&mut rt, Ok(kept(true, false)));
    assert!(
        shows(&rt, words::UNCONFIRMED),
        "a later good read doesn't bring Manage back on its own"
    );
    both_buttons_do_nothing(&mut rt);
    read_again(&mut rt, Ok(another_key()));
    wait(&mut rt, "a change outweighs the failed read", |rt| {
        shows(rt, words::CHANGED)
    });
    assert!(!shows(&rt, words::UNCONFIRMED));
    nothing_sent("pressing a stale Manage");
}

#[test]
fn manage_choice_for_a_key_no_longer_kept_goes_nowhere() {
    let mut rt = managing(kept(true, false), passkey());
    press(&mut rt, COPY);
    wait(&mut rt, "the choice of file opens", |rt| {
        shown(rt) == Some(Shown::Choice)
    });
    read_again(&mut rt, Ok(another_key()));
    press(&mut rt, crate::dialog::recovery_key::CONTINUE);
    wait(&mut rt, "the choice says the key changed", |rt| {
        shows(rt, words::CHANGED)
    });
    assert_eq!(shown(&rt), Some(Shown::Choice), "no flow opens");
    nothing_sent("Continue for a key no longer kept");
}

#[test]
fn manage_closes_when_its_window_shows_another_page() {
    let mut rt = managing(kept(true, false), passkey());
    rt.update(|s, _| s.show_view_keyed("Focus"));
    rt.frame(0.);
    wait(&mut rt, "Manage closes with its page", |rt| {
        shown(rt).is_none()
    });
    nothing_sent("leaving the page");
}

/// Two windows: the main one shows a dialog for the recovery key, and the
/// second's Manage… or any other entry brings it forward instead of opening
/// a second. Where the system won't bring it forward, the dialog stays where
/// it is, with whatever it waits for.
#[test]
fn manage_in_a_second_window_brings_the_first_forward_and_never_moves_its_dialog() {
    let (mut rt, b) = two_windows();
    take();
    rt.update(|s, _| {
        let page = &mut s.panes.sign_ins.recovery;
        page.driver.run = Some(record);
        page.known = Known {
            status: alfonso_core::wire::recovery::decode_status(Ok(KEPT.as_bytes())).ok(),
            failure: None,
        };
        page.passkey = System::scripted(Scripted::new([]));
    });
    rt.update(|s, tx| crate::dialog::passkey_file::open(s, tx.window_key()));
    rt.frame(0.);
    let main_shows_passkey = |rt: &Runtime<App>| {
        matches!(
            rt.state.windows.get(None::<&str>).dialog.as_ref(),
            Some(Dialog::PasskeyFile(_))
        )
    };
    let in_b = |rt: &Runtime<App>, b: &str| rt.state.windows.get(Some(b)).dialog.is_some();
    assert!(main_shows_passkey(&rt));
    for activation in [Activation::Activated, Activation::Unsupported] {
        answer_raises(activation);
        take_raised();
        in_window(&mut rt, &b, crate::dialog::recovery_manage::open);
        assert_eq!(take_raised(), ["main"], "the main window was asked forward");
        assert!(!in_b(&rt, &b), "the second window opened nothing");
        assert!(
            main_shows_passkey(&rt),
            "the main window keeps its dialog ({activation:?})"
        );
        in_window(&mut rt, &b, |s, tx| {
            assert!(s.forward_to_holder(&Held::RecoveryKey, tx));
        });
        assert_eq!(take_raised(), ["main"]);
    }
    // An opening that is no press of the person's opens nothing either.
    in_window(&mut rt, &b, |s, tx| {
        let here = s.windows.id_of(tx.window_key());
        crate::dialog::recovery_key::open(s, here, Step::intro(Intent::Replace));
    });
    assert!(!in_b(&rt, &b));
    assert!(main_shows_passkey(&rt));

    // Once the main window's dialog closes, the second opens Manage itself.
    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    in_window(&mut rt, &b, crate::dialog::recovery_manage::open);
    assert!(take_raised().is_empty(), "nothing else to bring forward");
    assert!(matches!(
        rt.state.windows.get(Some(b.as_str())).dialog.as_ref(),
        Some(Dialog::RecoveryManage(_))
    ));
    nothing_sent("opening dialogs in two windows");
}
