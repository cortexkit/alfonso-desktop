//! The passkey file from Sign-ins & keys, in a window whose calls to the
//! vault are recorded instead of sent and answered with the vault's pinned
//! samples, and whose system passkey window is the scripted one.

use std::cell::RefCell;
use std::path::PathBuf;

use alfonso_core::gate::Gate;
use alfonso_core::sign_ins::passkey_file::{self as rules, Step, words};
use alfonso_core::sign_ins::recovery::words as key_words;
use rune::{FileDialogKind, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::driver::{Answer, receive};
use super::passkey::{PASSKEY_ACTION, PASSKEY_STRIP};
use super::*;
use crate::dialog::passkey_file::{CONTINUE, DONE, FILE, NOTICE, SAVE, SHOW};
use crate::screen_tests::{click, rect_of, window_of};
use crate::system_passkey::{Script, Scripted, System, scripted_answer};

mod disconnect;
mod stale;

macro_rules! passkey_sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../fixtures/recovery-passkey-desktop-v1/",
            $name
        ))
    };
}

const KEPT: &str =
    include_str!("../../../../fixtures/recovery-status-desktop-v1/status.kept-agreeing.json");
/// A kept key the person's other computers don't share, where the page
/// still shows the file strips under the key's own.
const DIFFERS: &str =
    include_str!("../../../../fixtures/recovery-status-desktop-v1/status.kept.json");
const VECTORS: &str = include_str!("../../../../fixtures/recovery-passkey-file-v1/vectors.json");
const PREPARED: &str = passkey_sample!("prepare.success.json");
const SEALED: &str = passkey_sample!("seal.success.json");
const SEAL_REQUEST: &str = passkey_sample!("seal.request.json");
/// When the prepare sample comes back, by this computer's clock: ten
/// minutes before its deadline.
const NOW: i64 = 1_800_000_000_000;

thread_local! {
    static CALLS: RefCell<Vec<(Value, Purpose)>> = const { RefCell::new(Vec::new()) };
}

fn record(_: &mut App, call: Call, purpose: Purpose, _: &mut Tx) {
    let body = match call {
        Call::Vault((_, _, body)) => serde_json::from_slice(&body).unwrap(),
        Call::Secret((_, _, body)) => serde_json::from_slice(body.as_ref()).unwrap(),
        Call::Restart => panic!("a passkey file never restarts the vault"),
    };
    CALLS.with_borrow_mut(|calls| calls.push((body, purpose)));
}

fn take() -> Vec<(Value, Purpose)> {
    CALLS.with_borrow_mut(std::mem::take)
}

/// The kept sample with the passkey file members put in as given; `None`
/// leaves one out, as a vault from before passkey files does.
fn status(made: Option<Value>, older: Option<bool>) -> Vec<u8> {
    status_from(KEPT, made, older)
}

/// The status sample `base` with the passkey file members put in as
/// [`status`] puts them.
fn status_from(base: &str, made: Option<Value>, older: Option<bool>) -> Vec<u8> {
    let mut body: Value = serde_json::from_str(base).unwrap();
    let result = body["result"].as_object_mut().unwrap();
    match made {
        Some(made) => {
            result.insert("passkey_file_made_at_ms".into(), made);
        }
        None => {
            result.remove("passkey_file_made_at_ms");
        }
    }
    match older {
        Some(older) => {
            result.insert("passkey_file_older_key".into(), older.into());
        }
        None => {
            result.remove("passkey_file_older_key");
        }
    }
    serde_json::to_vec(&body).unwrap()
}

fn none_yet() -> Vec<u8> {
    status(Some(Value::Null), Some(false))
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

fn passkey_strip_shows(rt: &Runtime<App>, words: &str) -> bool {
    let elements = rt.elements();
    let Some(strip) = elements
        .iter()
        .find(|el| el.key.as_deref() == Some(PASSKEY_STRIP) && !el.exiting)
    else {
        return false;
    };
    elements.iter().any(|el| {
        !el.exiting && el.path.starts_with(&strip.path) && el.text.as_deref() == Some(words)
    })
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
        crate::dialog::Dialog::PasskeyFile(opened) => Some(opened.step.clone()),
        _ => None,
    }
}

/// Answers the one call that is waiting with `reply`, after checking that
/// it was `method`; returns what was sent.
fn answer(rt: &mut Runtime<App>, method: &str, reply: Result<Vec<u8>, CallError>) -> Value {
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one call is waiting, got {calls:?}");
    let (message, purpose) = calls.pop().unwrap();
    assert_eq!(message["method"], method);
    rt.update(move |s, tx| receive(s, purpose, Answer::Vault(reply), tx));
    rt.frame(0.);
    message
}

/// Takes what the system's passkey window answered, as the page's poll does.
fn take_answers(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        super::poll(s, true, tx);
    });
    rt.frame(0.);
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
        page.driver.test_now = Some(NOW);
        page.passkey = system;
    });
    wait(&mut rt, "the page reads the key's state", |_| {
        CALLS.with_borrow(|calls| !calls.is_empty())
    });
    answer(&mut rt, "recovery.status", Ok(status.to_vec()));
    wait(&mut rt, "the recovery key strip is drawn", |rt| {
        rect_of(rt, STRIP).is_some()
    });
    crate::gate::take_authorized();
    rt
}

/// Opens the passkey file dialog as the person does: from the Passkey file
/// strip where the page shows one, and otherwise, for a plainly kept key,
/// from Manage's Make a copy… and the choice of a passkey file. Nothing is
/// sent or authorised on the way.
fn open_dialog(rt: &mut Runtime<App>) {
    if rect_of(rt, PASSKEY_ACTION).is_some() {
        press(rt, PASSKEY_ACTION);
    } else {
        press(rt, STRIP_ACTION);
        press(rt, crate::dialog::recovery_manage::COPY);
        press(rt, crate::dialog::recovery_choice::PASSKEY);
        press(rt, crate::dialog::recovery_key::CONTINUE);
    }
    wait(rt, "the dialog opens on its first step", |rt| {
        shows(rt, words::INTRO[0])
    });
    assert!(take().is_empty(), "opening the dialog sends nothing");
    assert!(
        crate::gate::take_authorized().is_empty(),
        "opening the dialog authorises nothing"
    );
}

/// Opens the dialog and presses Continue: the vault is asked to prepare,
/// once, with exactly the press's operation.
fn continue_from_strip(rt: &mut Runtime<App>) {
    open_dialog(rt);
    press(rt, CONTINUE);
    assert_eq!(
        crate::gate::take_authorized(),
        [rules::operation()],
        "Continue's press authorised exactly the prepare and its seal"
    );
}

/// Continue, with the prepare answered by the pinned sample: the passkey
/// window is asked.
fn prepared(rt: &mut Runtime<App>) {
    continue_from_strip(rt);
    let message = answer(rt, "recovery.passkey_prepare", Ok(PREPARED.into()));
    assert_eq!(message["params"], json!({}));
}

/// The seal that went, checked against the vault's sample byte for byte.
fn seal_sent(rt: &mut Runtime<App>) -> Purpose {
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one seal goes, got {calls:?}");
    let (message, purpose) = calls.pop().unwrap();
    let sample: Value = serde_json::from_str(SEAL_REQUEST).unwrap();
    assert_eq!(message, sample, "the seal is the vault's sample");
    assert!(
        matches!(purpose, Purpose::PasskeySeal(window, _) if window == window_id(rt)),
        "the seal is for the dialog's window, got {purpose:?}"
    );
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the seal spends no press of its own"
    );
    purpose
}

fn land(rt: &mut Runtime<App>, purpose: Purpose, reply: &str) {
    let bytes = reply.as_bytes().to_vec();
    rt.update(move |s, tx| receive(s, purpose, Answer::Vault(Ok(bytes)), tx));
    rt.frame(0.);
}

/// A folder of its own for one test's saved files.
fn folder(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("alfonso-passkey-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn vector_file() -> Vec<u8> {
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    hex::decode(vectors["outputs"]["file_hex"].as_str().unwrap()).unwrap()
}

/// While the person's other computers keep another key, the key isn't
/// plainly kept and the Passkey file strip stands under the key's own. A
/// plainly kept key's files are in Manage instead.
#[test]
fn passkey_strip_reads_none_yet_made_and_an_older_vault() {
    let system = || System::scripted(Scripted::new([]));
    let differing = |made, older| status_from(DIFFERS, made, older);
    {
        let rt = place(&none_yet(), system());
        assert!(
            rect_of(&rt, PASSKEY_STRIP).is_none(),
            "a plainly kept key has no file strip"
        );
        assert!(!shows(&rt, "Make a passkey file…"));
        assert!(shows(&rt, key_words::MANAGE_ACTION));
    }
    {
        let rt = place(&differing(Some(Value::Null), Some(false)), system());
        assert!(rect_of(&rt, PASSKEY_STRIP).is_some());
        assert!(passkey_strip_shows(&rt, "None for this key yet"));
        assert!(shows(&rt, words::LINE));
        assert!(shows(&rt, "Make a passkey file…"));
    }
    {
        let made = place(&differing(Some(NOW.into()), Some(false)), system());
        assert!(
            made.elements()
                .iter()
                .any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with("Made "))),
            "the strip says when the newest file was made"
        );
        assert!(shows(&made, words::MADE_LINE));
        assert!(shows(&made, "Make another…"));
    }
    {
        let older_vault = place(&differing(None, None), system());
        assert!(rect_of(&older_vault, PASSKEY_STRIP).is_some());
        assert!(
            !passkey_strip_shows(&older_vault, "None for this key yet"),
            "a vault that doesn't say gets no claim"
        );
        assert!(shows(&older_vault, words::LINE));
        assert!(shows(&older_vault, "Make a passkey file…"));
    }
    let older_key = place(&differing(Some(Value::Null), Some(true)), system());
    assert!(passkey_strip_shows(&older_key, "None for this key yet"));
    assert!(shows(&older_key, words::OLDER_LINE));
}

/// The vault's made-file sample, a plainly kept key, has the compact row
/// say to keep the passkey file safe, and Manage lists the file with the
/// day it was made in the person's time zone.
#[test]
fn passkey_made_file_sample_is_listed_in_manage_with_its_day() {
    const MADE: &str = include_str!(
        "../../../../fixtures/recovery-status-desktop-v1/status.passkey-file-made.json"
    );
    let mut rt = place(MADE.as_bytes(), System::scripted(Scripted::new([])));
    assert!(rect_of(&rt, PASSKEY_STRIP).is_none());
    assert!(shows(&rt, key_words::PASSKEY_FILE_LINE));
    press(&mut rt, STRIP_ACTION);
    wait(&mut rt, "Manage opens", |rt| {
        rect_of(rt, crate::dialog::recovery_manage::FILES).is_some()
    });
    assert!(shows(&rt, key_words::PASSKEY_FILE));
    assert!(!shows(&rt, key_words::PASSWORD_FILE), "none is claimed");
    assert!(
        rt.elements().iter().any(|e| !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.starts_with("Made "))),
        "the made-file sample draws Made with its day"
    );
    assert!(take().is_empty(), "Manage sends nothing");
}

#[test]
fn passkey_strip_is_not_shown_without_a_system_passkey_as_on_linux() {
    let rt = place(
        &status_from(DIFFERS, Some(Value::Null), Some(false)),
        System::none(),
    );
    assert!(
        rect_of(&rt, STRIP).is_some(),
        "the recovery key's strip shows"
    );
    assert!(
        rect_of(&rt, super::PASSWORD_STRIP).is_some(),
        "the password file's strip shows"
    );
    assert!(rect_of(&rt, PASSKEY_STRIP).is_none());
    assert!(!shows(&rt, words::TITLE));
}

#[test]
fn passkey_file_is_made_sealed_saved_and_shown_in_its_folder() {
    let window = Scripted::new([Script::Hold]);
    let mut rt = place(&none_yet(), System::scripted(window.clone()));
    prepared(&mut rt);
    wait(&mut rt, "the system's passkey window is open", |rt| {
        shows(rt, words::IN_PASSKEY_WINDOW)
    });
    let asks = window.asks();
    assert_eq!(asks.len(), 1, "one passkey is asked for");
    assert_eq!(asks[0].rp_id, "recovery.cortexkit.io");
    assert_eq!(asks[0].name, "CortexKit recovery 98eb7541");
    let vectors: Value = serde_json::from_str(VECTORS).unwrap();
    assert_eq!(
        hex::encode(&asks[0].prf_input),
        vectors["inputs"]["prf_input_hex"].as_str().unwrap()
    );
    idle(&mut rt);
    assert!(take().is_empty(), "nothing goes while the window is open");

    assert!(window.release(Script::Made));
    take_answers(&mut rt);
    let purpose = seal_sent(&mut rt);
    wait(&mut rt, "this computer's check runs", |rt| {
        shows(rt, words::CHECKING)
    });
    land(&mut rt, purpose, SEALED);
    let name = "cortexkit-recovery-98eb7541-a03e290b.ckrec";
    wait(&mut rt, "the file waits to be saved", |rt| {
        shows(rt, words::SAVE_TITLE) && shows(rt, name)
    });
    assert!(rect_of(&rt, FILE).is_some());
    assert!(shows(
        &rt,
        "About 200 bytes · opened by the passkey “CortexKit recovery 98eb7541”"
    ));
    // The vault records the file it made; the page reads its state again.
    answer(
        &mut rt,
        "recovery.status",
        Ok(status(Some(NOW.into()), Some(false))),
    );

    press(&mut rt, SAVE);
    let (kind, options) = rt.file_dialog().expect("the save window opens");
    assert_eq!(kind, FileDialogKind::Save);
    assert_eq!(options.file_name.as_deref(), Some(name));
    let folder = folder("saved");
    let chosen = "Spare copy – July.ckrec";
    let path = folder.join(chosen);
    // An earlier file of that name is replaced whole, never emptied first: a
    // second name for it still reads as it did.
    let earlier = folder.join("earlier");
    std::fs::write(&path, b"the earlier key").unwrap();
    std::fs::hard_link(&path, &earlier).unwrap();
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    wait(&mut rt, "the file is saved", |rt| {
        shows(rt, words::SAVED_TITLE)
    });
    assert_eq!(std::fs::read(&path).unwrap(), vector_file());
    assert_eq!(std::fs::read(&earlier).unwrap(), b"the earlier key");
    assert!(shows(&rt, chosen), "the saved file shows its chosen name");
    assert!(!shows(&rt, name), "the suggested name was replaced");
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    let place = rules::folder_words(
        &folder.to_string_lossy(),
        home.as_deref(),
        std::path::MAIN_SEPARATOR,
    );
    assert!(shows(&rt, &words::saved_in(&place)));
    assert!(shows(&rt, words::RECOVER));
    assert!(words::RECOVER.contains("you’ll also need a vault backup"));
    assert!(!words::RECOVER.contains("ck auth recover"));

    press(&mut rt, SHOW);
    assert_eq!(
        rt.state.panes.sign_ins.recovery.driver.revealed,
        std::slice::from_ref(&path)
    );
    assert!(take().is_empty(), "showing and saving send nothing");
    press(&mut rt, DONE);
    wait(&mut rt, "Done closes the dialog", |rt| step(rt).is_none());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn passkey_seal_goes_once_and_never_again_without_a_new_continue() {
    let window = Scripted::new([Script::Made]);
    let mut rt = place(&none_yet(), System::scripted(window.clone()));
    prepared(&mut rt);
    take_answers(&mut rt);
    let purpose = seal_sent(&mut rt);
    let again = |rt: &mut Runtime<App>| {
        let window = window_id(rt);
        rt.update(move |s, tx| {
            // A second answer for the press the dialog still waits on.
            let attempt = crate::dialog::passkey_file::opened_mut(s, window)
                .unwrap()
                .attempt;
            receive(
                s,
                Purpose::Passkey(window, attempt),
                Answer::Passkey(scripted_answer(Script::Made)),
                tx,
            );
        });
        rt.frame(0.);
    };
    again(&mut rt);
    assert!(take().is_empty(), "a second passkey answer sends no seal");
    land(
        &mut rt,
        purpose,
        passkey_sample!("seal.approval_declined.json"),
    );
    wait(&mut rt, "the declined check is said", |rt| {
        shows(rt, "You didn’t confirm. No file was made.")
    });
    answer(&mut rt, "recovery.status", Ok(none_yet()));
    again(&mut rt);
    idle(&mut rt);
    assert!(
        take().is_empty(),
        "after a declined seal nothing goes by itself"
    );
    assert_eq!(window.asks().len(), 1, "and no passkey is asked for");
    press(&mut rt, CONTINUE);
    assert_eq!(crate::gate::take_authorized(), [rules::operation()]);
    let message = answer(&mut rt, "recovery.passkey_prepare", Ok(PREPARED.into()));
    assert_eq!(message["params"], json!({}), "Continue prepares afresh");
}

/// Continue, the prepare sample, and then the scripted window's `script`.
fn after_passkey_window(script: Script) -> Runtime<App> {
    let mut rt = place(&none_yet(), System::scripted(Scripted::new([script])));
    prepared(&mut rt);
    take_answers(&mut rt);
    rt
}

#[test]
fn passkey_window_answers_without_a_passkey_say_why_and_send_no_seal() {
    for (script, line) in [
        (Script::NoPrf, words::UNSUPPORTED),
        (Script::Cancelled, words::PASSKEY_CANCELLED),
        (Script::Failed, key_words::THIS_COPY),
    ] {
        let mut rt = after_passkey_window(script);
        wait(&mut rt, line, |rt| shows(rt, line));
        assert!(rect_of(&rt, NOTICE).is_some());
        idle(&mut rt);
        assert!(take().is_empty(), "{script:?} sends no seal");
        press(&mut rt, CONTINUE);
        assert_eq!(
            take().len(),
            1,
            "a fresh Continue prepares again after {script:?}"
        );
    }
}

#[test]
fn passkey_made_after_ten_minutes_sends_no_seal() {
    let window = Scripted::new([Script::Hold]);
    let mut rt = place(&none_yet(), System::scripted(window.clone()));
    prepared(&mut rt);
    rt.update(|s, _| {
        s.panes.sign_ins.recovery.driver.test_now = Some(NOW + rules::LIFETIME_MS);
    });
    window.release(Script::Made);
    take_answers(&mut rt);
    wait(&mut rt, "the request has expired", |rt| {
        shows(rt, words::EXPIRED)
    });
    assert!(take().is_empty(), "a late passkey sends no seal");
}

#[test]
fn passkey_shared_refusals_have_the_recovery_keys_words() {
    let route = |code: &str| {
        let mut body: Value =
            serde_json::from_str(passkey_sample!("prepare.operator_carrier_required.json"))
                .unwrap();
        body["code"] = code.into();
        Err(CallError::Module(serde_json::from_value(body).unwrap()))
    };
    for (reply, line) in [
        (
            Ok(passkey_sample!("prepare.no_recovery_key.json").into()),
            key_words::CHANGED,
        ),
        (
            Ok(passkey_sample!("prepare.recovery_change_unfinished.json").into()),
            key_words::UNFINISHED_FIRST,
        ),
        (
            Ok(passkey_sample!("prepare.recovery_key_unreadable.json").into()),
            key_words::UNREADABLE_INSTEAD,
        ),
        (route("operator_carrier_required"), key_words::THIS_COPY),
        (route("module_unavailable"), key_words::UNREACHABLE),
    ] {
        let window = Scripted::new([]);
        let mut rt = place(&none_yet(), System::scripted(window.clone()));
        continue_from_strip(&mut rt);
        answer(&mut rt, "recovery.passkey_prepare", reply);
        wait(&mut rt, line, |rt| shows(rt, line));
        assert!(window.asks().is_empty(), "no passkey is asked for");
        assert!(take().is_empty());
    }
    // The seal's refusals other than a declined check say the same.
    let mut rt = after_passkey_window(Script::Made);
    let purpose = seal_sent(&mut rt);
    land(
        &mut rt,
        purpose,
        passkey_sample!("seal.recovery_key_changed.json"),
    );
    wait(&mut rt, "the key changed", |rt| {
        shows(rt, key_words::CHANGED)
    });
}

#[test]
fn passkey_continue_on_a_system_without_passkey_code_says_this_copy_cant() {
    let mut rt = place(&none_yet(), System::unbuilt());
    assert!(
        rt.state.panes.sign_ins.recovery.passkey.offered(),
        "macOS and Windows offer it"
    );
    prepared(&mut rt);
    take_answers(&mut rt);
    wait(&mut rt, "this copy can't", |rt| {
        shows(rt, key_words::THIS_COPY)
    });
    assert!(take().is_empty(), "no seal goes");
}

#[test]
fn passkey_dialog_closed_while_the_passkey_window_is_open_seals_nothing() {
    let window = Scripted::new([Script::Hold]);
    let mut rt = place(&none_yet(), System::scripted(window.clone()));
    prepared(&mut rt);
    wait(&mut rt, "the passkey window is open", |rt| {
        shows(rt, words::IN_PASSKEY_WINDOW)
    });
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.);
    wait(&mut rt, "Escape closes the dialog", |rt| step(rt).is_none());
    window.release(Script::Made);
    take_answers(&mut rt);
    idle(&mut rt);
    assert!(take().is_empty(), "the chain ended with the dialog");
}

#[test]
fn passkey_window_that_only_looks_sends_and_saves_nothing() {
    let mut rt = place(&none_yet(), System::scripted(Scripted::new([Script::Made])));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open_dialog(&mut rt);
    press(&mut rt, CONTINUE);
    idle(&mut rt);
    assert!(take().is_empty(), "a window that only looks sends nothing");
    assert_eq!(step(&rt), Some(Step::intro()), "and its step doesn't move");

    let mut rt = after_passkey_window(Script::Made);
    let purpose = seal_sent(&mut rt);
    land(&mut rt, purpose, SEALED);
    wait(&mut rt, "the file waits to be saved", |rt| {
        shows(rt, words::SAVE_TITLE)
    });
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, SAVE);
    idle(&mut rt);
    assert!(rt.file_dialog().is_none(), "no save window opens");
}

#[test]
fn passkey_save_window_that_cannot_open_says_nothing_was_saved() {
    let mut rt = after_passkey_window(Script::Made);
    let purpose = seal_sent(&mut rt);
    land(&mut rt, purpose, SEALED);
    wait(&mut rt, "the file waits to be saved", |rt| {
        shows(rt, words::SAVE_TITLE)
    });
    // Hold a system picker open so Rune answers the save request with Err.
    rt.update(|_, tx| tx.open_folder(rune::FileDialogOptions::default(), |_: &mut App, _, _| {}));
    wait(&mut rt, "the pre-existing picker", |rt| {
        rt.file_dialog().is_some()
    });
    press(&mut rt, SAVE);
    let words = "The save window couldn’t open, so nothing was saved. Try again.";
    wait(&mut rt, "the save window failure", |rt| shows(rt, words));
    assert!(rect_of(&rt, NOTICE).is_some());
    rt.resolve_file_dialog(None).unwrap();
    idle(&mut rt);
    press(&mut rt, SAVE);
    wait(
        &mut rt,
        "the save window opens without the failure line",
        |rt| {
            rt.file_dialog()
                .is_some_and(|(kind, _)| kind == rune::FileDialogKind::Save)
                && !shows(rt, words)
        },
    );
}

#[test]
fn passkey_save_that_fails_names_the_folder_and_offers_another() {
    let mut rt = after_passkey_window(Script::Made);
    let purpose = seal_sent(&mut rt);
    land(&mut rt, purpose, SEALED);
    press(&mut rt, SAVE);
    // A folder that isn't there can't take the file.
    let missing = folder("missing").join("gone");
    rt.resolve_file_dialog(Some(missing.join("file.ckrec")))
        .unwrap();
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    let place = rules::folder_words(
        &missing.to_string_lossy(),
        home.as_deref(),
        std::path::MAIN_SEPARATOR,
    );
    wait(&mut rt, "the save failed", |rt| {
        shows(rt, &words::not_saved(&place))
    });
    assert!(rect_of(&rt, NOTICE).is_some());
    idle(&mut rt);
    press(&mut rt, SAVE);
    assert!(rt.file_dialog().is_some(), "Save… opens again");
}
