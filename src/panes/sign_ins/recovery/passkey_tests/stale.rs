//! Answers that come back for an earlier opening of the passkey file
//! dialog, after the person closed it and opened it again in the same
//! window, on the same page. Closing a dialog ends the chain its press
//! started, so none of those answers may move the fresh opening, or send
//! anything for it; the fresh press's own answers still go through, once.

use alfonso_core::sign_ins::passkey_file::Made;
use alfonso_core::wire::recovery::passkey::PrfOutput;

use super::*;

/// Closes the dialog with Escape, as the person does.
fn close(rt: &mut Runtime<App>) {
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.);
    wait(rt, "Escape closes the dialog", |rt| step(rt).is_none());
    // A press on the reopened dialog's Continue is a press of its own, not
    // a second click of the earlier one.
    idle(rt);
}

/// The one call waiting, which must be the vault's prepare: what it is
/// for, to answer it later.
fn prepare_waiting() -> Purpose {
    let mut calls = take();
    assert_eq!(calls.len(), 1, "one prepare goes, got {calls:?}");
    let (message, purpose) = calls.pop().unwrap();
    assert_eq!(message["method"], "recovery.passkey_prepare");
    purpose
}

/// The prepare sample for another request than the sample's, as the vault
/// answers a prepare it was sent earlier.
fn earlier_prepare() -> String {
    let mut body: Value = serde_json::from_str(PREPARED).unwrap();
    body["result"]["request_id"] = "000000000000000000000000000000ee".into();
    body.to_string()
}

/// A passkey made by another passkey than the fresh window's.
fn made_by_another_passkey() -> Made {
    Made::Made {
        credential_id: vec![0xee; 16],
        prf_output: PrfOutput::new(vec![0x55; 32]).unwrap(),
    }
}

/// Continue, the prepare and the passkey window's passkey, the seal and its
/// file: the dialog waits for Save….
fn to_save(rt: &mut Runtime<App>) {
    prepared(rt);
    take_answers(rt);
    let purpose = seal_sent(rt);
    land(rt, purpose, SEALED);
    wait(rt, "the file waits to be saved", |rt| {
        shows(rt, words::SAVE_TITLE)
    });
    // The vault records the file it made; the page reads its state again.
    answer(
        rt,
        "recovery.status",
        Ok(status(Some(NOW.into()), Some(false))),
    );
}

#[test]
fn passkey_stale_prepare_after_a_close_and_reopen_moves_nothing() {
    let system = Scripted::new([Script::Hold]);
    let mut rt = place(&none_yet(), System::scripted(system.clone()));
    continue_from_strip(&mut rt);
    let earlier = prepare_waiting();
    close(&mut rt);
    continue_from_strip(&mut rt);
    let fresh = prepare_waiting();

    let reply = earlier_prepare();
    land(&mut rt, earlier, &reply);
    idle(&mut rt);
    assert!(
        system.asks().is_empty(),
        "the earlier opening's request opens no passkey window"
    );
    assert_eq!(
        step(&rt),
        Some(Step::Intro {
            preparing: true,
            notice: None,
        }),
        "the fresh opening still waits for its own prepare"
    );
    assert!(take().is_empty(), "nothing goes for the earlier request");

    land(&mut rt, fresh, PREPARED);
    wait(
        &mut rt,
        "the fresh request opens the passkey window",
        |rt| shows(rt, words::IN_PASSKEY_WINDOW),
    );
    assert_eq!(system.asks().len(), 1, "one passkey is asked for");
    assert!(system.release(Script::Made));
    take_answers(&mut rt);
    // The seal is the vault's sample, so it names the fresh request.
    seal_sent(&mut rt);
    idle(&mut rt);
    assert!(take().is_empty(), "the seal goes once");
}

#[test]
fn passkey_stale_window_answer_after_a_close_and_reopen_seals_nothing() {
    for stale in [made_by_another_passkey as fn() -> Made, || Made::Cancelled] {
        let earlier = Scripted::new([Script::Hold]);
        let mut rt = place(&none_yet(), System::scripted(earlier.clone()));
        prepared(&mut rt);
        wait(&mut rt, "the earlier passkey window is open", |rt| {
            shows(rt, words::IN_PASSKEY_WINDOW)
        });
        close(&mut rt);
        // The fresh opening's passkey window is another scripted one, so the
        // earlier window can still answer late.
        let fresh = Scripted::new([Script::Hold]);
        let system = System::scripted(fresh.clone());
        rt.update(move |s, _| s.panes.sign_ins.recovery.passkey = system);
        prepared(&mut rt);
        wait(&mut rt, "the fresh passkey window is open", |rt| {
            shows(rt, words::IN_PASSKEY_WINDOW)
        });

        assert!(earlier.release_with(stale()));
        take_answers(&mut rt);
        idle(&mut rt);
        assert!(
            take().is_empty(),
            "the earlier window's answer sends no seal"
        );
        assert!(
            matches!(step(&rt), Some(Step::Passkey { .. })),
            "the fresh opening still waits for its own window, got {:?}",
            step(&rt)
        );

        assert!(fresh.release(Script::Made));
        take_answers(&mut rt);
        seal_sent(&mut rt);
        idle(&mut rt);
        assert!(take().is_empty(), "the seal goes once");
    }
}

#[test]
fn passkey_stale_save_window_after_a_close_and_reopen_saves_nothing() {
    let system = Scripted::new([Script::Made, Script::Made]);
    let mut rt = place(&none_yet(), System::scripted(system));
    to_save(&mut rt);
    press(&mut rt, SAVE);
    assert!(rt.file_dialog().is_some(), "the earlier save window opens");
    close(&mut rt);
    to_save(&mut rt);

    // The earlier save window answers in the same turn as the fresh
    // opening's Save….
    let folder = folder("stale-save");
    let earlier = folder.join("earlier.ckrec");
    let [x, y, w, h] = rect_of(&rt, SAVE).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.resolve_file_dialog(Some(earlier.clone())).unwrap();
    rt.frame(0.);
    idle(&mut rt);
    assert!(
        !earlier.exists(),
        "the place picked for the closed dialog gets no file"
    );
    assert!(
        matches!(step(&rt), Some(Step::Save { choosing: true, .. })),
        "the fresh Save… waits for its own window, got {:?}",
        step(&rt)
    );

    let fresh = folder.join("fresh.ckrec");
    rt.resolve_file_dialog(Some(fresh.clone()))
        .expect("the fresh save window is open");
    wait(&mut rt, "the file is saved", |rt| {
        shows(rt, words::SAVED_TITLE)
    });
    assert_eq!(std::fs::read(&fresh).unwrap(), vector_file());
    assert!(take().is_empty(), "saving sends nothing");
    let _ = std::fs::remove_dir_all(&folder);
}
