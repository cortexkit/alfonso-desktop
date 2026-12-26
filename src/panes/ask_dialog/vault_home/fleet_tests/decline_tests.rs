//! A fleet card's one Decline on this computer's list, in a window, with
//! Approvals a recorder the test answers: the answer it sends and the gate
//! operation it spends, when it may go at all, and what each reply leads
//! to. A Decline needs none of what an Allow does: the switch, M, the
//! vault's home or an approval key.

use std::sync::Arc;

use alfonso_core::wire::Op;
use alfonso_core::wire::vault_answer::envelopes_built;
use subc_client_rs::CallError;

use super::commit_tests::recording;
use super::*;
use crate::screen_tests::top_of;

/// The second record a v1.9 local list served, the card the recorded local
/// Declines answer, `edit`ed.
fn second(list: &str, edit: impl FnOnce(&mut Value)) -> Card {
    let mut record = recording(list)["reply"]["result"]["records"][1].clone();
    edit(&mut record);
    consent::card(&record).unwrap()
}

const V4_LIST: &str = "local-desktop-v4-list.json";

/// What the card says it ended with, once it is over.
fn over(w: &Fleet) -> Option<String> {
    match &*w.rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.exchange.over.clone(),
        _ => None,
    }
}

fn open(w: &Fleet) -> bool {
    matches!(&*w.rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.id == w.id)
}

fn listed(w: &Fleet) -> Option<Card> {
    w.rt.state.data.approvals.cards.get(&w.id).cloned()
}

/// Readies Decline by its number key, then makes `change` and presses it
/// again at once, before the window can draw the change.
fn decline_after(w: &mut Fleet, change: impl FnOnce(&mut App) + 'static) {
    w.press("2");
    w.rt.update(move |s, tx| {
        change(s);
        send::option_pressed(s, 1, Press::Direct, tx);
    });
    settle(&mut w.rt, 3);
}

/// The recorded local Declines, through the window, with the app's answers
/// to fleet cards switched off and on: the answer is exactly the recorded
/// one, the press spends the card's `ask.answer` Decline, no
/// envelope is built and nothing goes to the vault; the recorded receipt
/// settles the card and closes the dialog.
#[test]
fn a_local_decline_sends_the_recorded_answer_and_its_receipt_settles_it() {
    for on in [false, true] {
        let _set = fleet_secret_card::switched_for_tests(on);
        for (list, answer) in [
            (V4_LIST, "local-desktop-v4-decline.json"),
            (
                "local-desktop-local-v2-list.json",
                "local-desktop-local-v2-decline.json",
            ),
        ] {
            let card = second(list, |_| {});
            let frame = recording(answer);
            let built = envelopes_built();
            let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
            crate::gate::take_authorized();
            w.declines();
            assert_eq!(
                w.sent(),
                [json!({"method": frame["method"], "params": frame["params"]})],
                "{answer}"
            );
            assert_eq!(
                crate::gate::take_authorized(),
                [answering(&card.id, fleet_secret_card::DECLINE)]
            );
            assert_eq!(envelopes_built(), built, "{answer}: an envelope");
            assert!(w.calls(Op::VaultSecretApprove).is_empty(), "{answer}");
            assert!(w.answers.borrow().is_empty(), "an ordinary answer went");
            w.answer(Ok(frame["reply"].clone()));
            assert!(listed(&w).is_none(), "{answer}: settled");
            assert!(!open(&w), "{answer}: the dialog closed");
        }
    }
}

/// A card naming no Fonso, and a marked card that can't be read, each
/// decline the same way with nothing this computer would need for an
/// Allow: no M, no home answer and no approval key. All a Decline needs is
/// the connection its card's watch served it over.
#[test]
fn a_decline_needs_no_machine_home_or_key_and_builds_nothing() {
    let mut unreadable = served(V4);
    unreadable["secretUse"]["computer"]
        .as_object_mut()
        .unwrap()
        .remove("clash");
    for card in [
        card_of(&served("null-agent-v4-get.json")),
        consent::card(&unreadable).unwrap(),
    ] {
        assert!(card.fleet.is_some());
        let built = envelopes_built();
        let mut w = Fleet::open(&card, None, |_| {});
        assert!(!w.allow_drawn());
        crate::gate::take_authorized();
        w.declines();
        assert_eq!(
            crate::gate::take_authorized(),
            [answering(&card.id, fleet_secret_card::DECLINE)]
        );
        assert_eq!((w.commits(), envelopes_built()), (0, built), "{}", card.id);
    }
}

/// A card whose own deadline can't be read takes no answer at all: it
/// says so, draws neither action, and a forced press of either sends
/// nothing, even with Allow's every other check met.
#[test]
fn without_a_deadline_that_can_be_read_neither_answer_goes() {
    let _on = fleet_secret_card::allow_for_tests();
    for (why, deadline) in [
        ("missing", None),
        ("null", Some(Value::Null)),
        ("text", Some(json!("1700000600000"))),
        ("negative", Some(json!(-1))),
        ("unsafe", Some(json!(fleet_secret_card::MOST_SAFE + 1))),
    ] {
        let card = second(V4_LIST, move |record| match deadline {
            None => {
                record.as_object_mut().unwrap().remove("expiresAtMs");
            }
            Some(deadline) => record["expiresAtMs"] = deadline,
        });
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        assert!(!w.allow_drawn() && !w.decline_drawn(), "{why}");
        assert!(
            top_of(&w.rt, alfonso_core::panes::ask_dialog::approval::NO_CHOICE).is_some(),
            "{why}: says it takes no answer"
        );
        for digit in ["1", "1", "2", "2"] {
            w.press(digit);
        }
        assert!(w.sent().is_empty() && w.commits() == 0, "{why}");
    }
}

/// On the app's clock read at the press, never the minute the dialog
/// shows: a Decline goes one millisecond before the card's deadline, and
/// not at it or after it. Each press spends its own gate operation.
#[test]
fn a_decline_goes_only_before_the_cards_deadline_on_the_apps_clock() {
    let card = second(V4_LIST, |_| {});
    let deadline = card.fleet.as_deref().unwrap().deadline().unwrap();
    for (at, goes) in [
        (deadline - 1, true),
        (deadline, false),
        (deadline + 1, false),
    ] {
        let mut w = Fleet::open(&card, None, |_| {});
        crate::gate::take_authorized();
        decline_after(&mut w, move |s| s.test_clock.as_ref().unwrap().set(at));
        assert_eq!(w.sent().len(), usize::from(goes), "at {at}");
        assert_eq!(
            crate::gate::take_authorized(),
            [answering(&card.id, fleet_secret_card::DECLINE)],
            "at {at}"
        );
    }
}

/// The card's deadline changed while Decline was pressed: the press acts
/// on the card it was drawn from, so it sends nothing, though it spends its
/// gate operation; a fresh press on the card as drawn now goes, while the
/// new deadline is still ahead.
#[test]
fn a_deadline_changed_while_pressed_sends_nothing_until_a_fresh_press() {
    let card = second(V4_LIST, |_| {});
    let deadline = card.fleet.as_deref().unwrap().deadline().unwrap();
    let later = second(V4_LIST, move |record| {
        record["expiresAtMs"] = json!(deadline + 60_000);
    });
    let mut w = Fleet::open(&card, None, |_| {});
    crate::gate::take_authorized();
    let changed = later.clone();
    decline_after(&mut w, move |s| {
        listed_here(s, Update::Changed(Box::new(changed)));
    });
    assert!(w.sent().is_empty(), "the stale press");
    assert_eq!(
        crate::gate::take_authorized(),
        [answering(&card.id, fleet_secret_card::DECLINE)]
    );
    assert!(w.decline_drawn(), "the card as it is now");
    w.declines();
    // Moved to a deadline already past on the app's clock: no Decline.
    let mut w = Fleet::open(&card, None, |_| {});
    let now = card.created_at + 60_000;
    let past = second(V4_LIST, move |record| record["expiresAtMs"] = json!(now));
    decline_after(&mut w, move |s| {
        listed_here(s, Update::Changed(Box::new(past)));
    });
    w.press("2");
    w.press("2");
    assert!(w.sent().is_empty() && !w.decline_drawn());
}

/// The card's deadline and its statement's disagree, so the card can't be
/// read and Allow is never offered; its Decline follows the card's own
/// deadline whichever comes first, even after the statement's has passed.
#[test]
fn a_decline_follows_the_cards_deadline_when_its_statement_names_another() {
    let _on = fleet_secret_card::allow_for_tests();
    let inner = second(V4_LIST, |_| {})
        .fleet
        .as_deref()
        .unwrap()
        .deadline()
        .unwrap();
    for (outer, at, goes) in [
        (inner + 60_000, inner + 1, true),
        (inner + 60_000, inner + 60_000, false),
        (inner - 60_000, inner - 60_001, true),
        (inner - 60_000, inner - 60_000, false),
    ] {
        let card = second(V4_LIST, move |record| record["expiresAtMs"] = json!(outer));
        assert!(matches!(card.vault, Some(Err(_))), "{outer}");
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        assert!(!w.allow_drawn(), "{outer}: Allow");
        decline_after(&mut w, move |s| s.test_clock.as_ref().unwrap().set(at));
        assert_eq!(w.sent().len(), usize::from(goes), "{outer} at {at}");
        assert_eq!(w.commits(), 0);
    }
}

/// What comes back for a local Decline, each ending as the dialog already
/// says it, and none ever sending anything again: a refusal that leaves the
/// card waiting says why and offers nothing more; a record of the filing
/// ended otherwise says how, without claiming the Decline was taken; a
/// reply that proves nothing says nothing and leaves the card listed.
#[test]
fn what_comes_back_for_a_local_decline() {
    let card = second(V4_LIST, |_| {});
    let receipt = recording("local-desktop-v4-decline.json")["reply"].clone();
    let declined = || {
        let mut w = Fleet::open(&card, None, |_| {});
        w.allow_quiet("still waiting for the description and home");
        w.declines();
        assert!(!w.allow_drawn(), "the Decline holds before its reply");
        w
    };
    // Refused, the card still waiting: the mapped words, no word of trying
    // again, and neither action.
    for refusal in [
        Ok(json!({"error": {"code": "elicitation_invalid_answer", "message": "raw service text"}})),
        Err(CallError::Module(subc_protocol::ErrorBody::new(
            "elicitation_invalid_answer",
            "raw service text",
        ))),
    ] {
        let mut w = declined();
        w.answer(refusal);
        assert_eq!(w.says().as_deref(), Some("The answer was not taken."));
        assert!(listed(&w).is_some() && open(&w));
        assert!(!w.allow_drawn() && !w.decline_drawn());
        w.sends_nothing_more("after a refused Decline");
        assert_eq!(w.sent().len(), 1);
    }
    // Ended otherwise: answered elsewhere, expired or withdrawn.
    let conflict = |change: fn(&mut Value)| {
        let mut record = receipt["result"]["elicitation"].clone();
        change(&mut record);
        json!({"result": {"ok": false, "code": "conflict", "elicitation": record}})
    };
    type Change = fn(&mut Value);
    let endings: [(Change, &str); 4] = [
        (
            |r| {
                r["answeredChoiceId"] = json!("allow");
            },
            "This approval was already answered with \u{201c}Allow\u{201d}.",
        ),
        (
            |r| {
                r.as_object_mut().unwrap().remove("answeredSurface");
                r["answeredDevice"] = json!("11111111111111111111111111111111");
            },
            "This approval was already answered with \u{201c}Decline\u{201d}.",
        ),
        (
            |r| r["state"] = json!("expired"),
            "This approval expired before the answer.",
        ),
        (
            |r| r["state"] = json!("withdrawn"),
            "The Fonso withdrew this approval.",
        ),
    ];
    for (change, words) in endings {
        let mut w = declined();
        w.answer(Ok(conflict(change)));
        assert_eq!(over(&w).as_deref(), Some(words));
        assert!(listed(&w).is_none(), "{words}: the ended card left");
        assert_eq!(w.sent().len(), 1, "{words}");
    }
    // Nothing proven: no words, nothing drawn, the card still listed.
    let mut wrong_round = receipt.clone();
    wrong_round["result"]["elicitation"]["round"] = json!(0);
    let mut other_card = receipt.clone();
    other_card["result"]["elicitation"]["elicitationId"] = json!("el_1");
    let mut pending = receipt.clone();
    pending["result"]["elicitation"]["state"] = json!("pending");
    let mut paired = receipt.clone();
    paired["result"]["elicitation"]["answeredDevice"] = json!("33333333333333333333333333333333");
    for (why, reply) in [
        ("an explicit round", Ok(wrong_round)),
        ("another card", Ok(other_card)),
        ("a pending record", Ok(pending)),
        ("a paired device beside it", Ok(paired)),
        ("a bare ok", Ok(json!({"result": {"ok": true}}))),
        (
            "already answered, no record",
            Ok(json!({"result": {"ok": true, "alreadyAnswered": true}})),
        ),
        (
            "a lost reply",
            Err(CallError::OutcomeUnknown("lost".into())),
        ),
    ] {
        let mut w = declined();
        w.answer(reply);
        assert_eq!((w.says(), over(&w)), (None, None), "{why}");
        assert!(listed(&w).is_some() && open(&w), "{why}");
        assert!(!w.allow_drawn() && !w.decline_drawn(), "{why}");
        w.sends_nothing_more(why);
        assert_eq!(w.sent().len(), 1, "{why}");
    }
}

/// The recorded receipt of the very filing declined never settles, or
/// closes, a card that replaced it under the same id and round; and the
/// replacement takes no second Decline, its filing's key being spent.
#[test]
fn a_receipt_never_settles_a_card_that_replaced_the_one_declined() {
    let card = second(V4_LIST, |_| {});
    let receipt = recording("local-desktop-v4-decline.json")["reply"].clone();
    let mut w = Fleet::open(&card, None, |_| {});
    w.declines();
    let replacement = second(V4_LIST, |record| {
        record["noAnswer"] = json!("If nobody answers, the key stays unused.");
    });
    let changed = replacement.clone();
    w.update(move |s| {
        listed_here(s, Update::Changed(Box::new(changed)));
    });
    w.answer(Ok(receipt));
    assert_eq!(listed(&w), Some(replacement));
    assert!(open(&w) && over(&w).is_none() && w.says().is_none());
    assert!(!w.decline_drawn());
    w.sends_nothing_more("on the replacement");
    assert_eq!(w.sent().len(), 1);
}

/// An ordinary Decline kept under the fleet card's id, round and choice is
/// never sent for it: the fleet card's Decline is built afresh, with both
/// features, and goes on its own route. The legacy filing listed instead
/// still sends the Decline kept for it.
#[test]
fn an_ordinary_decline_kept_under_the_cards_id_never_answers_it() {
    let fleet = second(V4_LIST, |_| {});
    let path = format!(
        "{}/fixtures/desktop-dev-cards-v1/secret-use-list.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let frame: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut legacy = frame["reply"]["result"]["records"][0].clone();
    legacy["elicitationId"] = json!(fleet.id);
    let legacy = consent::card(&legacy).unwrap();
    assert!(legacy.fleet.is_none());
    assert_eq!((&legacy.id, legacy.round), (&fleet.id, fleet.round));
    let kept = Arc::new(AnswerRequest::new(&legacy, "decline", Vec::new()).unwrap());
    let keep = |legacy: Card, kept: Arc<AnswerRequest>| {
        move |s: &mut App| {
            s.panes
                .ask_dialog
                .approval_requests
                .keep(&legacy, kept)
                .unwrap();
        }
    };
    let mut w = Fleet::open(&fleet, None, keep(legacy.clone(), kept.clone()));
    w.declines();
    assert!(
        w.answers.borrow().is_empty(),
        "the kept ordinary Decline went"
    );
    // The positive control: the legacy filing, listed under the same id
    // and round, sends the very Decline kept for it.
    let mut w = Fleet::open(&legacy, None, keep(legacy.clone(), kept.clone()));
    let at = legacy
        .options
        .iter()
        .position(|option| option.id == "decline")
        .unwrap();
    let digit = (at + 1).to_string();
    w.press(&digit);
    w.press(&digit);
    let sent = w.answers.borrow();
    assert_eq!(sent.len(), 1, "the legacy Decline");
    assert!(Arc::ptr_eq(&sent[0], &kept));
}
