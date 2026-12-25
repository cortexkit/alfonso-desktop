//! Taking the other computers' recovery key from Sign-ins & keys, in a
//! window whose calls to the vault are recorded instead of sent and
//! answered with the vault's pinned samples (`fixtures/recovery-import-
//! desktop-v1`), whose system file chooser is answered by the test, and
//! whose system passkey window is the scripted one.

use std::cell::RefCell;
use std::path::PathBuf;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::key_import::{self as rules, Open, Step, words};
use alfonso_core::sign_ins::recovery::words as key_words;
use rune::{FileDialogKind, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

use super::driver::{Answer, receive};
use super::*;
use crate::dialog::recovery_import::{
    ANOTHER, CONTINUE, DONE, FILE, NOTICE, PASSWORD, SOURCE, WORD, opened_in,
};
use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::system_passkey::{CREDENTIAL_ID, Script, Scripted, System};
use crate::ui::secret_words::field_key;

macro_rules! import_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/recovery-import-desktop-v1/",
            $name
        ))
    };
}

mod disconnect;
mod stale;

const DIFFERS: &str = include_str!(
    "../../../../fixtures/recovery-status-desktop-v1/status.this-computer-differs.json"
);
const NO_KEY: &str =
    include_str!("../../../../fixtures/recovery-status-desktop-v1/status.no-key.json");
const VECTORS: &str = include_str!("../../../../fixtures/recovery-passkey-file-v1/vectors.json");

/// The key every import sample takes.
const KEY_ID: &str = "98eb754175c8f03265af4994858466a0";

thread_local! {
    static CALLS: RefCell<Vec<(Value, String, Purpose)>> = const { RefCell::new(Vec::new()) };
}

/// Records a call with its body as sent, byte for byte.
fn record(_: &mut App, call: Call, purpose: Purpose, _: &mut Tx) {
    let body = match call {
        Call::Vault((_, _, body)) => String::from_utf8(body).unwrap(),
        Call::Secret((_, _, body)) => String::from_utf8(body.as_ref().to_vec()).unwrap(),
        Call::Restart => panic!("taking a key never restarts the vault"),
    };
    let message = serde_json::from_str(&body).unwrap();
    CALLS.with_borrow_mut(|calls| calls.push((message, body, purpose)));
}

fn take() -> Vec<(Value, String, Purpose)> {
    CALLS.with_borrow_mut(std::mem::take)
}

/// The status sample `body` with the other computers agreeing on the
/// samples' key, edited in memory.
fn with_fleet_key(body: &str) -> Vec<u8> {
    let mut body: Value = serde_json::from_str(body).unwrap();
    body["result"]["fleet_recovery_key_id"] = KEY_ID.into();
    serde_json::to_vec(&body).unwrap()
}

/// This computer keeps another key than its other computers'.
fn differs() -> Vec<u8> {
    with_fleet_key(DIFFERS)
}

/// A computer with no key yet; its other computers keep one.
fn joining() -> Vec<u8> {
    with_fleet_key(NO_KEY)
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
/// the same control is a press of its own; nothing should go meanwhile.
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

fn press(rt: &mut Runtime<App>, control: &str) {
    wait(rt, control, |rt| rect_of(rt, control).is_some());
    click(rt, rect_of(rt, control).unwrap());
}

fn window_id(rt: &Runtime<App>) -> crate::state::WindowId {
    rt.state.windows.first_id()
}

fn step(rt: &Runtime<App>) -> Option<Step> {
    match rt.state.windows.first().dialog.as_ref()? {
        crate::dialog::Dialog::RecoveryImport(opened) => Some(opened.step.clone()),
        _ => None,
    }
}

fn typed(rt: &Runtime<App>) -> usize {
    opened_in(&rt.state, window_id(rt)).map_or(0, |opened| opened.words.typed())
}

/// Answers the one call that is waiting with `reply`, after checking that
/// it was `method`; returns what was sent, as sent.
fn answer(rt: &mut Runtime<App>, method: &str, reply: &[u8]) -> String {
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one call is waiting, got {calls:?}");
    let (message, body, purpose) = calls.pop().unwrap();
    assert_eq!(message["method"], method);
    let reply = reply.to_vec();
    rt.update(move |s, tx| receive(s, purpose, Answer::Vault(Ok(reply)), tx));
    rt.frame(0.);
    body
}

/// Sign-ins & keys at the reference size with the system passkey `system`,
/// its calls recorded, its first read of the key's state answered with
/// `status`.
fn place(status: &[u8], system: System) -> Runtime<App> {
    take();
    let mut rt = window_of((1728., 1080.));
    rt.update(move |s, _| {
        s.show_view_keyed(super::super::TITLE);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        let page = &mut s.panes.sign_ins.recovery;
        page.driver.run = Some(record);
        page.passkey = system;
    });
    wait(&mut rt, "the page reads the key's state", |_| {
        CALLS.with_borrow(|calls| !calls.is_empty())
    });
    answer(&mut rt, "recovery.status", status);
    wait(&mut rt, "the recovery key strip is drawn", |rt| {
        rect_of(rt, STRIP).is_some()
    });
    crate::gate::take_authorized();
    rt
}

/// The strip's "Use their key…" opens the dialog's first step, sending
/// nothing.
fn open_from_strip(rt: &mut Runtime<App>, joining: bool) {
    assert!(shows(rt, key_words::IMPORT_ACTION));
    press(rt, STRIP_ACTION);
    let first = if joining {
        words::CHOOSE_NEW_BODY
    } else {
        words::CHOOSE_BODY
    };
    wait(rt, "the dialog opens on its first step", |rt| {
        shows(rt, first)
    });
    assert_eq!(shows(rt, words::OLD_WORDS), !joining);
    assert!(take().is_empty(), "opening the dialog sends nothing");
}

/// Picks the card for `source` and presses Continue: nothing is sent, and
/// the gate authorises nothing.
fn choose(rt: &mut Runtime<App>, source: &str) {
    press(rt, &format!("{SOURCE}-{source}"));
    idle(rt);
    press(rt, CONTINUE);
    idle(rt);
    assert!(take().is_empty(), "choosing sends nothing");
    assert!(crate::gate::take_authorized().is_empty());
}

/// Types `text` into the field `key`.
fn type_in(rt: &mut Runtime<App>, key: &str, text: &str) {
    let key = key.to_owned();
    rt.update(move |_, tx| tx.focus(key, false));
    settle(rt, 2);
    rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// The words a sample request sends.
fn sample_words(request: &str) -> String {
    let request: Value = serde_json::from_str(request).unwrap();
    request["params"]["words"].as_str().unwrap().to_owned()
}

/// The words step, from the strip, with the sample's words pasted into the
/// first field.
fn words_given(rt: &mut Runtime<App>, joining: bool, request: &str) {
    open_from_strip(rt, joining);
    choose(rt, "words");
    wait(rt, "the word fields", |rt| {
        rect_of(rt, &field_key(WORD, 23)).is_some()
    });
    assert!(shows(rt, words::WORDS_BODY));
    type_in(rt, &field_key(WORD, 0), &sample_words(request));
    assert_eq!(
        typed(rt),
        sample_words(request).split(' ').count(),
        "every word is in the fields"
    );
}

/// Continue on the second step: the gate lets it through once, for the
/// import of the other computers' key, and one import goes, which is
/// returned as sent with what it is for.
fn import_once(rt: &mut Runtime<App>) -> (String, Purpose) {
    press(rt, CONTINUE);
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::operation(KEY_ID)],
        "Continue's press authorised exactly the import"
    );
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one import goes per press, got {calls:?}");
    let (message, body, purpose) = calls.pop().unwrap();
    assert_eq!(message["method"], "recovery.key_import");
    assert!(
        matches!(purpose, Purpose::Import(window, _) if window == window_id(rt)),
        "the import is for the dialog's window, got {purpose:?}"
    );
    (body, purpose)
}

fn land(rt: &mut Runtime<App>, purpose: Purpose, reply: &str) {
    let bytes = reply.as_bytes().to_vec();
    rt.update(move |s, tx| receive(s, purpose, Answer::Vault(Ok(bytes)), tx));
    rt.frame(0.);
}

/// The first step reached Done: the vault keeps the other computers' key,
/// the strip reads it from the answer, and nothing else goes.
fn done(rt: &mut Runtime<App>, joining: bool) {
    wait(rt, "the key is taken", |rt| shows(rt, words::DONE_TITLE));
    assert!(shows(rt, words::DONE_BODY));
    assert_eq!(shows(rt, words::DONE_OLD_WORDS), !joining);
    assert_eq!(typed(rt), 0, "the words are wiped once the key is taken");
    let status = rt.state.panes.sign_ins.recovery.known.status.clone();
    assert_eq!(
        status.and_then(|status| status.recovery_key_id).as_deref(),
        Some(KEY_ID),
        "the strip reads the answer"
    );
    assert!(take().is_empty(), "a taken key needs no other call");
    idle(rt);
    press(rt, DONE);
    wait(rt, "Done closes the dialog", |rt| step(rt).is_none());
    assert!(
        !shows(rt, key_words::IMPORT_ACTION),
        "the strip offers it no more"
    );
}

/// Unpadded base64url, decoded; the app has no base64 crate of its own.
fn b64url(text: &str) -> Vec<u8> {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bits = 0u32;
    let mut held = 0;
    let mut out = Vec::new();
    for letter in text.bytes() {
        let value = LETTERS.iter().position(|&l| l == letter).unwrap() as u32;
        bits = bits << 6 | value;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    out
}

/// A folder of its own for one test's files.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("alfonso-import-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// Answers the system's file chooser with a file named `name` holding
/// `bytes`.
fn pick_file(rt: &mut Runtime<App>, test: &str, name: &str, bytes: &[u8]) {
    let (kind, _) = rt.file_dialog().expect("the file chooser opens");
    assert_eq!(kind, FileDialogKind::Open);
    let path = folder(test).join(name);
    std::fs::write(&path, bytes).unwrap();
    rt.resolve_file_dialog(Some(path)).unwrap();
    wait(rt, "the chosen file is shown", |rt| shows(rt, name));
    assert!(rect_of(rt, FILE).is_some());
}

fn vector_file() -> Vec<u8> {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    hex::decode(vectors["outputs"]["file_hex"].as_str().unwrap()).unwrap()
}

fn ready(rt: &Runtime<App>) -> bool {
    step(rt).is_some_and(|step| step.ready())
}

#[test]
fn import_strip_offers_the_other_computers_key() {
    let rt = place(&differs(), System::none());
    assert!(shows(&rt, key_words::FLEET_DIFFERS_STATUS));
    assert!(shows(&rt, key_words::FLEET_DIFFERS_LINE));
    assert!(shows(&rt, key_words::IMPORT_ACTION));
    let rt = place(&joining(), System::none());
    assert!(shows(&rt, key_words::NONE_STATUS));
    assert!(shows(&rt, key_words::JOINING_LINE));
    assert!(shows(&rt, key_words::IMPORT_ACTION));
}

#[test]
fn import_choose_step_offers_a_passkey_file_only_with_a_system_passkey() {
    for (system, cards) in [
        (System::none(), 2),
        (System::scripted(Scripted::new([])), 3),
    ] {
        let mut rt = place(&differs(), system);
        open_from_strip(&mut rt, false);
        let shown = ["words", "passkey", "password"]
            .iter()
            .filter(|source| rect_of(&rt, &format!("{SOURCE}-{source}")).is_some())
            .count();
        assert_eq!(shown, cards);
        assert!(rect_of(&rt, &format!("{SOURCE}-words")).is_some());
        assert!(rect_of(&rt, &format!("{SOURCE}-password")).is_some());
    }
}

#[test]
fn import_words_on_a_joining_computer_finish_with_one_sentence() {
    let mut rt = place(&joining(), System::none());
    words_given(&mut rt, true, import_sample!("words-joining.request.json"));
    idle(&mut rt);
    let (body, purpose) = import_once(&mut rt);
    assert_eq!(body, import_sample!("words-joining.request.json"));
    assert_eq!(typed(&rt), 24, "the words stay while the vault answers");
    wait(&mut rt, "this computer's check runs", |rt| {
        shows(rt, key_words::CHECKING)
    });
    assert!(!ready(&rt), "Continue waits");
    land(&mut rt, purpose, import_sample!("words-joining.reply.json"));
    done(&mut rt, true);
}

#[test]
fn import_words_replacing_a_key_finish_with_the_old_words_line() {
    let mut rt = place(&differs(), System::none());
    words_given(&mut rt, false, import_sample!("words-replace.request.json"));
    idle(&mut rt);
    let (body, purpose) = import_once(&mut rt);
    assert_eq!(body, import_sample!("words-replace.request.json"));
    land(&mut rt, purpose, import_sample!("words-replace.reply.json"));
    done(&mut rt, false);
}

/// A key already kept is answered at once by the vault, which asks no check
/// of this computer: the dialog finishes on that one answer, and the
/// computer had no old words.
#[test]
fn import_of_a_key_already_kept_finishes_on_the_one_answer() {
    let mut rt = place(&joining(), System::none());
    words_given(&mut rt, true, import_sample!("already-kept.request.json"));
    idle(&mut rt);
    let (body, purpose) = import_once(&mut rt);
    assert_eq!(body, import_sample!("already-kept.request.json"));
    land(&mut rt, purpose, import_sample!("already-kept.reply.json"));
    done(&mut rt, true);
}

#[test]
fn import_bad_words_keep_the_words_for_another_press() {
    let mut rt = place(&differs(), System::none());
    words_given(
        &mut rt,
        false,
        import_sample!("recovery_input_invalid.bad-words.request.json"),
    );
    idle(&mut rt);
    let (body, purpose) = import_once(&mut rt);
    assert_eq!(
        body,
        import_sample!("recovery_input_invalid.bad-words.request.json")
    );
    land(
        &mut rt,
        purpose,
        import_sample!("recovery_input_invalid.bad-words.reply.json"),
    );
    wait(&mut rt, "the words make no key", |rt| {
        shows(rt, words::WORDS_WRONG)
    });
    assert!(rect_of(&rt, NOTICE).is_some());
    assert_eq!(typed(&rt), 4, "the words stay, so one can be put right");
    assert!(ready(&rt));
    // The page reads the key's state again; it changed nothing.
    answer(&mut rt, "recovery.status", &differs());
    idle(&mut rt);
    assert!(take().is_empty(), "nothing goes again by itself");
}

#[test]
fn import_words_for_another_key_are_wiped() {
    let mut rt = place(&differs(), System::none());
    words_given(
        &mut rt,
        false,
        import_sample!("recovery_key_mismatch.request.json"),
    );
    idle(&mut rt);
    let (_, purpose) = import_once(&mut rt);
    land(
        &mut rt,
        purpose,
        import_sample!("recovery_key_mismatch.reply.json"),
    );
    wait(&mut rt, "the words open another key", |rt| {
        shows(rt, words::WORDS_OTHER)
    });
    assert_eq!(typed(&rt), 0, "the wrong set is wiped");
    answer(&mut rt, "recovery.status", &differs());
}

#[test]
fn import_declined_check_says_so_and_keeps_the_words() {
    let mut rt = place(&differs(), System::none());
    words_given(
        &mut rt,
        false,
        import_sample!("approval_declined.request.json"),
    );
    idle(&mut rt);
    let (_, purpose) = import_once(&mut rt);
    land(
        &mut rt,
        purpose,
        import_sample!("approval_declined.reply.json"),
    );
    wait(&mut rt, "the check was cancelled", |rt| {
        shows(rt, key_words::DECLINED)
    });
    assert_eq!(typed(&rt), 24);
    assert!(ready(&rt), "a fresh press may try again");
    answer(&mut rt, "recovery.status", &differs());
}

/// Continue's one press sends one import, and a refused try sends nothing
/// more until the person presses again.
#[test]
fn import_goes_once_per_press_and_never_again_by_itself() {
    let mut rt = place(&differs(), System::none());
    words_given(&mut rt, false, import_sample!("store_error.request.json"));
    idle(&mut rt);
    let (_, purpose) = import_once(&mut rt);
    idle(&mut rt);
    assert!(
        take().is_empty(),
        "nothing more goes while the vault answers"
    );
    land(&mut rt, purpose, import_sample!("store_error.reply.json"));
    wait(&mut rt, "the vault couldn't save it", |rt| {
        shows(rt, key_words::STORE_ERROR)
    });
    answer(&mut rt, "recovery.status", &differs());
    idle(&mut rt);
    assert!(
        take().is_empty(),
        "a refused try isn't sent again by itself"
    );
    let (body, _) = import_once(&mut rt);
    assert_eq!(body, import_sample!("store_error.request.json"));
}

#[test]
fn import_with_too_few_words_lets_the_vault_say_they_make_no_key() {
    let mut rt = place(&differs(), System::none());
    open_from_strip(&mut rt, false);
    choose(&mut rt, "words");
    type_in(&mut rt, &field_key(WORD, 0), "abandon amount liar");
    idle(&mut rt);
    let (body, purpose) = import_once(&mut rt);
    let sent: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(sent["params"]["words"], "abandon amount liar");
    land(
        &mut rt,
        purpose,
        import_sample!("recovery_input_invalid.bad-words.reply.json"),
    );
    wait(&mut rt, "the words make no key", |rt| {
        shows(rt, words::WORDS_WRONG)
    });
    answer(&mut rt, "recovery.status", &differs());
}

/// A word that isn't in the word list is marked once the person has moved
/// on from it, never while it is still being typed.
#[test]
fn import_word_not_in_the_list_is_marked_after_it_is_typed() {
    let mut rt = place(&differs(), System::none());
    open_from_strip(&mut rt, false);
    choose(&mut rt, "words");
    let danger = rt.state.palette.danger;
    let marked = |rt: &Runtime<App>, at: usize| {
        let [x, y, w, h] = rect_of(rt, &field_key(WORD, at)).unwrap();
        rt.elements().iter().any(|e| {
            let [ex, ey, ew, eh] = e.rect;
            !e.exiting
                && e.border_color == Some(danger)
                && ex <= x
                && ey <= y
                && ex + ew >= x + w
                && ey + eh >= y + h
        })
    };
    type_in(&mut rt, &field_key(WORD, 0), "adjst");
    assert!(!marked(&rt, 0), "still being typed");
    type_in(&mut rt, &field_key(WORD, 1), "amount");
    wait(&mut rt, "the first word is marked", |rt| marked(rt, 0));
    assert!(!marked(&rt, 1));
    type_in(&mut rt, &field_key(WORD, 2), "abandn ");
    wait(&mut rt, "a word followed by a space is judged", |rt| {
        marked(rt, 2)
    });
    assert!(take().is_empty(), "marking sends nothing");
}

#[test]
fn import_password_file_not_a_recovery_file_waits_for_another() {
    let mut rt = place(&differs(), System::none());
    open_from_strip(&mut rt, false);
    choose(&mut rt, "password");
    let request: Value = serde_json::from_str(import_sample!(
        "recovery_file_invalid.not-a-recovery-file.request.json"
    ))
    .unwrap();
    let params = &request["params"];
    let bytes = b64url(params["password_file_b64url"].as_str().unwrap());
    pick_file(&mut rt, "not-a-file", "notes.txt", &bytes);
    assert!(shows(&rt, words::PASSWORD_BODY));
    assert!(shows(&rt, &words::password_file_line(bytes.len())));
    type_in(&mut rt, PASSWORD, params["password"].as_str().unwrap());
    idle(&mut rt);
    let (body, purpose) = import_once(&mut rt);
    assert_eq!(
        body,
        import_sample!("recovery_file_invalid.not-a-recovery-file.request.json")
    );
    land(
        &mut rt,
        purpose,
        import_sample!("recovery_file_invalid.not-a-recovery-file.reply.json"),
    );
    wait(&mut rt, "it isn't a recovery file", |rt| {
        shows(rt, words::NOT_A_FILE)
    });
    assert!(!ready(&rt), "Continue waits for another file");
    assert!(
        opened_in(&rt.state, window_id(&rt)).is_some_and(|opened| opened.password.text.is_empty()),
        "the password is wiped"
    );
    answer(&mut rt, "recovery.status", &differs());
    idle(&mut rt);
    press(&mut rt, CONTINUE);
    idle(&mut rt);
    assert!(take().is_empty(), "the same file can't go again");
    press(&mut rt, ANOTHER);
    assert!(rt.file_dialog().is_some(), "Choose another file… opens it");
}

#[test]
fn import_password_file_sends_the_samples_file_and_password() {
    let mut rt = place(&differs(), System::none());
    open_from_strip(&mut rt, false);
    choose(&mut rt, "password");
    let request: Value =
        serde_json::from_str(import_sample!("password-file.request.json")).unwrap();
    let params = &request["params"];
    let bytes = b64url(params["password_file_b64url"].as_str().unwrap());
    pick_file(
        &mut rt,
        "password",
        "cortexkit-recovery-98eb7541.ckrec",
        &bytes,
    );
    type_in(&mut rt, PASSWORD, params["password"].as_str().unwrap());
    idle(&mut rt);
    let (body, purpose) = import_once(&mut rt);
    assert_eq!(body, import_sample!("password-file.request.json"));
    land(&mut rt, purpose, import_sample!("password-file.reply.json"));
    done(&mut rt, false);
}

#[test]
fn import_passkey_file_opens_with_its_passkey_and_sends_its_answer() {
    let window = Scripted::new([Script::Hold]);
    let mut rt = place(&differs(), System::scripted(window.clone()));
    open_from_strip(&mut rt, false);
    choose(&mut rt, "passkey");
    let name = "cortexkit-recovery-98eb7541-a03e290b.ckrec";
    pick_file(&mut rt, "passkey", name, &vector_file());
    assert!(shows(&rt, words::PASSKEY_BODY));
    assert!(shows(
        &rt,
        "About 200 bytes · opened by the passkey “CortexKit recovery 98eb7541”"
    ));
    idle(&mut rt);
    press(&mut rt, CONTINUE);
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::operation(KEY_ID)],
        "Continue's press authorised opening the file and the import"
    );
    wait(&mut rt, "the system's passkey window is open", |rt| {
        shows(rt, words::IN_PASSKEY_WINDOW)
    });
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    assert_eq!(
        window.opens(),
        [Open {
            rp_id: "recovery.cortexkit.io",
            credential_id: CREDENTIAL_ID.to_vec(),
            prf_input: hex::decode(vectors["inputs"]["prf_input_hex"].as_str().unwrap()).unwrap(),
        }]
    );
    assert!(window.asks().is_empty(), "no passkey is made");
    idle(&mut rt);
    assert!(take().is_empty(), "nothing goes while the window is open");

    assert!(window.release(Script::Made));
    rt.update(|s, tx| {
        super::poll(s, true, tx);
    });
    rt.frame(0.);
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one import goes, got {calls:?}");
    let (_, body, purpose) = calls.pop().unwrap();
    assert_eq!(body, import_sample!("passkey-file.request.json"));
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the import spends no press of its own"
    );
    wait(&mut rt, "this computer's check runs", |rt| {
        shows(rt, key_words::CHECKING)
    });
    land(&mut rt, purpose, import_sample!("passkey-file.reply.json"));
    done(&mut rt, false);
}

#[test]
fn import_passkey_window_cancelled_changes_nothing_until_a_fresh_press() {
    let window = Scripted::new([Script::Cancelled]);
    let mut rt = place(&differs(), System::scripted(window.clone()));
    open_from_strip(&mut rt, false);
    choose(&mut rt, "passkey");
    pick_file(&mut rt, "cancelled", "file.ckrec", &vector_file());
    idle(&mut rt);
    press(&mut rt, CONTINUE);
    assert_eq!(crate::gate::take_authorized(), [rules::operation(KEY_ID)]);
    rt.update(|s, tx| {
        super::poll(s, true, tx);
    });
    rt.frame(0.);
    wait(&mut rt, "nothing changed", |rt| {
        shows(rt, words::PASSKEY_CANCELLED)
    });
    assert_eq!(words::PASSKEY_CANCELLED, "Nothing changed.");
    idle(&mut rt);
    assert!(take().is_empty(), "no import goes");
    assert_eq!(window.opens().len(), 1);
    assert!(ready(&rt), "the file stays for a fresh press");
    idle(&mut rt);
    press(&mut rt, CONTINUE);
    assert_eq!(crate::gate::take_authorized(), [rules::operation(KEY_ID)]);
    assert_eq!(
        window.opens().len(),
        2,
        "a fresh press opens the window again"
    );
}

#[test]
fn import_passkey_file_that_isnt_a_recovery_file_sends_nothing() {
    let window = Scripted::new([Script::Made]);
    let mut rt = place(&differs(), System::scripted(window.clone()));
    open_from_strip(&mut rt, false);
    choose(&mut rt, "passkey");
    let notes = b"Shopping: milk, eggs, bread.\n";
    pick_file(&mut rt, "notfile", "notes.ckrec", notes);
    assert!(shows(&rt, words::NOT_A_FILE));
    assert!(shows(&rt, "About 100 bytes"), "only its size is known");
    assert!(!ready(&rt), "Continue waits for another file");
    idle(&mut rt);
    press(&mut rt, CONTINUE);
    idle(&mut rt);
    assert!(take().is_empty());
    assert!(window.opens().is_empty(), "the passkey window isn't opened");
}

#[test]
fn import_in_a_window_that_only_looks_sends_and_chooses_nothing() {
    let mut rt = place(&differs(), System::none());
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    words_given(&mut rt, false, import_sample!("words-replace.request.json"));
    idle(&mut rt);
    press(&mut rt, CONTINUE);
    idle(&mut rt);
    assert!(take().is_empty(), "a window that only looks sends nothing");
    let mut rt = place(&differs(), System::none());
    open_from_strip(&mut rt, false);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, &format!("{SOURCE}-password"));
    idle(&mut rt);
    press(&mut rt, CONTINUE);
    idle(&mut rt);
    assert!(rt.file_dialog().is_none(), "no chooser opens");
}
