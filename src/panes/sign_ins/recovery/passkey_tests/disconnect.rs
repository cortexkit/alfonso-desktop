//! The daemon's connection to the vault lost, or replaced by a fresh one,
//! while the passkey file dialog waits on the calls Continue started. The
//! answers on their way through the lost connection never come, so the
//! dialog may not keep waiting for them: a prepare or a passkey window that
//! hadn't reached the seal ends that try and lets a fresh press start
//! again; a seal on its way is an answer that may never be known, which is
//! never sent again; a file waiting to be saved stays.

use super::*;

/// The vault's connection becomes `epoch` (none: no daemon at all), and the
/// page's poll sees it. A fresh connection reads the key's state again,
/// which is answered.
fn link(rt: &mut Runtime<App>, epoch: Option<u64>) {
    rt.update(move |s, _| s.panes.sign_ins.recovery.driver.test_epoch = Some(epoch));
    take_answers(rt);
    if epoch.is_some() {
        answer(rt, "recovery.status", Ok(none_yet()));
    }
    idle(rt);
}

/// After the connection was lost and came back, Continue is a fresh press
/// that prepares a new request, once.
fn fresh_continue(rt: &mut Runtime<App>) {
    press(rt, CONTINUE);
    assert_eq!(crate::gate::take_authorized(), [rules::operation()]);
    let calls = take();
    assert_eq!(calls.len(), 1, "one prepare goes, got {calls:?}");
    assert_eq!(calls[0].0["method"], "recovery.passkey_prepare");
}

fn ended_with(rt: &Runtime<App>, line: &'static str) -> bool {
    step(rt)
        == Some(Step::Intro {
            preparing: false,
            notice: Some(line),
        })
}

/// Each way the connection goes: replaced straight away by a fresh one,
/// and dropped with no daemon left.
const LINKS: [Option<u64>; 2] = [Some(1), None];

#[test]
fn passkey_link_lost_while_preparing_ends_the_try() {
    for epoch in LINKS {
        let mut rt = place(&none_yet(), System::scripted(Scripted::new([])));
        continue_from_strip(&mut rt);
        assert_eq!(take().len(), 1, "the prepare went");
        link(&mut rt, epoch);
        assert!(
            ended_with(&rt, key_words::UNREACHABLE),
            "{epoch:?}: the try ends, got {:?}",
            step(&rt)
        );
        assert!(take().is_empty(), "{epoch:?}: nothing is sent again");
        if epoch.is_none() {
            link(&mut rt, Some(2));
        }
        fresh_continue(&mut rt);
    }
}

#[test]
fn passkey_link_lost_while_the_passkey_window_is_open_ends_the_try() {
    for epoch in LINKS {
        let window = Scripted::new([Script::Hold]);
        let mut rt = place(&none_yet(), System::scripted(window.clone()));
        prepared(&mut rt);
        wait(&mut rt, "the passkey window is open", |rt| {
            shows(rt, words::IN_PASSKEY_WINDOW)
        });
        link(&mut rt, epoch);
        assert!(
            ended_with(&rt, key_words::UNREACHABLE),
            "{epoch:?}: the try ends, got {:?}",
            step(&rt)
        );
        // The window's answer, once the try has ended, seals nothing.
        assert!(window.release(Script::Made));
        take_answers(&mut rt);
        idle(&mut rt);
        assert!(take().is_empty(), "{epoch:?}: no seal goes");
        if epoch.is_none() {
            link(&mut rt, Some(2));
        }
        fresh_continue(&mut rt);
    }
}

#[test]
fn passkey_link_lost_while_sealing_is_an_answer_never_known() {
    for epoch in LINKS {
        let mut rt = after_passkey_window(Script::Made);
        seal_sent(&mut rt);
        link(&mut rt, epoch);
        assert!(
            ended_with(&rt, key_words::NO_ANSWER),
            "{epoch:?}: the seal's answer is never known, got {:?}",
            step(&rt)
        );
        idle(&mut rt);
        assert!(take().is_empty(), "{epoch:?}: the seal isn't sent again");
    }
}

#[test]
fn passkey_link_lost_leaves_a_file_waiting_to_be_saved() {
    for epoch in LINKS {
        let mut rt = after_passkey_window(Script::Made);
        let purpose = seal_sent(&mut rt);
        land(&mut rt, purpose, SEALED);
        answer(
            &mut rt,
            "recovery.status",
            Ok(status(Some(NOW.into()), Some(false))),
        );
        let before = step(&rt);
        assert!(matches!(before, Some(Step::Save { .. })));
        link(&mut rt, epoch);
        assert_eq!(step(&rt), before, "{epoch:?}: the file still waits");
        assert!(
            matches!(
                rt.state.windows.first().dialog.as_ref(),
                Some(crate::dialog::Dialog::PasskeyFile(opened)) if opened.file.is_some()
            ),
            "{epoch:?}: and the window still holds it"
        );
    }
}
