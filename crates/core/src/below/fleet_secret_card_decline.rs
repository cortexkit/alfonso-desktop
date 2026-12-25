//! Tests of `crate::fleet_secret_card` that need a page: its words, rows or controls.

use crate::fleet_secret_card::decline::Feed;
use crate::fleet_secret_card::decline::Handoff;
use crate::fleet_secret_card::samples::V19;
use crate::fleet_secret_card::samples::card;
use crate::fleet_secret_card::samples::recording;
use crate::fleet_secret_card::*;
use crate::wire::card_picks::Selections;
use crate::wire::consent::AnswerRequest;
use crate::wire::consent::AnswerRequests;
use crate::wire::consent::Card;
use serde_json::Value;
use serde_json::json;
use std::sync::Arc;

const BOTH: [&str; 2] = ["secret-use-approval", "secret-use-envelope"];

fn local() -> Feed {
    Feed::Local { epoch: 4 }
}

/// The record a v1.9 local list served second: the card the recorded
/// local Declines answer.
fn declined_here(list: &str) -> Value {
    recording(V19, list)["reply"]["result"]["records"][1].clone()
}

fn handoff(card: &Card, feed: Feed) -> Handoff {
    decline::review(card, feed, 0)
        .unwrap_or_else(|| panic!("{}: no Decline", card.id))
        .hand_off()
}

fn sent(request: &AnswerRequest) -> Value {
    serde_json::from_slice(request.body()).unwrap()
}

/// A legacy secret-use card, served under `id`.
fn legacy(id: &str) -> Value {
    let mut record =
        recording("desktop-dev-cards-v1", "secret-use-list.json")["reply"]["result"]["records"][0]
            .clone();
    record["elicitationId"] = json!(id);
    record
}

/// An ordinary Decline kept under the fleet card's id, round and choice
/// never answers it: every builder makes the fleet card's Decline afresh,
/// with both features. The legacy filing still gets the Decline kept for
/// it.
#[test]
fn no_answer_kept_for_an_earlier_filing_answers_a_fleet_card() {
    let fleet = card(&declined_here("local-desktop-v4-list.json"));
    let legacy = card(&legacy(&fleet.id));
    assert!(legacy.fleet.is_none());
    assert_eq!((&legacy.id, legacy.round), (&fleet.id, fleet.round));
    let kept_decline = Arc::new(AnswerRequest::new(&legacy, "decline", Vec::new()).unwrap());
    assert_eq!(
        sent(&kept_decline)["params"],
        json!({"choiceId": "decline", "clientFeatures": ["secret-use-approval"], "elicitationId": fleet.id})
    );
    let mut kept = AnswerRequests::default();
    kept.keep(&legacy, kept_decline.clone()).unwrap();
    let legacy_gets = |kept: &AnswerRequests| {
        kept.get(&legacy, "decline")
            .is_some_and(|again| Arc::ptr_eq(&again, &kept_decline))
    };
    assert!(legacy_gets(&kept), "the legacy filing's own Decline");
    assert!(kept.get(&fleet, "decline").is_none());
    assert!(
        kept.picked(&fleet, "decline", &Selections::default())
            .is_none()
    );
    assert!(kept.keep(&fleet, kept_decline.clone()).is_err());
    // Whichever builder makes the fleet card's Decline, it is made afresh,
    // with both features, never the one kept under its id.
    let afresh = |request: &AnswerRequest| {
        assert_eq!(
            sent(request)["params"],
            json!({"choiceId": "decline", "clientFeatures": BOTH, "elicitationId": fleet.id})
        );
    };
    afresh(&AnswerRequest::new(&fleet, "decline", Vec::new()).unwrap());
    afresh(&AnswerRequest::picked(&fleet, "decline", &Selections::default()).unwrap());
    let ordinary = crate::panes::ask_dialog::approval::request(&fleet, "decline", &kept).unwrap();
    assert!(!Arc::ptr_eq(&ordinary, &kept_decline));
    afresh(&ordinary);
    afresh(handoff(&fleet, local()).request());
    assert!(legacy_gets(&kept), "the legacy filing keeps its Decline");
}
