//! Tests of `crate::wire::hire` that need a page: its words, rows or controls.

use crate::panes::hire::proposal::Card;
use crate::panes::hire::proposal::Stage;
use crate::wire::Op;
use crate::wire::agent_details::Failure;
use crate::wire::agent_details::Request;
use crate::wire::asks;
use crate::wire::asks::Pending;
use crate::wire::hire::Decision;
use crate::wire::hire::*;
use crate::wire::snapshot;
use crate::wire::snapshot::Notice;
use crate::wire::snapshot::Update;
use serde_json::Value;
use serde_json::json;
use subc_client_rs::CallError;

const SAMPLES: &str = include_str!("../../../../fixtures/hire-app-v1/samples.json");

fn samples() -> serde_json::Map<String, Value> {
    serde_json::from_str(SAMPLES).expect("the pinned samples")
}

fn case(name: &str) -> Value {
    samples()
        .remove(name)
        .unwrap_or_else(|| panic!("no sample {name}"))
}

fn pending(row: Value) -> Pending {
    let body = serde_json::to_vec(&json!({"result": [row]})).unwrap();
    let (mut rows, unreadable) = asks::pending(&body).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    rows.pop().unwrap()
}

fn open_hire() -> Value {
    case("ask-list-open-proposals")["reply"]["result"][0].take()
}

fn lookup(row: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({"result": row})).unwrap())
}

fn review_before_answer(mut answered: Value, keep_agent: bool) -> Pending {
    let fields = answered.as_object_mut().unwrap();
    for key in [
        "answer",
        "answeredAt",
        "answeredAtMs",
        "answeredBy",
        "resolution",
    ] {
        fields.remove(key);
    }
    if !keep_agent {
        answered["hireDecision"]
            .as_object_mut()
            .unwrap()
            .remove("resultAgentId");
    }
    pending(answered)
}

fn assert_answer_bytes(request: &Request, operation: &crate::gate::Operation, mut expected: Value) {
    assert_eq!(request.op(), Op::CoreAskAnswer);
    expected.sort_all_objects();
    let exact =
        serde_json::to_vec(&json!({"method": "ask.persist_answer", "params": expected})).unwrap();
    assert_eq!(
        request.body(),
        exact,
        "the exact answer includes the reviewed revision"
    );
    assert_eq!(operation.choice.as_bytes(), exact);
}

#[test]
fn proposal_identity_uses_the_row_revision_not_the_list_or_watch_version() {
    let mut row = open_hire();
    let implicit = ProposalIdentity::of(&pending(row.clone())).unwrap();
    row["asOf"]["seq"] = json!(999);
    row["askedAt"] = json!(42);
    row["revision"] = json!(1);
    assert_eq!(
        ProposalIdentity::of(&pending(row.clone())),
        Some(implicit.clone())
    );

    let source = asks::source();
    let watch = |version| {
        let mut reply = case("ask-watch-hire-proposal")["reply"].take();
        reply["changed"][0]["row"] = row.clone();
        reply["changed"][0]["version"] = json!(version);
        let body = serde_json::to_vec(&reply).unwrap();
        let (Notice::Changes(Update::Changes { changed, .. }), unreadable) =
            snapshot::notice(&body, source.key, source.row).unwrap()
        else {
            panic!("a watched proposal row");
        };
        assert!(unreadable.is_empty());
        assert_eq!(changed[0].1, version);
        ProposalIdentity::of(&changed[0].0).unwrap()
    };
    assert_eq!(watch(899), implicit);
    assert_eq!(watch(900), implicit);
    row["revision"] = json!(2);
    assert_ne!(ProposalIdentity::of(&pending(row.clone())), Some(implicit));
    row["revision"] = json!(0);
    assert!(Card::reviewing(&pending(row.clone())).is_none());
    row["revision"] = Value::Null;
    assert!((source.row)(row).is_err());
}

#[test]
fn reviewed_proposal_answers_and_retries_carry_the_reviewed_revision() {
    let mut hire = open_hire();
    let mut retire = case("ask-list-open-proposals")["reply"]["result"][1].take();
    for revision in [1, 7] {
        if revision != 1 {
            hire["revision"] = json!(revision);
            retire["revision"] = json!(revision);
        }
        for (row, answer, reply) in [
            (&hire, Answer::Approve, None),
            (&hire, Answer::Decline, None),
            (&hire, Answer::Decline, Some("  Not yet.  ")),
            (&retire, Answer::Approve, None),
        ] {
            let row = pending(row.clone());
            let mut card = Card::reviewing(&row).unwrap();
            let (operation, request) = card.request(&row.ask.id, answer, reply, 5).unwrap();
            let mut expected = json!({
                "answer": answer.label(), "answeredAt": 5,
                "expectedRevision": revision, "requestID": row.ask.id,
            });
            if let Some(reply) = reply {
                expected["reply"] = json!(reply);
            }
            assert_answer_bytes(&request, &operation, expected);
            assert!(card.request("a-different-ask", answer, reply, 5).is_none());
            assert_same_retry(&mut card, answer, request);
        }
    }

    let pinned: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/hire-persona-v1.10/samples.json"
    ))
    .unwrap();
    let mut catalog = pinned["catalog-card-with-picks"]["reply"]["result"][0].clone();
    for revision in [1, 7] {
        if revision != 1 {
            catalog["revision"] = json!(revision);
        }
        let row = pending(catalog.clone());
        let mut card = Card::reviewing(&row).unwrap();
        let Some(Decision::Hire(hire)) = &row.ask.hire else {
            panic!("a Catalog hire")
        };
        assert!(card.approve(&row.ask.id, &hire.picks, 5).is_none());
        assert!(card.pick(&hire.picks[0], "cal-personal"));
        assert!(card.pick(&hire.picks[0], "also-bound"));
        assert!(card.pick(&hire.picks[1], "room-updates"));
        let mut expected = pinned["catalog-approve-with-picks"]["request"]["params"].clone();
        expected["expectedRevision"] = json!(revision);
        let at = expected["answeredAt"].as_i64().unwrap();
        let (operation, request) = card.approve(&row.ask.id, &hire.picks, at).unwrap();
        assert_answer_bytes(&request, &operation, expected);
        assert_same_retry(&mut card, Answer::Approve, request);
    }
}

fn assert_same_retry(card: &mut Card, answer: Answer, request: Request) {
    card.start(answer, request.clone());
    assert!(card.finish(
        &request,
        answer_reply(Err(CallError::OutcomeUnknown("lost".into())))
    ));
    let (retry_operation, retry) = card.retry().unwrap();
    assert_eq!(retry.body(), request.body());
    assert_eq!(retry_operation, request.operation());
}

#[test]
fn approval_lookup_cannot_replace_or_remove_an_already_observed_agent() {
    let mut echoed = case("ask-answered-hire-started")["reply"]["result"].take();
    let row = review_before_answer(echoed.clone(), true);
    let reviewed = ProposalIdentity::of(&row).unwrap();
    assert!(reviewed_outcome_reply(&reviewed, None, lookup(&echoed)).is_ok());
    echoed["hireDecision"]["resultAgentId"] = json!("replacement");
    assert_eq!(
        reviewed_outcome_reply(&reviewed, None, lookup(&echoed)),
        Err(Failure::Unanswered)
    );
    echoed["hireDecision"]
        .as_object_mut()
        .unwrap()
        .remove("resultAgentId");
    assert_eq!(
        reviewed_outcome_reply(&reviewed, None, lookup(&echoed)),
        Err(Failure::Unanswered)
    );

    let row = review_before_answer(echoed.clone(), false);
    let mut card = Card::reviewing(&row).unwrap();
    let (_, request) = card.approve(&row.ask.id, &[], 5).unwrap();
    card.start(Answer::Approve, request.clone());
    assert!(card.finish(&request, Ok(())));
    card.start_outcome();
    echoed["hireDecision"]["resultAgentId"] = json!("first-result");
    echoed.as_object_mut().unwrap().remove("resolution");
    let result = reviewed_outcome_reply(
        card.reviewed().unwrap(),
        card.observed_agent(),
        lookup(&echoed),
    );
    assert!(card.finish_outcome(result));
    assert_eq!(card.made(), Some("first-result"));
    assert!(card.read_again());
    card.start_outcome();
    assert_eq!(card.observed_agent(), Some("first-result"));
    for changed in [Some("different-result"), None] {
        match changed {
            Some(id) => echoed["hireDecision"]["resultAgentId"] = json!(id),
            None => {
                echoed["hireDecision"]
                    .as_object_mut()
                    .unwrap()
                    .remove("resultAgentId");
            }
        }
        assert_eq!(
            reviewed_outcome_reply(
                card.reviewed().unwrap(),
                card.observed_agent(),
                lookup(&echoed)
            ),
            Err(Failure::Unanswered)
        );
    }
}

#[test]
fn only_a_definitive_first_refusal_releases_the_proposal_guard() {
    let row = pending(open_hire());
    let sending = || {
        let mut card = Card::reviewing(&row).unwrap();
        let (_, request) = card
            .request(&row.ask.id, Answer::Decline, Some("Not yet"), 7)
            .unwrap();
        card.start(Answer::Decline, request.clone());
        (card, request)
    };
    for uncertain in [false, true] {
        for (code, terminal, revised) in [
            ("invalid_request", false, false),
            ("ask_not_open", true, false),
            ("proposal_not_open", true, false),
            ("conflict", true, false),
            ("ask_revised", false, true),
        ] {
            for reply in [
                lookup(&json!({"ok": false, "code": code, "request": {"revision": 9}})),
                Err(CallError::Module(
                    serde_json::from_value(json!({"code": code, "message": "no"})).unwrap(),
                )),
            ] {
                let (mut card, request) = sending();
                if uncertain {
                    assert!(card.finish(
                        &request,
                        answer_reply(Err(CallError::OutcomeUnknown("lost".into())))
                    ));
                    card.start(Answer::Decline, card.retry().unwrap().1);
                }
                assert!(card.finish(&request, answer_reply(reply)));
                assert_eq!(card.uncertain(), uncertain, "{code}");
                assert_eq!(matches!(card.stage, Stage::Retired(_)), terminal, "{code}");
                assert_eq!(matches!(card.stage, Stage::Revised(_)), revised, "{code}");
                assert_eq!(card.open(), !terminal && !revised && !uncertain, "{code}");
                assert!(!card.outcome_due());
                if uncertain && !terminal && !revised {
                    assert_eq!(card.retry().unwrap().1.body(), request.body(), "{code}");
                } else {
                    assert!(card.retry().is_none(), "{code}");
                }
            }
        }
    }

    for reply in [
        Ok(b"not JSON".to_vec()),
        lookup(&json!({"unreadable": true})),
        lookup(&json!({"ok": false, "code": ""})),
        Err(CallError::OutcomeUnknown("lost".into())),
    ] {
        let (mut card, request) = sending();
        assert!(card.finish(&request, answer_reply(reply)));
        assert!(card.uncertain());
        assert!(!card.open());
        assert_eq!(card.retry().unwrap().1.body(), request.body());
    }
    for success in [
        json!({"ok": true}),
        json!({"alreadyAnswered": true}),
        json!({"thread": []}),
    ] {
        let (mut card, request) = sending();
        assert!(card.finish(&request, answer_reply(lookup(&success))));
        assert!(matches!(card.stage, Stage::Taken(Answer::Decline, _)));
        assert!(!card.outcome_due());
    }
}
