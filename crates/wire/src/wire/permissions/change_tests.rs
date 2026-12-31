//! The kinds of change always allowed in one place, as Browser and Computer
//! Use lists and removes them in `fixtures/ability-changes-v1-1223d-pretag`
//! and Approvals passes that on.

use serde_json::{Value, json};

use super::*;

fn recorded(case: &str) -> Value {
    let all: Vec<Value> =
        serde_json::from_str(fixture!("ability-changes-v1-1223d-pretag/permissions.json")).unwrap();
    all.into_iter()
        .find(|sample| sample["case"] == case)
        .unwrap_or_else(|| panic!("no sample {case}"))["reply"]
        .clone()
}

/// The recorded list `case` as Approvals lists it among its modules'.
fn passed_on(case: &str) -> Value {
    let mut entry = recorded(case);
    entry["module"] = json!("cerebellum");
    entry["status"] = json!("ok");
    json!({"modules": [entry], "version": case})
}

fn whole(reply: &Value) -> Inventory {
    match inventory(reply).unwrap() {
        (InventoryRead::Full(list), unreadable) => {
            assert!(unreadable.is_empty(), "{unreadable:?}");
            list
        }
        other => panic!("not a whole list: {other:?}"),
    }
}

fn answered(body: &Value) -> Revoke {
    revoke_outcome(Ok(serde_json::to_vec(&json!({ "result": body })).unwrap()))
}

#[test]
fn a_standing_change_names_its_kind_and_its_place() {
    let list = whole(&passed_on("a standing rule"));
    let [grant] = &list.grants[..] else {
        panic!("one row: {:?}", list.grants)
    };
    assert_eq!(grant.scope_kind, Some(ScopeKind::AbilityChange));
    assert_eq!(
        (grant.subject.as_str(), grant.scope.as_str()),
        (
            "Edit events",
            "The calendar \u{201c}A calendar\u{201d} (An account)"
        )
    );
    assert!(grant.ordinary() && !list.incomplete);
}

/// A module that left permissions out says so on its own entry, or beside its
/// rows as last read. Any value but `false` counts, as it does for Approvals.
#[test]
fn a_list_with_permissions_left_out_says_so() {
    let left_out = passed_on("the rules can't be read");
    assert!(whole(&left_out).incomplete);
    let mut odd = left_out.clone();
    odd["modules"][0]["incomplete"] = json!("some");
    assert!(whole(&odd).incomplete);
    odd["modules"][0]["incomplete"] = json!(false);
    assert!(!whole(&odd).incomplete);
    let away = json!({"modules": [{
        "module": "cerebellum",
        "status": "unreachable",
        "last_read": {"read_at_ms": 10, "grants": [], "incomplete": true},
    }], "version": "away"});
    assert!(whole(&away).incomplete);

    // The page is drawn again when only that changes.
    let mut held = Permissions::default();
    held.apply_read(inventory(&odd));
    let mut again = left_out;
    again["version"] = json!("later");
    assert!(held.apply_read(inventory(&again)));
    assert!(held.inventory.as_ref().unwrap().incomplete);
}

/// Approvals says that permissions were left out only to an app that asks.
#[test]
fn the_list_asks_whether_permissions_were_left_out() {
    assert_eq!(
        list_params_with_features(None)["clientFeatures"],
        json!([
            "email-scope",
            "email-scope-replies",
            "last-read-permissions",
            "incomplete-permissions",
            "permissions-catalog-state",
            "permissions-went-back"
        ])
    );
}

#[test]
fn a_removal_says_what_it_did_in_the_services_words() {
    assert_eq!(answered(&recorded("a rule is removed")), Revoke::Revoked);
    let said = recorded("a removal turns all changes off");
    let words = said["message"].as_str().unwrap();
    let outcome = answered(&said);
    assert_eq!(outcome, Revoke::RevokedSaying(words.into()));
    assert_eq!(outcome.words(), words);
    let mut long = said.clone();
    long["message"] = json!("x".repeat(201));
    assert_eq!(answered(&long), Revoke::Revoked, "too long to show");
    assert_eq!(answered(&long).words(), "Revoked.");

    // Approvals gives its holder's unconfirmed save as its own `pending`.
    let mut waits = recorded("a removal while a change it covers is running");
    waits["outcome"] = json!("pending");
    let words = waits["message"].as_str().unwrap().to_owned();
    assert_eq!(answered(&waits), Revoke::Pending(Some(words)));

    let refused = json!({"outcome": "refused", "code": "permissions_unavailable"});
    assert_eq!(
        answered(&refused).words(),
        "Nothing was changed. Permissions aren\u{2019}t available right now."
    );
}

/// What a finished removal said outlasts its row, and the reads after it,
/// until the person leaves the page or sends the next removal.
#[test]
fn a_finished_removals_words_stay_until_the_page_is_left() {
    let with = passed_on("a standing rule");
    let without = json!({
        "modules": [{"module": "cerebellum", "status": "ok", "grants": []}],
        "version": "after",
    });
    let removed = || {
        let mut held = Permissions::default();
        held.apply_read(inventory(&with));
        let grant = held.inventory.as_ref().unwrap().grants[0].clone();
        held.revoked(&grant, Revoke::RevokedSaying("All off.".into()), None);
        held.apply_read(inventory(&without));
        held.apply_read(inventory(&without));
        assert_eq!(held.saved.len(), 1);
        assert_eq!(held.saved[0].message.as_deref(), Some("All off."));
        (held, grant)
    };
    let (mut held, _) = removed();
    assert!(held.left() && held.saved.is_empty());
    assert!(!held.left(), "nothing more to forget");
    let (mut held, grant) = removed();
    held.revoked(&grant, Revoke::Sending, None);
    assert!(held.saved.is_empty());
}

/// Once a row goes, the ones below it move up, and for a second a press on one
/// of them counts for nothing. The rows above it stand where they stood, and one
/// that took another's place has moved nowhere.
#[test]
fn rows_that_just_moved_up_take_no_press() {
    let row = |id: &str| {
        let mut row = recorded("a standing rule")["grants"][0].clone();
        row["id"] = json!(id);
        row
    };
    let mut held = Permissions::default();
    let mut moved = |ids: &[&str]| -> String {
        let grants: Vec<Value> = ids.iter().map(|id| row(id)).collect();
        let reply = json!({
            "modules": [{"module": "cerebellum", "status": "ok", "grants": grants}],
            "version": ids.join(" "),
        });
        held.apply_read(Ok(inventory(&reply).unwrap()));
        let now = Instant::now();
        let rows: Vec<Grant> = held.inventory.as_ref().unwrap().shown().cloned().collect();
        assert!(
            rows.iter()
                .all(|row| !held.just_moved_up(row, now + MOVED_UP))
        );
        rows.iter()
            .filter(|row| held.just_moved_up(row, now))
            .map(|row| row.id.as_str())
            .collect()
    };
    assert_eq!(moved(&["a", "b"]), "", "the first list");
    assert_eq!(moved(&["a", "b", "c", "d"]), "", "two rows more");
    assert_eq!(moved(&["a", "c", "d"]), "cd", "b went");
}
