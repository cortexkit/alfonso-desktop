//! A saved login on this computer's list whose yes also covers pressing the
//! website's sign-in button (`fixtures/secret-sign-in-v1`): what the
//! card says, and what one press on it sends. "Until you revoke it" signs a
//! permission, so it is tested where those are (`source::approval_key`).

use alfonso_core::fleet_secret_card::allow_for_tests;
use alfonso_core::saved_login_sign_in::FEATURE;
use alfonso_core::wire::Op;
use alfonso_core::wire::vault_approval::test_envelope;

use super::*;
use crate::panes::ask_dialog::choice_scenes::fonso;

fn suite(name: &str) -> Value {
    let path = format!(
        "{}/fixtures/secret-sign-in-v1/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn listed(suite: &Value) -> Value {
    suite["local-desktop"]["get"]["reply"]["result"].clone()
}

/// `card` open on this computer, which knows Cedar and that its vault asks the
/// person here.
pub(super) fn opened(card: &Card) -> Fleet {
    Fleet::open(card, Some(fleet_home(F)), |s| {
        s.data.fleet.agents.insert("agent-A".into(), fonso());
        trusted(s);
    })
}

pub(super) fn worker_record() -> Card {
    card_of(&listed(&suite("worker-card")))
}

fn said(w: &Fleet, words: &str) -> bool {
    let mut nodes = w.rt.elements().into_iter();
    nodes.any(|node| !node.exiting && node.text.as_deref() == Some(words))
}

/// Presses Allow on the card of `name` as it opened: the vault gets one
/// commit over the very statement that says `sign_in`, and once it has granted
/// that, Approvals gets the recorded `choice`.
#[track_caller]
fn allowed_once(name: &str, choice: &str, sentence: &str) {
    let _fleet = allow_for_tests();
    let suite = suite(name);
    let mut w = opened(&card_of(&listed(&suite)));
    assert!(said(&w, sentence), "{sentence}");
    assert!(said(
        &w,
        "Sign in to login.example.test with the saved login \u{201c}example-login\u{201d}?"
    ));
    assert!(said(
        &w,
        "The Fonso never sees the password. The computer types it into the sign-in form and \
         presses the sign-in button."
    ));
    w.press("1");
    let request = {
        let called = w.called.borrow();
        assert_eq!(called.len(), 1, "one call");
        assert_eq!(called[0].op, Op::VaultSecretApprove);
        let envelope = called[0].body["params"]["envelope_b64url"]
            .as_str()
            .unwrap();
        // The recording of a paired computer signs the same statement.
        let paired = &suite["paired-desktop"]["answers"][choice]["answer"]["params"];
        let recorded = test_envelope(paired["envelope_b64url"].as_str().unwrap());
        let envelope = test_envelope(envelope);
        assert_eq!(envelope["items"], recorded["items"]);
        assert_eq!(envelope["duration"], "once");
        envelope["items"][0]["request_id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert!(w.choices().is_empty(), "nothing to Approvals yet");
    w.answer(Ok(commit_tests::granted(&request)));
    let sent = w.choices();
    let [sent] = sent.as_slice() else {
        panic!("one choice: {sent:?}")
    };
    let recorded = &suite["local-desktop"]["answers"][choice]["answer"]["params"];
    let without = |params: &Value| {
        let mut params = params.clone();
        let features = params.as_object_mut().unwrap().remove("clientFeatures");
        (params, features.unwrap().as_array().unwrap().clone())
    };
    let ((sent, named), (recorded, all)) = (without(&sent["params"]), without(recorded));
    assert_eq!(sent, recorded);
    assert!(named.contains(&json!(FEATURE)));
    assert!(named.iter().all(|one| all.contains(one)), "{named:?}");
}

#[test]
fn once_on_a_fonsos_card_signs_in_and_sends_the_recorded_answer() {
    allowed_once(
        "permission-card",
        "once",
        "Cedar may sign in to https://login.example.test with the secret example-login.",
    );
}

#[test]
fn a_workers_card_signs_in_and_sends_the_recorded_answer() {
    allowed_once(
        "worker-card",
        "allow",
        "A worker of Cedar may sign in to https://login.example.test with the secret \
         example-login.",
    );
}

/// A worker's statement that writes the member as `false` can't be read whole.
/// The card says so, and takes only its Decline.
#[test]
fn a_statement_that_says_false_offers_no_allow() {
    let _fleet = allow_for_tests();
    let refusals = suite("refusals");
    let grant = &refusals["statement-says-false"]["params"]["grant"];
    let mut record = listed(&suite("worker-card"));
    record["secretUse"]["items"][0]["statement_b64url"] = grant["local_statement_b64url"].clone();
    let card = consent::card(&record).unwrap();
    assert!(matches!(card.vault, Some(Err(_))));
    let mut w = opened(&card);
    assert!(said(
        &w,
        "This approval can’t be read here, so it can only be declined."
    ));
    assert!(!w.allow_drawn());
    w.press("1");
    assert!(w.called.borrow().is_empty() && w.sent().is_empty());
    w.press("2");
    w.press("2");
    let sent = w.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["params"]["choiceId"], "decline");
}
