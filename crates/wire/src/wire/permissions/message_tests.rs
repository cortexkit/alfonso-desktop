//! What a pending removal waits for, in the service's own words: when they
//! are used, and how long the page keeps them.

use serde_json::{Value, json};

use super::recorded::recording;
use super::*;

const WORDS: &str = "The rule is removed. Apple Mail may still finish an email or draft that was \
                     already handed to it.";

/// The reply to the scoped removal `sent` of one row, with `outcome` and
/// `message`.
fn results(sent: &Value, outcome: &str, message: &Value) -> Result<Vec<u8>, CallError> {
    let target = &sent["targets"][0];
    let reply = json!({"results": [{
        "module": target["module"],
        "id": target["id"],
        "row_key": target["row_key"],
        "outcome": outcome,
        "message": message,
    }]});
    Ok(serde_json::to_vec(&json!({ "result": reply })).unwrap())
}

/// The one shared row of the recorded list `name`.
fn shared(name: &str) -> (Inventory, Grant) {
    let read = inventory(&recording(name)["reply"]).unwrap().0;
    let InventoryRead::Full(list) = read else {
        panic!("{name} is a whole list")
    };
    let row = list.grants[0].clone();
    (list, row)
}

/// The words are taken from a `pending` outcome, of a single revoke and of a
/// shared one alike, and from a single revoke that did more than end its one
/// grant, only when they are one line of 1 to 200 characters. Nothing else
/// about the outcome changes with them.
#[test]
fn only_some_outcomes_bring_words_and_only_ones_that_can_be_shown() {
    let (_, row) = shared("applied");
    let identity = row.identity().unwrap();
    let sent = scoped_revoke_params(&identity, RemovalScope::AllComputers);
    let both = |outcome: &str, message: Value| {
        let single = json!({"outcome": outcome, "message": message});
        let single = serde_json::to_vec(&json!({ "result": single })).unwrap();
        (
            revoke_outcome(Ok(single)),
            scoped_revoke_outcome(results(&sent, outcome, &message), &sent),
        )
    };
    let said = Some(WORDS.to_owned());
    assert_eq!(
        both("pending", json!(format!(" {WORDS}\n"))),
        (Revoke::Pending(said.clone()), Scoped::Accepted(said))
    );
    for unusable in [
        json!(null),
        json!(7),
        json!("  "),
        json!("The rule is removed.\nReally."),
        json!("x".repeat(201)),
    ] {
        assert_eq!(
            both("pending", unusable.clone()),
            (Revoke::Pending(None), Scoped::Accepted(None)),
            "{unusable}"
        );
        for (outcome, plain) in [("revoked", Revoke::Revoked), ("stopping", Revoke::Stopping)] {
            assert_eq!(both(outcome, unusable.clone()).0, plain, "{unusable}");
        }
    }
    for (outcome, revoke) in [
        ("revoked", Revoke::RevokedSaying(WORDS.into())),
        ("stopping", Revoke::RevokedSaying(WORDS.into())),
        ("already_gone", Revoke::AlreadyGone),
    ] {
        assert_eq!(
            both(outcome, json!(WORDS)),
            (revoke, Scoped::Accepted(None)),
            "{outcome}"
        );
    }
    assert_eq!(
        both("module_unreachable", json!(WORDS)),
        (Revoke::Unknown, Scoped::Unknown)
    );
}

/// A single revoke's words are kept with its notice, for one notice per
/// row, until a list read after it no longer has the row waiting. A later
/// answer without words takes none away.
#[test]
fn a_single_revokes_words_last_until_the_row_no_longer_waits() {
    let list: Value = serde_json::from_str(fixture!(
        "permissions-v1/served-list-all-revoke-pending.json"
    ))
    .unwrap();
    let read = |waiting: bool| {
        let mut reply = list["reply"].clone();
        reply["version"] = json!(format!("waiting: {waiting}"));
        let row = &mut reply["modules"][0]["grants"][0];
        if !waiting {
            row.as_object_mut().unwrap().remove("revoke_pending");
        }
        inventory(&reply)
    };
    let mut held = Permissions::default();
    held.apply_read(read(false));
    let grant = held.inventory.as_ref().unwrap().grants[0].clone();
    held.revoked(&grant, Revoke::Pending(Some(WORDS.into())), None);
    held.revoked(&grant, Revoke::Pending(None), None);
    let words = |held: &Permissions| -> Vec<Option<String>> {
        let saved = held.saved.iter();
        saved.map(|saved| saved.message.clone()).collect()
    };
    assert_eq!(words(&held), [Some(WORDS.to_owned())]);
    held.apply_read(read(true));
    held.apply_read(Err("no answer".into()));
    assert_eq!(words(&held), [Some(WORDS.to_owned())]);
    held.apply_read(read(false));
    assert!(held.saved.is_empty());
}

/// A shared removal's words are kept while the list has the removal
/// unfinished on some computer, or says nothing reliable of it, and go once
/// it is complete, was kept on this computer alone, or left the list. Only
/// a whole list from a read begun after the answer counts.
#[test]
fn a_shared_removals_words_last_while_the_list_has_it_unfinished() {
    let (applied, row) = shared("applied");
    let mut damaged = shared("kept-pending-local-desktop").0;
    let flawed = damaged.grants[0].shared.as_mut().unwrap();
    (flawed.removal, flawed.flaw) = (None, Some(Flaw::Damaged));
    let mut gone = applied.clone();
    gone.grants.clear();
    for (what, next, stays) in [
        ("unfinished", shared("kept-pending-local-desktop").0, true),
        (
            "not recorded yet",
            shared("kept-awaiting-removal-record").0,
            true,
        ),
        ("not readable", damaged, true),
        ("complete", shared("kept-complete-local-desktop").0, false),
        ("kept here alone", shared("kept-local-removal").0, false),
        ("no removal", applied.clone(), false),
        ("left the list", gone, false),
    ] {
        let mut held = Permissions::default();
        held.apply_read(Ok((InventoryRead::Full(applied.clone()), vec![])));
        held.begin_read();
        held.shared_removal_said(&row, WORDS.into());
        held.read_whole_next();
        held.apply_read(Ok((InventoryRead::Full(applied.clone()), vec![])));
        assert_eq!(held.saved.len(), 1, "{what}: an earlier read ended it");
        held.begin_read();
        held.apply_read(Ok((InventoryRead::Full(next), vec![])));
        assert_eq!(held.saved.len(), usize::from(stays), "{what}");
    }
}

/// The words belong to the grant they came for: another shared grant listed
/// under the same id, still waiting, keeps none of them.
#[test]
fn another_grant_under_the_same_id_does_not_keep_the_words() {
    let (_, row) = shared("applied");
    let mut held = Permissions::default();
    held.shared_removal_said(&row, WORDS.into());
    let mut other = shared("kept-pending-local-desktop").0;
    other.grants[0].shared.as_mut().unwrap().grant_id = "another".into();
    held.begin_read();
    held.apply_read(Ok((InventoryRead::Full(other), vec![])));
    assert!(held.saved.is_empty());
}
