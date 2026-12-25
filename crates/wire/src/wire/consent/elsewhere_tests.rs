//! A paired computer's approval cards, held beside this computer's: each
//! list keeps its own cards, and each card keeps the computer that lists it.

use serde_json::Value;

use super::*;

const WORKSHOP: &str = "workshop-fingerprint";
const SHED: &str = "shed-fingerprint";

/// The paired-phone list Cingulate served for the flow runner's seven
/// cards, which a paired desktop reads the same way.
fn phone_list() -> Value {
    serde_json::from_slice(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/phone-list-pending.json"
    ))
    .unwrap()
}

/// The phone list's cards through the real reader, each id given `prefix`
/// so two computers can list different cards.
fn listed(prefix: &str) -> Vec<Card> {
    let mut list = phone_list();
    for record in list["result"]["records"].as_array_mut().unwrap() {
        let id = record["elicitationId"].as_str().unwrap().to_owned();
        record["elicitationId"] = format!("{prefix}{id}").into();
    }
    let (cards, next, unreadable) = page(&serde_json::to_vec(&list).unwrap()).unwrap();
    assert_eq!((next, unreadable.len()), (None, 0));
    cards
}

fn ids(approvals: &Approvals) -> Vec<&str> {
    approvals.cards.keys().map(String::as_str).collect()
}

#[test]
fn each_computers_list_keeps_its_own_cards_and_their_computer() {
    let mut approvals = Approvals::default();
    let here = listed("h-");
    approvals.apply(Update::All(here[..2].to_vec()));
    assert!(approvals.apply_there(WORKSHOP, Update::All(listed("w-")[..2].to_vec())));
    approvals.apply_there(SHED, Update::All(listed("s-")[..1].to_vec()));
    assert_eq!(
        ids(&approvals),
        ["h-el_1", "h-el_2", "s-el_1", "w-el_1", "w-el_2"]
    );
    assert_eq!(approvals.computer_of("h-el_1"), None);
    assert_eq!(approvals.computer_of("w-el_2"), Some(WORKSHOP));
    assert_eq!(approvals.computer_of("s-el_1"), Some(SHED));
    assert!(approvals.read);
    assert!(approvals.listed_on(WORKSHOP).is_some_and(|list| list.read));

    // This computer's full read replaces only its own cards.
    approvals.apply(Update::All(here[..1].to_vec()));
    assert_eq!(ids(&approvals), ["h-el_1", "s-el_1", "w-el_1", "w-el_2"]);

    // A list can't remove or settle a card another list holds.
    let mut settled = here[0].clone();
    settled.state = "answered".into();
    assert!(!approvals.apply_there(WORKSHOP, Update::Changed(Box::new(settled))));
    assert!(!approvals.apply_there(WORKSHOP, Update::Removed("s-el_1".into())));
    assert!(!approvals.apply(Update::Removed("w-el_1".into())));
    assert_eq!(ids(&approvals), ["h-el_1", "s-el_1", "w-el_1", "w-el_2"]);
    assert!(approvals.apply_there(WORKSHOP, Update::Removed("w-el_1".into())));
    assert_eq!(approvals.computer_of("w-el_1"), None);

    // A computer that can't be reached keeps its cards, and says why.
    let reason = "Approvals can\u{2019}t be reached right now.".to_owned();
    assert!(approvals.apply_there(WORKSHOP, Update::Failed(reason.clone())));
    assert_eq!(ids(&approvals), ["h-el_1", "s-el_1", "w-el_2"]);
    assert_eq!(
        approvals.listed_on(WORKSHOP).unwrap().failed.as_ref(),
        Some(&reason)
    );
    assert_eq!(approvals.failed, None, "this computer's list is fine");

    // Unpaired, its cards go; the other computer's stay.
    assert!(approvals.keep_computers(|computer| computer == SHED));
    assert_eq!(ids(&approvals), ["h-el_1", "s-el_1"]);
    assert!(approvals.listed_on(WORKSHOP).is_none());
    assert!(!approvals.keep_computers(|computer| computer == SHED));
}

#[test]
fn this_computers_list_takes_an_id_first() {
    let mut approvals = Approvals::default();
    let same = listed("")[0].clone();
    approvals.apply(Update::All(vec![same.clone()]));
    // A paired computer listing the same id doesn't take it over.
    approvals.apply_there(WORKSHOP, Update::All(vec![same.clone()]));
    approvals.apply_there(WORKSHOP, Update::Changed(Box::new(same.clone())));
    assert_eq!(approvals.computer_of(&same.id), None);
    approvals.apply(Update::All(Vec::new()));
    assert!(approvals.cards.is_empty());
    // Listed there first, then here: this computer's list takes it.
    approvals.apply_there(WORKSHOP, Update::All(vec![same.clone()]));
    assert_eq!(approvals.computer_of(&same.id), Some(WORKSHOP));
    assert!(approvals.apply(Update::Changed(Box::new(same.clone()))));
    assert_eq!(approvals.computer_of(&same.id), None);
}

#[test]
fn a_full_read_of_one_list_marks_only_its_own_cards_observed() {
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(listed("h-")[..1].to_vec()));
    approvals.apply_there(WORKSHOP, Update::All(listed("w-")[..1].to_vec()));
    let here = approvals.observed["h-el_1"];
    approvals.apply_there(WORKSHOP, Update::All(listed("w-")[..1].to_vec()));
    assert_eq!(approvals.observed["h-el_1"], here);
    assert!(approvals.observed["w-el_1"] > here);
}

#[test]
fn a_card_says_whether_it_needs_the_persons_check() {
    let cases: Value =
        serde_json::from_slice(fixture_bytes!("consent-card-picks-v1.1/cases.json")).unwrap();
    let pending = serde_json::to_vec(&cases["phone_pending"]["reply"]["body"]).unwrap();
    let (cards, _, _) = page(&pending).unwrap();
    assert_eq!(cards[0].require_presence, Some(true));
    // A card that doesn't say leaves it unknown.
    assert_eq!(listed("")[0].require_presence, None);
}

/// The recorded card names Alma as the asker, so its headline omits the
/// computer either way. Check the marker itself on the operator reply.
#[test]
fn only_applies_to_every_computer_marks_a_card_for_every_computer() {
    let operator = card_from_bytes(fixture_bytes!(
        "cingulate-consent-card-applies-to-v1/operator-get-reply.json"
    ))
    .unwrap();
    assert!(operator.every_computer);
    let served = || phone_list()["result"]["records"][0].clone();
    assert!(!card(&served()).unwrap().every_computer);
    let mut requester = served();
    requester["applies_to"] = "every_computer".into();
    assert!(!card(&requester).unwrap().every_computer);
    let with = |value: Value| {
        let mut record = served();
        record["appliesTo"] = value;
        card(&record).unwrap().every_computer
    };
    assert!(with("every_computer".into()));
    for other in [
        Value::from("this_computer"),
        Value::from("fleet"),
        Value::from(""),
        Value::Null,
        serde_json::json!({"every_computer": true}),
    ] {
        assert!(!with(other.clone()), "{other}");
    }
    // `scope` says nothing about it, whatever it holds.
    let mut scoped = served();
    scoped["scope"] = "fleet".into();
    assert!(!card(&scoped).unwrap().every_computer);
    let presence: Value =
        serde_json::from_slice(fixture_bytes!("consent-card-picks-v1.1/cases.json")).unwrap();
    let pack = &presence["phone_pending"]["reply"]["body"]["result"]["records"][0];
    assert!(pack["scope"].is_object());
    assert!(!card(pack).unwrap().every_computer);
}
