//! A vault card's grant when the app closes between its two writes, and what
//! a request sent again may prove.

use serde_json::{Value, json};

use super::*;
use crate::approvals_under_way::Kind;
use crate::approvals_under_way::disk::Disk;
use crate::wire::consent::card;
use crate::wire::vault_approval::CONFIRMING;

const ISSUED: i64 = 1_700_000_000_000;

fn listed(text: &str) -> Card {
    let sample: Value = serde_json::from_str(text).unwrap();
    let reply = sample.get("reply").unwrap_or(&sample);
    let reply = reply.get("result").unwrap_or(reply);
    let record = reply.get("records").map_or(reply, |records| &records[0]);
    card(record).unwrap()
}

/// One card of each kind, and what an Allow of it picks.
fn cards() -> Vec<(Card, &'static str, Vec<String>, Option<Duration>)> {
    let secret = listed(fixture!("desktop-dev-cards-v1/secret-use-list.json"));
    let Some(Ok(VaultCard::SecretUse { items })) = &secret.vault else {
        panic!("a saved-key request");
    };
    let ids = vec![items[0].request_id.clone()];
    vec![
        (secret, "allow", ids, Some(Duration::Once)),
        (
            listed(fixture!("desktop-dev-cards-v1/flow-install-list.json")),
            "install",
            vec![],
            None,
        ),
        (
            listed(fixture!(
                "vault-access-cards-served-v1/grant-with-computer-get-reply.json"
            )),
            "allow",
            vec![],
            None,
        ),
    ]
}

fn pressed(
    (card, choice, ids, duration): &(Card, &str, Vec<String>, Option<Duration>),
    under_way: &UnderWay,
) -> VaultAnswer {
    let confirm = Authority::Confirm(CONFIRMING.into());
    let issued = ISSUED.min(card.created_at.max(1));
    VaultAnswer::new(card, choice, ids, *duration, issued, &confirm)
        .unwrap()
        .kept_in(under_way)
}

/// The reply that grants all that `answer` asks.
fn grants(answer: &VaultAnswer) -> Vec<u8> {
    let envelopes = answer.entry.envelopes().unwrap();
    let rows: Vec<Value> = envelopes
        .iter()
        .filter_map(|envelope| envelope["items"].as_array())
        .flatten()
        .map(|item| json!({"request_id": item["request_id"], "outcome": "granted"}))
        .collect();
    let reply = match answer.vault.op {
        Op::VaultSecretApprove => json!({"results": rows}),
        Op::VaultSecretApproveBatch => json!({"applied": rows.len(), "status": "approved"}),
        // Its reply names the grant's members, which this doesn't rebuild.
        _ => Value::Null,
    };
    serde_json::to_vec(&reply).unwrap()
}

/// How a send ended; none while a call hangs.
type Outcome = Option<Result<Answered, Stopped>>;

/// Sends `answer`, giving each call the next of `replies`, and returns the
/// bodies that went. With no reply left the app has closed: the call hangs.
fn send(
    answer: &mut VaultAnswer,
    replies: Vec<Result<Vec<u8>, CallError>>,
) -> (Outcome, Vec<(Op, Vec<u8>)>) {
    let replies = std::cell::RefCell::new(std::collections::VecDeque::from(replies));
    let sent = std::cell::RefCell::new(Vec::new());
    let outcome = {
        let mut sending = std::pin::pin!(answer.send_wire(|op, body| {
            sent.borrow_mut().push((op, body));
            let reply = replies.borrow_mut().pop_front();
            async move {
                match reply {
                    Some(reply) => reply,
                    None => std::future::pending().await,
                }
            }
        }));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match sending.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(outcome) => Some(outcome),
            std::task::Poll::Pending => None,
        }
    };
    (outcome, sent.into_inner())
}

fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown("lost reply".into()))
}

/// For every kind of vault card: closed while the vault was asked, the same
/// request goes again; closed after its yes, only the same answer does.
#[test]
fn each_kind_goes_on_after_a_start_from_the_step_it_reached() {
    for one in cards() {
        let kind = one.0.kind.clone();
        let disk = Disk::default();
        let mut first = pressed(&one, &disk.start(0));
        let (outcome, asked) = send(&mut first, vec![]);
        assert!(outcome.is_none() && asked.len() == 1, "{kind}");
        assert_eq!(disk.stages(), [("vault".into(), "asked".into())], "{kind}");

        let start = disk.start(0);
        let entry = &start.waiting(Kind::Vault)[0];
        let mut again = VaultAnswer::continued(&one.0, entry)
            .unwrap_or_else(|| panic!("{kind} comes back"))
            .kept_in(&start);
        assert_eq!(again.step(), Step::Vault, "{kind}");
        if first.vault.op == Op::VaultAccessApprove {
            // Its yes is played back from the recording in the access tests.
            start.granted(&entry.key());
            assert_eq!(send(&mut again, vec![]).1, asked, "{kind}: the same bytes");
        } else {
            let (outcome, sent) = send(&mut again, vec![Ok(grants(&first))]);
            assert!(outcome.is_none(), "{kind}: the answer is on its way");
            assert_eq!(sent[0], asked[0], "{kind}: the same bytes");
        }
        assert_eq!(
            disk.stages(),
            [("vault".into(), "granted".into())],
            "{kind}"
        );

        let start = disk.start(0);
        let entry = &start.waiting(Kind::Vault)[0];
        let mut last = VaultAnswer::continued(&one.0, entry)
            .unwrap()
            .kept_in(&start);
        assert_eq!(last.step(), Step::Answer, "{kind}");
        let (outcome, sent) = send(&mut last, vec![lost()]);
        assert!(
            matches!(outcome, Some(Err(Stopped::Unanswered(_)))),
            "{kind}"
        );
        assert_eq!(sent, [(Op::ConsentAnswer, first.answer.clone())], "{kind}");
        assert_eq!(disk.entries().len(), 1, "{kind}: still not answered");
        last.under_way.over(&last.entry.key());
    }
}

/// The entry goes with the answer, and with a refusal of the vault, which
/// proves that nothing was granted.
#[test]
fn an_entry_goes_with_the_answer_or_with_the_vaults_no() {
    let one = &cards()[0];
    let refused = |code: &str| {
        let id = &one.2[0];
        let rows = json!([{"request_id": id, "outcome": "refused", "code": code}]);
        serde_json::to_vec(&json!({"results": rows})).unwrap()
    };
    let disk = Disk::default();
    let mut answer = pressed(one, &disk.start(0));
    let yes = grants(&answer);
    let taken = br#"{"ok":true}"#.to_vec();
    let (outcome, _) = send(&mut answer, vec![Ok(yes), Ok(taken)]);
    assert_eq!(outcome, Some(Ok(Answered::Taken)));
    assert!(disk.entries().is_empty());
    let mut answer = pressed(one, &disk.start(0));
    let (outcome, _) = send(&mut answer, vec![Ok(refused("superseded"))]);
    assert!(matches!(outcome, Some(Err(Stopped::NothingAllowed(_)))));
    assert!(disk.entries().is_empty());
}

/// Sent again more than two minutes later, a request the vault never granted
/// comes back `approval_invalid`: nothing stands, and the person can allow
/// again. The first time the same code is an ordinary refusal. A retry that
/// never left, or that the vault had no time for, proves nothing.
#[test]
fn only_the_vaults_own_word_on_a_resend_proves_that_nothing_was_granted() {
    let one = &cards()[0];
    let rows = json!([{"request_id": one.2[0], "outcome": "refused", "code": TOO_LATE}]);
    let late = || Ok(serde_json::to_vec(&json!({"results": rows})).unwrap());
    let busy = || {
        let error = json!({"error": {"class": "transient", "code": "busy"}});
        Ok(serde_json::to_vec(&error).unwrap())
    };
    let disk = Disk::default();
    let mut answer = pressed(one, &disk.start(0));
    let (outcome, _) = send(&mut answer, vec![late()]);
    assert_eq!(
        outcome,
        Some(Err(Stopped::NothingAllowed(NONE_ALLOWED.into())))
    );

    let mut answer = pressed(one, &disk.start(0));
    for reply in [lost(), Err(crate::wire::no_link()), busy()] {
        let (outcome, _) = send(&mut answer, vec![reply]);
        assert_eq!(outcome, Some(Err(Stopped::Unconfirmed)));
        assert_eq!(disk.entries().len(), 1);
    }
    let (outcome, _) = send(&mut answer, vec![late()]);
    assert_eq!(
        outcome,
        Some(Err(Stopped::NothingAllowed(ALLOW_AGAIN.into())))
    );
    assert!(disk.entries().is_empty());

    // The other kinds say it as one refusal of the whole request.
    for one in &cards()[1..] {
        let mut answer = pressed(one, &disk.start(0));
        let refused = json!({"error": {"class": "permanent", "code": TOO_LATE}});
        send(&mut answer, vec![lost()]);
        let (outcome, _) = send(&mut answer, vec![Ok(serde_json::to_vec(&refused).unwrap())]);
        let kind = &one.0.kind;
        assert_eq!(
            outcome,
            Some(Err(Stopped::NothingAllowed(ALLOW_AGAIN.into()))),
            "{kind}"
        );
        assert!(disk.entries().is_empty(), "{kind}");
    }
}

/// An entry counts only for the card it was written for, and only with the
/// request a press on that card makes.
#[test]
fn an_entry_that_the_card_doesnt_give_back_is_not_taken_up() {
    let [secret, flow, ..] = &cards()[..] else {
        unreachable!()
    };
    let disk = Disk::default();
    let mut answer = pressed(secret, &disk.start(0));
    send(&mut answer, vec![]);
    let entry = disk.start(0).waiting(Kind::Vault).remove(0);
    assert!(VaultAnswer::continued(&secret.0, &entry).is_some());

    let mut round = secret.0.clone();
    round.round += 1;
    let mut options = secret.0.clone();
    options.options.pop();
    for changed in [&round, &options, &flow.0] {
        assert!(VaultAnswer::continued(changed, &entry).is_none());
    }
    let mut other = pressed(flow, &UnderWay::default()).entry;
    other.card = entry.card.clone();
    let planted = [
        crate::approvals_under_way::Entry {
            request: other.request.clone(),
            ..entry.clone()
        },
        crate::approvals_under_way::Entry {
            answer: approvals_under_way::Answer::Vault {
                choice: "decline".into(),
                duration: Some("once".into()),
            },
            ..entry.clone()
        },
        crate::approvals_under_way::Entry {
            operation: approvals_under_way::Operation::SecretApproveSigned,
            ..entry.clone()
        },
        crate::approvals_under_way::Entry {
            computer: Some("51c3".into()),
            ..entry.clone()
        },
    ];
    for planted in &planted {
        assert!(VaultAnswer::continued(&secret.0, planted).is_none());
    }
}
