//! "Until you revoke it" for a saved login whose yes also covers pressing the
//! website's sign-in button (`fixtures/secret-sign-in-v1`): the card says
//! what the permission lets the Fonso do, and one press sends its one
//! signature.

use alfonso_approval_key::CheckOutcome;

use super::lost::GET;
use super::served::{answered_here, closes, list_of, list_reply, settle_gate};
use super::signing::prompt;
use super::*;

/// A second after the card was filed.
const AT: i64 = 1_700_000_001_000;
const GRANT: &str = "37373737373737373737373737373737";
const ALLOW: &str = "option-1";
const FEATURES: [&str; 5] = [
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-alternatives",
    "secret-sign-in",
];

fn recorded() -> Value {
    let suite: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/secret-sign-in-v1/permission-card.json"
    ))
    .unwrap();
    suite["paired-desktop"]["get"]["reply"]["result"].clone()
}

/// `record` open from the list of paired computer A, a second after it was
/// filed. The recording is older than the time these windows start at, so the
/// time that the card's choices go by is set back, too.
fn open(record: &Value) -> (Window, Arc<Recorder>) {
    let (mut w, a, _) = Window::paired(false);
    w.rt.update(|s, _| {
        s.test_clock.as_ref().unwrap().set(AT);
        s.model.now = AT;
        list_reply(s, Some(A), &list_of(record));
    });
    w.open("el_1");
    settle_gate(&mut w);
    (w, a)
}

fn said(w: &Window, words: &str) -> bool {
    let mut nodes = w.rt.elements().into_iter();
    nodes.any(|node| !node.exiting && node.text.as_deref() == Some(words))
}

#[test]
fn until_you_revoke_it_says_and_signs_that_the_fonso_may_sign_in() {
    let record = recorded();
    let (mut w, a) = open(&record);
    w.linked();
    a.reply(GET, serde_json::to_vec(&json!({"result": record})).unwrap());
    let prompt = prompt(&mut w);
    let before = drawn(w.state()).and_then(|drawn| drawn.allow);
    press(&mut w, "vault-duration-Until you revoke it");
    w.until("Allow for the permission", |s| {
        drawn(s).is_some_and(|drawn| {
            drawn.allow.is_some() && drawn.allow != before && drawn.record.as_deref() == Some(GRANT)
        })
    });
    w.rt.frame(1.);
    w.rt.frame(0.);
    // This computer has no Fonso of that id, so the id stands for its name.
    assert!(said(
        &w,
        "agent-A may sign in to https://login.example.test with the secret example-login."
    ));
    let choice = format!("grant:{GRANT}");
    a.reply_when(ANSWER, json!({}), answered_here(&record, &choice, AT));
    press(&mut w, ALLOW);
    w.until("the one check", |_| prompt.asked() == 1);
    assert!(answers(&a).is_empty(), "nothing is sent before the check");
    prompt.answer(CheckOutcome::Approved);
    closes(&mut w, "the accepted answer closes the card");
    assert_eq!(prompt.asked(), 1);
    let sent = answers(&a);
    let [answer] = &sent[..] else {
        panic!("one answer: {sent:?}")
    };
    let signature = &answer["grantSignatures"][0]["signature_b64url"];
    assert!(signature.as_str().is_some_and(|text| !text.is_empty()));
    // The recorded answer with this window's own key and signature.
    assert_eq!(
        *answer,
        json!({
            "elicitationId": "el_1",
            "choiceId": choice,
            "clientFeatures": FEATURES,
            "grantSignatures": [{
                "grant_id": GRANT, "signer": w.approval, "signature_b64url": signature,
            }],
        })
    );
}

/// The permission signs in and the statement beside it doesn't say so: the card
/// says that it can't be checked, and takes only its Decline.
#[test]
fn a_card_whose_permission_and_statement_disagree_takes_only_its_decline() {
    let refusals: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/secret-sign-in-v1/refusals.json"
    ))
    .unwrap();
    let mut record = recorded();
    record["grant"]["local_statement_b64url"] =
        refusals["only-the-row-signs-in"]["params"]["grant"]["local_statement_b64url"].clone();
    let (mut w, a) = open(&record);
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), answered_here(&record, "decline", AT));
    w.until("only Decline", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_none() && drawn.decline.is_some())
    });
    settle_gate(&mut w);
    assert!(rect_of(&w.rt, "permission-unreviewable").is_some());
    assert!(rect_of(&w.rt, ALLOW).is_none());
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    press(&mut w, "permission-answer-2");
    closes(&mut w, "the declined card closes");
    assert_eq!(prompt.asked(), 0);
    let sent = answers(&a);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["choiceId"], "decline");
}
