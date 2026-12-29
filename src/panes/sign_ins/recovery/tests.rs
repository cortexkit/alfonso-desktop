//! The recovery key from Sign-ins & keys, in a window whose calls to the
//! vault and the daemon are recorded instead of sent and answered with the
//! vault's pinned samples.

use std::cell::RefCell;

use alfonso_core::gate::Gate;
use alfonso_core::log;
use alfonso_core::sign_ins::recovery::{self as rules, Step};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::Value;
use subc_client_rs::CallError;

use super::driver::{Answer, receive};
use super::*;

mod choice;
mod one_key;
use crate::dialog::recovery_key::{CONTINUE, FINISH, GRID, NEXT, NOTICE, RESTART, WRITTEN};
use crate::screen_tests::{click, rect_of, window_of};
use crate::shown::Shown;

macro_rules! status_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/recovery-status-desktop-v1/",
            $name
        ))
    };
}

macro_rules! create_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/recovery-create-desktop-v1/",
            $name
        ))
    };
}

const NO_KEY: &str = status_sample!("status.no-key.json");
const KEPT: &str = status_sample!("status.kept.json");
const KEPT_AGREEING: &str = status_sample!("status.kept-agreeing.json");
const PENDING: &str = status_sample!("status.pending.json");
const UNREADABLE: &str = status_sample!("status.unreadable.json");
const DISCARDED: &str = status_sample!("discard.success.json");
const PREPARED: &str = create_sample!("prepare.success.json");
const CONFIRMED: &str = create_sample!("confirm.success.json");
const DECLINED: &str = create_sample!("prepare.approval_declined.json");
const UNREADABLE_PREPARED: &str = status_sample!("unreadable-replace.prepare.json");
const UNREADABLE_CONFIRMED: &str = status_sample!("unreadable-replace.confirm.json");
const WORDS_TO_ID: &str = create_sample!("words-to-id.json");

/// The id the prepare samples give the new key.
const NEW_KEY: &str = "00000000000000000000000000000002";
/// When the test's "I've written them down" goes, by this computer's clock.
const SENT_AT: i64 = 1_800_000_100_000;

/// What reached the recorded route.
#[derive(Debug)]
enum Sent {
    Vault(Value),
    Restart,
}

thread_local! {
    static CALLS: RefCell<Vec<(Sent, Purpose)>> = const { RefCell::new(Vec::new()) };
}

fn record(_: &mut App, call: Call, purpose: Purpose, _: &mut Tx) {
    let sent = match call {
        Call::Vault((_, _, body)) => Sent::Vault(serde_json::from_slice(&body).unwrap()),
        Call::Secret((_, _, body)) => Sent::Vault(serde_json::from_slice(body.as_ref()).unwrap()),
        Call::Restart => Sent::Restart,
    };
    CALLS.with_borrow_mut(|calls| calls.push((sent, purpose)));
}

fn take() -> Vec<(Sent, Purpose)> {
    CALLS.with_borrow_mut(std::mem::take)
}

/// The public test words the creation set pairs with their key id; no
/// real vault's key.
fn public_words() -> Vec<String> {
    let pair: Value = serde_json::from_str(WORDS_TO_ID).unwrap();
    pair["words"]
        .as_str()
        .unwrap()
        .split(' ')
        .map(str::to_owned)
        .collect()
}

/// A prepare answer with the sample's `<recovery-words>` placeholder put
/// back as the public test words, in memory.
fn with_words(sample: &str) -> Vec<u8> {
    sample
        .replace("<recovery-words>", &public_words().join(" "))
        .into_bytes()
}

/// `status.kept-agreeing.json` records a kept key the other computers agree
/// on: this computer's key is theirs.
fn plainly_kept() -> String {
    KEPT_AGREEING.to_owned()
}

/// A state the vault reports once it has opened again after the restart:
/// `key` kept, opened `opened_at`. Built from the kept sample in memory.
fn reopened(key: &str, opened_at: i64) -> Vec<u8> {
    let mut body: Value = serde_json::from_str(KEPT).unwrap();
    body["result"]["recovery_key_id"] = key.into();
    body["result"]["fleet_recovery_key_id"] = key.into();
    body["result"]["vault_opened_at_ms"] = opened_at.into();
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

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    click(rt, rect_of(rt, control).unwrap());
}

fn window_id(rt: &Runtime<App>) -> crate::state::WindowId {
    rt.state.windows.first_id()
}

/// Answers the one call that is waiting with `bytes`, after checking that
/// it was `method` and is the only one.
fn answer(rt: &mut Runtime<App>, method: &str, bytes: Vec<u8>) -> Value {
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one call is waiting, got {calls:?}");
    let (sent, purpose) = calls.pop().unwrap();
    let Sent::Vault(message) = sent else {
        panic!("{method} was expected, the daemon was asked instead");
    };
    assert_eq!(message["method"], method);
    rt.update(move |s, tx| receive(s, purpose, Answer::Vault(Ok(bytes)), tx));
    rt.frame(0.);
    message
}

/// Answers the page's own read of the key's state, which follows each
/// change, with `bytes`.
fn answer_status(rt: &mut Runtime<App>, bytes: Vec<u8>) {
    let message = answer(rt, "recovery.status", bytes);
    assert_eq!(message["params"], serde_json::json!({}));
}

/// Sign-ins & keys at the reference size, its calls recorded, its first
/// read of the key's state answered with `status`.
fn place(status: &str) -> Runtime<App> {
    take();
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| {
        s.show_view_keyed(super::super::TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let driver = &mut s.panes.sign_ins.recovery.driver;
        driver.run = Some(record);
        driver.test_now = Some(SENT_AT);
    });
    wait(&mut rt, "the page reads the key's state", |_| {
        CALLS.with_borrow(|calls| !calls.is_empty())
    });
    answer_status(&mut rt, status.as_bytes().to_vec());
    wait(&mut rt, "the strip is drawn", |rt| {
        rect_of(rt, STRIP).is_some()
    });
    crate::gate::take_authorized();
    rt
}

fn step(rt: &Runtime<App>) -> Option<Step> {
    match rt.state.windows.first().dialog.as_ref()? {
        crate::dialog::Dialog::RecoveryKey(opened) => Some(opened.step.clone()),
        _ => None,
    }
}

fn words_held(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().recovery_words.is_some()
}

/// Opens the dialog from the strip and presses Continue. A plainly kept
/// key's row opens Manage, whose Replace… opens the review.
fn continue_from_strip(rt: &mut Runtime<App>, title: &str) {
    press(rt, STRIP_ACTION);
    wait(rt, "a dialog opens", |rt| {
        rt.state.windows.first().dialog.is_some()
    });
    if crate::dialog::recovery_manage::opened(&rt.state, window_id(rt)).is_some() {
        assert_eq!(title, rules::words::REPLACE_TITLE);
        press(rt, crate::dialog::recovery_manage::REPLACE);
    }
    wait(rt, "the dialog opens on its first step", |rt| {
        shows(rt, title)
    });
    assert!(take().is_empty(), "opening the dialog sends nothing");
    if title == alfonso_core::sign_ins::recovery_choice::words::CHOOSE_TITLE {
        press(rt, crate::dialog::recovery_choice::PAPER);
    } else {
        assert!(rect_of(rt, crate::dialog::recovery_choice::PAPER).is_none());
        assert!(rect_of(rt, crate::dialog::recovery_choice::PASSWORD).is_none());
        assert!(rect_of(rt, crate::dialog::recovery_choice::PASSKEY).is_none());
    }
    press(rt, CONTINUE);
}

/// Answers Continue with new words and the read that follows.
fn words_shown(rt: &mut Runtime<App>, sample: &str, replace: bool) {
    let message = answer(rt, "recovery.key_create_prepare", with_words(sample));
    assert_eq!(message["params"], serde_json::json!({ "replace": replace }));
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::prepare_operation(replace)],
        "Continue's press authorised exactly this"
    );
    answer_status(rt, NO_KEY.as_bytes().to_vec());
    wait(rt, "the words are shown", |rt| rect_of(rt, GRID).is_some());
    for word in public_words() {
        assert!(shows(rt, &word), "{word} is shown");
    }
}

/// Presses "I've written them down" and checks what went.
fn written(rt: &mut Runtime<App>) -> (Value, Purpose) {
    press(rt, WRITTEN);
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one confirm goes, got {calls:?}");
    let (Sent::Vault(message), purpose) = calls.pop().unwrap() else {
        panic!("the vault is asked to keep the words");
    };
    assert_eq!(message["method"], "recovery.key_create_confirm");
    assert_eq!(
        message["params"],
        serde_json::json!({
            "recovery_key_id": NEW_KEY,
            "request_id": "00000000000000000000000000000001",
        })
    );
    assert_eq!(
        purpose,
        Purpose::Confirm {
            window: window_id(rt),
            sent_at_ms: SENT_AT,
        }
    );
    (message, purpose)
}

fn land(rt: &mut Runtime<App>, purpose: Purpose, answer: Answer) {
    rt.update(move |s, tx| receive(s, purpose, answer, tx));
    rt.frame(0.);
}

/// The words show once. A click on a question's notification leaves them in
/// front, and the question where it is listed.
#[test]
fn a_clicked_question_never_comes_over_the_recovery_words() {
    let mut rt = place(NO_KEY);
    continue_from_strip(
        &mut rt,
        alfonso_core::sign_ins::recovery_choice::words::CHOOSE_TITLE,
    );
    words_shown(&mut rt, PREPARED, false);
    let question = rt.state.model.asks[0].id.clone();
    crate::screen_tests::click_notification(&mut rt, &question);
    assert!(rect_of(&rt, GRID).is_some(), "the words are gone");
    assert!(words_held(&rt));
    assert!(step(&rt).is_some_and(|step| step.shows_words()));
    assert!(rt.state.windows.first().covered_dialogs.is_empty());
    assert!(rt.state.model.asks.iter().any(|ask| ask.id == question));
}

#[test]
fn recovery_window_creates_a_key_shows_its_words_once_and_keeps_them() {
    let mut rt = place(NO_KEY);
    assert!(shows(&rt, "None yet"));
    continue_from_strip(
        &mut rt,
        alfonso_core::sign_ins::recovery_choice::words::CHOOSE_TITLE,
    );
    wait(&mut rt, "Continue waits for this computer's check", |rt| {
        shows(rt, rules::words::CHECKING)
    });
    press(&mut rt, CONTINUE);
    words_shown(&mut rt, PREPARED, false);
    let deadline = rules::words::deadline(&alfonso_core::model::clock(
        1_800_000_600_000,
        rt.state.zone(),
    ));
    assert!(shows(&rt, &deadline), "the vault's deadline is the note");
    assert!(
        !rt.elements()
            .iter()
            .any(|e| !e.exiting && e.label.as_deref().is_some_and(|l| l.contains("Copy"))),
        "the words have no Copy"
    );
    let (_, purpose) = written(&mut rt);
    press(&mut rt, WRITTEN);
    assert!(
        take().is_empty(),
        "a second press while it goes sends nothing"
    );
    land(
        &mut rt,
        purpose,
        Answer::Vault(Ok(CONFIRMED.as_bytes().to_vec())),
    );
    wait(&mut rt, "the key is kept", |rt| {
        shows(rt, rules::words::KEPT_BODY)
            && shows(
                rt,
                alfonso_core::sign_ins::recovery_choice::words::KEPT_TITLE,
            )
    });
    assert!(!words_held(&rt), "kept, the words are wiped");
    assert!(rect_of(&rt, GRID).is_none());
    answer_status(&mut rt, plainly_kept().into_bytes());
    wait(&mut rt, "the row says the key is set up", |rt| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Set up ")))
    });
}

#[test]
fn recovery_window_replaces_a_kept_key() {
    let mut rt = place(&plainly_kept());
    continue_from_strip(&mut rt, "Replace the recovery key");
    words_shown(&mut rt, PREPARED, true);
    let (_, purpose) = written(&mut rt);
    land(
        &mut rt,
        purpose,
        Answer::Vault(Ok(CONFIRMED.as_bytes().to_vec())),
    );
    wait(&mut rt, "the key is replaced", |rt| {
        shows(rt, rules::words::REPLACED_BODY)
    });
    assert!(!words_held(&rt));
}

#[test]
fn recovery_window_replaces_a_key_the_vault_cant_read() {
    let mut rt = place(UNREADABLE);
    assert!(shows(&rt, "Can’t be read"));
    continue_from_strip(&mut rt, rules::words::UNREADABLE_BODY[0]);
    words_shown(&mut rt, UNREADABLE_PREPARED, true);
    let (_, purpose) = written(&mut rt);
    land(
        &mut rt,
        purpose,
        Answer::Vault(Ok(UNREADABLE_CONFIRMED.as_bytes().to_vec())),
    );
    wait(&mut rt, "the key is replaced", |rt| {
        shows(rt, rules::words::REPLACED_BODY)
    });
}

#[test]
fn recovery_window_says_a_declined_check_changed_nothing_and_never_asks_again_itself() {
    let mut rt = place(NO_KEY);
    continue_from_strip(
        &mut rt,
        alfonso_core::sign_ins::recovery_choice::words::CHOOSE_TITLE,
    );
    answer(
        &mut rt,
        "recovery.key_create_prepare",
        DECLINED.as_bytes().to_vec(),
    );
    answer_status(&mut rt, NO_KEY.as_bytes().to_vec());
    wait(&mut rt, "the declined line shows", |rt| {
        shows(rt, "You didn’t confirm. Nothing was kept.")
    });
    assert!(rect_of(&rt, NOTICE).is_some());
    assert!(!words_held(&rt));
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    assert!(take().is_empty(), "nothing is asked again without a press");
    press(&mut rt, CONTINUE);
    let calls = take();
    assert_eq!(calls.len(), 1, "a fresh press asks once");
}

/// A window whose answer to "I've written them down" was lost, with the
/// person's press on "Restart the vault and check" made and the daemon's
/// restart answered.
fn restarted() -> Runtime<App> {
    let mut rt = place(&plainly_kept());
    continue_from_strip(&mut rt, "Replace the recovery key");
    words_shown(&mut rt, PREPARED, true);
    let (_, purpose) = written(&mut rt);
    land(
        &mut rt,
        purpose,
        Answer::Vault(Err(CallError::OutcomeUnknown("the answer was lost".into()))),
    );
    answer_status(&mut rt, plainly_kept().into_bytes());
    wait(
        &mut rt,
        "the dialog asks whether the vault kept them",
        |rt| shows(rt, rules::words::UNSURE_TITLE),
    );
    assert!(words_held(&rt), "the words stay on screen");
    assert!(rect_of(&rt, GRID).is_some());
    crate::gate::take_authorized();
    press(&mut rt, RESTART);
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one restart goes, got {calls:?}");
    let (sent, purpose) = calls.pop().unwrap();
    assert!(matches!(sent, Sent::Restart));
    assert_eq!(purpose, Purpose::Restart(window_id(&rt)));
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::restart_operation()],
        "the press authorised exactly the restart"
    );
    press(&mut rt, RESTART);
    assert!(take().is_empty(), "one press, one restart");
    land(&mut rt, purpose, Answer::Restarted(Ok(true)));
    rt
}

/// Answers the read that waits while the vault restarts with `bytes`, and
/// returns how many more reads may follow it.
fn answer_settle(rt: &mut Runtime<App>, bytes: Vec<u8>) -> u32 {
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one read waits, got {calls:?}");
    let (Sent::Vault(message), purpose) = calls.pop().unwrap() else {
        panic!("a read of the vault's state follows the restart");
    };
    assert_eq!(message["method"], "recovery.status");
    let Purpose::Settle { left, .. } = purpose else {
        panic!("a read while the vault restarts, got {purpose:?}");
    };
    land(rt, purpose, Answer::Vault(Ok(bytes)));
    left
}

#[test]
fn recovery_window_lost_confirm_that_the_vault_kept() {
    let mut rt = restarted();
    // The vault hasn't opened again since the words went: it says nothing.
    let first = answer_settle(&mut rt, reopened(NEW_KEY, SENT_AT));
    assert_eq!(first, rules::SETTLE_READS);
    assert!(shows(&rt, rules::words::UNSURE_TITLE), "still unsure");
    assert!(words_held(&rt));
    let second = answer_settle(&mut rt, reopened(NEW_KEY, SENT_AT + 1));
    assert_eq!(second, first - 1);
    wait(&mut rt, "the words were kept", |rt| {
        shows(rt, rules::words::REPLACED_BODY)
    });
    assert!(!words_held(&rt), "settled, the words are wiped");
    assert!(take().is_empty(), "nothing more is read or sent");
}

#[test]
fn recovery_window_lost_confirm_that_the_vault_didnt_keep() {
    let mut rt = restarted();
    answer_settle(
        &mut rt,
        reopened("34113bfccacd07804a40390223604c55", SENT_AT + 5_000),
    );
    wait(&mut rt, "the words weren't kept", |rt| {
        shows(rt, rules::words::DISCARDED_TITLE)
    });
    assert!(shows(&rt, rules::words::DISCARDED_BODY));
    assert!(!words_held(&rt));
    assert!(take().is_empty());
}

/// The connection to the vault becomes `epoch` (none: no daemon at all), and
/// the page's poll sees it. A fresh one reads the key's state again, which is
/// answered with `status`.
fn link(rt: &mut Runtime<App>, epoch: Option<u64>, status: &str) {
    rt.update(move |s, tx| {
        s.panes.sign_ins.recovery.driver.test_epoch = Some(epoch);
        super::poll(s, true, tx);
    });
    rt.frame(0.);
    if epoch.is_some() {
        answer_status(rt, status.as_bytes().to_vec());
    }
}

/// Presses `control` long enough after the last press that Rune doesn't take
/// the two for a double click.
fn press_later(rt: &mut Runtime<App>, control: &str) {
    for _ in 0..20 {
        rt.frame(1. / 30.);
    }
    press(rt, control);
}

/// Each way the connection goes: replaced straight away by a fresh one, and
/// dropped with no daemon left.
const LINKS: [Option<u64>; 2] = [Some(1), None];

/// The answer to "I've written them down" can't come any more once the
/// connection it went over is gone, though the vault may have kept the words.
/// The dialog asks for the restart that settles it, which goes by when the
/// words were sent.
#[test]
fn recovery_window_asks_whether_the_words_were_kept_once_the_link_is_lost() {
    for epoch in LINKS {
        let mut rt = place(&plainly_kept());
        continue_from_strip(&mut rt, "Replace the recovery key");
        words_shown(&mut rt, PREPARED, true);
        written(&mut rt);
        link(&mut rt, epoch, &plainly_kept());
        wait(&mut rt, "the dialog waits forever", |rt| {
            shows(rt, rules::words::UNSURE_TITLE)
        });
        assert!(words_held(&rt), "{epoch:?}: the words stay on screen");
        assert!(take().is_empty(), "{epoch:?}: nothing is sent again");
        if epoch.is_none() {
            link(&mut rt, Some(2), &plainly_kept());
        }
        press_later(&mut rt, RESTART);
        let (_, purpose) = take().pop().expect("the restart goes");
        land(&mut rt, purpose, Answer::Restarted(Ok(true)));
        answer_settle(&mut rt, reopened(NEW_KEY, SENT_AT + 1));
        wait(&mut rt, "the words were kept", |rt| {
            shows(rt, rules::words::REPLACED_BODY)
        });
    }
}

/// The dialog's other waits end with the connection as well, each at its own
/// button, which can be pressed again.
#[test]
fn recovery_window_waits_for_nothing_on_a_lost_link() {
    let mut rt = place(&plainly_kept());
    continue_from_strip(&mut rt, "Replace the recovery key");
    assert_eq!(take().len(), 1, "the prepare went");
    link(&mut rt, Some(1), &plainly_kept());
    wait(&mut rt, "Continue says why", |rt| {
        shows(rt, rules::words::NO_ANSWER)
    });
    press_later(&mut rt, CONTINUE);
    assert_eq!(take().len(), 1, "a fresh press asks once");

    let mut rt = restarted();
    assert_eq!(take().len(), 1, "a read waits for the vault");
    link(&mut rt, Some(1), &plainly_kept());
    wait(&mut rt, "the restart says why", |rt| {
        shows(rt, rules::words::NOT_BACK)
    });
    press_later(&mut rt, RESTART);
    assert!(matches!(take().as_slice(), [(Sent::Restart, _)]));

    let mut rt = place(PENDING);
    press(&mut rt, STRIP_ACTION);
    press_later(&mut rt, FINISH);
    assert_eq!(take().len(), 1, "the discard went");
    link(&mut rt, Some(1), PENDING);
    wait(&mut rt, "Finish says why", |rt| {
        shows(rt, rules::words::NO_ANSWER)
    });
    press_later(&mut rt, FINISH);
    assert_eq!(take().len(), 1, "a fresh press asks once");
}

#[test]
fn recovery_window_finishes_a_change_then_offers_to_replace() {
    let mut rt = place(PENDING);
    assert!(shows(&rt, "Change not finished"));
    press(&mut rt, STRIP_ACTION);
    wait(&mut rt, "the dialog opens on finishing", |rt| {
        shows(rt, rules::words::FINISH_BODY)
    });
    assert!(take().is_empty());
    press(&mut rt, FINISH);
    assert_eq!(crate::gate::take_authorized(), [rules::discard_operation()]);
    let message = answer(
        &mut rt,
        "recovery.key_change_discard",
        DISCARDED.as_bytes().to_vec(),
    );
    assert_eq!(message["params"], serde_json::json!({}));
    answer_status(&mut rt, DISCARDED.as_bytes().to_vec());
    wait(&mut rt, "the change is finished", |rt| {
        shows(rt, rules::words::FINISHED_TITLE) && shows(rt, rules::words::FINISHED_REPLACE)
    });
    press(&mut rt, NEXT);
    wait(&mut rt, "Replace opens", |rt| {
        shows(rt, "Replace the recovery key")
    });
    assert!(take().is_empty(), "the next step sends nothing by itself");
}

#[test]
fn recovery_window_that_only_looks_sends_no_change() {
    let mut rt = place(NO_KEY);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, STRIP_ACTION);
    wait(&mut rt, "the dialog opens", |rt| {
        shows(
            rt,
            alfonso_core::sign_ins::recovery_choice::words::CHOOSE_TITLE,
        )
    });
    press(&mut rt, CONTINUE);
    for _ in 0..10 {
        rt.frame(1. / 60.);
    }
    assert!(take().is_empty(), "a window that only looks sends nothing");
    assert!(matches!(
        crate::dialog::recovery_choice::opened(&rt.state, window_id(&rt))
            .map(|opened| &opened.flow.step),
        Some(alfonso_core::sign_ins::recovery_choice::Step::Choose {
            checking: false,
            ..
        })
    ));
}

#[test]
fn recovery_window_secrets_never_reach_a_log_line_a_saved_setting_or_the_clipboard() {
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    let mut drafts = 0;
    let mut rt = None;
    let mut file_secrets = None;
    let lines = log::capture(|| {
        let mut window = place(&plainly_kept());
        window.use_clipboard(&clipboard);
        drafts = Shown::version(&window.state.drafts);
        continue_from_strip(&mut window, "Replace the recovery key");
        words_shown(&mut window, PREPARED, true);
        // Select everything, then copy: the words don't go.
        for key in [Key::Command('a'), Key::Command('c')] {
            window.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            window.frame(0.);
        }
        if let Some(path) = window
            .elements()
            .iter()
            .find(|e| e.text.as_deref() == Some(public_words()[0].as_str()))
            .map(|e| e.path.clone())
        {
            window.update(move |_, tx| tx.select_text(path, 0..3));
            window.key(KeyEvent {
                key: Key::Command('c'),
                mods: Mods::default(),
            });
            window.frame(0.);
        }
        let (_, purpose) = written(&mut window);
        land(
            &mut window,
            purpose,
            Answer::Vault(Err(CallError::OutcomeUnknown("lost".into()))),
        );
        answer_status(&mut window, plainly_kept().into_bytes());
        assert!(format!("{:?}", step(&window)).contains(NEW_KEY));
        rt = Some(window);
        file_secrets = Some(choice::check_file_secrets());
    });
    let mut rt = rt.unwrap();
    let (password, file) = file_secrets.unwrap();
    for line in &lines {
        assert!(!line.contains(&password));
        assert!(!line.contains(&file));
        assert!(!line.contains("ck-recovery-export/v1"));
    }
    // Word by word: a field's name may hold one of the words inside it, as
    // `expires_at_ms` holds "expire".
    let tokens = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphabetic())
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let logged: Vec<String> = lines.iter().flat_map(|line| tokens(line)).collect();
    let stepped = tokens(&format!("{:?}", step(&rt)));
    for word in public_words() {
        assert!(!logged.contains(&word), "{word} reached the log: {lines:?}");
        assert!(!stepped.contains(&word), "{word} is in the dialog's step");
    }
    assert!(
        lines.iter().any(|line| line.contains("confirm failed")),
        "the lost answer itself is logged: {lines:?}"
    );
    assert_eq!(clipboard.content().unwrap().text(), "unchanged");
    assert_eq!(
        Shown::version(&rt.state.drafts),
        drafts,
        "no saved draft was touched"
    );
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.);
    wait(&mut rt, "Escape closes the dialog", |rt| step(rt).is_none());
    assert!(!words_held(&rt), "closing wipes the words");
}

/// The vault asks the person at this computer before it makes, keeps or
/// throws away a recovery key, and may wait 290 seconds for them.
#[test]
fn a_change_of_the_recovery_key_waits_for_the_person_and_a_read_does_not() {
    use crate::dialog::recovery_choice::Reply;

    let rt = place(NO_KEY);
    let window = window_id(&rt);
    for purpose in [
        Purpose::Prepare(window),
        Purpose::Confirm {
            window,
            sent_at_ms: SENT_AT,
        },
        Purpose::Discard(window),
        Purpose::Choice(window, 1, Reply::Prepare),
        Purpose::Choice(window, 1, Reply::Confirm),
    ] {
        let wait = driver::plain_options(purpose).timeout;
        assert_eq!(wait.as_secs(), 300, "{purpose:?}");
    }
    let read = driver::plain_options(Purpose::Status).timeout;
    assert_eq!(read.as_secs(), 20);
}
