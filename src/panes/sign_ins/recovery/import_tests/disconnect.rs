//! The daemon's connection to the vault lost, or replaced by a fresh one,
//! while the dialog that takes the other computers' key waits on the calls
//! Continue started. The answers on their way through the lost connection
//! never come, so the dialog may not keep waiting for them: a passkey
//! window that hadn't reached the import ends that try and lets a fresh
//! press start again; an import on its way is an answer that may never be
//! known, which a fresh read of the vault's state settles when it can, and
//! which is never sent again. A file being chosen, and a finished dialog,
//! stay.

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

/// The vault's connection becomes `epoch` (none: no daemon at all), and the
/// page's poll sees it; returns the calls that went because of it.
fn link(rt: &mut Runtime<App>, epoch: Option<u64>) -> Vec<(Value, String, Purpose)> {
    rt.update(move |s, _| s.panes.sign_ins.recovery.driver.test_epoch = Some(epoch));
    rt.update(|s, tx| {
        super::super::poll(s, true, tx);
    });
    rt.frame(0.);
    take()
}

/// Answers `call`, which must be a read of the key's state, with `status`.
fn read_answered(rt: &mut Runtime<App>, call: (Value, String, Purpose), status: &[u8]) {
    assert_eq!(call.0["method"], "recovery.status");
    land(rt, call.2, std::str::from_utf8(status).unwrap());
}

/// A fresh connection: the page reads the key's state, which is answered.
fn reconnect(rt: &mut Runtime<App>, epoch: u64) {
    let mut calls = link(rt, Some(epoch));
    assert_eq!(
        calls.len(),
        1,
        "the page reads the key's state, got {calls:?}"
    );
    read_answered(rt, calls.pop().unwrap(), &differs());
}

/// The vault keeping the other computers' key.
fn taken() -> Vec<u8> {
    let mut body: Value = serde_json::from_slice(&differs()).unwrap();
    body["result"]["recovery_key_id"] = KEY_ID.into();
    serde_json::to_vec(&body).unwrap()
}

fn ready_with(rt: &Runtime<App>, line: &'static str) -> bool {
    matches!(
        step(rt),
        Some(Step::Give {
            phase: Phase::Ready,
            notice: Some(notice),
            ..
        }) if notice == line
    )
}

/// Each way the connection goes: dropped with no daemon left, and replaced
/// straight away by a fresh one.
const LINKS: [Option<u64>; 2] = [None, Some(1)];

#[test]
fn import_link_lost_while_the_passkey_window_is_open_ends_the_try() {
    for epoch in LINKS {
        let window = Scripted::new([Script::Hold]);
        let mut rt = place(&differs(), System::scripted(window.clone()));
        open_from_strip(&mut rt, false);
        choose(&mut rt, "passkey");
        pick_file(&mut rt, "link-window", "file.ckrec", &vector_file());
        idle(&mut rt);
        press(&mut rt, CONTINUE);
        assert_eq!(crate::gate::take_authorized(), [rules::operation(KEY_ID)]);
        wait(&mut rt, "the system's passkey window is open", |rt| {
            shows(rt, words::IN_PASSKEY_WINDOW)
        });
        match epoch {
            Some(epoch) => reconnect(&mut rt, epoch),
            None => assert!(link(&mut rt, None).is_empty()),
        }
        assert!(
            ready_with(&rt, key_words::UNREACHABLE),
            "{epoch:?}: the try ends, got {:?}",
            step(&rt)
        );
        assert!(ready(&rt), "{epoch:?}: the file stays for a fresh press");
        // The window's answer, once the try has ended, sends nothing.
        assert!(window.release(Script::Made));
        rt.update(|s, tx| {
            super::super::poll(s, true, tx);
        });
        rt.frame(0.);
        idle(&mut rt);
        assert!(take().is_empty(), "{epoch:?}: no import goes");
        if epoch.is_none() {
            reconnect(&mut rt, 2);
        }
        idle(&mut rt);
        press(&mut rt, CONTINUE);
        assert_eq!(crate::gate::take_authorized(), [rules::operation(KEY_ID)]);
        assert_eq!(window.opens().len(), 2, "a fresh press opens the window");
    }
}

#[test]
fn import_link_replaced_while_importing_is_settled_by_a_fresh_read() {
    for (status, done_after) in [(taken(), true), (differs(), false)] {
        let request = sample!("words-replace.request.json");
        let mut rt = place(&differs(), System::none());
        words_given(&mut rt, false, request);
        idle(&mut rt);
        let (_, purpose) = import_once(&mut rt);
        let Purpose::Import(window, attempt) = purpose else {
            panic!("expected a single import");
        };
        let mut calls = link(&mut rt, Some(1));
        assert_eq!(
            calls.len(),
            1,
            "one status read must serve the page and the import, got {calls:?}"
        );
        let check = calls.pop().unwrap();
        assert_eq!(check.2, Purpose::ImportCheck(window, attempt));
        // A separate page refresh has no link to this particular press.
        land(
            &mut rt,
            Purpose::Status,
            std::str::from_utf8(&differs()).unwrap(),
        );
        assert!(
            matches!(
                step(&rt),
                Some(Step::Give {
                    phase: Phase::Lost,
                    ..
                })
            ),
            "the page's read settles nothing, got {:?}",
            step(&rt)
        );
        read_answered(&mut rt, check, &status);
        if done_after {
            done(&mut rt, false);
        } else {
            assert!(
                ready_with(&rt, key_words::NO_ANSWER),
                "the key wasn't taken, got {:?}",
                step(&rt)
            );
            assert_eq!(typed(&rt), 24, "the words stay for a fresh press");
            idle(&mut rt);
            assert!(take().is_empty(), "the import isn't sent again");
        }
    }
}

#[test]
fn import_link_lost_while_importing_has_no_answer() {
    let request = sample!("words-replace.request.json");
    let mut rt = place(&differs(), System::none());
    words_given(&mut rt, false, request);
    idle(&mut rt);
    import_once(&mut rt);
    assert!(
        link(&mut rt, None).is_empty(),
        "nothing goes with no daemon"
    );
    assert!(
        ready_with(&rt, key_words::NO_ANSWER),
        "the import's answer is never known, got {:?}",
        step(&rt)
    );
    assert_eq!(typed(&rt), 24, "the words stay for a fresh press");
    reconnect(&mut rt, 2);
    idle(&mut rt);
    assert!(take().is_empty(), "the import isn't sent again");
    assert!(ready(&rt));
}

#[test]
fn import_link_lost_leaves_a_chooser_and_a_finished_dialog() {
    for epoch in LINKS {
        let mut rt = place(&differs(), System::none());
        open_from_strip(&mut rt, false);
        press(&mut rt, &format!("{SOURCE}-password"));
        idle(&mut rt);
        press(&mut rt, CONTINUE);
        assert!(rt.file_dialog().is_some());
        match epoch {
            Some(epoch) => reconnect(&mut rt, epoch),
            None => assert!(link(&mut rt, None).is_empty()),
        }
        assert_eq!(
            step(&rt),
            Some(Step::Choose {
                source: Source::PasswordFile,
                choosing: true,
            }),
            "{epoch:?}: the chooser still waits"
        );
        pick_file(&mut rt, "link-chooser", "file.ckrec", b"a password file");

        let mut rt = place(&differs(), System::none());
        let request = sample!("words-replace.request.json");
        words_given(&mut rt, false, request);
        idle(&mut rt);
        let (_, purpose) = import_once(&mut rt);
        land(&mut rt, purpose, sample!("words-replace.reply.json"));
        wait(&mut rt, "the key is taken", |rt| {
            step(rt) == Some(Step::Done)
        });
        match epoch {
            Some(epoch) => reconnect(&mut rt, epoch),
            None => assert!(link(&mut rt, None).is_empty()),
        }
        assert_eq!(step(&rt), Some(Step::Done), "{epoch:?}: still done");
    }
}
