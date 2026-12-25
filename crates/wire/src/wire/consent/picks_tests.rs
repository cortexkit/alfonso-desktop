//! Cards with picks (`fixtures/consent-card-picks-v1.1`): the lists a card
//! asks the person to choose from, read from Approvals' records, and the
//! answer an Allow makes from them. An Allow sends the card's picks digest
//! back unchanged with the ids picked in every list, in the order picked;
//! a decline sends neither. A card that needs this computer's check waits
//! for it, so its Allow has the long deadline.

use serde_json::{Value, json};

use super::*;

fn cases() -> Value {
    serde_json::from_str(fixture!("consent-card-picks-v1.1/cases.json")).unwrap()
}

/// The card version 2 of Garden Planner's picks, as the desktop's approved
/// answer was made on: the record its reply carries, still pending.
fn version_two() -> Card {
    let mut record =
        cases()["desktop_approved"]["answer"]["reply"]["body"]["result"]["elicitation"].clone();
    record["state"] = json!("pending");
    card(&record).unwrap()
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

fn sent(request: &AnswerRequest) -> Value {
    serde_json::from_slice(request.body()).unwrap()
}

#[test]
fn a_desktop_record_reads_its_picks_digest_and_presence() {
    let pending = card(&cases()["desktop_pending"]["reply"]["body"]).unwrap();
    assert_eq!(pending.requester, "Fonsos and Projects");
    assert_eq!(
        pending.prompt,
        "Let Garden Planner use these calendars and chats?"
    );
    let Some(Ok(picks)) = &pending.picks else {
        panic!("the record's picks read: {:?}", pending.picks);
    };
    assert_eq!(picks.digest, "garden-planner example v1");
    let labels: Vec<&str> = picks.sections.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Calendars for River Example", "Chats for Sky Example"]
    );
    assert_eq!(pending.require_presence, Some(true));
    assert!(pending.can_grant());
    // A card without picks has none, and needs no check unless it says so.
    let plain = card(&json!({"elicitationId": "e", "state": "pending", "options": []})).unwrap();
    assert_eq!(plain.picks, None);
    assert_eq!(plain.require_presence, None);
    // Picks this app can't use keep the card, but it can only be declined.
    let mut broken = cases()["desktop_pending"]["reply"]["body"]["result"].clone();
    broken.as_object_mut().unwrap().remove("picksDigest");
    let broken = card(&broken).unwrap();
    assert!(matches!(broken.picks, Some(Err(_))));
    assert!(!broken.can_grant());
}

/// The desktop's recorded Allow, byte for byte in meaning: the card's
/// digest echoed, every list named, the ids in the order picked.
#[test]
fn an_allow_echoes_the_picks_digest_and_the_selections_in_order() {
    let card = version_two();
    let picked = Selections::from([("calendars".to_owned(), ids(&["volunteers", "greenhouse"]))]);
    let request = AnswerRequest::picked(&card, "approve", &picked).unwrap();
    let recorded = &cases()["desktop_approved"]["answer"];
    assert_eq!(
        sent(&request),
        json!({"method": recorded["method"], "params": recorded["params"]})
    );
    assert_eq!(
        request.picks(),
        Some(&(
            "garden-planner example v2".to_owned(),
            Selections::from([
                ("calendars".to_owned(), ids(&["volunteers", "greenhouse"])),
                ("chats".to_owned(), vec![]),
            ])
        ))
    );
    // The check this card needs can take Approvals' whole wait.
    assert_eq!(request.timeout(), Duration::from_secs(300));
}

#[test]
fn a_decline_carries_no_picks_and_an_allow_needs_them() {
    let card = version_two();
    let picked = Selections::from([("calendars".to_owned(), ids(&["volunteers"]))]);
    let decline = AnswerRequest::picked(&card, "decline", &picked).unwrap();
    let params = &sent(&decline)["params"];
    assert_eq!(params["choiceId"], "decline");
    assert!(params.get("picksDigest").is_none() && params.get("selections").is_none());
    assert_eq!(decline.picks(), None);
    assert_eq!(decline.timeout(), call_options().timeout);
    // An Allow made without picks, or short of a list's fewest, isn't made.
    assert_eq!(
        AnswerRequest::new(&card, "approve", Vec::new()).err(),
        Some(PICK_FIRST.to_owned())
    );
    let none = Selections::from([("chats".to_owned(), ids(&["garden-club"]))]);
    assert_eq!(
        AnswerRequest::picked(&card, "approve", &none).err(),
        Some(PICK_FIRST.to_owned())
    );
}

#[test]
fn a_kept_allow_goes_again_only_for_the_same_picks_on_the_same_digest() {
    let card = version_two();
    let one = Selections::from([("calendars".to_owned(), ids(&["volunteers"]))]);
    let two = Selections::from([("calendars".to_owned(), ids(&["greenhouse"]))]);
    let mut kept = AnswerRequests::default();
    let first = Arc::new(AnswerRequest::picked(&card, "approve", &one).unwrap());
    kept.keep(&card, Arc::clone(&first)).unwrap();
    assert!(kept.picked(&card, "approve", &one).is_some());
    assert!(kept.picked(&card, "approve", &two).is_none(), "other picks");
    // An Allow with other picks replaces the kept one.
    let second = Arc::new(AnswerRequest::picked(&card, "approve", &two).unwrap());
    let held = kept.keep(&card, Arc::clone(&second)).unwrap();
    assert!(Arc::ptr_eq(&held, &second));
    // Once the card's picks change, nothing kept goes again.
    let mut newer = card.clone();
    if let Some(Ok(picks)) = &mut newer.picks {
        picks.digest = "garden-planner example v3".into();
    }
    assert!(kept.get(&newer, "approve").is_none());
}

#[test]
fn picks_refusals_say_what_to_do_next() {
    let cases = cases();
    let reason = |case: &Value| {
        let body = serde_json::to_vec(&case["reply"]["body"]).unwrap();
        match answered(&body).unwrap() {
            (Answered::Closed(reason), Some(card)) => {
                assert_eq!(card.state, "pending", "the card stays to answer again");
                reason
            }
            other => panic!("not a refusal: {other:?}"),
        }
    };
    let refusals = &cases["answer_refusals"];
    assert_eq!(reason(&refusals["stale-digest"]), PICKS_CHANGED);
    assert_eq!(reason(&refusals["too-few-picks"]), PICKS_REFUSED);
    assert_eq!(reason(&refusals["unknown-id"]), PICKS_REFUSED);
    assert_eq!(reason(&cases["desktop_cancelled"]), PRESENCE_REQUIRED);
    assert_eq!(
        PRESENCE_REQUIRED,
        "Not approved. Verifying it\u{2019}s you didn\u{2019}t complete. The request is still waiting."
    );
    // The stale answer's own card holds the newest picks to choose from.
    let body = serde_json::to_vec(&refusals["stale-digest"]["reply"]["body"]).unwrap();
    let (_, Some(newest)) = answered(&body).unwrap() else {
        panic!("the refusal carries the card");
    };
    let Some(Ok(picks)) = newest.picks else {
        panic!("the newest picks read");
    };
    assert_eq!(picks.digest, "garden-planner example v2");
}
