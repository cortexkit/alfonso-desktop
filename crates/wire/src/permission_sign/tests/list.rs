//! The list with permissions that wait and "no"s that hold on several
//! computers, as recorded and with one member wrong.

use super::*;
use crate::wire::permissions::{Flaw, Grant, Holder};

const LISTED: &str = "/with_the_feature/reply";

fn list(edit: impl FnOnce(&mut Value)) -> Inventory {
    let mut reply = recorded("list", LISTED);
    edit(&mut reply);
    inventory_of_reply(&reply)
}

fn row<'a>(inventory: &'a Inventory, id: &str) -> &'a Grant {
    inventory.shown().find(|grant| grant.id == id).unwrap()
}

fn asks(inventory: &Inventory, id: &str) -> (bool, bool) {
    let grant = row(inventory, id);
    let asks = |action| Target::of(grant, action).is_some();
    (asks(Action::Confirm), asks(Action::Lift))
}

#[test]
fn the_recorded_list_says_what_waits_what_is_a_no_and_what_a_no_stops() {
    for name in ["with_the_feature", "connected_devices_does_not_answer"] {
        let inventory = inventory_of_reply(&recorded("list", &format!("/{name}/reply")));
        assert_eq!(
            asks(&inventory, "mail-1-agent-cedar"),
            (true, false),
            "{name}"
        );
        assert_eq!(asks(&inventory, "no-2"), (false, true));
        assert_eq!(asks(&inventory, "no-3"), (false, true));
        assert_eq!(asks(&inventory, "mail-local"), (false, false));
        assert_eq!(
            row(&inventory, "mail-local").stopped_by.as_deref(),
            Some("no-2")
        );
        assert_eq!(row(&inventory, "mail-local-2").stopped_by, None);
        let no = row(&inventory, "no-2").shared.as_ref().unwrap();
        assert!(no.every_computer);
        assert_eq!(no.grant_id, "02".repeat(16));
        // None is known while Connected Devices doesn't answer.
        let known = if name == "with_the_feature" { 3 } else { 0 };
        assert_eq!(no.computers.len(), known, "{name}");
        assert!(row(&inventory, "no-2").holder.is_every_fonso());
        let two = row(&inventory, "no-3").shared.as_ref().unwrap();
        assert_eq!((two.every_computer, two.computers.len()), (false, 2));
    }
}

#[test]
fn an_older_approvals_lists_none_of_it() {
    let inventory = inventory_of_reply(&recorded("list", "/without_the_feature/reply"));
    assert_eq!(inventory.grants.len(), 4);
    for grant in &inventory.grants {
        assert!(!grant.waiting && grant.shared.is_none());
        assert_eq!(Target::of(grant, Action::Confirm), None);
        assert_eq!(Target::of(grant, Action::Lift), None);
        assert!(grant.ordinary(), "it is removed as it always was");
    }
}

#[test]
fn a_row_that_cannot_be_read_costs_only_itself() {
    type Edit = fn(&mut Value);
    let waits: [(&str, Edit); 6] = [
        ("a wait for something else", |row| {
            row["waiting"]["reason"] = "a_new_reason".into()
        }),
        ("a wait without a reason", |row| row["waiting"] = json!({})),
        ("a wait that is no object", |row| {
            row["waiting"] = Value::Null
        }),
        ("no digest", |row| {
            row["fleet"]["record_digest"] = "63701a".into()
        }),
        ("a denial's id beside its own", |row| {
            row["fleet"]["deny_id"] = "05".repeat(16).into()
        }),
        ("no record at all", |row| {
            row.as_object_mut().unwrap().remove("fleet");
        }),
    ];
    for (what, edit) in waits {
        let inventory = list(|reply| edit(&mut reply["modules"][0]["grants"][2]));
        assert_eq!(
            asks(&inventory, "mail-1-agent-cedar"),
            (false, false),
            "{what}"
        );
        let grant = row(&inventory, "mail-1-agent-cedar");
        assert!(grant.flagged(), "{what}: it is never shown as one in force");
        assert!(!grant.ordinary(), "{what}");
        assert_eq!(asks(&inventory, "no-2"), (false, true), "{what}");
    }
    let nos: [(&str, Edit); 6] = [
        ("computers that are neither", |row| {
            row["fleet"]["computers"] = "some".into()
        }),
        ("a permission's id beside its own", |row| {
            row["fleet"]["grant_id"] = "05".repeat(16).into();
        }),
        ("no row key", |row| row["fleet"]["row_key"] = "".into()),
        ("a removal", |row| {
            row["revoke"] = json!({"scope": "this_computer"})
        }),
        ("a wait", |row| {
            row["waiting"] = json!({"reason": "needs_check"})
        }),
        ("a computer without a name for its state", |row| {
            row["fleet"]["states"][0]["state"] = Value::Null;
        }),
    ];
    for (what, edit) in nos {
        let inventory = list(|reply| edit(&mut reply["modules"][0]["grants"][3]));
        assert_eq!(asks(&inventory, "no-2"), (false, false), "{what}");
        assert_eq!(asks(&inventory, "no-3"), (false, true), "{what}");
        assert_eq!(
            asks(&inventory, "mail-1-agent-cedar"),
            (true, false),
            "{what}"
        );
    }
    // A "no" named only as a permission is from before they could be lifted.
    let inventory = list(|reply| {
        let fleet = reply["modules"][0]["grants"][4]["fleet"]
            .as_object_mut()
            .unwrap();
        let id = fleet.remove("deny_id").unwrap();
        fleet.insert("grant_id".into(), id);
    });
    let old = row(&inventory, "no-3").shared.as_ref().unwrap();
    assert_eq!(old.flaw, Some(Flaw::NotAllow));
}

#[test]
fn a_no_keeps_its_own_sentence_where_the_list_gives_one() {
    let inventory = list(|reply| {
        let older = reply["modules"][0]["grants"][4].as_object_mut().unwrap();
        older.remove("line").unwrap();
    });
    assert_eq!(
        row(&inventory, "no-2").line.as_deref(),
        Some("No Fonso may send email with Gmail to press@example.com.")
    );
    assert_eq!(row(&inventory, "no-3").line, None);
    assert!(matches!(
        row(&inventory, "no-2").holder,
        Holder::Other { .. }
    ));
}
