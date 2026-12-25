//! What Browser and Computer Use says where a Fonso may also be let make
//! changes, in `fixtures/ability-changes-v1-1223d-pretag`.

use super::*;

const REMINDERS: &str = "@cortexkit/ability-reminders";

fn recorded(file: &str, case: &str) -> Value {
    let all: Vec<Value> = serde_json::from_str(file).unwrap();
    all.into_iter()
        .find(|sample| sample["case"] == case)
        .unwrap_or_else(|| panic!("no sample {case}"))
}

fn list_of(case: &str) -> Listing {
    let sample = recorded(
        fixture!("ability-changes-v1-1223d-pretag/settings-list.json"),
        case,
    );
    listing(&serde_json::to_vec(&sample["reply"]).unwrap()).unwrap()
}

fn answer(case: &str) -> Vec<u8> {
    let sample = recorded(
        fixture!("ability-changes-v1-1223d-pretag/settings-save.json"),
        case,
    );
    serde_json::to_vec(&sample["reply"]).unwrap()
}

/// Whether changes can be allowed is read from `changes` alone: a computer
/// that can't keep the permission lists the change operations all the same.
#[test]
fn each_recorded_list_says_whether_changes_can_be_allowed() {
    for (case, changes) in [
        ("unsupported", [None, None, None]),
        (
            "supported without a grant",
            [Some(false), Some(false), Some(false)],
        ),
        ("reading only", [Some(false), Some(false), Some(false)]),
        ("changes on", [Some(true), Some(false), Some(false)]),
    ] {
        let listed = list_of(case);
        let said: Vec<_> = listed.abilities.iter().map(|row| row.changes).collect();
        assert_eq!(said, changes, "{case}");
        assert_eq!(listed.grant_items, GrantItems::Max(16));
    }
}

/// Anything but true or false counts as nothing said, and costs neither the
/// row nor the rest of the list.
#[test]
fn a_row_saying_something_else_of_changes_offers_none() {
    for said in [json!(null), json!("yes"), json!(1), json!({})] {
        let mut list: Value = serde_json::from_slice(&bytes("list.granted")).unwrap();
        list["result"]["abilities"][0]["changes"] = said.clone();
        let list = listed(&serde_json::to_vec(&list).unwrap()).unwrap();
        assert_eq!(list.len(), 3, "{said}");
        assert_eq!(list[0].changes, None, "{said}");
        assert_eq!(list[0].state, State::Granted, "{said}");
    }
}

#[test]
fn each_recorded_save_says_what_holds_now() {
    let op = Op::AbilityAccessGrant;
    for (case, changes) in [
        ("only turns changes on", true),
        ("only turns changes off", false),
        ("the access is saved but changes stay off", false),
    ] {
        assert_eq!(
            switch_answer(op, Ok(answer(case))),
            Ok(Switched::Granted { changes }),
            "{case}"
        );
        assert_eq!(switched(op, &answer(case)), Ok(State::Granted), "{case}");
    }
    assert_eq!(
        granted_items(&[CALENDAR, REMINDERS], &answer("a mixed batch")),
        GrantResult::Granted(vec![Some(true), Some(false)])
    );
    assert_eq!(
        switch_answer(op, Ok(answer("an older client saves while changes are on"))),
        Err(Refusal::ChangesRequired)
    );
    // In a grant of several, the refusal names the ability.
    let named = json!({
        "outcome": "ability_changes_required",
        "detail": {"ability": REMINDERS},
    });
    assert_eq!(
        granted_items(&[CALENDAR, REMINDERS], named.to_string().as_bytes()),
        GrantResult::Refused {
            reason: Refusal::ChangesRequired,
            abilities: vec![REMINDERS.to_owned()],
        }
    );
}
