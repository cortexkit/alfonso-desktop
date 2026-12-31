//! A request that closes because the person stopped the Fonso, for each kind of
//! card, as Approvals answered it
//! (`fixtures/consent-person-stopped-v1-pretag`).

use serde_json::{Value, json};

use super::{Answered, Approvals, Card, PERSON_STOPPED, Update, answered, card_from_bytes};

fn cases() -> serde_json::Map<String, Value> {
    serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/consent-person-stopped-v1-pretag/cases.json"
    )))
    .unwrap()
}

fn read(reply: &Value) -> Card {
    card_from_bytes(&serde_json::to_vec(reply).unwrap()).unwrap()
}

#[test]
fn a_card_says_that_the_person_stopped_it_and_a_late_yes_hears_the_same() {
    let cases = cases();
    assert_eq!(cases.len(), 4);
    for (name, case) in &cases {
        let closed = read(&case["desktop_get"]["reply"]);
        assert_eq!(closed.state, "withdrawn", "{name}");
        assert!(closed.person_stopped && !closed.access_added, "{name}");
        assert!(read(&case["paired_app_get"]["reply"]).person_stopped);

        let mut filed = case["desktop_get"]["reply"].clone();
        filed["result"]["state"] = json!("pending");
        filed["result"]
            .as_object_mut()
            .unwrap()
            .remove("withdrawnReason");
        let filed = read(&filed);
        for computer in [None, Some("garden-shed")] {
            let mut held = Approvals::default();
            let mut apply = |update| match computer {
                None => held.apply(update),
                Some(there) => held.apply_there(there, update),
            };
            apply(Update::All(vec![filed.clone()]));
            assert!(apply(Update::Changed(Box::new(closed.clone()))), "{name}");
            assert!(held.cards.is_empty(), "{name}");
            assert!(held.person_stopped(&closed.id), "{name}");
            held.apply(Update::Changed(Box::new(filed.clone())));
            assert!(!held.person_stopped(&closed.id), "{name}: asked again");
        }

        let late = serde_json::to_vec(&case["later_answer"]["reply"]).unwrap();
        let (Answered::Closed(words), _) = answered(&late).unwrap() else {
            panic!("{name}: the card was closed first");
        };
        assert_eq!(words, PERSON_STOPPED, "{name}");
    }
}

/// Another word, which a later version may send, stays an ordinary withdrawal.
#[test]
fn an_unknown_reason_is_not_the_persons_stop() {
    let mut reply = cases()["ordinary_card"]["desktop_get"]["reply"].clone();
    reply["result"]["withdrawnReason"] = json!("a_later_word");
    let card = read(&reply);
    assert_eq!(card.state, "withdrawn");
    assert!(!card.person_stopped && !card.access_added);
}
