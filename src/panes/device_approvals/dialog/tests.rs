use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::wire::Op;
use alfonso_core::wire::device_approvals::{cards, tests::case};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::holder::pane_key;
use crate::panes::device_approvals::calls::{Calls, land, requests};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::views::Component;

fn approvals(s: &mut App, tx: &mut Tx) {
    crate::live_device_approval_readings(s);
    let held = &mut s.data.device_approvals;
    let mut pending = held.pending();
    pending[0].code = Some("111122223333".into());
    held.begin_read();
    held.landed(Ok((pending.into(), vec![])));
    crate::pane_alone(s, Component::DeviceApprovals);
    tx.focus(pane_key(2), false);
}

fn window() -> Runtime<App> {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        approvals(s, tx);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn tap(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} should be drawn"));
    click(rt, rect);
}

fn type_code(rt: &mut Runtime<App>, typed: &str) {
    press(rt, Key::Text(typed.into()));
}

fn answer_request(id: &str, kind: &str, decision: &str, code: Option<&str>) -> (Op, Value) {
    let mut params = json!({"kind":kind,"decision":decision,"id":id});
    if let Some(code) = code {
        params["code"] = code.into();
    }
    (
        Op::CallosumDeviceApprovalAnswer,
        json!({"method":"callosum.device_approval_answer", "params":params}),
    )
}

fn read_request() -> (Op, Value) {
    (
        Op::CallosumDeviceApprovalsRead,
        json!({"method":"callosum.device_approvals_read", "params":{}}),
    )
}

fn closed(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().dialog.is_none() && rect_of(rt, crate::dialog::SURFACE).is_none()
}

fn typed(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(FIELD) && !e.exiting)?
        .text
}

#[test]
fn either_card_button_or_key_opens_its_question_without_sending_and_only_for_answerable_cards() {
    for (action, question) in [
        ("approve", "Let “Office computer” join your account?"),
        ("cancel", "Cancel “Office computer”’s request to join?"),
    ] {
        for pointer in [true, false] {
            let mut rt = window();
            let shortcut = Key::Text(action[..1].into());
            press(&mut rt, shortcut.clone());
            assert!(closed(&rt), "a shortcut with no reached card opens nothing");
            if pointer {
                tap(&mut rt, &format!("device-{action}-2-0"));
            } else {
                press(&mut rt, Key::Down);
                press(&mut rt, shortcut);
            }
            assert!(
                top_of(&rt, question).is_some(),
                "{action} opens its question"
            );
            assert!(requests(&rt).is_empty(), "opening a question sends nothing");

            if pointer {
                tap(&mut rt, "dialog-close");
            } else {
                press(&mut rt, Key::Escape);
            }
            assert!(closed(&rt));
            assert!(requests(&rt).is_empty(), "closing a question sends nothing");
        }
    }

    let mut rt = window();
    rt.update(|s, _| {
        let card = s.data.device_approvals.pending().remove(0);
        s.data.device_approvals.sending(&card);
    });
    press(&mut rt, Key::Down);
    for (letter, action) in [("a", "approve"), ("c", "cancel")] {
        // While its answer is on the way, a card's buttons keep their places.
        tap(&mut rt, &format!("device-{action}-2-0"));
        assert!(closed(&rt), "a press opens nothing meanwhile");
        press(&mut rt, Key::Text(letter.into()));
        assert!(closed(&rt), "an unanswerable card cannot open its answer");
    }
    assert!(requests(&rt).is_empty());
}

#[test]
fn return_on_the_focused_close_control_closes_without_sending() {
    let mut rt = window();
    tap(&mut rt, "device-cancel-2-0");
    rt.update(|_, tx| tx.focus("dialog-close", true));
    settle(&mut rt, 2);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some("dialog-close"))
    );
    press(&mut rt, Key::Enter);
    assert!(closed(&rt));
    assert!(
        requests(&rt).is_empty(),
        "Return on Close did not authorize an answer"
    );
}

#[test]
fn join_approval_rejects_a_short_code_and_return_or_the_button_gates_only_the_digits() {
    for (by_button, code) in [(false, "1234 5678 9012"), (true, "1234-5678-9012")] {
        let mut rt = window();
        let id = rt.state.data.device_approvals.pending()[0].id.clone();
        tap(&mut rt, "device-approve-2-0");
        type_code(&mut rt, "1234-5678 901");
        press(&mut rt, Key::Enter);
        assert!(requests(&rt).is_empty());
        assert!(top_of(&rt, "Type all 12 digits of the code.").is_some());
        // The code entry keeps only the digits it was given.
        assert_eq!(typed(&rt).as_deref(), Some("12345678901"));

        for _ in 0..11 {
            press(&mut rt, Key::Backspace);
        }
        assert_eq!(typed(&rt).as_deref(), Some(""));
        type_code(&mut rt, code);
        assert_eq!(typed(&rt).as_deref(), Some("123456789012"));
        let send = |rt: &mut Runtime<App>| {
            if by_button {
                tap(rt, SEND);
            } else {
                press(rt, Key::Enter);
            }
        };
        rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
        send(&mut rt);
        assert!(
            requests(&rt).is_empty(),
            "an answer cannot pass an unsettled gate"
        );
        rt.update(|s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            *s.windows.first_mut().presses = Default::default();
        });
        send(&mut rt);
        assert_eq!(
            requests(&rt),
            [answer_request(&id, "join", "approve", Some("123456789012"))]
        );
    }
}

#[test]
fn a_device_approval_answer_and_its_retry_use_the_revision_shown_in_the_dialog() {
    let mut rt = window();
    let (mut list, unreadable) = cards(&case("pair_read_marks_a_computer")["reply"]).unwrap();
    assert!(unreadable.is_empty());
    let shown = list.cards.remove(2);
    rt.update(|s, _| {
        s.data
            .device_approvals
            .landed(Ok((vec![shown.clone()].into(), vec![])));
    });
    rt.frame(0.);
    tap(&mut rt, "device-approve-2-0");
    assert!(top_of(&rt, "Let “Studio computer” join your account?").is_some());

    // The list can receive a newer revision while the question is open.
    let mut newer = shown;
    newer.revision = Some("2".into());
    rt.update(|s, _| {
        s.data
            .device_approvals
            .landed(Ok((vec![newer].into(), vec![])));
    });
    let recorded = case("pair_approve_matching_revision")["request"].clone();
    type_code(&mut rt, recorded["params"]["code"].as_str().unwrap());
    press(&mut rt, Key::Enter);
    let expected = (Op::CallosumDeviceApprovalAnswer, recorded);
    let one = std::slice::from_ref(&expected);
    assert_eq!(requests(&rt).as_slice(), one, "the first answer");

    let refusal =
        serde_json::from_value(case("pair_bad_code_nothing_sent")["error"].clone()).unwrap();
    land(&mut rt, Err(CallError::Module(refusal)));
    assert!(!closed(&rt));
    let answers = |rt: &Runtime<App>| {
        requests(rt)
            .into_iter()
            .filter(|(op, _)| *op == Op::CallosumDeviceApprovalAnswer)
            .collect::<Vec<_>>()
    };
    assert_eq!(answers(&rt).as_slice(), one, "nothing retried on its own");
    press(&mut rt, Key::Enter);
    assert_eq!(
        answers(&rt),
        [expected.clone(), expected],
        "the person's retry"
    );
}

#[test]
fn cancelling_a_join_has_no_field_and_sends_without_a_code() {
    let mut rt = window();
    let id = rt.state.data.device_approvals.pending()[0].id.clone();
    tap(&mut rt, "device-cancel-2-0");
    assert!(rect_of(&rt, FIELD).is_none());
    press(&mut rt, Key::Enter);
    assert_eq!(requests(&rt), [answer_request(&id, "join", "cancel", None)]);
}

#[test]
fn either_removal_answer_requires_a_typed_code_and_sends_the_removal_kind() {
    for (action, decision) in [("approve", "approve"), ("cancel", "cancel")] {
        let mut rt = window();
        let id = rt.state.data.device_approvals.pending()[1].id.clone();
        tap(&mut rt, &format!("device-{action}-2-1"));
        press(&mut rt, Key::Enter);
        assert!(
            requests(&rt).is_empty(),
            "an empty removal code must not send"
        );
        assert!(top_of(&rt, "Type all 12 digits of the code.").is_some());
        type_code(&mut rt, "1234-5678 9012");
        press(&mut rt, Key::Enter);
        assert_eq!(
            requests(&rt),
            [answer_request(
                &id,
                "removal",
                decision,
                Some("123456789012")
            )]
        );
    }
}

#[test]
fn only_the_removal_card_shows_a_code_and_neither_cards_nor_dialogs_show_fingerprints() {
    let mut rt = window();
    let cards = rt.state.data.device_approvals.pending();
    let assert_public_words = |rt: &Runtime<App>| {
        let texts: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting)
            .flat_map(|e| [e.text, e.label].into_iter().flatten())
            .collect();
        let has = |private: &str| texts.iter().any(|line| line.contains(private));
        assert!(
            !has("111122223333") && !has("1111 2222 3333"),
            "a join's code was drawn"
        );
        assert!(
            !has("877037854794"),
            "a removal's code belongs to its card only"
        );
        assert_eq!(
            texts
                .iter()
                .filter(|line| line.contains("8770 3785 4794"))
                .count(),
            1
        );
        // Join cards carry no fingerprint; the removal card's must stay private.
        for card in cards.iter().filter(|card| !card.fingerprint.is_empty()) {
            assert!(
                !has(&card.fingerprint[..8]),
                "even a fingerprint prefix must stay private"
            );
        }
    };
    assert_public_words(&rt);
    for decide in ["approve", "cancel"] {
        tap(&mut rt, &format!("device-{decide}-2-0"));
        assert!(!closed(&rt));
        assert_public_words(&rt);
        press(&mut rt, Key::Escape);
        tap(&mut rt, &format!("device-{decide}-2-1"));
        assert!(
            rect_of(&rt, FIELD).is_some(),
            "a removal needs a code for either answer"
        );
        assert_public_words(&rt);
        press(&mut rt, Key::Escape);
    }
}

#[test]
fn taken_closes_the_dialog_and_the_read_shows_the_answered_card() {
    let mut rt = window();
    tap(&mut rt, "device-cancel-2-0");
    tap(&mut rt, SEND);
    assert!(top_of(&rt, "Sending…").is_none());
    rt.update(|s, _| crate::test_support::gate_later(s, 0.6));
    crate::screen_tests::let_pass(&mut rt, 0.6);
    assert!(top_of(&rt, "Sending…").is_some());
    land(&mut rt, Ok(br#"{"outcome":"taken"}"#.to_vec()));
    assert!(closed(&rt));
    assert_eq!(requests(&rt)[1], read_request());
    land(&mut rt, Ok(br#"{"approvals":[]}"#.to_vec()));
    assert!(top_of(&rt, "ANSWERED HERE").is_some());
    assert!(
        top_of(
            &rt,
            "“Office computer”: You cancelled it. It won’t join your account."
        )
        .is_some()
    );
    assert!(rect_of(&rt, "device-2-0").is_none());
    assert_eq!(requests(&rt).len(), 2);
}

#[test]
fn callosum_recordings_unconfirmed_removal_rereads_before_offering_another_answer() {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/device-approval-ops-v1.7/cases.json"
    ))
    .unwrap();
    let recorded = vectors["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "removal_approve_unconfirmed")
        .unwrap();
    let waiting = case("read_each_answerable_kind")["reply"].clone();

    for still_waiting in [true, false] {
        let mut rt = window();
        tap(&mut rt, "device-approve-2-1");
        type_code(
            &mut rt,
            recorded["request"]["params"]["code"].as_str().unwrap(),
        );
        tap(&mut rt, SEND);
        land(
            &mut rt,
            Err(CallError::Module(
                serde_json::from_value(recorded["error"].clone()).unwrap(),
            )),
        );
        assert!(closed(&rt));
        let words = "The answer went out, but nobody confirmed it. It may have counted.";
        assert!(top_of(&rt, words).is_some());
        assert!(rect_of(&rt, "device-approve-2-1").is_none());
        assert_eq!(
            requests(&rt),
            [
                (
                    Op::CallosumDeviceApprovalAnswer,
                    recorded["request"].clone()
                ),
                read_request()
            ]
        );

        let mut fresh = waiting.clone();
        if !still_waiting {
            fresh["approvals"].as_array_mut().unwrap().remove(1);
        }
        land(&mut rt, Ok(serde_json::to_vec(&fresh).unwrap()));
        assert!(top_of(&rt, words).is_none());
        assert_eq!(rect_of(&rt, "device-approve-2-1").is_some(), still_waiting);
        assert!(
            top_of(&rt, "ANSWERED HERE").is_none(),
            "the read does not prove who removed a request"
        );
        assert_eq!(requests(&rt).len(), 2, "nothing was sent a second time");
    }
}

#[test]
fn lost_answer_closes_and_blocks_another_answer_until_an_explicit_read_still_lists_the_card() {
    let mut rt = window();
    tap(&mut rt, "device-cancel-2-0");
    tap(&mut rt, SEND);
    land(&mut rt, Err(CallError::OutcomeUnknown("lost reply".into())));
    assert!(closed(&rt));
    let waiting = || Ok(serde_json::to_vec(&case("read_each_answerable_kind")["reply"]).unwrap());
    assert_eq!(requests(&rt)[1], read_request());
    land(&mut rt, waiting());
    for action in ["approve", "cancel"] {
        assert!(
            rect_of(&rt, &format!("device-{action}-2-0")).is_none(),
            "a lost answer must not offer another answer"
        );
    }
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Text("a".into()));
    assert!(
        closed(&rt),
        "the shortcut must not offer another answer either"
    );
    tap(&mut rt, "device-check-2-0");
    settle(&mut rt, 2);
    let sent = requests(&rt);
    assert_eq!(sent.len(), 3);
    assert_eq!(sent[1..], [read_request(), read_request()]);
    assert!(
        rect_of(&rt, "device-approve-2-0").is_none(),
        "checking did not answer or reopen anything"
    );
    land(&mut rt, waiting());
    assert!(rect_of(&rt, "device-approve-2-0").is_some());
    assert_eq!(
        requests(&rt),
        sent,
        "only the next person's answer could send again"
    );
}

#[test]
fn waiting_controls_in_place_device_approval() {
    use crate::test_support::waiting;

    let mut rt = window();
    tap(&mut rt, "device-cancel-2-0");
    rt.update(|_, tx| crate::ui::focus(tx, SEND));
    settle(&mut rt, 2);
    let answer = waiting::observe(
        &mut rt,
        SEND,
        |rt| {
            requests(rt)
                .first()
                .is_some_and(|(op, _)| *op == Op::CallosumDeviceApprovalAnswer)
        },
        |rt| land(rt, Err(CallError::OutcomeUnknown("lost reply".into()))),
        closed,
    );
    let still_listed =
        || Ok(serde_json::to_vec(&case("read_each_answerable_kind")["reply"]).unwrap());
    assert_eq!(requests(&rt)[1], read_request());
    land(&mut rt, still_listed());
    let check = "device-check-2-0";
    rt.update(|_, tx| crate::ui::focus(tx, check));
    settle(&mut rt, 2);
    let checked = waiting::observe(
        &mut rt,
        check,
        |rt| requests(rt).get(2) == Some(&read_request()),
        |rt| land(rt, still_listed()),
        |rt| rect_of(rt, "device-approve-2-0").is_some(),
    );
    for (key, report) in [(SEND, answer), (check, checked)] {
        assert!(
            report.while_waiting().is_empty(),
            "{key}: {:#?}",
            report.while_waiting()
        );
        assert_eq!(report.focus_problem(), None, "{key}");
    }
    assert_eq!(requests(&rt).len(), 3);
}

#[test]
fn a_refusal_leaves_the_text_and_reason_and_a_double_click_or_repeat_does_not_resend() {
    let mut rt = window();
    tap(&mut rt, "device-approve-2-0");
    type_code(&mut rt, "1234-5678 9012");
    let button = rect_of(&rt, SEND).unwrap();
    click(&mut rt, button);
    let refusal = serde_json::from_value(case("bad_code_nothing_sent")["error"].clone()).unwrap();
    land(&mut rt, Err(CallError::Module(refusal)));
    assert!(!closed(&rt));
    assert_eq!(typed(&rt).as_deref(), Some("123456789012"));
    assert!(top_of(&rt, "That code doesn’t match. Nothing was sent.").is_some());
    assert_eq!(
        requests(&rt).len(),
        2,
        "a refusal sent a read, not another answer"
    );
    click(&mut rt, button);
    rt.update(|_, tx| tx.focus(FIELD, false));
    settle(&mut rt, 2);
    rt.repeat_key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert_eq!(
        requests(&rt).len(),
        2,
        "neither another click nor a held Return sends"
    );
}

#[test]
fn a_window_driven_by_a_script_sends_neither_revoke_nor_device_answer() {
    let mut rt = window();
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only();
        crate::live_permission_readings(s);
        crate::pane_outside(s, Component::Permissions);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Down);
    tap(&mut rt, "permission-revoke-2-0");
    rt.update(|_, tx| tx.focus(pane_key(2), false));
    press(&mut rt, Key::Delete);
    assert!(
        requests(&rt).is_empty(),
        "a scripted revoke left the window"
    );

    rt.update(approvals);
    settle(&mut rt, 3);
    tap(&mut rt, "device-approve-2-0");
    type_code(&mut rt, "1234-5678 9012");
    press(&mut rt, Key::Enter);
    tap(&mut rt, SEND);
    assert!(
        requests(&rt).is_empty(),
        "a scripted answer left the window"
    );
}

#[test]
fn the_design_sample_sends_nothing_and_both_controls_say_there_is_no_link() {
    let mut rt = window();
    rt.update(|s, _| s.model.source = Source::Sample);
    tap(&mut rt, "device-approve-2-0");
    type_code(&mut rt, "1234-5678 9012");
    press(&mut rt, Key::Enter);
    assert!(top_of(&rt, "There is no link to CortexKit. Nothing was sent.").is_some());
    assert!(requests(&rt).is_empty());

    rt.update(|s, tx| {
        s.close_dialog(tx.window_key());
        crate::live_permission_readings(s);
        crate::pane_outside(s, Component::Permissions);
        s.model.source = Source::Sample;
        tx.focus(pane_key(2), false);
    });
    press(&mut rt, Key::Down);
    // A logical key alone stops at the computer check. Use the physical
    // shortcut to reach the offline Revoke path in the sample.
    rt.key_with(
        Key::Backspace.into(),
        rune::PhysicalKeyCode::Backspace,
        None,
    );
    rt.frame(0.);
    assert!(top_of(&rt, "There is no link to CortexKit.").is_some());
    assert!(requests(&rt).is_empty());
}

/// The digits the code entry's cells show, left to right.
fn cells(rt: &Runtime<App>) -> String {
    // The entry's one field lies over its cells.
    let [x, y, w, h] = rect_of(rt, FIELD).expect("the code entry");
    let mut shown: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            !e.exiting
                && e.text
                    .as_deref()
                    .is_some_and(|t| t.len() == 1 && t.bytes().all(|b| b.is_ascii_digit()))
                && (x..=x + w).contains(&e.rect[0])
                && (y..=y + h).contains(&e.rect[1])
        })
        .map(|e| (e.rect[0], e.text.unwrap_or_default()))
        .collect();
    shown.sort_by(|a, b| a.0.total_cmp(&b.0));
    shown.into_iter().map(|(_, digit)| digit).collect()
}

#[test]
fn the_code_entry_fills_its_cells_in_order_steps_back_and_takes_a_pasted_code() {
    let mut rt = window();
    let id = rt.state.data.device_approvals.pending()[0].id.clone();
    tap(&mut rt, "device-approve-2-0");
    let field = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(FIELD) && !e.exiting)
        .expect("the code entry");
    assert_eq!(
        field.label.as_deref(),
        Some("Code, 12 digits"),
        "a screen reader meets one field"
    );
    assert!(field.focused, "the code entry takes the keyboard");

    for key in ["6", "1", "x", "3", "-", " ", "0"] {
        type_code(&mut rt, key);
    }
    assert_eq!(typed(&rt).as_deref(), Some("6130"), "only digits are taken");
    assert_eq!(cells(&rt), "6130");
    press(&mut rt, Key::Backspace);
    assert_eq!(typed(&rt).as_deref(), Some("613"));
    assert_eq!(cells(&rt), "613", "Backspace steps back one cell");
    press(&mut rt, Key::Home);
    type_code(&mut rt, "0");
    assert_eq!(
        typed(&rt).as_deref(),
        Some("6130"),
        "the cells fill in order"
    );

    tap(&mut rt, SEND);
    rt.update(|_, tx| tx.focus(FIELD, false));
    settle(&mut rt, 2);
    press(&mut rt, Key::Enter);
    assert!(requests(&rt).is_empty(), "Approve waits for all 12 digits");

    rt.paste("6130-8098-6999");
    rt.frame(0.);
    assert_eq!(typed(&rt).as_deref(), Some("613080986999"));
    assert_eq!(cells(&rt), "613080986999", "a pasted code fills every cell");
    type_code(&mut rt, "5");
    assert_eq!(
        typed(&rt).as_deref(),
        Some("613080986999"),
        "twelve at most"
    );
    for _ in 0..12 {
        press(&mut rt, Key::Backspace);
    }
    assert_eq!(cells(&rt), "");
    rt.paste("6130 8098 6999");
    rt.frame(0.);
    assert_eq!(cells(&rt), "613080986999");

    rt.update(|s, _| *s.windows.first_mut().presses = Default::default());
    tap(&mut rt, SEND);
    assert_eq!(
        requests(&rt),
        [answer_request(&id, "join", "approve", Some("613080986999"))]
    );
}
