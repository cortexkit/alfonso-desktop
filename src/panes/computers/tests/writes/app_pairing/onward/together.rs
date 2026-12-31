//! One "They match" that takes the app along: from the code to a computer
//! that is ready, with one press and each request once; what turns it back to
//! the row's own buttons; and that it depends on no page and no window.

use alfonso_core::approval_registration::{Action as Step, Ticket};
use alfonso_core::panes::approval_key::System;
use alfonso_core::wire::paired_approval::registration::{
    ConfirmReply, RegisteredFacts, StatusReply,
};
use alfonso_fed::batch::{
    BatchConsentTarget, BatchEnd, BatchOutcome, BatchProgress, BatchTarget, BatchTargetState,
    ConfirmerState, LowerHex,
};
use serde_json::Value;

use super::*;
use crate::panes::computers::one_step::Owner;
use crate::source::approval_key::TEST_DEVICE_KEY;

const LINE: &str = "This also adds Alfonso on Test station to Test workshop: you see its Fonsos \
                    here and can answer for it.";
const LINE_WITHOUT_KEY: &str =
    "This also adds Alfonso on Test station to Test workshop: you see its Fonsos here.";
const ADDING: &str = "Adding Alfonso to Test workshop…";
const BATCH: &str = "42424242424242424242424242424242";

fn device_key() -> String {
    hex::encode(TEST_DEVICE_KEY)
}

fn error(value: Value) -> CallError {
    CallError::Module(serde_json::from_value(value).unwrap())
}

/// Connected Devices as it answers here: `turns_down` is its code for a
/// pairing that names the app, `misses` how often the other computer isn't
/// connected yet when the app is to be added, and `both` that one answer to
/// the code may take the app along and allow introductions.
#[derive(Clone, Copy, Default)]
struct Answers {
    turns_down: Option<&'static str>,
    misses: usize,
    both: bool,
}

/// Callosum's recorded answer to opening a window whose one answer takes both,
/// for the window of these tests.
fn opened_for_both() -> Vec<u8> {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../../../../fixtures/computer-pairing-ops-v14/cases.json"
    ))
    .unwrap();
    let cases = cases["cases"].as_array().unwrap();
    let opened = cases
        .iter()
        .find(|case| case["id"] == "computer_open_success");
    let mut reply = opened.unwrap()["reply"].clone();
    reply["window_id"] = WINDOW.into();
    serde_json::to_vec(&reply).unwrap()
}

fn local_reply(request: &Value) -> Vec<u8> {
    let target = target_key();
    serde_json::to_vec(&json!({
        "batch_id": BATCH,
        "capability": "ca".repeat(32),
        "confirmer_key": "61".repeat(32),
        "device": {"class": "app", "fingerprint": APP, "name": "Alfonso on Test station"},
        "request_id": request["params"]["request_id"],
        "targets": [{
            "target_key": target.to_hex(),
            "name": NAME,
            "short_fp": &target.fingerprint()[..8],
        }],
    }))
    .unwrap()
}

fn answers(seen: &CallsSeen, how: Answers) -> Calls {
    let seen = seen.clone();
    let mut misses = how.misses;
    Box::new(move |op, body, deadline| {
        let request: Value = serde_json::from_slice(&body).unwrap();
        seen.0.borrow_mut().push((op, body, deadline));
        match op {
            Op::CallosumPairOpen if how.both => Some(Ok(opened_for_both())),
            Op::CallosumPairConfirm => Some(match how.turns_down {
                Some(code) if request["params"].get("app").is_some() => {
                    Err(error(json!({"code": code, "message": "no"})))
                }
                _ => Ok(b"{}".to_vec()),
            }),
            Op::CallosumRemotePairingBatchOpen if misses > 0 => {
                misses -= 1;
                Some(Err(error(json!({
                    "code": "fed_peer_unreachable",
                    "message": "the computer of this pairing isn't connected yet",
                    "detail": {"retryable": true},
                }))))
            }
            Op::CallosumRemotePairingBatchOpen => Some(Ok(local_reply(&request))),
            op => replies(op),
        }
    })
}

/// A window whose row shows the code, in an app that can go along. `made`
/// when this computer has an approval key already.
fn at_code(seen: &CallsSeen, how: Answers, made: bool) -> Runtime<App> {
    let mut rt = before_code(seen, how, made);
    notice(&mut rt, code());
    rt
}

fn before_code(seen: &CallsSeen, how: Answers, made: bool) -> Runtime<App> {
    let mut rt = unpaired(seen);
    watch(&mut rt, seen, Vec::new(), false);
    rt.update(|s, _| {
        s.computer_call = Some(answers(seen, how));
        s.data.approval_keys.test_store(made);
        s.panes.computers.account.batch.device_key = Some(device_key());
        s.data.computers.introduction_epoch = how.both.then_some(2);
    });
    key(&mut rt, "p");
    rt
}

const BOX: &str = "Test workshop may also add computers to Test station";

/// Whether the box under the code is drawn ticked; none while there is no box.
fn ticked(rt: &Runtime<App>) -> Option<bool> {
    let elements = rt.elements();
    let line = elements
        .iter()
        .find(|e| !e.exiting && e.role == "checkbox" && e.label.as_deref() == Some(BOX))?;
    let inside = format!("{}/", line.path);
    let filled = rt.state.palette.picked_mark;
    let marks = |e: &rune::ElementInfo| e.path.starts_with(&inside) && e.fill == filled;
    Some(elements.iter().any(marks))
}

const BOTH: Answers = Answers {
    turns_down: None,
    misses: 0,
    both: true,
};

/// The box and "They match", by pointer or key: ticked, one request allows
/// both, so the computer asks once; left alone, the request is the one that
/// names the app and nothing else.
#[test]
fn together_a_ticked_box_goes_with_they_match() {
    for by_key in [false, true] {
        for ticks in [false, true] {
            let seen = CallsSeen::default();
            let mut rt = at_code(&seen, BOTH, true);
            assert!(shows(&rt, LINE));
            assert_eq!(ticked(&rt), Some(false), "ticked beforehand");
            crate::gate::take_authorized();
            let mut go = |label: &str, letter: &str| {
                rt.frame(0.6);
                if by_key {
                    key(&mut rt, letter);
                } else {
                    hit(&mut rt, label);
                }
                settle(&mut rt, 2);
            };
            // On, off and, where it is to stay on, on again.
            go(BOX, "b");
            go(BOX, "b");
            if ticks {
                go(BOX, "b");
            }
            assert_eq!(ticked(&rt), Some(ticks), "key: {by_key}");
            assert!(confirms(&seen).is_empty());
            rt.frame(0.6);
            if by_key {
                key(&mut rt, "m");
            } else {
                hit(&mut rt, "They match");
            }
            settle(&mut rt, 2);
            let sent = confirms(&seen);
            assert_eq!(sent.len(), 1, "key: {by_key}");
            assert!(sent[0]["app"]["device_key"].is_string());
            let allows = sent[0].get("allow_introductions");
            assert_eq!(allows, ticks.then_some(&Value::Bool(true)));
            assert_eq!(sent[0].get("allow_remote_pairing"), None);
            let passed = crate::gate::take_authorized();
            assert_eq!(passed.len(), 1);
            assert_eq!(
                passed[0].choice.ends_with("; may add computers here"),
                ticks
            );
            assert_eq!(ticked(&rt), None, "the answer has gone");
        }
    }
}

/// What goes is what the box showed when "They match" was pressed: a tick
/// that comes or goes before the button is let go sends nothing.
#[test]
fn together_a_tick_that_changes_under_they_match_sends_nothing() {
    for before in [false, true] {
        let seen = CallsSeen::default();
        let mut rt = at_code(&seen, BOTH, true);
        if before {
            key(&mut rt, "b");
        }
        assert_eq!(ticked(&rt), Some(before));
        rt.frame(0.6);
        let [x, y, w, h] = labelled(&rt, "They match").unwrap();
        rt.pointer_move(x + w / 2., y + h / 2.);
        rt.pointer_down(x + w / 2., y + h / 2.);
        rt.frame(0.);
        key(&mut rt, "b");
        assert_eq!(ticked(&rt), Some(!before));
        rt.pointer_up(x + w / 2., y + h / 2.);
        settle(&mut rt, 2);
        assert!(confirms(&seen).is_empty(), "ticked before: {before}");
        rt.frame(0.6);
        hit(&mut rt, "They match");
        assert_eq!(confirms(&seen).len(), 1);
    }
}

/// The box stands only while the service says that one answer takes both and
/// the app goes along. Once either is gone, so is the box, and its key and
/// its tick do nothing.
#[test]
fn together_the_box_goes_with_what_it_needs() {
    let seen = CallsSeen::default();
    let mut rt = at_code(&seen, Answers::default(), true);
    assert_eq!(ticked(&rt), None, "the service doesn't say it takes both");
    key(&mut rt, "b");
    assert_eq!(ticked(&rt), None);

    for app_goes in [false, true] {
        let seen = CallsSeen::default();
        let mut rt = at_code(&seen, BOTH, true);
        key(&mut rt, "b");
        assert_eq!(ticked(&rt), Some(true));
        rt.update(|s, _| {
            if app_goes {
                s.panes.computers.account.batch.device_key = None;
            } else {
                let generation = s.data.computer_pairing.generation();
                s.data.computer_pairing.change(generation, |session| {
                    session.app_may_allow_introductions = false;
                });
            }
        });
        settle(&mut rt, 2);
        assert_eq!(ticked(&rt), None);
        rt.frame(0.6);
        key(&mut rt, "b");
        key(&mut rt, "m");
        settle(&mut rt, 2);
        let sent = confirms(&seen);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].get("allow_introductions"), None);
        assert_eq!(sent[0].get("app").is_some(), !app_goes);
    }
}

/// The tick is for one pairing: the next one's box stands empty.
#[test]
fn together_the_next_pairing_begins_without_the_tick() {
    let seen = CallsSeen::default();
    let mut rt = at_code(&seen, BOTH, true);
    key(&mut rt, "b");
    assert_eq!(ticked(&rt), Some(true));
    notice(&mut rt, wire::Step::Expired { here: false });
    rt.frame(0.6);
    key(&mut rt, "p");
    notice(&mut rt, code());
    assert_eq!(ticked(&rt), Some(false));
}

/// The app is turned down: what the person ticked still goes with the answer
/// for the two computers, and nothing that they didn't.
#[test]
fn together_a_refusal_of_the_app_keeps_the_tick() {
    let seen = CallsSeen::default();
    let how = Answers {
        turns_down: Some("fed_not_authorized"),
        ..BOTH
    };
    let mut rt = at_code(&seen, how, true);
    key(&mut rt, "b");
    rt.frame(0.6);
    key(&mut rt, "m");
    settle(&mut rt, 2);
    let sent = confirms(&seen);
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[1],
        json!({"allow_introductions": true, "match": true, "window_id": WINDOW})
    );
}

fn params(seen: &CallsSeen, op: Op) -> Vec<Value> {
    let read = |body: &[u8]| serde_json::from_slice::<Value>(body).unwrap()["params"].clone();
    seen.0
        .borrow()
        .iter()
        .filter(|(sent, ..)| *sent == op)
        .map(|(_, body, _)| read(body))
        .collect()
}

fn confirms(seen: &CallsSeen) -> Vec<Value> {
    params(seen, Op::CallosumPairConfirm)
}

/// The requests to add the app.
fn batches(seen: &CallsSeen) -> Vec<Value> {
    params(seen, Op::CallosumRemotePairingBatchOpen)
}

/// The app's own side ended for this computer, as the account library's run
/// reports it.
fn side_ends(rt: &mut Runtime<App>, state: BatchTargetState, confirmer_state: ConfirmerState) {
    let target = target_key();
    let progress = BatchProgress {
        batch_id: Some(LowerHex([0x42; 16])),
        targets: vec![BatchTarget {
            computer: BatchConsentTarget {
                target_key: LowerHex(*target.as_bytes()),
                name: Some(NAME.into()),
                offered_name: None,
                short_fingerprint: target.fingerprint()[..8].into(),
                excluded: None,
            },
            state,
            confirmer_state,
            confirmer_code: None,
            attempt_ref: None,
        }],
        end: Some(BatchEnd::Finished(BatchOutcome::Completed)),
    };
    rt.update(|s, _| {
        let account = &mut s.panes.computers.account;
        account.batch.report_for_test(BATCH, progress);
    });
    settle(rt, 3);
}

fn added(rt: &mut Runtime<App>) {
    side_ends(rt, BatchTargetState::Granted, ConfirmerState::Granted);
}

fn facts() -> PairingFacts {
    PairingFacts {
        computer: "01".repeat(32),
        device_fingerprint: TEST_DEVICE_FINGERPRINT.into(),
        pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
    }
}

/// The computer says over its new link that it holds no key of this desktop.
fn read_there(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let none = StatusReply::None(facts());
        s.data.approval_keys.test_status_over(&id(), 1, none);
    });
    settle(rt, 2);
}

/// Takes the planned confirmation of the approval key, with what it sends.
fn key_confirmation(rt: &mut Runtime<App>) -> (Ticket, Value) {
    let mut taken = None;
    rt.update(|s, _| taken = s.data.approval_keys.test_take_action());
    let Some(Step::Confirm(ticket, plan)) = taken else {
        panic!("no confirmation of the approval key");
    };
    let sent = plan.for_test_connection(None).unwrap().1.clone();
    (ticket, sent)
}

/// Once this computer accepts the answer, a later deadline for the same
/// code gives the other computer time, not a second chance to answer here.
#[test]
fn a_local_match_waits_for_the_peer_without_a_second_answer() {
    let seen = CallsSeen::default();
    let mut rt = before_code(&seen, Answers::default(), true);
    let ours = |confirm_by| wire::Step::Code {
        code: "082 917".into(),
        confirm_by,
        peer_confirmed: false,
        takes_place_of: None,
    };
    notice(&mut rt, ours(4_000_000_120_000));
    assert!(shows(&rt, LINE));
    key(&mut rt, "m");
    settle(&mut rt, 3);
    assert_eq!(confirms(&seen).len(), 1);
    assert!(confirms(&seen)[0]["app"]["device_key"].is_string());
    notice(&mut rt, ours(4_000_000_128_000));
    let offered = drawn(&rt, "They match");
    read_it(&mut rt);
    key(&mut rt, "m");
    key(&mut rt, "n");
    assert_eq!(
        confirms(&seen).len(),
        1,
        "a repeated code offered {offered:?}"
    );
    assert_eq!(offered, None);
    assert!(shows(&rt, "Now answer on Test workshop"));
    assert!(batches(&seen).is_empty());
    notice(
        &mut rt,
        wire::Step::Code {
            code: "082 917".into(),
            confirm_by: 4_000_000_128_000,
            peer_confirmed: true,
            takes_place_of: None,
        },
    );
    assert!(shows(&rt, "Both computers say they match."));
    assert!(batches(&seen).is_empty());
    computers_paired(&mut rt);
    assert_eq!(batches(&seen).len(), 1);
}

/// From the code to "ready" with one press. Four requests change something,
/// each once: the pairing, adding the app, its approval key, and the other
/// computer's vault.
#[test]
fn together_one_press_goes_from_the_code_to_ready() {
    let seen = CallsSeen::default();
    let mut rt = at_code(&seen, Answers::default(), true);
    assert!(shows(&rt, LINE));
    crate::gate::take_authorized();
    key(&mut rt, "m");
    settle(&mut rt, 2);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "callosum.pairing_computer_confirm");
    assert_eq!(passed[0].target, WINDOW.to_string());
    let named = rt.state.data.approval_keys.test_fingerprint();
    assert_eq!(
        passed[0].choice,
        format!("match; app {}; approval key {named}", device_key())
    );
    let sent = confirms(&seen);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["app"]["device_key"], device_key());
    let approval_key = sent[0]["app"]["approval_key"].clone();
    assert!(approval_key.is_string());
    assert!(batches(&seen).is_empty());

    computers_paired(&mut rt);
    assert!(shows(&rt, TITLE) && shows(&rt, ADDING));
    assert_eq!(drawn(&rt, "Pair this app"), None);
    assert_eq!(drawn(&rt, "Not now"), Some(true));
    let sent = batches(&seen);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["window_id"], WINDOW);
    assert_eq!(sent[0]["device_key"], device_key());
    settle(&mut rt, 3);
    let account = &rt.state.panes.computers.account;
    assert_eq!(account.batch.started_for_test(), Some(BATCH));
    assert!(planned(&rt).is_empty(), "the key went before the app");

    added(&mut rt);
    assert!(shows(&rt, ADDING));
    read_there(&mut rt);
    wait(&mut rt, 1.1);
    assert_eq!(planned(&rt), ["confirm"]);
    let (ticket, sent) = key_confirmation(&mut rt);
    assert_eq!(sent["window_id"], WINDOW);
    assert_eq!(sent["approval_key"], approval_key);
    assert_eq!(sent["computer"], id());
    rt.update(|s, _| {
        let registered = ConfirmReply::Registered(RegisteredFacts {
            pairing: facts(),
            approval_key_fingerprint: s.data.approval_keys.test_fingerprint(),
        });
        let keys = &mut s.data.approval_keys;
        keys.test_confirmed(&ticket, Ok(registered));
    });
    settle(&mut rt, 2);
    assert_eq!(planned(&rt), ["vault"]);
    assert!(shows(&rt, ADDING), "ready before it is");
    rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        keys.test_vault_stored_for_permissions();
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, READY));
    assert_eq!(drawn(&rt, "Done"), Some(true));
    assert!(planned(&rt).is_empty());
    assert_eq!((confirms(&seen).len(), batches(&seen).len()), (1, 1));
    assert!(crate::gate::take_authorized().is_empty(), "a second press");
    let computers = &rt.state.panes.computers;
    assert!(computers.together.is_over());
    assert_eq!(computers.one_step.owner, None);
}

/// Connected Devices takes no app along, as an older one: the two computers
/// alone are asked for on the same press, and the row ends at its own button.
#[test]
fn together_a_refusal_of_the_app_ends_at_the_rows_own_button() {
    let seen = CallsSeen::default();
    let how = Answers {
        turns_down: Some("fed_bad_request"),
        ..Answers::default()
    };
    let mut rt = at_code(&seen, how, true);
    key(&mut rt, "m");
    settle(&mut rt, 2);
    let sent = confirms(&seen);
    assert_eq!(sent.len(), 2);
    assert!(sent[0].get("app").is_some());
    assert_eq!(sent[1], json!({"match": true, "window_id": WINDOW}));
    let session = rt.state.data.computer_pairing.session.as_ref();
    assert_eq!(session.unwrap().refusal, None);
    computers_paired(&mut rt);
    settle(&mut rt, 3);
    assert!(shows(&rt, TITLE) && shows(&rt, NEXT));
    assert!(!shows(&rt, ADDING));
    assert_eq!(drawn(&rt, "Pair this app"), Some(true));
    wait(&mut rt, 4.);
    assert!(batches(&seen).is_empty());
    assert!(planned(&rt).is_empty());
}

/// The person's no pairs nothing and asks nothing again, and the strip says
/// so as it always does.
#[test]
fn together_a_no_asks_nothing_again() {
    let seen = CallsSeen::default();
    let how = Answers {
        turns_down: Some("fed_operator_confirmation_refused"),
        ..Answers::default()
    };
    let mut rt = at_code(&seen, how, true);
    key(&mut rt, "m");
    settle(&mut rt, 2);
    assert_eq!(confirms(&seen).len(), 1);
    assert!(shows(
        &rt,
        "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was paired."
    ));
}

/// The line under the code names only what will be sent.
#[test]
fn together_the_line_names_only_what_goes_along() {
    for (system, made, line) in [
        (System::Mac, true, Some(LINE)),
        // The Secure Enclave makes one without asking.
        (System::Mac, false, Some(LINE)),
        (System::Windows, true, Some(LINE)),
        // Windows Hello would ask while it makes one.
        (System::Windows, false, Some(LINE_WITHOUT_KEY)),
        (System::Linux, true, None),
    ] {
        let seen = CallsSeen::default();
        let mut rt = at_code(&seen, Answers::default(), made);
        rt.update(|s, _| {
            s.data.approval_keys.system = system;
            s.data.approval_keys.changed();
        });
        settle(&mut rt, 2);
        for words in [LINE, LINE_WITHOUT_KEY] {
            assert_eq!(shows(&rt, words), line == Some(words), "{system:?} {made}");
        }
    }
    let seen = CallsSeen::default();
    let mut rt = at_code(&seen, Answers::default(), true);
    rt.update(|s, _| {
        let account = &mut s.panes.computers.account;
        account.paired_for_test(vec![id()]);
    });
    settle(&mut rt, 2);
    assert!(!shows(&rt, LINE), "the app is paired already");
}

/// A key that isn't there yet is made first, on the same press, and the
/// request names it.
#[test]
fn together_a_missing_key_is_made_before_anything_is_sent() {
    let seen = CallsSeen::default();
    let mut rt = at_code(&seen, Answers::default(), false);
    key(&mut rt, "m");
    settle(&mut rt, 2);
    assert_eq!(planned(&rt), ["make key"]);
    assert!(confirms(&seen).is_empty());
    assert!(
        labelled(&rt, "They match").is_none(),
        "it can be pressed again"
    );
    rt.update(|s, _| s.data.approval_keys.test_make_for_pairing());
    settle(&mut rt, 2);
    let sent = confirms(&seen);
    assert_eq!(sent.len(), 1);
    assert!(sent[0]["app"]["approval_key"].is_string());
}

/// A computer that just paired needs a moment to connect: the same request
/// goes again after one second and then two, with the same one-use id.
#[test]
fn together_a_computer_not_connected_yet_is_asked_the_same_again() {
    let seen = CallsSeen::default();
    let how = Answers {
        misses: 2,
        ..Answers::default()
    };
    let mut rt = at_code(&seen, how, true);
    key(&mut rt, "m");
    computers_paired(&mut rt);
    assert_eq!(batches(&seen).len(), 1);
    assert!(shows(&rt, ADDING));
    wait(&mut rt, 1.1);
    assert_eq!(batches(&seen).len(), 2);
    wait(&mut rt, 1.);
    assert_eq!(batches(&seen).len(), 2, "it didn't wait two seconds");
    wait(&mut rt, 1.2);
    let sent = batches(&seen);
    assert_eq!(sent.len(), 3);
    assert!(sent.iter().all(|open| *open == sent[0]));
    wait(&mut rt, 4.);
    assert_eq!(batches(&seen).len(), 3);
}

/// "Not now" stops what wasn't sent, and the row shows a computer paired that
/// far. A connection to the daemon that was replaced stops it too, and leaves
/// the row at its own button.
#[test]
fn together_not_now_and_a_new_connection_stop_the_rest() {
    for not_now in [true, false] {
        let seen = CallsSeen::default();
        let how = Answers {
            misses: 1,
            ..Answers::default()
        };
        let mut rt = at_code(&seen, how, true);
        key(&mut rt, "m");
        computers_paired(&mut rt);
        read_it(&mut rt);
        assert!(shows(&rt, ADDING));
        if not_now {
            hit(&mut rt, "Not now");
        } else {
            rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(9));
            settle(&mut rt, 2);
        }
        assert!(!shows(&rt, ADDING));
        assert_eq!(shows(&rt, TITLE), !not_now);
        assert_eq!(drawn(&rt, "Pair this app"), Some(true));
        wait(&mut rt, 4.);
        assert_eq!(batches(&seen).len(), 1);
        assert!(planned(&rt).is_empty());
        assert!(rt.state.panes.computers.together.is_over());
        assert_eq!(rt.state.panes.computers.one_step.owner, None);
    }
}

/// The app wasn't let in in time: the reason and a new try, with nothing sent
/// for the approval key.
#[test]
fn together_an_end_without_the_app_says_why_and_offers_a_new_try() {
    let seen = CallsSeen::default();
    let mut rt = at_code(&seen, Answers::default(), true);
    key(&mut rt, "m");
    computers_paired(&mut rt);
    settle(&mut rt, 3);
    side_ends(&mut rt, BatchTargetState::Expired, ConfirmerState::Expired);
    assert!(shows(&rt, "The time to finish pairing ran out."));
    assert_eq!(drawn(&rt, "Try again"), Some(true));
    assert!(planned(&rt).is_empty());
}

/// Leaving the page, and closing the window it began in, stop nothing: what
/// was allowed goes out, and another window shows how it stands.
#[test]
fn together_it_goes_on_without_its_page_or_its_window() {
    const B: &str = "b";
    let seen = CallsSeen::default();
    let mut rt = at_code(&seen, Answers::default(), true);
    let pane = pane_id(&rt);
    rt.update(|s, _| {
        s.open_test_window(B);
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some(B)).gate = Gate::settled(now);
    });
    key(&mut rt, "m");
    // The row closes, then its window, before the computers are paired.
    press(&mut rt, Key::Left);
    rt.update(|s, _| crate::placement::forget_window(s, None));
    rt.set_window_key(Some(B));
    settle(&mut rt, 2);
    computers_paired(&mut rt);
    assert_eq!(batches(&seen).len(), 1);
    settle(&mut rt, 3);
    rt.update(|s, tx| {
        let window = s.windows.id_of(tx.window_key());
        disclose(s, window, pane, &id(), Disclosure::Open);
    });
    settle(&mut rt, 2);
    assert!(shows(&rt, ADDING), "the other window doesn't show it");
    let owner = &rt.state.panes.computers.one_step.owner;
    assert_eq!(*owner, Some(Owner::Together));
    added(&mut rt);
    read_there(&mut rt);
    wait(&mut rt, 1.1);
    let (_, sent) = key_confirmation(&mut rt);
    assert_eq!(sent["window_id"], WINDOW);
}
