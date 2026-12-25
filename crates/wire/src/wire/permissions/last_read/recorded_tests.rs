//! The permissions service's own recordings of a module that stopped after it
//! was read: its list, and the removals pressed on rows that only its last
//! read still shows.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::*;

const STOPPED: [(&str, &str); 2] = [
    (
        "phone",
        fixture!("permissions-last-read-v1/stopped-phone.json"),
    ),
    (
        "local desktop",
        fixture!("permissions-last-read-v1/stopped-local-desktop.json"),
    ),
];

fn recording(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// What a recorded call answered.
fn reply(recording: &Value, step: &str) -> Value {
    recording[step]["reply"].clone()
}

fn whole(reply: &Value) -> Inventory {
    match inventory(reply).unwrap() {
        (InventoryRead::Full(inventory), lines) => {
            assert_eq!(lines, Vec::<String>::new());
            inventory
        }
        (other, _) => panic!("not a whole list: {other:?}"),
    }
}

fn land(held: &mut Permissions, reply: &Value) {
    held.begin_read();
    held.apply_read(inventory(reply));
}

fn shown(inventory: &Inventory) -> Vec<&str> {
    inventory.shown().map(|row| row.id.as_str()).collect()
}

/// A recorded reply as it arrives: the recording leaves out the `result`
/// that a management surface puts around it.
fn bytes(reply: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({ "result": reply })).unwrap())
}

/// The row `id` as the recorded list showed it while the module ran.
fn row(recording: &Value, id: &str) -> Grant {
    whole(&reply(recording, "read"))
        .grants
        .into_iter()
        .find(|row| row.id == id)
        .unwrap()
}

#[test]
fn a_stopped_modules_rows_are_the_ones_it_was_last_read_with() {
    for (name, text) in STOPPED {
        let recording = recording(text);
        assert!(
            list_params_with_features(None)["clientFeatures"]
                .as_array()
                .unwrap()
                .contains(&recording["stopped"]["request"]["clientFeatures"][0]),
            "the app asks for these rows by the service's name for them"
        );
        let ran = whole(&reply(&recording, "read"));
        let stopped = whole(&reply(&recording, "stopped"));
        assert!(stopped.grants.is_empty(), "{name}");
        let kept = stopped.last_read_of("plexus").unwrap();
        assert_eq!(kept.read_at_ms, 1_060_000, "{name}");
        assert_eq!(
            shown(&stopped),
            ["mail-allow", "mail-deny", "mail-pending", "mail-shared"],
            "{name}"
        );
        for (kept, ran) in kept.grants.iter().zip(&ran.grants) {
            let waits = kept.id == "mail-pending";
            assert_eq!(kept.revoke_pending, waits, "{name}: {}", kept.id);
            let mut ran = ran.clone();
            ran.revoke_pending = waits;
            assert_eq!(*kept, ran, "{name}: nothing else about it changed");
        }

        let without = whole(&reply(&recording, "stopped_without_feature"));
        assert!(without.last_read.is_empty(), "{name}");
        assert_eq!(without.missing, stopped.missing, "{name}");

        let one = whole(&reply(&recording, "stopped_filtered"));
        assert!(!shown(&one).is_empty(), "{name}");
        assert!(shown(&one).len() < 4, "{name}: only one Fonso's rows");
    }
}

#[test]
fn no_rows_and_no_last_read_are_told_apart() {
    let empty = whole(&reply(
        &recording(fixture!("permissions-last-read-v1/empty.json")),
        "stopped",
    ));
    assert_eq!(empty.last_read_of("plexus").unwrap().grants, Vec::new());
    for text in [
        fixture!("permissions-last-read-v1/never-read.json"),
        fixture!("permissions-last-read-v1/non-durable.json"),
    ] {
        let unknown = whole(&reply(&recording(text), "stopped"));
        assert!(unknown.last_read.is_empty());
        assert_eq!(unknown.missing.len(), 1);
    }
}

/// From the press to the list that reads the module again.
#[test]
fn a_removal_pressed_while_the_module_is_stopped_waits_until_it_runs_again() {
    let recording = recording(fixture!("permissions-last-read-v1/revoke-allow-phone.json"));
    let row = row(&recording, "mail-allow");
    let mut held = Permissions::default();
    land(&mut held, &reply(&recording, "read"));
    assert_eq!(revoke_params(&row), recording["revoke"]["request"]);
    let answer = revoke_outcome(bytes(&reply(&recording, "revoke")));
    assert_eq!(answer, Revoke::Pending(None));
    held.revoked(&row, answer, None);

    land(&mut held, &reply(&recording, "while_pending"));
    let marked: Vec<_> = held
        .inventory
        .as_ref()
        .unwrap()
        .shown()
        .filter(|row| row.revoke_pending)
        .map(|row| row.id.clone())
        .collect();
    assert_eq!(marked, ["mail-allow"]);
    assert_eq!(held.saved.len(), 1);

    // The service has the module's word and hides the row. The list still
    // comes without the module, so it doesn't settle the notice yet.
    land(&mut held, &reply(&recording, "confirmed_before_read"));
    let inventory = held.inventory.as_ref().unwrap();
    assert!(!shown(inventory).contains(&"mail-allow"));
    assert_eq!(held.saved.len(), 1);

    land(&mut held, &reply(&recording, "back_online"));
    let inventory = held.inventory.as_ref().unwrap();
    assert!(!shown(inventory).contains(&"mail-allow"));
    assert!(inventory.last_read.is_empty());
    assert!(held.saved.is_empty());
    assert_eq!(held.revoke_of(&row), None);
}

#[test]
fn a_removal_of_a_remembered_row_is_asked_for_as_any_other() {
    for (text, id) in [
        (
            fixture!("permissions-last-read-v1/revoke-allow-local-desktop.json"),
            "mail-allow",
        ),
        (
            fixture!("permissions-last-read-v1/revoke-deny.json"),
            "mail-deny",
        ),
    ] {
        let recording = recording(text);
        assert_eq!(
            revoke_params(&row(&recording, id)),
            recording["revoke"]["request"]
        );
        assert_eq!(
            revoke_outcome(bytes(&reply(&recording, "revoke"))),
            Revoke::Pending(None),
            "{id}"
        );
    }
}

#[test]
fn a_shared_row_is_removed_by_its_remembered_identity() {
    for (text, scope) in [
        (
            fixture!("permissions-last-read-v1/revoke-shared-this-computer.json"),
            RemovalScope::ThisComputer,
        ),
        (
            fixture!("permissions-last-read-v1/revoke-shared-all-computers.json"),
            RemovalScope::AllComputers,
        ),
    ] {
        let recording = recording(text);
        let identity = row(&recording, "mail-shared").identity().unwrap();
        let sent = scoped_revoke_params(&identity, scope);
        assert_eq!(sent, recording["revoke"]["request"]);
        assert_eq!(
            scoped_revoke_outcome(bytes(&reply(&recording, "revoke")), &sent),
            Scoped::Accepted(None)
        );
    }

    let changed = recording(fixture!(
        "permissions-last-read-v1/revoke-shared-row-changed.json"
    ));
    assert_eq!(
        scoped_revoke_outcome(
            bytes(&reply(&changed, "revoke")),
            &changed["revoke"]["request"]
        ),
        Scoped::Refused(ScopedRefusal::RowChanged)
    );
}

/// The service takes one of these and not the other. The app never sends
/// either: it names only rows it was given.
#[test]
fn a_row_the_service_does_not_remember_is_never_said_to_be_removed() {
    let single = recording(fixture!(
        "permissions-last-read-v1/revoke-unknown-single.json"
    ));
    assert_eq!(
        revoke_outcome(bytes(&reply(&single, "revoke"))),
        Revoke::Pending(None)
    );
    let targets = recording(fixture!(
        "permissions-last-read-v1/revoke-unknown-targets.json"
    ));
    let sent = &targets["revoke"]["request"];
    assert_eq!(
        sent["targets"],
        json!([{"id": "mail-unknown", "module": "plexus"}])
    );
    assert_eq!(
        scoped_revoke_outcome(bytes(&reply(&targets, "revoke")), sent),
        Scoped::Unknown
    );
}
