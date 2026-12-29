use serde_json::Value;

use super::*;
use crate::wire::computers::{Device, DeviceEvent, inventory};

const HERE: &str = "f05fcd1fe8d7be51f79bf91c6b7cf285";
const STUDIO: &str = "425ed4e4a36b30ea21b90e21c712c649";
const ATTIC: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
const WORKSHOP: &str = "4113d54b0b611294b7f595b691c9db54";

/// Callosum's recorded reply for why this computer isn't paired with the hub.
fn recorded(reason: &str) -> Inventory {
    let cases: Value =
        serde_json::from_str(fixture!("hub-conflicts-v1.3-pretag/cases-v1.3.json")).unwrap();
    let bytes = serde_json::to_vec(&cases[reason]).unwrap();
    let (held, unreadable) = inventory(&bytes).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    held
}

fn holding(inventory: Inventory) -> Computers {
    let mut held = Computers::default();
    held.apply_devices(DeviceEvent::Snapshot(inventory));
    held
}

fn device(fingerprint: &str, name: &str, class: &str, trust: &str, tunnel: &str) -> Device {
    Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        class: class.into(),
        trust: Some(trust.into()),
        tunnel: tunnel.into(),
        ..Device::default()
    }
}

/// Workshop was removed. This computer, Laptop, is paired with Studio and
/// Attic, of which Attic is off.
fn removed_hub() -> Inventory {
    Inventory {
        name: Some("Laptop".into()),
        devices: vec![
            device(STUDIO, "Studio", "computer", "verified", "established"),
            device("phone", "Aaron's phone", "phone", "verified", "established"),
            device(WORKSHOP, "Workshop", "computer", "verified", "established"),
            device("old", "Old one", "computer", "tombstoned", "established"),
            device(ATTIC, "attic", "computer", "verified", "closed:not_running"),
        ],
        ..recorded("removed")
    }
}

fn shown(card: &Card) -> (Option<&Failure>, Vec<(&str, bool, bool)>) {
    let Body::Choose { failure, rows, .. } = &card.body else {
        panic!("no choice: {card:?}");
    };
    let rows = rows
        .iter()
        .map(|row| (row.name.as_str(), row.here, row.connected))
        .collect();
    (failure.as_ref(), rows)
}

#[test]
fn a_removed_main_computer_asks_for_a_new_one() {
    let held = holding(removed_hub());
    let card = Held::default().card(&held).unwrap();
    assert_eq!(card.title, "Choose a new main computer");
    let Body::Choose { words, .. } = &card.body else {
        panic!("{card:?}");
    };
    assert_eq!(
        words,
        "Workshop was your main computer and is no longer in your account. Your computers keep \
         working, but they share no rooms, Fonso moves or memories until another one takes its \
         place. Choose one that is usually on."
    );
    assert_eq!(
        shown(&card),
        (
            None,
            vec![
                ("Laptop", true, true),
                ("attic", false, false),
                ("Studio", false, true)
            ]
        ),
        "this computer first, then the paired computers by name, and nothing else"
    );
}

#[test]
fn a_main_computer_that_was_only_unpaired_asks_for_no_new_one() {
    for reason in ["never_paired", "unpaired"] {
        let held = holding(recorded(reason));
        assert_eq!(Held::default().card(&held), None, "{reason}");
    }
    let mut unknown = recorded("removed");
    unknown.unpaired_hub.as_mut().unwrap().reason = Some("sold".into());
    assert_eq!(Held::default().card(&holding(unknown)), None);
    let older = Inventory {
        unpaired_hub: Some(UnpairedHub {
            fingerprint: WORKSHOP.into(),
            name: "Workshop".into(),
            reason: None,
        }),
        ..recorded("removed")
    };
    assert_eq!(Held::default().card(&holding(older)), None);
    assert_eq!(Held::default().card(&Computers::default()), None);
}

#[test]
fn the_card_goes_by_itself_once_the_reply_names_a_hub() {
    let named = Inventory {
        hub: Some(STUDIO.into()),
        unpaired_hub: None,
        ..removed_hub()
    };
    assert_eq!(Held::default().card(&holding(named)), None);
}

#[test]
fn an_old_main_computer_without_a_name_is_not_called_by_its_fingerprint() {
    let mut inventory = removed_hub();
    inventory.devices.retain(|row| row.fingerprint != WORKSHOP);
    inventory.unpaired_hub.as_mut().unwrap().name = WORKSHOP.into();
    let card = Held::default().card(&holding(inventory)).unwrap();
    let Body::Choose { words, .. } = &card.body else {
        panic!("{card:?}");
    };
    assert!(words.starts_with("Your main computer is no longer in your account. "));
}

#[test]
fn a_press_stands_for_one_named_computer_that_is_connected() {
    let held = holding(removed_hub());
    let moves = Held::default();
    let press = |to: &str| moves.operation(&held, to, Some(7));
    let studio = press(STUDIO).unwrap();
    assert_eq!((studio.kind, studio.target.as_str()), ("hub.move", STUDIO));
    assert!(studio.choice.contains(WORKSHOP), "{}", studio.choice);
    assert_eq!(press(HERE).unwrap().target, HERE);
    assert_ne!(press(HERE), press(STUDIO));
    assert_ne!(
        moves.operation(&held, STUDIO, Some(8)),
        press(STUDIO),
        "another connection to the service is another press"
    );
    for off in [ATTIC, WORKSHOP, "phone", "old"] {
        assert_eq!(press(off), None, "{off}");
    }
    assert!(crate::gate_words::covers("hub.move"));
}

/// A move to `to` over `held`, with its number.
fn moving(held: &Computers, to: &str) -> (Held, u64) {
    let mut moves = Held::default();
    let number = moves.start(held, to).unwrap();
    (moves, number)
}

#[test]
fn a_move_keeps_its_card_until_the_person_puts_its_end_away() {
    let mut held = holding(removed_hub());
    let (mut moves, number) = moving(&held, STUDIO);
    let card = moves.card(&held).unwrap();
    assert_eq!(card.title, "Making Studio your main computer\u{2026}");
    assert_eq!(card.body, Body::Running);
    assert_eq!(moves.operation(&held, HERE, None), None);
    assert_eq!(
        moves.start(&held, HERE),
        None,
        "nothing starts beside a move"
    );
    moves.put_away();
    assert!(moves.running(), "a move at work isn't put away");

    // The reply names the new hub long before the program has ended.
    held.apply_devices(DeviceEvent::Snapshot(Inventory {
        hub: Some(STUDIO.into()),
        unpaired_hub: None,
        ..removed_hub()
    }));
    assert_eq!(moves.card(&held), Some(card));

    let off = |fingerprint: &str, name: &str| Offline {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
    };
    assert!(!moves.ended(number + 1, End::Unknown), "another move's end");
    assert!(moves.ended(
        number,
        End::Done {
            offline: vec![off(ATTIC, "attic")]
        }
    ));
    let card = moves.card(&held).unwrap();
    assert_eq!(card.title, "Studio is your main computer.");
    assert_eq!(
        card.body,
        Body::Ended(Some("attic will follow when it\u{2019}s back.".to_owned()))
    );
    assert!(
        !moves.ended(number, End::Declined),
        "an end isn't overwritten"
    );
    moves.put_away();
    assert_eq!(moves.card(&held), None);

    let held = holding(removed_hub());
    let (mut moves, number) = moving(&held, HERE);
    let offline = vec![off(ATTIC, "attic"), off(STUDIO, "Studio")];
    moves.ended(number, End::GoesOn { offline });
    let card = moves.card(&held).unwrap();
    assert_eq!(
        (card.title.as_str(), card.body),
        (
            "It isn\u{2019}t finished yet and goes on by itself.",
            Body::Ended(Some(
                "attic and Studio will follow when they\u{2019}re back.".to_owned()
            ))
        )
    );
}

#[test]
fn a_move_that_came_to_nothing_gives_the_buttons_back() {
    let held = holding(removed_hub());
    let after = |end: End| {
        let (mut moves, number) = moving(&held, STUDIO);
        assert!(moves.ended(number, end));
        assert!(moves.operation(&held, STUDIO, None).is_some());
        let card = moves.card(&held).unwrap();
        let (failure, rows) = shown(&card);
        assert_eq!(rows.len(), 3);
        failure.map(|failure| (failure.words, failure.why.clone()))
    };
    assert_eq!(
        after(End::Declined),
        None,
        "a no to the check is no failure"
    );
    let why = Some("The target is unavailable.".to_owned());
    assert_eq!(
        after(End::Failed { why: why.clone() }),
        Some(("It didn\u{2019}t work. Nothing has changed.", why))
    );
    let (words, why) = after(End::Unknown).unwrap();
    assert!(!words.contains("Nothing has changed"), "{words}");
    assert_eq!(why, None);

    let (mut moves, number) = moving(&held, STUDIO);
    assert!(moves.not_started(number, "It isn't there."));
    let card = moves.card(&held).unwrap();
    assert_eq!(
        shown(&card).0.unwrap().why.as_deref(),
        Some("It isn't there.")
    );
    // The next one starts without the last one's failure, and what went
    // wrong about one main computer says nothing of the next.
    let mut other = removed_hub();
    other.unpaired_hub.as_mut().unwrap().fingerprint = "another".into();
    assert_eq!(shown(&moves.card(&holding(other)).unwrap()).0, None);
    moves.start(&held, HERE).unwrap();
    assert_eq!(moves.card(&held).unwrap().body, Body::Running);
}
