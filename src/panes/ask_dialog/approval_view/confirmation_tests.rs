use std::cell::{Cell, RefCell};
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::vault_access_view;
use alfonso_core::vault_view::CONFIRMATION_WAITING;
use alfonso_core::wire::{Op, consent, vault_approval, vault_cards::home};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;
use tokio::sync::oneshot;

use super::{CONFIRMED_HOME, install, record};
use crate::screen_tests::{click, let_pass, rect_of, top_of, window_of};
use crate::source::VaultHomeReply;
use crate::state::App;

const FIRST: &str = "option-1";
const SECOND: &str = "option-2";
const DECLINED: &str = "You didn’t confirm. Nothing was allowed.";
const APPROVED: &str = "Approved. It can use this access now.";

type Sender = oneshot::Sender<Result<Vec<u8>, CallError>>;
type Calls = Rc<RefCell<Vec<(Op, Vec<u8>, Option<Sender>)>>>;

fn until(rt: &mut Runtime<App>, waiting: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..80 {
        if ready(rt) {
            return;
        }
        rt.frame(0.025);
    }
    panic!("timed out waiting for {waiting}");
}

fn number(rt: &mut Runtime<App>) {
    key(rt, Key::Text("1".into()));
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.025);
}

fn window(home_body: &'static [u8]) -> (Runtime<App>, String, Calls) {
    window_on(consent::card(&record("grant")).unwrap(), home_body)
}

fn window_on(card: consent::Card, home_body: &'static [u8]) -> (Runtime<App>, String, Calls) {
    let mut rt = window_of((1440., 900.));
    let calls = Calls::default();
    let send = calls.clone();
    let id = card.id.clone();
    rt.update(move |s, _| {
        install(s, card, false);
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.vault_home_read = Some(Box::new(move |serial| {
            Some(VaultHomeReply {
                serial,
                home: home::decode(home_body),
            })
        }));
        s.panes.ask_dialog.vault_wire = Some(Rc::new(move |op, bytes| {
            let (sender, receiver) = oneshot::channel();
            send.borrow_mut().push((op, bytes, Some(sender)));
            receiver
        }));
    });
    until(&mut rt, "the access card", |rt| {
        rect_of(rt, FIRST).is_some()
    });
    let _ = crate::gate::take_authorized();
    (rt, id, calls)
}

/// On the vault's home in confirm mode, one press sends the vault's grant
/// with the card's id and, once it lands, Cingulate's answer naming the
/// choice alone, as Cingulate's sample records it. The answer used to carry
/// the vault's envelope too; Cingulate now refuses any member but the choice.
#[test]
fn vault_confirmation_secret_sends_the_grant_then_the_choice_alone_and_closes() {
    let served: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/desktop-vault-cards-v1/desktop-list-pending-reply.json"
    ))
    .unwrap();
    let card = consent::card(&served["result"]["records"][0]).unwrap();
    let (mut rt, id, calls) = window_on(card, CONFIRMED_HOME);
    begin(&mut rt, &calls);
    {
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1, "one press sends one vault request");
        assert_eq!(calls[0].0, Op::VaultSecretApprove);
        let request: Value = serde_json::from_slice(&calls[0].1).unwrap();
        assert_eq!(request["params"]["card_ref"], id);
    }
    assert_eq!(
        crate::gate::take_authorized(),
        [crate::panes::ask_dialog::approval::operation(&id, "Allow")]
    );
    land(
        &calls,
        0,
        Ok(recorded_reply(include_bytes!(
            "../../../../fixtures/desktop-confirm-v1/allow.confirmed.json"
        ))),
    );
    until(&mut rt, "Cingulate's answer", |_| calls.borrow().len() >= 2);
    {
        let calls = calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].0, Op::ConsentAnswer);
        assert_eq!(
            String::from_utf8_lossy(&calls[1].1),
            include_str!(
                "../../../../fixtures/desktop-vault-cards-v1/secret-use-allow-request.json"
            )
        );
    }
    land(
        &calls,
        1,
        Ok(include_bytes!(
            "../../../../fixtures/desktop-vault-cards-v1/secret-use-allow-reply.json"
        )
        .to_vec()),
    );
    until(&mut rt, "the secret card to close", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    assert!(!rt.state.data.approvals.cards.contains_key(&id));
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the answer after the grant needs no second press"
    );
    assert_eq!(calls.borrow().len(), 2);
}

fn begin(rt: &mut Runtime<App>, calls: &Calls) {
    let before = calls.borrow().len();
    number(rt);
    until(rt, "the computer’s check", |rt| {
        top_of(rt, CONFIRMATION_WAITING).is_some() && calls.borrow().len() > before
    });
}

fn land(calls: &Calls, index: usize, reply: Result<Vec<u8>, CallError>) {
    calls.borrow_mut()[index]
        .2
        .take()
        .unwrap()
        .send(reply)
        .unwrap();
}

fn recorded_reply(bytes: &[u8]) -> Vec<u8> {
    let sample: Value = serde_json::from_slice(bytes).unwrap();
    serde_json::to_vec(&sample["reply"]).unwrap()
}

fn land_backoff(rt: &mut Runtime<App>, calls: &Calls) -> (Rc<Cell<i64>>, i64, String) {
    // The operator's recording supplies the reason and delay; the vault's
    // recording supplies the response frame in which it reports them.
    let operator: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/app-confirm-v1/app-confirm-backoff.json"
    ))
    .unwrap();
    let mut vault: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/desktop-confirm-v1/allow.declined.json"
    ))
    .unwrap();
    let error = &mut vault["reply"]["result"]["error"];
    error["reason"] = operator["detail"]["reason"].clone();
    error["retry_after_ms"] = operator["detail"]["retry_after_ms"].clone();
    let delay = error["retry_after_ms"].as_i64().unwrap();

    let received = rt.state.model.now + 10_000;
    let clock = Rc::new(Cell::new(received));
    rt.update(|s, _| s.test_clock = Some(clock.clone()));
    land(calls, 0, Ok(serde_json::to_vec(&vault["reply"]).unwrap()));
    let line = format!(
        "This computer stopped asking. Try again in {} s.",
        delay / 1000
    );
    until(rt, "the fixed wait notice", |rt| {
        top_of(rt, &line).is_some()
    });
    (clock, received + delay, line)
}

fn focusable(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .find(|el| !el.exiting && el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("{key} not drawn"))
        .focusable
}

#[test]
fn vault_access_backoff_holds_allow_across_reopening_and_releases_at_the_deadline() {
    let (mut rt, id, calls) = window(CONFIRMED_HOME);
    // Leave enough of the recorded card's lifetime to see the wait end.
    rt.update(|s, _| s.model.now -= 120_000);
    begin(&mut rt, &calls);
    let (clock, until_ms, line) = land_backoff(&mut rt, &calls);
    assert!(
        !focusable(&rt, FIRST),
        "access Allow must be off during backoff"
    );
    let allow = rect_of(&rt, FIRST).unwrap();
    click(&mut rt, allow);
    rt.frame(0.025);
    assert_eq!(
        calls.borrow().len(),
        1,
        "an Allow click during backoff sent"
    );
    number(&mut rt);
    assert_eq!(
        calls.borrow().len(),
        1,
        "an Allow shortcut during backoff sent"
    );

    key(&mut rt, Key::Escape);
    until(&mut rt, "Esc to close the card", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    rt.update(|s, _| {
        assert!(super::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
    });
    until(&mut rt, "Allow and its retained wait notice", |rt| {
        rect_of(rt, FIRST).is_some() && top_of(rt, &line).is_some()
    });
    assert!(
        !focusable(&rt, FIRST),
        "reopening made Allow live during backoff"
    );

    clock.set(until_ms - 1);
    let_pass(&mut rt, 60.);
    assert!(
        !focusable(&rt, FIRST),
        "Allow came back before the deadline from receipt"
    );
    assert!(
        top_of(&rt, &line).is_some(),
        "the notice must not count down"
    );
    clock.set(until_ms);
    let_pass(&mut rt, 60.);
    assert!(
        focusable(&rt, FIRST),
        "the minute tick must turn Allow back on"
    );
    assert_eq!(calls.borrow().len(), 1, "the minute tick sent a retry");
    begin(&mut rt, &calls);
    assert_eq!(
        calls.borrow().len(),
        2,
        "the next Allow must send exactly once"
    );
    assert_eq!(calls.borrow()[1].0, Op::VaultAccessApprove);
}

#[test]
fn vault_grant_backoff_holds_allow_and_typed_return_but_not_decline() {
    let sample: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/desktop-vault-cards-v1/desktop-list-pending-reply.json"
    ))
    .unwrap();
    let mut card = consent::card(&sample["result"]["records"][0]).unwrap();
    // Keep the vault request but use the recorded consent card's kind and
    // inputs, so the model gives it a masked field whose Return submits.
    let typed: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/sealed-text-v1.1/desktop-card-reply.json"
    ))
    .unwrap();
    let typed = consent::card(&typed["result"]).unwrap();
    card.kind = typed.kind;
    card.inputs = typed.inputs;
    let (mut rt, _, calls) = window_on(card, CONFIRMED_HOME);
    let answers = Rc::new(RefCell::new(Vec::new()));
    let sent = answers.clone();
    rt.update(move |s, _| {
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            sent.borrow_mut().push(request.clone());
            None
        }));
    });

    let secret = crate::panes::ask_dialog::approval_view::SECRET_FIELD;
    let field = rect_of(&rt, secret).unwrap();
    click(&mut rt, field);
    key(&mut rt, Key::Enter);
    until(&mut rt, "Return to start the first check", |_| {
        calls.borrow().len() == 1
    });
    land_backoff(&mut rt, &calls);
    assert!(
        !focusable(&rt, FIRST),
        "grant Allow must be off during backoff"
    );
    assert!(
        focusable(&rt, SECOND),
        "Decline must stay live during backoff"
    );

    let field = rect_of(&rt, secret).unwrap();
    click(&mut rt, field);
    key(&mut rt, Key::Enter);
    assert_eq!(calls.borrow().len(), 1, "typed Return during backoff sent");
    assert!(answers.borrow().is_empty());

    rt.update(|_, tx| tx.focus(crate::dialog::SURFACE, true));
    rt.frame(0.025);
    key(&mut rt, Key::Text("2".into()));
    key(&mut rt, Key::Text("2".into()));
    until(&mut rt, "the Decline answer", |_| {
        !answers.borrow().is_empty()
    });
    let sent: Value = serde_json::from_slice(answers.borrow()[0].body()).unwrap();
    assert_eq!(sent["params"]["choiceId"], "decline");
    assert_eq!(
        calls.borrow().len(),
        1,
        "Decline sent another vault request"
    );
}

#[test]
fn vault_confirmation_one_press_sends_one_vault_request_then_finalizes() {
    let (mut rt, id, calls) = window(CONFIRMED_HOME);
    assert!(top_of(&rt, vault_access_view::APPROVE).is_some());
    assert!(rect_of(&rt, "ask-option-0-check").is_some());
    assert!(rect_of(&rt, "ask-option-1-check").is_none());
    assert!(calls.borrow().is_empty());
    begin(&mut rt, &calls);
    assert_eq!(
        calls.borrow().len(),
        1,
        "one press must send exactly one vault request"
    );
    assert_eq!(calls.borrow()[0].0, Op::VaultAccessApprove);
    let request: Value = serde_json::from_slice(&calls.borrow()[0].1).unwrap();
    let envelope =
        vault_approval::test_envelope(request["params"]["envelope_b64url"].as_str().unwrap());
    assert_eq!(
        envelope["device_fingerprint"],
        "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a"
    );
    assert_eq!(request["params"].as_object().unwrap().len(), 1);
    assert!(rect_of(&rt, FIRST).is_none() && rect_of(&rt, SECOND).is_none());
    assert!(rect_of(&rt, crate::dialog::CLOSE_BUTTON).is_none());
    number(&mut rt);
    assert_eq!(
        calls.borrow().len(),
        1,
        "a press while confirming sends nothing"
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [crate::panes::ask_dialog::approval::operation(
            &id,
            vault_access_view::APPROVE
        )]
    );
    land(&calls, 0, Ok(serde_json::to_vec(&json!({"result": {
        "request_id": envelope["request_id"], "result": {"grant_created": true}, "state": "approved"
    }})).unwrap()));
    until(&mut rt, "Cingulate finalization", |_| {
        calls.borrow().len() >= 2
    });
    assert_eq!(
        calls
            .borrow()
            .iter()
            .map(|(op, _, _)| *op)
            .collect::<Vec<_>>(),
        [Op::VaultAccessApprove, Op::ConsentAnswer]
    );
    land(
        &calls,
        1,
        Ok(include_bytes!(
            "../../../../fixtures/vault-access-cards-served-v1/answer-phone-allow-reply.json"
        )
        .to_vec()),
    );
    until(&mut rt, "the completed card", |rt| {
        top_of(rt, APPROVED).is_some()
    });
    assert!(!rt.state.data.approvals.cards.contains_key(&id));
}

#[test]
fn vault_confirmation_decline_keeps_the_card_answerable() {
    let (mut rt, id, calls) = window(CONFIRMED_HOME);
    begin(&mut rt, &calls);
    land(
        &calls,
        0,
        Ok(recorded_reply(include_bytes!(
            "../../../../fixtures/desktop-confirm-v1/allow.declined.json"
        ))),
    );
    until(&mut rt, "the cancelled check to settle", |rt| {
        top_of(rt, DECLINED).is_some() || !rt.state.data.approvals.cards.contains_key(&id)
    });
    assert!(
        rt.state.data.approvals.cards.contains_key(&id),
        "cancelling the computer’s check must leave the card pending"
    );
    assert!(top_of(&rt, DECLINED).is_some());
    assert!(top_of(&rt, vault_access_view::APPROVE).is_some());
    assert!(top_of(&rt, vault_access_view::DECLINE).is_some());
    assert_eq!(
        calls.borrow().len(),
        1,
        "a refusal must not finalize the card"
    );
    begin(&mut rt, &calls);
    assert_eq!(calls.borrow().len(), 2, "the next press can ask again");
}

#[test]
fn vault_confirmation_unavailable_and_not_home_never_finalize_the_card() {
    for (sample, line, allow) in [
        (
            &include_bytes!("../../../../fixtures/desktop-confirm-v1/allow.unavailable.json")[..],
            "This computer couldn’t ask you to verify it’s you. Try again in a moment.",
            true,
        ),
        (
            &include_bytes!("../../../../fixtures/desktop-confirm-v1/allow.not-home.json")[..],
            "Approve this on the computer that holds your vault, or on your phone.",
            false,
        ),
    ] {
        let (mut rt, id, calls) = window(CONFIRMED_HOME);
        begin(&mut rt, &calls);
        land(&calls, 0, Ok(recorded_reply(sample)));
        until(&mut rt, line, |rt| top_of(rt, line).is_some());
        assert_eq!(top_of(&rt, vault_access_view::APPROVE).is_some(), allow);
        assert!(top_of(&rt, vault_access_view::DECLINE).is_some());
        assert!(rt.state.data.approvals.cards.contains_key(&id));
        assert_eq!(calls.borrow().len(), 1);
    }
}

#[test]
fn vault_confirmation_try_again_replays_the_exact_lost_request() {
    let (mut rt, _, calls) = window(CONFIRMED_HOME);
    begin(&mut rt, &calls);
    land(
        &calls,
        0,
        Err(CallError::OutcomeUnknown("test lost reply".into())),
    );
    until(&mut rt, "Try again", |rt| top_of(rt, "Try again").is_some());
    assert_eq!(calls.borrow().len(), 1);
    assert!(top_of(&rt, vault_access_view::DECLINE).is_none());
    assert!(top_of(&rt, vault_access_view::LOST).is_some());
    number(&mut rt);
    until(&mut rt, "the explicit retry", |_| calls.borrow().len() == 2);
    let calls = calls.borrow();
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
}

#[test]
fn vault_confirmation_authority_off_removes_allow_before_any_press() {
    let (mut rt, _, calls) = window(br#"{"home":true,"home_member_id":"fed-computer:5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a","desktop_approval":{"mode":"off","device_fingerprint":null}}"#);
    assert!(top_of(&rt, vault_access_view::APPROVE).is_none());
    assert!(top_of(&rt, vault_access_view::DECLINE).is_some());
    number(&mut rt);
    assert!(calls.borrow().is_empty());
}
