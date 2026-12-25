//! Settings cards that wait without a deadline, and a card that names the
//! cards it replaces, read from Approvals' own samples
//! (`fixtures/config-plan-waiting-v1-pretag`) as this computer's list and a
//! paired one's hold them.

use serde_json::json;

use super::super::*;

const STUDIO: &str = "studio";

fn waiting() -> Value {
    serde_json::from_str(fixture!("config-plan-waiting-v1-pretag/waiting-card.json")).unwrap()
}

fn replaced() -> Value {
    serde_json::from_str(fixture!("config-plan-waiting-v1-pretag/replaced-card.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn watched(sent: &Value) -> Card {
    match item(&bytes(sent)).unwrap() {
        Item::Changed { card, .. } => *card,
        other => panic!("{other:?}"),
    }
}

/// The card of one recorded read, by the reader that takes such a read.
fn read(recorded: &Value) -> Card {
    match recorded["method"].as_str().unwrap() {
        "consent.list_pending" => {
            let (mut cards, next, unreadable) = page(&bytes(&recorded["reply"])).unwrap();
            assert!(next.is_none() && unreadable.is_empty() && cards.len() == 1);
            cards.remove(0)
        }
        "consent.get" => card_from_bytes(&bytes(&recorded["reply"])).unwrap(),
        "consent.watch_pending" => watched(&recorded["item"]),
        other => panic!("{other}"),
    }
}

fn hold(approvals: &mut Approvals, computer: Option<&str>, update: Update) -> bool {
    match computer {
        Some(at) => approvals.apply_there(at, update),
        None => approvals.apply(update),
    }
}

/// A card without a deadline reads as waiting on every route and by every
/// read, three days after it was filed and again when it asks once more.
#[test]
fn a_card_without_a_deadline_waits_on_every_route() {
    let sample = waiting();
    for (reads, round) in [("operator_reads", 0), ("operator_reads_asked_again", 1)] {
        let reads = sample[reads].as_array().unwrap();
        assert_eq!(reads.len(), 9);
        for recorded in reads {
            let at = format!("{} {}", recorded["route"], recorded["method"]);
            let card = read(recorded);
            assert_eq!((&*card.id, &*card.state), ("el_1", "pending"), "{at}");
            assert_eq!((card.expires_at, card.round), (None, round), "{at}");
            assert!(card.replaces.is_empty() && card.plan.is_some(), "{at}");
        }
    }
    for (route, computer) in [("local_desktop", None), ("paired_desktop", Some(STUDIO))] {
        let of = |reads: &str| {
            let mut cards = sample[reads].as_array().unwrap().iter();
            read(cards.find(|read| read["route"] == route).unwrap())
        };
        let mut approvals = Approvals::default();
        let first = of("operator_reads");
        assert!(hold(&mut approvals, computer, Update::All(vec![first])));
        let again = Box::new(of("operator_reads_asked_again"));
        assert!(hold(&mut approvals, computer, Update::Changed(again)));
        assert_eq!(approvals.computer_of("el_1"), computer);
        assert_eq!(approvals.cards["el_1"].round, 1);
        assert!(!approvals.was_withdrawn("el_1", computer));
    }
}

/// The list and the watch both name what a card replaces, newest first, and
/// the list of either computer then holds the newest card alone.
#[test]
fn the_newest_card_names_every_card_it_replaces() {
    let sample = replaced();
    let (listed, _, unreadable) = page(&bytes(&sample["list_now"]["reply"])).unwrap();
    assert!(unreadable.is_empty());
    assert_eq!(listed[0].replaces, ["el_2", "el_1"]);
    let gone = card_from_bytes(&bytes(&sample["first_card_now"]["reply"])).unwrap();
    assert_eq!((&*gone.id, &*gone.state), ("el_1", "withdrawn"));
    for computer in [None, Some(STUDIO)] {
        let mut approvals = Approvals::default();
        let mut held = Vec::new();
        for sent in sample["open_page"]["items"].as_array().unwrap() {
            hold(
                &mut approvals,
                computer,
                Update::Changed(Box::new(watched(sent))),
            );
            held.push(approvals.cards.keys().cloned().collect::<Vec<_>>());
        }
        assert_eq!(
            held,
            [vec!["el_1"], vec![], vec!["el_2"], vec![], vec!["el_3"]]
        );
        assert_eq!(approvals.cards["el_3"], listed[0]);
        for old in ["el_1", "el_2"] {
            assert!(approvals.was_withdrawn(old, computer));
            assert_eq!(approvals.replacement(old, computer).unwrap().id, "el_3");
            let elsewhere = computer.xor(Some(STUDIO));
            assert!(!approvals.was_withdrawn(old, elsewhere));
            assert!(approvals.replacement(old, elsewhere).is_none());
        }
        assert!(approvals.replacement("el_3", computer).is_none());
    }
}

/// While two cards that name the same old one are both listed, the one the
/// other replaces is passed over; two that name each other replace nothing.
#[test]
fn the_card_nothing_else_replaces_takes_the_place() {
    let sample = replaced();
    let items = &sample["open_page"]["items"];
    let (mut second, third) = (watched(&items[2]), watched(&items[4]));
    second.created_at = third.created_at + 1;
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(vec![second.clone(), third.clone()]));
    assert_eq!(approvals.replacement("el_1", None).unwrap().id, "el_3");
    second.replaces.push("el_3".into());
    approvals.apply(Update::All(vec![second, third]));
    assert!(approvals.replacement("el_1", None).is_none());
}

/// Any kind of card can replace others. A list that is missing, empty or not
/// readable names none, and the card stays as readable as before.
#[test]
fn an_unreadable_list_replaces_nothing_and_keeps_the_card() {
    let settings = replaced()["list_now"]["reply"]["result"]["records"][0].clone();
    let grants: Value = serde_json::from_str(fixture!("grant-card-v2.3/cases.json")).unwrap();
    let grant = grants["cases"][2]["get"]["reply"]["result"].clone();
    let app: Value = serde_json::from_str(fixture!("transient-preview-v1/phone.json")).unwrap();
    let app = app["get"]["reply"]["result"].clone();
    for served in [settings, grant, app] {
        let kind = served["kind"].clone();
        let read = |replaces: Option<Value>| {
            let mut served = served.clone();
            served.as_object_mut().unwrap().remove("replaces");
            if let Some(replaces) = replaces {
                served["replaces"] = replaces;
            }
            card_from_bytes(&bytes(&served)).unwrap()
        };
        let plain = read(None);
        assert_eq!(plain.replaces, <[String; 0]>::default(), "{kind}");
        for unreadable in [
            json!([]),
            json!(null),
            json!("el_1"),
            json!({"id": "el_1"}),
            json!(["el_1", 7]),
            json!(["el_1", ""]),
        ] {
            let card = read(Some(unreadable.clone()));
            assert!(card.replaces.is_empty(), "{kind} {unreadable}");
            assert_eq!(
                (&card.id, &card.state, &card.title, card.options.len()),
                (&plain.id, &plain.state, &plain.title, plain.options.len()),
                "{kind} {unreadable}"
            );
            assert_eq!(
                card.grant_review().is_some(),
                plain.grant_review().is_some(),
                "{kind} {unreadable}"
            );
        }
        let named = read(Some(json!(["el_9", plain.id, "el_8"])));
        assert_eq!(named.replaces, ["el_9", "el_8"], "{kind}: never itself");
    }
}
