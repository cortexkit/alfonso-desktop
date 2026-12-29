//! Answers that come back for an earlier opening of the dialog that takes
//! the other computers' key, after the person closed it and opened it
//! again in the same window, on the same page. Closing a dialog ends the
//! chain its press started, so none of those answers may move the fresh
//! opening, wipe what the person gave it, or send anything for it; the
//! fresh press's own answers still go through, once. What an earlier
//! import's answer says of the vault's state still reaches the page.

use alfonso_core::sign_ins::key_import::{Phase, Source};

use super::*;

/// A pinned sample of the vault's import; the path is relative to this
/// file, a folder deeper than the other import tests.
macro_rules! sample {
    ($name:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/recovery-import-desktop-v1/",
            $name
        ))
    };
}

/// Closes the dialog with Escape, as the person does.
fn close(rt: &mut Runtime<App>) {
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.);
    crate::dialog::discard::let_go_if_asked(rt);
    wait(rt, "Escape closes the dialog", |rt| step(rt).is_none());
}

fn checking(rt: &Runtime<App>) -> bool {
    matches!(
        step(rt),
        Some(Step::Give {
            phase: Phase::Checking,
            ..
        })
    )
}

/// From the strip to Continue on a chosen passkey file, which opens the
/// system's passkey window.
fn passkey_continue(rt: &mut Runtime<App>, test: &str) {
    open_from_strip(rt, false);
    choose(rt, "passkey");
    pick_file(rt, test, "file.ckrec", &vector_file());
    idle(rt);
    press(rt, CONTINUE);
    assert_eq!(crate::gate::take_authorized(), [rules::operation(KEY_ID)]);
    wait(rt, "the system's passkey window is open", |rt| {
        shows(rt, words::IN_PASSKEY_WINDOW)
    });
}

/// Takes what the system's passkey window answered, as the page's poll does.
fn take_answers(rt: &mut Runtime<App>) {
    rt.update(|s, tx| {
        super::super::poll(s, true, tx);
    });
    rt.frame(0.);
}

#[test]
fn import_stale_answer_after_a_close_and_reopen_leaves_the_fresh_dialog() {
    let request = sample!("words-replace.request.json");
    let mut rt = place(&differs(), System::none());
    words_given(&mut rt, false, request);
    idle(&mut rt);
    let (_, earlier) = import_once(&mut rt);
    close(&mut rt);
    words_given(&mut rt, false, request);
    idle(&mut rt);
    let (body, fresh) = import_once(&mut rt);
    assert_eq!(body, request);

    land(
        &mut rt,
        earlier,
        sample!("recovery_key_mismatch.reply.json"),
    );
    idle(&mut rt);
    assert!(
        checking(&rt),
        "the fresh opening still waits for its own answer, got {:?}",
        step(&rt)
    );
    assert!(!shows(&rt, words::WORDS_OTHER));
    assert_eq!(typed(&rt), 24, "the fresh opening's words aren't wiped");
    // The earlier import was refused; the page reads the key's state again,
    // as it does after any refusal.
    answer(&mut rt, "recovery.status", &differs());
    idle(&mut rt);
    assert!(take().is_empty(), "nothing else goes");

    land(&mut rt, fresh, sample!("words-replace.reply.json"));
    done(&mut rt, false);
}

#[test]
fn import_stale_passkey_window_after_a_close_and_reopen_sends_nothing() {
    for stale in [Script::Made, Script::Cancelled] {
        let earlier = Scripted::new([Script::Hold]);
        let mut rt = place(&differs(), System::scripted(earlier.clone()));
        passkey_continue(&mut rt, "stale-window-earlier");
        close(&mut rt);
        // The fresh opening's passkey window is another scripted one, so the
        // earlier window can still answer late.
        let fresh = Scripted::new([Script::Hold]);
        let system = System::scripted(fresh.clone());
        rt.update(move |s, _| s.panes.sign_ins.recovery.passkey = system);
        passkey_continue(&mut rt, "stale-window-fresh");

        assert!(earlier.release(stale));
        take_answers(&mut rt);
        idle(&mut rt);
        assert!(
            take().is_empty(),
            "the earlier window's {stale:?} sends no import"
        );
        assert!(
            matches!(
                step(&rt),
                Some(Step::Give {
                    phase: Phase::Passkey,
                    notice: None,
                    ..
                })
            ),
            "the fresh opening still waits for its own window after {stale:?}, got {:?}",
            step(&rt)
        );

        assert!(fresh.release(Script::Made));
        take_answers(&mut rt);
        let mut calls = take();
        assert_eq!(calls.len(), 1, "one import goes, got {calls:?}");
        let (_, body, purpose) = calls.pop().unwrap();
        assert_eq!(body, sample!("passkey-file.request.json"));
        land(&mut rt, purpose, sample!("passkey-file.reply.json"));
        done(&mut rt, false);
    }
}

#[test]
fn import_stale_file_chooser_after_a_close_and_reopen_gives_the_fresh_dialog_nothing() {
    let mut rt = place(&differs(), System::none());
    open_from_strip(&mut rt, false);
    press(&mut rt, &format!("{SOURCE}-password"));
    idle(&mut rt);
    press(&mut rt, CONTINUE);
    assert!(rt.file_dialog().is_some(), "the earlier chooser opens");
    close(&mut rt);
    open_from_strip(&mut rt, false);
    press(&mut rt, &format!("{SOURCE}-password"));
    idle(&mut rt);

    // The earlier chooser answers in the same turn as the fresh opening's
    // Continue.
    let folder = folder("stale-chooser");
    let earlier = folder.join("earlier.ckrec");
    std::fs::write(&earlier, b"an earlier file").unwrap();
    let [x, y, w, h] = rect_of(&rt, CONTINUE).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.resolve_file_dialog(Some(earlier)).unwrap();
    rt.frame(0.);
    idle(&mut rt);
    assert!(
        !shows(&rt, "earlier.ckrec"),
        "the file chosen for the closed dialog isn't shown"
    );
    assert_eq!(
        step(&rt),
        Some(Step::Choose {
            source: Source::PasswordFile,
            choosing: true,
        }),
        "the fresh Continue waits for its own chooser"
    );
    assert!(
        opened_in(&rt.state, window_id(&rt)).is_some_and(|opened| opened.file.is_none()),
        "the fresh opening holds no file"
    );

    let request: Value = serde_json::from_str(sample!("password-file.request.json")).unwrap();
    let bytes = b64url(request["params"]["password_file_b64url"].as_str().unwrap());
    pick_file(&mut rt, "stale-chooser-fresh", "fresh.ckrec", &bytes);
    assert!(take().is_empty(), "choosing sends nothing");
    let _ = std::fs::remove_dir_all(&folder);
}
