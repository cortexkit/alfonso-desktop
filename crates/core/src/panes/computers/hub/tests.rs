use serde_json::Value;

use super::*;
use crate::wire::computers::{
    Candidate, Candidates, Computers, Device, DeviceEvent, HubConflict, Inventory, UnpairedHub,
    inventory,
};
use crate::wire::pairing::{Pairing, Step};
use crate::wire::settings::lifecycle::{self, HUB_COMMANDS};

/// The row of the daemon's public
/// [control-plane.md](https://github.com/cortexkit/subconscious)
/// (section 6, the capabilities `server.describe` lists) that defines the
/// capability, word for word as subc-daemon 0.54.11 gives it, so the row
/// can be found and compared again. No tagged sample exists: the
/// capability is one string in a list the app already reads, so its
/// documented row is what is pinned.
const DOCS_ROW: &str = "| `hub-commands/v1` | `server.describe` only, never `HELLO_ACK`. The \
                        `ck` installed with this daemon has `ck hub status`, `ck hub move` and \
                        `ck hub join`; `ck` and the daemon ship and are placed together. An app \
                        checks it before telling the person to run one of them. |";

const HERE: &str = "a94e3b17c0d258f671ab9e04d3c5620f";
const TEST_VM: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
const WORKSHOP: &str = "4113d54b0b611294b7f595b691c9db54";

/// One of Callosum's recorded devices replies, as it names the other hub.
fn recorded(id: &str) -> Inventory {
    let cases: Value =
        serde_json::from_str(fixture!("hub-conflicts-vectors-v1.2/cases-v1.1.json")).unwrap();
    let bytes = serde_json::to_vec(&cases[id]).unwrap();
    let (held, unreadable) = inventory(&bytes).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    held
}

fn computer(fingerprint: &str, name: &str, state: &str) -> Candidate {
    Candidate {
        fingerprint: fingerprint.into(),
        name: name.into(),
        platform: "macos".into(),
        state: state.into(),
        online: None,
        last_seen_ms: None,
    }
}

fn device(fingerprint: &str, name: &str, hub: Option<(&str, Option<&str>)>) -> Device {
    Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: Some("macos".into()),
        class: "computer".into(),
        trust: None,
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: hub.map(|(fingerprint, name)| HubConflict {
            their_hub_fingerprint: fingerprint.into(),
            their_hub_name: name.map(str::to_string),
        }),
        ..Device::default()
    }
}

/// What the app holds after reading `list` and the inventory `held`.
fn holding(list: Vec<Candidate>, held: Inventory) -> Computers {
    let mut computers = Computers::default();
    computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: list,
        },
        Vec::new(),
    )));
    computers.apply_devices(DeviceEvent::Snapshot(held));
    computers
}

/// mac-garden, paired with Test VM, which uses `hub`.
fn mac_studio(devices: Vec<Device>) -> Inventory {
    Inventory {
        fingerprint: Some(HERE.into()),
        name: Some("mac-garden".into()),
        devices,
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    }
}

fn ways(card: &Conflict) -> Vec<(&str, &str, &str)> {
    let Next::Ways(ways) = &card.next else {
        panic!("expected the two commands, got {:?}", card.next);
    };
    ways.iter()
        .map(|way| (way.head.as_str(), way.place.as_str(), way.command.as_str()))
        .collect()
}

/// Test VM uses its own hub: the card names both computers, says what a hub
/// is for and what two cost, and gives the command for each side, word
/// for word as this test checks them.
#[test]
fn computers_two_hubs_card_has_its_words() {
    let held = holding(
        vec![computer(TEST_VM, "Test VM", "paired")],
        mac_studio(vec![device(
            TEST_VM,
            "Test VM",
            Some((TEST_VM, Some("Test VM"))),
        )]),
    );
    let cards = conflicts(&held, Some(true));
    let [card] = cards.as_slice() else {
        panic!("expected one card, got {cards:?}");
    };
    assert_eq!(
        card.title,
        "Choose one main computer for mac-garden and Test VM"
    );
    assert_eq!(
        card.words,
        "Your computers share rooms, Fonso moves and memories through one main computer. \
         These two each use their own, so what one shares doesn’t reach the other."
    );
    assert_eq!(
        ways(card),
        [
            (
                "Keep this computer as the main computer",
                "On Test VM, run:",
                "ck hub join mac-garden"
            ),
            (
                "Use Test VM as the main computer",
                "On this computer, run:",
                "ck hub join \"Test VM\""
            ),
        ]
    );
    assert_eq!(
        CLOSING,
        "The command lists the Fonsos and projects that come along and asks you to confirm. \
         Rooms made on a computer before it joins stay on that computer. Plugins, personas and \
         other packages that only the computer that joins has are removed, so install those you \
         want to keep on the main computer first."
    );
}

/// Callosum's recorded conflict: Studio names itself as its hub, and this
/// computer has no name in the account yet, so its command takes its
/// pairing id.
#[test]
fn computers_recorded_conflict_names_studio_and_this_computers_pairing_id() {
    let held = holding(Vec::new(), recorded("conflict"));
    let cards = conflicts(&held, Some(true));
    let [card] = cards.as_slice() else {
        panic!("expected one card, got {cards:?}");
    };
    assert_eq!(
        card.title,
        "Choose one main computer for this computer and Studio"
    );
    assert_eq!(
        ways(card),
        [
            (
                "Keep this computer as the main computer",
                "On Studio, run:",
                "ck hub join f05fcd1fe8d7be51f79bf91c6b7cf285"
            ),
            (
                "Use Studio as the main computer",
                "On this computer, run:",
                "ck hub join Studio"
            ),
        ]
    );
    assert!(conflicts(&holding(Vec::new(), recorded("no_conflict")), Some(true)).is_empty());
}

/// A Callosum from before it named the other hub: the name comes from the
/// paired computer itself.
#[test]
fn computers_hub_with_no_name_from_callosum_takes_its_row_name() {
    let held = holding(
        vec![computer(TEST_VM, "Test VM", "paired")],
        mac_studio(vec![device(TEST_VM, "Test VM", Some((TEST_VM, None)))]),
    );
    let cards = conflicts(&held, Some(true));
    assert_eq!(ways(&cards[0])[1].0, "Use Test VM as the main computer");
    assert_eq!(ways(&cards[0])[1].2, "ck hub join \"Test VM\"");
}

/// Computers that name the same hub share a card; each other hub has its
/// own. A hub this computer knows no name for is "another computer", its
/// fingerprint goes in the command, and pairing with it comes first.
#[test]
fn computers_naming_one_hub_share_a_card_and_an_unknown_hub_is_paired_first() {
    let third = "77aa77aa77aa77aa77aa77aa77aa77aa";
    let held = holding(
        vec![
            computer("studio", "Studio", "paired"),
            computer("loft", "Loft", "paired"),
            computer("attic", "Attic", "paired"),
        ],
        mac_studio(vec![
            device("studio", "Studio", Some((third, None))),
            device("attic", "Attic", Some(("attic", Some("Attic")))),
            device("loft", "Loft", Some((third, None))),
        ]),
    );
    let cards = conflicts(&held, Some(true));
    let [shared, attic] = cards.as_slice() else {
        panic!("expected two cards, got {cards:?}");
    };
    assert_eq!(shared.hub, third);
    assert_eq!(
        shared.title,
        "Choose one main computer for mac-garden, Studio and Loft"
    );
    assert_eq!(
        shared.words,
        format!(
            "{WHAT_A_HUB_DOES} Studio and Loft use another computer as the main computer, so \
             what one shares doesn’t reach the other."
        )
    );
    assert_eq!(
        ways(shared),
        [
            (
                "Keep this computer as the main computer",
                "On Studio and Loft, run:",
                "ck hub join mac-garden"
            ),
            (
                "Use another computer as the main computer",
                "Pair this computer with that computer first. Then, on this computer, run:",
                "ck hub join 77aa77aa77aa77aa77aa77aa77aa77aa"
            ),
        ]
    );
    assert_eq!(
        attic.title,
        "Choose one main computer for mac-garden and Attic"
    );
    assert_eq!(ways(attic)[1].1, "On this computer, run:");
}

/// A third hub Callosum names: its name replaces "another computer" and
/// the fingerprint, and it is still paired with first.
#[test]
fn computers_third_hub_named_by_callosum_is_named_everywhere() {
    let held = holding(
        vec![computer(TEST_VM, "Test VM", "paired")],
        mac_studio(vec![device(
            TEST_VM,
            "Test VM",
            Some((WORKSHOP, Some("Work shop"))),
        )]),
    );
    let cards = conflicts(&held, Some(true));
    assert_eq!(
        cards[0].words,
        format!(
            "{WHAT_A_HUB_DOES} Test VM uses Work shop as the main computer, so what one shares \
             doesn’t reach the other."
        )
    );
    assert_eq!(
        ways(&cards[0])[1],
        (
            "Use Work shop as the main computer",
            "Pair this computer with Work shop first. Then, on this computer, run:",
            "ck hub join \"Work shop\""
        )
    );
}

/// Until the daemon lists the capability, the card names no command; and
/// before it has answered, it says neither that the command is there nor
/// that it isn't.
#[test]
fn computers_hub_card_names_commands_only_once_the_daemon_lists_them() {
    let held = holding(
        vec![computer(TEST_VM, "Test VM", "paired")],
        mac_studio(vec![device(
            TEST_VM,
            "Test VM",
            Some((TEST_VM, Some("Test VM"))),
        )]),
    );
    assert_eq!(conflicts(&held, Some(false))[0].next, Next::NotYet);
    assert_eq!(conflicts(&held, None)[0].next, Next::Unknown);
    assert_eq!(
        NOT_YET,
        "Choosing one main computer isn’t in this version of CortexKit yet. Both computers \
         keep working on their own."
    );
}

#[test]
fn computers_hub_command_takes_a_name_as_one_shell_argument() {
    assert_eq!(argument("mac-garden"), "mac-garden");
    assert_eq!(argument("box_2.local"), "box_2.local");
    assert_eq!(argument("Test VM"), "\"Test VM\"");
    assert_eq!(argument("Ada's Mac"), "\"Ada's Mac\"");
    assert_eq!(
        argument("say \"hi\" $HOME `x` \\"),
        "\"say \\\"hi\\\" \\$HOME \\`x\\` \\\\\""
    );
}

/// The capability the card waits for is the one Subconscious documents,
/// and a `server.describe` reply in the shape the daemon sends is read for
/// it.
#[test]
fn computers_hub_commands_capability_is_pinned_and_read_from_server_describe() {
    let named = DOCS_ROW.split('|').nth(1).unwrap().trim().trim_matches('`');
    assert_eq!(named, HUB_COMMANDS);
    assert!(DOCS_ROW.contains("`ck hub join`"));
    let mut reply: Value =
        serde_json::from_str(fixture!("server-describe-disk-v1/healthy.json")).unwrap();
    let read = |reply: &Value| {
        let subc_control::ClientControlResponse::ServerDescribe {
            capabilities, disk, ..
        } = serde_json::from_value(reply.clone()).unwrap()
        else {
            panic!("expected a server.describe reply");
        };
        lifecycle::description(&capabilities, disk.as_deref())
    };
    assert!(!read(&reply).hub_commands);
    reply["capabilities"]
        .as_array_mut()
        .unwrap()
        .push(HUB_COMMANDS.into());
    let described = read(&reply);
    assert!(described.hub_commands);
    assert!(described.disk.is_some(), "the disk reading is kept");
}

/// Callosum's recorded reply for a computer that isn't paired with the hub:
/// the card names the hub, and its button pairs with the hub's row.
#[test]
fn computers_unpaired_hub_card_offers_pairing_with_the_hub() {
    let held = holding(
        vec![computer(WORKSHOP, "Workshop", "available")],
        recorded("unpaired_hub"),
    );
    let card = unpaired(&held, &Pairing::default()).expect("the pairing card");
    assert_eq!(
        card,
        Unpaired {
            hub: WORKSHOP.into(),
            title: "This computer isn’t paired with your main computer",
            words: "Your other computers use Workshop as their main computer. Until this computer \
                    is paired with Workshop, it shares no rooms, Fonso moves or memories with \
                    them."
                .into(),
            pair: Some(Pair {
                label: "Pair with Workshop".into(),
                resting: false,
            }),
            note: "Both computers show a 6-digit code. You confirm on each that they match.".into(),
        }
    );
    assert_eq!(pair_stop(Some(&card)), Some(PAIR_STOP));
    assert_eq!(
        pairable(&held, WORKSHOP).map(|c| c.name.as_str()),
        Some("Workshop")
    );
}

/// Callosum says why this computer isn't paired with the hub. Only a pairing
/// that was ended here changes the card's title, and a hub that left the
/// account has no pairing card at all.
#[test]
fn computers_unpaired_hub_card_goes_by_the_reason() {
    let cases: Value =
        serde_json::from_str(fixture!("hub-conflicts-v1.3/cases-v1.3.json")).unwrap();
    let card = |reason: Option<&str>| {
        let bytes = serde_json::to_vec(&cases["never_paired"]).unwrap();
        let mut held = inventory(&bytes).unwrap().0;
        held.unpaired_hub.as_mut().unwrap().reason = reason.map(str::to_owned);
        let list = vec![computer(WORKSHOP, "Workshop", "available")];
        unpaired(&holding(list, held), &Pairing::default())
    };
    let today = card(None).expect("the card of an older Callosum");
    assert_eq!(today.title, UNPAIRED_TITLE);
    for reason in ["never_paired", "sold"] {
        assert_eq!(card(Some(reason)).as_ref(), Some(&today), "{reason}");
    }
    assert_eq!(
        card(Some("unpaired")),
        Some(Unpaired {
            title: "This computer is no longer paired with your main computer",
            ..today
        })
    );
    assert_eq!(card(Some("removed")), None);
}

/// With no row to pair with, the card has no button and says what pairing
/// needs; the cursor has no stop on it.
#[test]
fn computers_unpaired_hub_with_no_row_to_pair_has_no_button() {
    for list in [
        Vec::new(),
        vec![computer(WORKSHOP, "Workshop", "unavailable")],
    ] {
        let held = holding(list, recorded("unpaired_hub"));
        let card = unpaired(&held, &Pairing::default()).unwrap();
        assert_eq!(card.pair, None);
        assert_eq!(
            card.note,
            "Pairing with Workshop needs it to be on and reachable from this computer."
        );
        assert_eq!(pair_stop(Some(&card)), None);
    }
}

/// The button rests while the pairing with the hub is under way and after
/// it paired, until the reply carries the hub; it comes back when the
/// pairing ends without pairing.
#[test]
fn computers_unpaired_hub_button_rests_while_pairing_with_the_hub() {
    let held = holding(
        vec![computer(WORKSHOP, "Workshop", "available")],
        recorded("unpaired_hub"),
    );
    let label = |pairing: &Pairing| {
        let pair = unpaired(&held, pairing).unwrap().pair.unwrap();
        (pair.label, pair.resting)
    };
    let mut pairing = Pairing::default();
    let generation = pairing.begin(WORKSHOP, "Workshop");
    assert_eq!(
        label(&pairing),
        ("Pairing with Workshop\u{2026}".into(), true)
    );
    pairing.change(generation, |session| {
        session.step = Step::Paired {
            name: "Workshop".into(),
            typed: false,
            took_place_of: None,
        }
    });
    assert_eq!(
        label(&pairing),
        ("Pairing with Workshop\u{2026}".into(), true)
    );
    pairing.change(generation, |session| {
        session.step = Step::Declined { here: false }
    });
    assert_eq!(label(&pairing), ("Pair with Workshop".into(), false));
    // A pairing with another computer leaves the hub's button as it is.
    let mut other = Pairing::default();
    other.begin(TEST_VM, "Test VM");
    assert_eq!(label(&other), ("Pair with Workshop".into(), false));
}

/// The card leaves once the reply carries a hub, which drops `unpaired_hub`.
#[test]
fn computers_unpaired_hub_card_leaves_when_the_reply_has_a_hub() {
    let held = holding(
        vec![computer(WORKSHOP, "Workshop", "available")],
        Inventory {
            unpaired_hub: None,
            ..recorded("unpaired_hub")
        },
    );
    assert_eq!(unpaired(&held, &Pairing::default()), None);
    let named = holding(
        Vec::new(),
        Inventory {
            unpaired_hub: Some(UnpairedHub {
                fingerprint: WORKSHOP.into(),
                name: "Workshop".into(),
                reason: None,
            }),
            ..recorded("no_conflict")
        },
    );
    assert!(unpaired(&named, &Pairing::default()).is_some());
}

/// The pairing card's button is the cursor's first stop: above the first
/// row, reached by Up and Home, while a cursor not yet moved stays on the
/// first computer.
#[test]
fn computers_cursor_reaches_the_pairing_card_first() {
    let held = holding(
        vec![
            computer(WORKSHOP, "Workshop", "available"),
            computer(TEST_VM, "Test VM", "paired"),
        ],
        Inventory {
            fingerprint: Some(HERE.into()),
            name: Some("mac-garden".into()),
            unpaired_hub: Some(UnpairedHub {
                fingerprint: WORKSHOP.into(),
                name: "Workshop".into(),
                reason: None,
            }),
            local_network_refused: false,
            devices: vec![device(TEST_VM, "Test VM", None)],
            ..Inventory::default()
        },
    );
    let card = [PAIR_STOP.to_owned()];
    let step = |cursor, by| super::super::step(&held, false, &card, cursor, by);
    assert_eq!(step(None, 1).as_deref(), Some(TEST_VM));
    assert_eq!(step(None, -1).as_deref(), Some(PAIR_STOP));
    assert_eq!(
        step(Some(PAIR_STOP), 1).as_deref(),
        Some(super::super::LOCAL_ROW)
    );
    assert_eq!(step(Some(TEST_VM), isize::MIN).as_deref(), Some(PAIR_STOP));
    assert_eq!(
        super::super::step(&held, false, &[], None, -1).as_deref(),
        Some(super::super::LOCAL_ROW),
        "with no card the first row is the first stop"
    );
}
