//! The kinds of change always allowed in one place, on the page, from the
//! lists and removals recorded in `fixtures/ability-changes-v1-1223d-pretag`
//! as Approvals passes them on.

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

fn list(held: &mut Permissions, entry: Value) -> List {
    let mut entry = entry;
    entry["module"] = json!("cerebellum");
    entry["status"] = json!("ok");
    let version = entry.to_string();
    let read = permissions::inventory(&json!({"modules": [entry], "version": version}));
    held.apply_read(read);
    list_of(held, None)
}

#[test]
fn a_standing_change_shows_its_kind_over_its_place() {
    let page = list(&mut Permissions::default(), recorded("a standing rule"));
    let row = &page.given[0].rows[0];
    assert_eq!(row.subject, "Edit events");
    assert_eq!(
        row.scope,
        "The calendar \u{201c}A calendar\u{201d} (An account)"
    );
    assert!(row.revoke.is_some() && page.missing.is_empty());
}

/// With nothing else listed, the page doesn't say that there are none.
#[test]
fn permissions_left_out_are_said_over_the_rows() {
    let words = "Some permissions couldn\u{2019}t be read. They don\u{2019}t count until they can.";
    let mut held = Permissions::default();
    let page = list(&mut held, recorded("the rules can't be read"));
    assert_eq!(page.missing, [words]);
    assert!(page.empty.is_none() && page.given.is_empty());
    let mut rows = recorded("a standing rule");
    rows["incomplete"] = json!(true);
    let page = list(&mut held, rows);
    assert_eq!((page.missing.len(), page.given.len()), (1, 1));
    let page = list(&mut held, json!({"grants": []}));
    assert!(page.missing.is_empty() && page.empty.is_some());
}

/// What the removal says stands on its row in place of "Revoked.", and over
/// the list once the row is gone: once, whichever place it is in.
#[test]
fn a_removals_own_words_stand_in_place_of_ours() {
    let mut held = Permissions::default();
    let page = list(&mut held, recorded("a standing rule"));
    let grant = page.given[0].rows[0].revoke.as_ref().unwrap().grant.clone();
    let answer = json!({"result": recorded("a removal turns all changes off")});
    let words = answer["result"]["message"].as_str().unwrap().to_owned();
    let outcome = permissions::revoke_outcome(Ok(answer.to_string().into_bytes()));
    held.revoked(&grant, outcome, None);
    let page = list_of(&held, None);
    assert_eq!(page.given[0].rows[0].status.as_ref(), Some(&words));
    assert!(page.given[0].rows[0].revoke.is_none() && page.saved.is_empty());
    let page = list(&mut held, json!({"grants": []}));
    assert_eq!(page.saved, [words]);
}
