use std::path::Path;

use alfonso_core::sign_ins::passkey_file::Made;
use alfonso_core::sign_ins::recovery::words as key_words;
use alfonso_core::sign_ins::recovery_choice::{Step as ChoiceStep, Way, words};
use alfonso_core::wire::recovery::fixture_encoding::{Engine as _, URL_SAFE_NO_PAD};
use alfonso_core::wire::recovery::passkey::PrfOutput;
use rune::FileDialogKind;

use super::*;
use crate::dialog::recovery_choice::{
    AGAIN, BACK, FIRST, MAKE, PAPER, PASSKEY, PASSWORD, SAVE, SHOW_WORDS, opened,
};
use crate::system_passkey::{Script, Scripted, System};

macro_rules! file_sample {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../../fixtures/recovery-file-choice-v1.2/",
            $name
        ))
    };
}

const CREATE_PASSWORD: &[u8] = file_sample!("create-password.json");
const CREATE_PASSKEY: &[u8] = file_sample!("create-passkey.json");
const KEPT_PASSWORD: &[u8] = file_sample!("kept-password.json");
const FILE: &[u8] = file_sample!("kept-password-vector.ckrec");

struct Folder(std::path::PathBuf);

impl Folder {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "alfonso-recovery-choice-{}-{next}",
            std::process::id()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn exchanges(bytes: &[u8]) -> Vec<Value> {
    serde_json::from_slice(bytes).unwrap()
}

fn from_window(rt: &Runtime<App>) -> Option<&crate::dialog::recovery_choice::Opened> {
    opened(&rt.state, window_id(rt))
}

fn take_call(method: &str) -> (Value, Purpose) {
    CALLS.with_borrow_mut(|calls| {
        let at = calls
            .iter()
            .position(|(sent, _)| matches!(sent, Sent::Vault(body) if body["method"] == method))
            .unwrap_or_else(|| panic!("expected {method}, not in recorded calls"));
        let (Sent::Vault(body), purpose) = calls.remove(at) else {
            unreachable!()
        };
        (body, purpose)
    })
}

fn play(rt: &mut Runtime<App>, exchange: &Value, response: &Value) {
    let request = &exchange["request"];
    let (sent, purpose) = take_call(request["method"].as_str().unwrap());
    assert!(
        &sent == request,
        "request matches the pin for {}",
        request["method"]
    );
    land(
        rt,
        purpose,
        Answer::Vault(Ok(serde_json::to_vec(response).unwrap())),
    );
}

fn play_prepare(rt: &mut Runtime<App>, exchange: &Value) {
    let mut response = exchange["response"].clone();
    // The sample masks freshly generated words, so only the test substitutes
    // the public words from the existing recovery creation vector.
    response["result"]["words"] = public_words().join(" ").into();
    play(rt, exchange, &response);
    answer_status_if_asked(rt, NO_KEY);
}

fn answer_status_if_asked(rt: &mut Runtime<App>, status: &str) {
    if CALLS.with_borrow(|calls| calls.iter().any(|(_, purpose)| *purpose == Purpose::Status)) {
        let (_, purpose) = take_call("recovery.status");
        land(rt, purpose, Answer::Vault(Ok(status.as_bytes().to_vec())));
    }
}

fn choosing(rt: &mut Runtime<App>, way: &str) {
    press(rt, STRIP_ACTION);
    wait(rt, words::CHOOSE_TITLE, |rt| shows(rt, words::CHOOSE_TITLE));
    press(rt, way);
    press(rt, CONTINUE);
}

fn type_in(rt: &mut Runtime<App>, key: &'static str, text: &str) {
    wait(rt, key, |rt| rect_of(rt, key).is_some());
    rt.update(move |_, tx| tx.focus(key, false));
    rt.frame(0.);
    rt.key(KeyEvent {
        key: Key::Text(text.into()),
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn fill(rt: &mut Runtime<App>, text: &str) {
    type_in(rt, FIRST, text);
    type_in(rt, AGAIN, text);
}

fn password_of(exchange: &Value) -> &str {
    exchange["request"]["params"]["password"].as_str().unwrap()
}

fn password_step() -> Runtime<App> {
    let mut rt = place(NO_KEY);
    rt.update(|s, _| s.panes.sign_ins.recovery.passkey = System::none());
    choosing(&mut rt, PASSWORD);
    assert!(rect_of(&rt, PASSKEY).is_none());
    assert!(rect_of(&rt, PAPER).is_some());
    play_prepare(&mut rt, &exchanges(CREATE_PASSWORD)[0]);
    wait(&mut rt, words::PASSWORD_TITLE, |rt| {
        shows(rt, words::PASSWORD_TITLE)
    });
    rt
}

fn play_file(rt: &mut Runtime<App>, exchange: &Value, bytes: &[u8], status: &str) {
    let mut response = exchange["response"].clone();
    response["result"]["file_b64url"] = URL_SAFE_NO_PAD.encode(bytes).into();
    play(rt, exchange, &response);
    answer_status_if_asked(rt, status);
}

fn password_save() -> Runtime<App> {
    let mut rt = password_step();
    let fixture = exchanges(CREATE_PASSWORD);
    fill(&mut rt, password_of(&fixture[1]));
    press(&mut rt, MAKE);
    assert!(
        from_window(&rt)
            .unwrap()
            .password
            .iter()
            .all(|edit| edit.text.is_empty())
    );
    play_file(&mut rt, &fixture[1], FILE, NO_KEY);
    wait(&mut rt, words::PASSWORD_SAVE_TITLE, |rt| {
        shows(rt, words::PASSWORD_SAVE_TITLE)
    });
    rt
}

fn save_to(rt: &mut Runtime<App>, folder: &Path) -> std::path::PathBuf {
    // Two Save attempts in a row must be separate presses, not a double
    // click on the same control.
    for _ in 0..20 {
        rt.frame(1. / 30.);
    }
    press(rt, SAVE);
    let (kind, options) = rt.file_dialog().expect("Save opens the system picker");
    assert_eq!(kind, FileDialogKind::Save);
    let path = folder.join(options.file_name.as_ref().unwrap());
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    path
}

fn confirm(rt: &mut Runtime<App>, exchange: &Value, path: &Path, expected_bytes: &[u8]) {
    wait(rt, "the written file starts the confirm", |rt| {
        matches!(
            from_window(rt).map(|opened| &opened.flow.step),
            Some(ChoiceStep::Confirming { .. })
        )
    });
    assert_eq!(std::fs::read(path).unwrap(), expected_bytes);
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("Your recovery file is saved in "))
    }));
    assert!(
        !shows(rt, words::KEPT_TITLE),
        "a saved copy is not yet a kept key"
    );
    assert!(
        rt.resolve_file_dialog(Some(path.to_owned())).is_err(),
        "one answer per picker"
    );
    play(rt, exchange, &exchange["response"]);
    wait(rt, words::KEPT_TITLE, |rt| shows(rt, words::KEPT_TITLE));
    assert!(
        CALLS.with_borrow(|calls| calls.iter().all(|(_, purpose)| *purpose == Purpose::Status))
    );
}

#[test]
fn recovery_choice_password_saves_before_confirm_and_shows_held_words() {
    let mut rt = password_save();
    let fixture = exchanges(CREATE_PASSWORD);
    let folder = Folder::new();
    let path = save_to(&mut rt, folder.path());
    confirm(&mut rt, &fixture[2], &path, FILE);
    let authorizations = crate::gate::take_authorized();
    assert_eq!(authorizations.len(), 3);
    assert_eq!(authorizations[0], Way::Password.prepare_operation());
    assert_eq!(authorizations[1].kind, fixture[1]["request"]["method"]);
    assert_eq!(authorizations[2].kind, fixture[2]["request"]["method"]);
    play(&mut rt, &fixture[3], &fixture[3]["response"]);
    assert!(shows(&rt, words::kept_opens(Way::Password)));
    assert!(rect_of(&rt, GRID).is_none());
    press(&mut rt, SHOW_WORDS);
    wait(&mut rt, "the words are visible", |rt| {
        rect_of(rt, GRID).is_some()
    });
    for word in public_words() {
        assert!(shows(&rt, &word));
    }
    assert!(
        take().is_empty(),
        "the words already held need no vault check"
    );
    escape(&mut rt);
    assert!(from_window(&rt).is_none());
    assert!(!words_held(&rt));
}

fn passkey_window() -> (Runtime<App>, std::sync::Arc<Scripted>) {
    let system = Scripted::new([Script::Hold]);
    let mut rt = place(NO_KEY);
    let system_for_app = System::scripted(system.clone());
    rt.update(move |s, _| s.panes.sign_ins.recovery.passkey = system_for_app);
    choosing(&mut rt, PASSKEY);
    let fixture = exchanges(CREATE_PASSKEY);
    play_prepare(&mut rt, &fixture[0]);
    play(&mut rt, &fixture[1], &fixture[1]["response"]);
    answer_status_if_asked(&mut rt, NO_KEY);
    wait(&mut rt, "passkey window is open", |rt| {
        shows(
            rt,
            alfonso_core::sign_ins::passkey_file::words::IN_PASSKEY_WINDOW,
        )
    });
    assert_eq!(system.asks().len(), 1);
    assert_eq!(
        URL_SAFE_NO_PAD.encode(&system.asks()[0].prf_input),
        fixture[1]["response"]["result"]["prf_input_b64url"]
    );
    assert!(
        take().is_empty(),
        "nothing goes while the passkey window is open"
    );
    (rt, system)
}

#[test]
fn recovery_choice_passkey_seals_the_prepared_key_and_confirms_only_after_save() {
    let (mut rt, system) = passkey_window();
    let fixture = exchanges(CREATE_PASSKEY);
    let params = &fixture[2]["request"]["params"];
    let decode = |key| {
        URL_SAFE_NO_PAD
            .decode(params[key].as_str().unwrap())
            .unwrap()
    };
    assert!(system.release_with(Made::Made {
        credential_id: decode("credential_id_b64url"),
        prf_output: PrfOutput::new(decode("prf_output_b64url")).unwrap(),
    }));
    wait(
        &mut rt,
        "the passkey answers and the vault is asked to seal",
        |_| CALLS.with_borrow(|calls| !calls.is_empty()),
    );
    let pin = include_str!("../../../../../fixtures/recovery-passkey-desktop-v1/seal.success.json");
    let reply: Value = serde_json::from_str(pin).unwrap();
    let file = URL_SAFE_NO_PAD
        .decode(reply["result"]["file_b64url"].as_str().unwrap())
        .unwrap();
    play_file(&mut rt, &fixture[2], &file, NO_KEY);
    assert!(shows(
        &rt,
        alfonso_core::sign_ins::passkey_file::words::SAVE_TITLE
    ));
    let folder = Folder::new();
    let path = save_to(&mut rt, folder.path());
    confirm(&mut rt, &fixture[3], &path, &file);
    play(&mut rt, &fixture[4], &fixture[4]["response"]);
    assert!(shows(&rt, words::kept_opens(Way::Passkey)));
    assert_eq!(
        words::kept_opens(Way::Passkey),
        "This file holds your recovery key, not your vault. If you lose every computer, you’ll also need a vault backup. Until the desktop can restore it, keep a password file or the 24 words on paper too."
    );
    assert_eq!(
        crate::gate::take_authorized().len(),
        2,
        "Continue and Save are the only gated presses"
    );
}

fn escape(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.);
    crate::dialog::discard::let_go_if_asked(rt);
    wait(rt, "the dialog closes", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
}

#[test]
fn recovery_choice_password_invalid_fields_send_nothing() {
    for (first, again, line) in [
        ("short", "short", words::TOO_SHORT),
        ("a long password", "different words", words::DIFFER),
    ] {
        let mut rt = password_step();
        type_in(&mut rt, FIRST, first);
        type_in(&mut rt, AGAIN, again);
        wait(&mut rt, line, |rt| shows(rt, line));
        press(&mut rt, MAKE);
        assert!(take().is_empty(), "invalid fields can't ask the vault");
    }
}

#[test]
fn recovery_choice_password_back_wipes_the_prepared_try_and_sends_nothing() {
    let mut rt = password_step();
    fill(&mut rt, password_of(&exchanges(CREATE_PASSWORD)[1]));
    press(&mut rt, BACK);
    wait(&mut rt, words::CHOOSE_TITLE, |rt| {
        shows(rt, words::CHOOSE_TITLE)
    });
    let opened = from_window(&rt).unwrap();
    assert!(opened.flow.prepared.is_none());
    assert!(opened.words.is_none());
    assert!(opened.password.iter().all(|edit| edit.text.is_empty()));
    assert!(take().is_empty(), "Back never writes or confirms");
    // Let the double-click interval pass before pressing Continue again.
    for _ in 0..20 {
        rt.frame(1. / 30.);
    }
    press(&mut rt, CONTINUE);
    play_prepare(&mut rt, &exchanges(CREATE_PASSWORD)[0]);
    assert!(
        shows(&rt, words::PASSWORD_TITLE),
        "a fresh press prepares again"
    );
}

#[test]
fn recovery_choice_closed_while_preparing_starts_no_passkey() {
    let fixture = exchanges(CREATE_PASSKEY);
    let mut rt = place(NO_KEY);
    let system = Scripted::new([]);
    let test_system = System::scripted(system.clone());
    rt.update(move |s, _| s.panes.sign_ins.recovery.passkey = test_system);
    choosing(&mut rt, PASSKEY);
    escape(&mut rt);
    play_prepare(&mut rt, &fixture[0]);
    assert!(
        take().is_empty(),
        "a late reply cannot start passkey prepare"
    );
    assert!(system.asks().is_empty());
}

#[test]
fn recovery_choice_paper_cancel_sends_no_confirm() {
    let mut rt = place(NO_KEY);
    choosing(&mut rt, PAPER);
    play_prepare(&mut rt, &exchanges(CREATE_PASSWORD)[0]);
    wait(&mut rt, "the paper step shows the words", |rt| {
        rect_of(rt, GRID).is_some()
    });
    escape(&mut rt);
    assert!(take().is_empty(), "closing the words does not confirm");
    assert!(!words_held(&rt));
}

#[test]
fn recovery_choice_closing_the_password_form_sends_no_file_request() {
    let mut rt = password_step();
    fill(&mut rt, password_of(&exchanges(CREATE_PASSWORD)[1]));
    escape(&mut rt);
    assert!(take().is_empty(), "closing the form sends nothing");
}

#[test]
fn recovery_choice_cancel_the_passkey_window_sends_no_seal() {
    let (mut rt, system) = passkey_window();
    assert!(system.release(Script::Cancelled));
    wait(&mut rt, words::CHOOSE_TITLE, |rt| {
        shows(rt, words::CHOOSE_TITLE)
    });
    let opened = from_window(&rt).unwrap();
    assert!(opened.flow.prepared.is_none());
    assert!(opened.words.is_none());
    assert!(
        take().is_empty(),
        "cancelling the passkey window cannot seal"
    );
}

#[test]
fn recovery_choice_closed_while_the_passkey_is_open_sends_no_seal() {
    let (mut rt, system) = passkey_window();
    escape(&mut rt);
    assert!(system.release(Script::Made));
    rt.frame(0.);
    assert!(
        take().is_empty(),
        "a passkey answer for a closed dialog cannot seal"
    );
}

#[test]
fn recovery_choice_cancelled_picker_sends_no_confirm() {
    let mut rt = password_save();
    press(&mut rt, SAVE);
    assert!(rt.file_dialog().is_some());
    rt.resolve_file_dialog(None).unwrap();
    wait(&mut rt, "Save is ready after a cancelled picker", |rt| {
        matches!(
            from_window(rt).map(|opened| &opened.flow.step),
            Some(ChoiceStep::Save {
                choosing: false,
                ..
            })
        )
    });
    assert!(take().is_empty(), "the cancelled picker cannot confirm");
    assert_eq!(
        crate::gate::take_authorized().len(),
        2,
        "the picker never spends the confirm permit"
    );
}

#[test]
fn recovery_choice_failed_write_sends_no_confirm() {
    let mut rt = password_save();
    let folder = Folder::new();
    let path = save_to(&mut rt, &folder.path().join("does not exist"));
    wait(&mut rt, "a failed local write stays on Save", |rt| {
        matches!(
            from_window(rt).map(|opened| &opened.flow.step),
            Some(ChoiceStep::Save {
                choosing: false,
                notice: Some(_),
                ..
            })
        )
    });
    assert!(!path.exists());
    assert!(take().is_empty(), "a failed local write cannot confirm");
}

#[test]
fn recovery_choice_expired_save_picker_cannot_write_or_confirm() {
    let mut rt = password_save();
    press(&mut rt, SAVE);
    assert!(rt.file_dialog().is_some());
    let expires = from_window(&rt)
        .unwrap()
        .flow
        .prepared
        .as_ref()
        .unwrap()
        .expires_at_ms;
    rt.update(move |s, _| s.panes.sign_ins.recovery.driver.test_now = Some(expires));
    let folder = Folder::new();
    let path = folder.path().join("late.ckrec");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    wait(&mut rt, words::EXPIRED, |rt| shows(rt, words::EXPIRED));
    assert!(!path.exists(), "a late picker cannot save");
    assert!(take().is_empty(), "a late picker cannot confirm");
    let opened = from_window(&rt).unwrap();
    assert!(opened.words.is_none() && opened.file.is_none() && opened.flow.prepared.is_none());
}

/// A new key's file is saved only together with the vault's confirm. While the
/// vault can't be reached, Save… says so and opens nothing, and a place picked
/// just as the link went is answered with the same words.
#[test]
fn recovery_choice_save_says_why_it_waits_while_the_vault_is_away() {
    let mut rt = password_save();
    let _ = take();
    link(&mut rt, None, NO_KEY);
    press(&mut rt, SAVE);
    assert!(
        rt.file_dialog().is_none(),
        "a place would be picked in vain"
    );
    wait(&mut rt, "Save… does nothing and says nothing", |rt| {
        shows(rt, key_words::NOT_REACHED_YET)
    });

    link(&mut rt, Some(2), NO_KEY);
    press_later(&mut rt, SAVE);
    assert!(rt.file_dialog().is_some(), "it can be pressed again");
    assert!(!shows(&rt, key_words::NOT_REACHED_YET));
    link(&mut rt, None, NO_KEY);
    let folder = Folder::new();
    let path = folder.path().join("away.ckrec");
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    wait(&mut rt, "the place picked is dropped in silence", |rt| {
        shows(rt, key_words::NOT_REACHED_YET)
    });
    assert!(!path.exists());
    assert!(take().is_empty(), "nothing is sent");
    assert!(
        from_window(&rt).unwrap().file.is_some(),
        "it can still be saved"
    );
}

/// Saving over an earlier recovery file never empties that one first: a
/// second name for it still reads as it did.
#[test]
fn recovery_choice_saving_over_an_earlier_file_replaces_it_whole() {
    let mut rt = password_save();
    let folder = Folder::new();
    press(&mut rt, SAVE);
    let (_, options) = rt.file_dialog().expect("Save opens the system picker");
    let path = folder.path().join(options.file_name.as_ref().unwrap());
    let earlier = folder.path().join("earlier");
    std::fs::write(&path, b"the earlier key").unwrap();
    std::fs::hard_link(&path, &earlier).unwrap();
    rt.resolve_file_dialog(Some(path.clone())).unwrap();
    confirm(&mut rt, &exchanges(CREATE_PASSWORD)[2], &path, FILE);
    assert_eq!(std::fs::read(&earlier).unwrap(), b"the earlier key");
    let left = std::fs::read_dir(folder.path()).unwrap().count();
    assert_eq!(left, 2, "something was left beside it");
}

#[test]
fn recovery_choice_after_leaving_the_page_a_picker_answer_does_nothing() {
    let mut rt = password_save();
    press(&mut rt, SAVE);
    assert!(rt.file_dialog().is_some());
    rt.update(|s, _| s.show_view_keyed("Focus"));
    rt.frame(0.);
    let folder = Folder::new();
    let path = folder.path().join("other-page.ckrec");
    let _ = rt.resolve_file_dialog(Some(path.clone()));
    rt.frame(0.);
    assert!(!path.exists());
    assert!(
        take().is_empty(),
        "a picker for a different page cannot confirm"
    );
}

/// The page for a copy Subconscious doesn't recognise drops what Save allowed:
/// the save window's answer never confirms the key to the vault, while the page
/// shows or after it.
#[test]
fn recovery_choice_a_picker_answer_once_the_page_hid_the_dialog_confirms_nothing() {
    use alfonso_core::wire::{Link, recognition::Recovery};
    for after in [false, true] {
        let mut rt = password_save();
        let _ = take();
        press(&mut rt, SAVE);
        let link = rt.state.data.link.clone();
        rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
        rt.frame(0.);
        if after {
            let link = link.clone();
            rt.update(move |s, _| *s.data.link = link);
            rt.frame(0.);
        }
        let folder = Folder::new();
        let path = folder.path().join("hidden.ckrec");
        rt.resolve_file_dialog(Some(path.clone())).unwrap();
        for _ in 0..3 {
            rt.frame(0.);
        }
        rt.update(move |s, _| *s.data.link = link);
        for _ in 0..3 {
            rt.frame(0.);
        }
        assert!(
            take()
                .iter()
                .all(|(_, purpose)| *purpose == Purpose::Status),
            "the vault was asked something, after the page: {after}"
        );
        // The copy the person chose to save is still theirs.
        assert!(path.exists());
        assert!(from_window(&rt).is_some(), "the dialog is gone");
    }
}

#[test]
fn recovery_choice_look_only_cannot_make_or_save_a_file() {
    let mut rt = password_step();
    fill(&mut rt, password_of(&exchanges(CREATE_PASSWORD)[1]));
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, MAKE);
    assert!(take().is_empty());
    let mut rt = password_save();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, SAVE);
    assert!(rt.file_dialog().is_none());
    assert!(take().is_empty());
}

fn kept_password_step() -> Runtime<App> {
    let mut rt = place(KEPT);
    press(&mut rt, PASSWORD_ACTION);
    wait(&mut rt, words::PASSWORD_TITLE, |rt| {
        shows(rt, words::PASSWORD_TITLE)
    });
    assert!(rect_of(&rt, BACK).is_none());
    rt
}

#[test]
fn recovery_choice_kept_password_requests_its_own_check_and_saves_without_confirming() {
    let mut rt = kept_password_step();
    let exchange = &exchanges(KEPT_PASSWORD)[0];
    assert!(exchange.get("operator_confirm").is_some());
    fill(&mut rt, password_of(exchange));
    press(&mut rt, MAKE);
    wait(&mut rt, "the computer checks the export", |rt| {
        shows(rt, key_words::CHECKING)
    });
    let status = exchanges(CREATE_PASSWORD)[3]["response"].to_string();
    let mut status: Value = serde_json::from_str(&status).unwrap();
    status["result"]["recovery_key_id"] = exchange["response"]["result"]["recovery_key_id"].clone();
    play_file(&mut rt, exchange, FILE, &status.to_string());
    let folder = Folder::new();
    let path = save_to(&mut rt, folder.path());
    wait(&mut rt, words::PASSWORD_SAVED_TITLE, |rt| {
        shows(rt, words::PASSWORD_SAVED_TITLE)
    });
    assert_eq!(std::fs::read(path).unwrap(), FILE);
    assert!(rect_of(&rt, SHOW_WORDS).is_none());
    // The read after it finds the key plainly kept with a password file: the
    // compact row stands in place of the file strips and says so.
    assert!(rect_of(&rt, PASSWORD_STRIP).is_none());
    assert!(shows(&rt, key_words::PASSWORD_FILE_LINE));
    assert!(take().is_empty(), "the key is already kept");
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "only the file creation was gated"
    );
}

#[test]
fn recovery_choice_password_refusals_do_not_resend_and_clear_both_fields() {
    for (sample, line) in [
        (
            file_sample!("password_rejected.json").as_slice(),
            words::TOO_SHORT,
        ),
        (
            file_sample!("request_unknown.json").as_slice(),
            "The vault no longer has this request, so the new key wasn’t kept.",
        ),
        (
            file_sample!("file_limit_reached.json").as_slice(),
            "This request has made too many files, so the new key wasn’t kept.",
        ),
        (
            file_sample!("recovery_busy.json").as_slice(),
            "The vault is busy with another recovery password, so no file was made.",
        ),
        (
            file_sample!("operator_declined.json").as_slice(),
            "You didn’t confirm. No file was made.",
        ),
    ] {
        let fixture = exchanges(sample);
        let exchange = fixture.last().unwrap();
        let create = exchange["request"]["params"]["create_request_id"].is_string();
        let mut rt = if create {
            password_step()
        } else {
            kept_password_step()
        };
        let good_password = password_of(&exchanges(CREATE_PASSWORD)[1]).to_owned();
        fill(&mut rt, &good_password);
        press(&mut rt, MAKE);
        let (_, purpose) = take_call("recovery.password_file_create");
        land(
            &mut rt,
            purpose,
            Answer::Vault(Ok(serde_json::to_vec(&exchange["response"]).unwrap())),
        );
        answer_status_if_asked(&mut rt, if create { NO_KEY } else { KEPT });
        wait(&mut rt, line, |rt| shows(rt, line));
        assert!(
            from_window(&rt)
                .unwrap()
                .password
                .iter()
                .all(|edit| edit.text.is_empty())
        );
        assert!(take().is_empty(), "a refused try never sends itself again");
    }
}

#[test]
fn recovery_choice_approval_backoff_disables_continue_until_the_wait_passes() {
    let mut rt = place(NO_KEY);
    choosing(&mut rt, PASSWORD);
    let backoff: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/app-confirm-v1/app-confirm-backoff.json"
    ))
    .unwrap();
    let mut response: Value = serde_json::from_str(DECLINED).unwrap();
    let delay = backoff["detail"]["retry_after_ms"].as_i64().unwrap();
    response["result"]["error"]["reason"] = backoff["detail"]["reason"].clone();
    response["result"]["error"]["retry_after_ms"] = delay.into();
    let (_, purpose) = take_call("recovery.key_create_prepare");
    land(
        &mut rt,
        purpose,
        Answer::Vault(Ok(serde_json::to_vec(&response).unwrap())),
    );
    answer_status_if_asked(&mut rt, NO_KEY);
    wait(&mut rt, "the fixed wait notice is drawn", |rt| {
        shows(
            rt,
            "This computer stopped asking. Try again in 600 s. Nothing was kept.",
        )
    });
    for _ in 0..20 {
        rt.frame(1. / 30.);
    }
    press(&mut rt, CONTINUE);
    assert!(
        take().is_empty(),
        "a press before the delay ends cannot ask again"
    );
    rt.update(move |s, _| s.panes.sign_ins.recovery.driver.test_now = Some(SENT_AT + delay));
    rt.frame(0.);
    assert!(
        take().is_empty(),
        "the deadline does not send anything itself"
    );
    for _ in 0..20 {
        rt.frame(1. / 30.);
    }
    press(&mut rt, CONTINUE);
    let _ = take_call("recovery.key_create_prepare");
}

#[test]
fn recovery_choice_unknown_check_reason_uses_the_plain_fallback() {
    let mut rt = place(NO_KEY);
    choosing(&mut rt, PASSWORD);
    let mut response: Value = serde_json::from_str(DECLINED).unwrap();
    response["result"]["error"]["reason"] = "future-check-reason".into();
    let (_, purpose) = take_call("recovery.key_create_prepare");
    land(
        &mut rt,
        purpose,
        Answer::Vault(Ok(serde_json::to_vec(&response).unwrap())),
    );
    answer_status_if_asked(&mut rt, NO_KEY);
    assert!(shows(&rt, key_words::DECLINED));
    assert!(!shows(&rt, "future-check-reason"));
}

fn saved_with_lost_confirm() -> (Runtime<App>, Folder, std::path::PathBuf) {
    let mut rt = password_save();
    let folder = Folder::new();
    let path = save_to(&mut rt, folder.path());
    wait(&mut rt, "the written file starts the confirm", |rt| {
        matches!(
            from_window(rt).map(|opened| &opened.flow.step),
            Some(ChoiceStep::Confirming { .. })
        )
    });
    let (_, purpose) = take_call("recovery.key_create_confirm");
    land(
        &mut rt,
        purpose,
        Answer::Vault(Err(CallError::OutcomeUnknown("lost".into()))),
    );
    (rt, folder, path)
}

#[test]
fn recovery_choice_lost_confirm_can_show_kept_from_a_matching_status() {
    let (mut rt, _folder, path) = saved_with_lost_confirm();
    let fixture = exchanges(CREATE_PASSWORD);
    play(&mut rt, &fixture[3], &fixture[3]["response"]);
    wait(&mut rt, words::KEPT_TITLE, |rt| {
        shows(rt, words::KEPT_TITLE)
    });
    assert!(path.exists());
    assert!(take().is_empty(), "the status read does not resend confirm");
}

#[test]
fn recovery_choice_lost_confirm_only_calls_a_file_useless_after_reopening() {
    let (mut rt, _folder, path) = saved_with_lost_confirm();
    answer_status(&mut rt, NO_KEY.as_bytes().to_vec());
    wait(&mut rt, words::UNSURE_TITLE, |rt| {
        shows(rt, words::UNSURE_TITLE)
    });
    assert!(
        !shows(&rt, words::NOT_KEPT_BODY),
        "a live read cannot settle a lost reply"
    );
    assert!(path.exists());
    assert!(take().is_empty());
    press(&mut rt, RESTART);
    let mut calls = take();
    assert_eq!(calls.len(), 1);
    let (Sent::Restart, purpose) = calls.pop().unwrap() else {
        panic!("the press restarts the vault")
    };
    land(&mut rt, purpose, Answer::Restarted(Ok(true)));
    let mut status: Value = serde_json::from_str(NO_KEY).unwrap();
    status["result"]["vault_opened_at_ms"] = (SENT_AT + 1).into();
    status["result"]["recovery_change_pending"] = true.into();
    answer_status(&mut rt, serde_json::to_vec(&status).unwrap());
    assert!(
        !shows(&rt, words::NOT_KEPT_BODY),
        "a pending change is not settled"
    );
    status["result"]["recovery_change_pending"] = false.into();
    answer_status(&mut rt, serde_json::to_vec(&status).unwrap());
    wait(&mut rt, words::NOT_KEPT_TITLE, |rt| {
        shows(rt, words::NOT_KEPT_TITLE)
    });
    assert!(shows(&rt, words::NOT_KEPT_BODY));
    assert!(
        path.exists(),
        "even an unneeded copy is not deleted by the app"
    );
    assert!(take().is_empty(), "settling never confirms again");
}

pub(super) fn check_file_secrets() -> (String, String) {
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    let mut rt = password_step();
    rt.use_clipboard(&clipboard);
    let drafts = Shown::version(&rt.state.drafts);
    let fixture = exchanges(CREATE_PASSWORD);
    let password = password_of(&fixture[1]).to_owned();
    fill(&mut rt, &password);
    for key in [Key::Command('a'), Key::Command('c')] {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.);
    }
    // Cancel a selection before clicking Make; the fields still contain the
    // password. It must not be copied even with keyboard selection.
    assert_eq!(clipboard.content().unwrap().text(), "unchanged");
    press(&mut rt, MAKE);
    play_file(&mut rt, &fixture[1], FILE, NO_KEY);
    assert!(!shows(&rt, &password));
    let folder = Folder::new();
    let _ = save_to(&mut rt, &folder.path().join("unwritable"));
    wait(&mut rt, "save failure is shown", |rt| {
        matches!(
            from_window(rt).map(|opened| &opened.flow.step),
            Some(ChoiceStep::Save {
                notice: Some(_),
                ..
            })
        )
    });
    assert!(take().is_empty());
    let held = from_window(&rt).unwrap();
    let file = URL_SAFE_NO_PAD.encode(FILE);
    let shown = format!("{:?} {:?}", held.flow.step, held.file);
    assert!(!shown.contains(&file));
    assert!(!shown.contains(&format!("{:?}", FILE)));
    assert!(!shown.contains(&password));
    assert_eq!(Shown::version(&rt.state.drafts), drafts);
    assert_eq!(clipboard.content().unwrap().text(), "unchanged");
    escape(&mut rt);
    (password, file)
}
