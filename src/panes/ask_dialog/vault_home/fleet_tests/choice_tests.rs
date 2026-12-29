//! A Fonso's own request for a secret on this computer's list, which the vault
//! files as a permission card that offers a choice of records
//! (`fixtures/grant-card-alternatives-v1.1`). It stands wherever a secret card
//! does, and its short durations go to the vault as a worker's request does,
//! with nothing signed here. The longer ones, which sign a record, are tested
//! where permissions are (`source::approval_key`).

use super::*;

/// The computer the recorded card holds on, whose vault filed it.
const HOME: &str = "10000000000000000000000000000000";

fn offering() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/grant-card-alternatives-v1.1/cases.json"
    );
    let mut suite: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    suite["served"]["get"]["reply"]["result"].take()
}

fn opened(record: &Value) -> Fleet {
    Fleet::open(&card_of(record), Some(fleet_home(HOME)), trusted)
}

fn said(w: &Fleet, words: &str) -> bool {
    let mut nodes = w.rt.elements().into_iter();
    nodes.any(|node| !node.exiting && node.text.as_deref() == Some(words))
}

/// The card is among the asks and counts as one that waits for the person,
/// and it is drawn with the durations it offers and the two ordinary answers.
#[test]
fn a_card_that_offers_records_shows_and_counts_as_a_secret_card_does() {
    let _on = fleet_secret_card::allow_for_tests();
    let w = opened(&offering());
    let asks = &w.rt.state.model.asks;
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].agent, "agent-A", "on the Fonso that asks");
    let model = &w.rt.state.model;
    use alfonso_core::panes::approvals_panel as panel;
    assert_eq!(panel::ordered(model, &[], None, false, &[]).len(), 1);
    assert!(panel::for_chat(model, "agent-A").is_some(), "in its chat");
    for key in [
        "vault-duration-Once",
        "vault-duration-For an hour",
        "vault-duration-For a day",
        "vault-duration-Until you revoke it",
        "option-1",
        "option-2",
    ] {
        assert!(w.drawn(key), "{key}");
    }
    assert!(!w.drawn("vault-also-workers"), "only with the last one");
    for words in ["Allow", "Decline", "github-token", "This computer"] {
        assert!(said(&w, words), "{words}");
    }
}

/// "Once" and "For a day" ask this computer's vault, once, with an envelope
/// that carries no signature. The gate is told the choice, the Fonso, the
/// secret and the statement.
#[test]
fn a_short_duration_goes_to_the_vault_once_and_unsigned() {
    let _on = fleet_secret_card::allow_for_tests();
    for (keys, choice) in [(&[][..], "once"), (&["t", "t"][..], "session")] {
        let mut w = opened(&offering());
        for key in keys {
            w.press(key);
        }
        crate::gate::take_authorized();
        w.press("1");
        let told = crate::gate::take_authorized();
        assert_eq!(told.len(), 1, "{choice}: {told:?}");
        assert_eq!(
            (told[0].kind, told[0].target.as_str()),
            ("ask.answer", "el_1")
        );
        for part in [
            format!("{}:{choice}", choice.len()),
            "7:agent-A".into(),
            "12:github-token".into(),
        ] {
            assert!(told[0].choice.contains(&part), "{:?}", told[0]);
        }
        let called = w.called.borrow();
        assert_eq!(called.len(), 1, "{choice}: one call");
        assert_eq!(called[0].op, alfonso_core::wire::Op::VaultSecretApprove);
        let params = called[0].body["params"].as_object().unwrap();
        let mut members: Vec<_> = params.keys().map(String::as_str).collect();
        members.sort_unstable();
        assert_eq!(members, ["card_ref", "envelope_b64url"], "{choice}");
        let envelope = params["envelope_b64url"].as_str().unwrap();
        let envelope = alfonso_core::wire::vault_approval::test_envelope(envelope);
        assert_eq!(envelope["duration"], choice);
        assert_eq!(envelope["device_fingerprint"], HOME);
        assert!(w.sent().is_empty(), "{choice}: nothing to Approvals yet");
    }
}

#[test]
fn the_hour_in_approval_dialog_counts_from_the_press_on_allow() {
    use fleet_secret_card::samples::{HOUR, recording};
    use std::time::{Duration, Instant};

    let _on = fleet_secret_card::allow_for_tests();
    for file in ["main-agent-card.json", "worker-card.json"] {
        let recording = recording(HOUR, file);
        let exchange = &recording["local-desktop"];
        let card = card_of(&exchange["get"]["reply"]["result"]);
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        assert!(w.drawn("vault-duration-For an hour"), "{file}");
        w.press("t");
        assert!(w.sent().is_empty() && w.called.borrow().is_empty());
        w.press("1");
        let request = {
            let called = w.called.borrow();
            assert_eq!(called.len(), 1, "{file}");
            assert_eq!(called[0].op, alfonso_core::wire::Op::VaultSecretApprove);
            let envelope = called[0].body["params"]["envelope_b64url"]
                .as_str()
                .unwrap();
            let envelope = alfonso_core::wire::vault_approval::test_envelope(envelope);
            let pressed = card.created_at + 60_000;
            assert_eq!(envelope["duration"], "hour");
            assert_eq!(envelope["issued_at_ms"], pressed);
            assert_eq!(envelope["grant_expires_at_ms"], pressed + 3_600_000);
            envelope["items"][0]["request_id"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert!(w.choices().is_empty(), "the choice waits for the vault");
        w.answer(Ok(commit_tests::granted(&request)));
        let deadline = Instant::now() + Duration::from_secs(3);
        while w.choices().is_empty() && Instant::now() < deadline {
            settle(&mut w.rt, 1);
        }
        let choices = w.choices();
        assert_eq!(choices.len(), 1, "{file}");
        assert_eq!(choices[0]["params"], exchange["answer"]["params"]);
        assert!(w.sent().is_empty(), "no ordinary answer or Decline");
    }
}

/// Approvals tells its list's watch of the answer before it replies. The card
/// gone from the list is then this window's own answer: nothing is said of
/// it, and the reply closes the window.
#[test]
fn the_card_gone_before_the_reply_is_the_persons_own_answer() {
    let _on = fleet_secret_card::allow_for_tests();
    let mut w = opened(&offering());
    w.press("1");
    let request = {
        let called = w.called.borrow();
        let envelope = called[0].body["params"]["envelope_b64url"]
            .as_str()
            .unwrap();
        let envelope = alfonso_core::wire::vault_approval::test_envelope(envelope);
        envelope["items"][0]["request_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    w.answer(Ok(commit_tests::granted(&request)));
    assert_eq!(w.choices().len(), 1, "the one choice");
    w.leaves_its_list();
    assert_eq!((w.says(), w.over()), (None, None));
    w.answer(Ok(
        json!({"result": {"ok": true, "alreadyAnswered": false}}),
    ));
    assert!(w.rt.state.windows.first().dialog.is_none());
}

/// A card that changed after it was drawn takes nothing of the press on what
/// was drawn before.
#[test]
fn a_card_that_changed_before_the_press_sends_nothing() {
    let _on = fleet_secret_card::allow_for_tests();
    let mut w = opened(&offering());
    let mut changed = offering();
    changed["expiresAtMs"] = json!(1_800_000_200_000_i64);
    let changed = card_of(&changed);
    w.press_after(move |s| listed_here(s, Update::All(vec![changed])));
    assert_eq!(w.handoffs(), 0);
    assert!(w.called.borrow().is_empty() && w.sent().is_empty());
}

/// Decline goes to Approvals, unsigned, whichever duration is picked.
#[test]
fn decline_is_the_plain_one_whichever_duration_is_picked() {
    let _on = fleet_secret_card::allow_for_tests();
    for turns in 0..4 {
        let mut w = opened(&offering());
        for _ in 0..turns {
            w.press("t");
        }
        w.press("2");
        w.press("2");
        let sent = w.sent();
        assert_eq!(sent.len(), 1, "after {turns} turns");
        assert_eq!(
            sent[0]["params"],
            json!({
                "choiceId": "decline",
                "clientFeatures": [
                    "grant-card",
                    "grant-card-groups",
                    "grant-card-secrets",
                    "grant-card-alternatives",
                ],
                "elicitationId": "el_1",
            })
        );
    }
}
