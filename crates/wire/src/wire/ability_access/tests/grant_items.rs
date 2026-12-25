//! A grant of several abilities in one call (`params.items`) and what
//! Browser and Computer Use's list says of it (`grant_items`), against the
//! pre-tag samples in `fixtures/ability-access-grant-items-v1-pre3` and
//! `fixtures/ability-access-pretag-b56a756c`.

use super::*;

const NOTES: &str = "@example/ability-notes";
const REMINDERS: &str = "@cortexkit/ability-reminders";
/// The abilities every sample grant names, in its order.
const ASKED: [&str; 3] = [CALENDAR, NOTES, REMINDERS];

/// A file of the grant-items samples, without the final newline the file
/// adds.
fn items_sample(name: &str) -> &'static str {
    let text = match name {
        "list" => fixture!("ability-access-grant-items-v1-pre3/list.reply.json"),
        "accepted.request" => {
            fixture!("ability-access-grant-items-v1-pre3/accepted.request.json")
        }
        "accepted" => fixture!("ability-access-grant-items-v1-pre3/accepted.reply.json"),
        "declined.request" => {
            fixture!("ability-access-grant-items-v1-pre3/declined.request.json")
        }
        "declined" => fixture!("ability-access-grant-items-v1-pre3/declined.reply.json"),
        "invalid-item.request" => {
            fixture!("ability-access-grant-items-v1-pre3/invalid-item.request.json")
        }
        "invalid-item" => fixture!("ability-access-grant-items-v1-pre3/invalid-item.reply.json"),
        "changed.request" => fixture!("ability-access-grant-items-v1-pre3/changed.request.json"),
        "changed" => fixture!("ability-access-grant-items-v1-pre3/changed.reply.json"),
        "several-changed.request" => {
            fixture!("ability-access-grant-items-v1-pre3/several-changed.request.json")
        }
        "titles-too-long" => {
            fixture!("ability-access-grant-items-v1-pre3/titles-too-long.reply.json")
        }
        "several-changed" => {
            fixture!("ability-access-grant-items-v1-pre3/several-changed.reply.json")
        }
        other => panic!("no grant-items sample {other}"),
    };
    text.strip_suffix('\n').unwrap_or(text)
}

/// The request the app makes for the items the sample `name` names, built
/// from them as the page would: each ability with its picks and digest.
fn items_request(name: &str) -> Request {
    let recorded: Value = serde_json::from_str(items_sample(name)).unwrap();
    let picks: Vec<(String, Selections, String)> = recorded["params"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["ability"].as_str().unwrap().to_owned(),
                serde_json::from_value(item["picks"].clone()).unwrap(),
                item["reach_digest"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let items: Vec<GrantItem<'_>> = picks
        .iter()
        .map(|(ability, picks, reach_digest)| GrantItem {
            ability,
            picks,
            reach_digest,
            changes: None,
        })
        .collect();
    grant_items(AGENT, &items)
}

#[test]
fn a_grant_of_several_is_byte_for_byte_the_recorded_request() {
    for name in [
        "accepted.request",
        "declined.request",
        "invalid-item.request",
        "changed.request",
        "several-changed.request",
    ] {
        let request = items_request(name);
        assert_eq!(request.op(), Op::AbilityAccessGrant, "{name}");
        assert_eq!(request.body(), items_sample(name).as_bytes(), "{name}");
    }
}

/// The list of a Browser and Computer Use that takes grants of several
/// abilities says how many, beside the abilities, which read as before; an
/// older list says nothing, which is not the same as a limit.
#[test]
fn the_list_says_how_many_abilities_one_grant_may_name() {
    let listed = listing(items_sample("list").as_bytes()).unwrap();
    assert_eq!(listed.grant_items, GrantItems::Max(16));
    assert_eq!(listed.abilities.len(), 3);
    assert_eq!(
        listed.abilities,
        super::listed(items_sample("list").as_bytes()).unwrap()
    );
    for name in ["list.granted", "list.none", "list.unavailable"] {
        let path = format!("ability-access-pretag-b56a756c/management/{name}.reply.json");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let body = std::fs::read(root.join(&path)).unwrap();
        let listed = listing(&body).unwrap();
        assert_eq!(listed.grant_items, GrantItems::Max(16), "{name}");
        // Each row reads as the older sample's same row does.
        let older = super::listed(&bytes(name)).unwrap();
        assert_eq!(listed.abilities, older, "{name}");
        assert_eq!(
            listing(&bytes(name)).unwrap().grant_items,
            GrantItems::Absent
        );
    }
    assert_eq!(
        listing_reply(Ok(items_sample("list").as_bytes().to_vec()))
            .unwrap()
            .grant_items,
        GrantItems::Max(16)
    );
}

/// Any `grant_items` but an object whose `max` is a whole number from 1 to
/// 16 is unreadable, a `null` one included; the abilities still read.
#[test]
fn a_limit_this_app_cant_read_is_unreadable_never_absent() {
    let with = |grant_items: Value| {
        let mut list: Value = serde_json::from_str(items_sample("list")).unwrap();
        list["result"]["grant_items"] = grant_items;
        listing(&serde_json::to_vec(&list).unwrap()).unwrap()
    };
    for (grant_items, said) in [
        (json!({"max": 1}), GrantItems::Max(1)),
        (json!({"max": 16}), GrantItems::Max(16)),
        (json!({"max": 4, "later": true}), GrantItems::Max(4)),
        (json!(null), GrantItems::Unreadable),
        (json!({}), GrantItems::Unreadable),
        (json!({"max": null}), GrantItems::Unreadable),
        (json!({"max": 0}), GrantItems::Unreadable),
        (json!({"max": 17}), GrantItems::Unreadable),
        (json!({"max": -1}), GrantItems::Unreadable),
        (json!({"max": 2.5}), GrantItems::Unreadable),
        (json!({"max": "16"}), GrantItems::Unreadable),
        (json!(16), GrantItems::Unreadable),
        (json!([16]), GrantItems::Unreadable),
    ] {
        let listed = with(grant_items.clone());
        assert_eq!(listed.grant_items, said, "{grant_items}");
        assert_eq!(listed.abilities.len(), 3, "{grant_items}");
    }
    // A bare list, as a paired route may give it, reads the same.
    let list: Value = serde_json::from_str(items_sample("list")).unwrap();
    let bare = serde_json::to_vec(&list["result"]).unwrap();
    assert_eq!(listing(&bare).unwrap().grant_items, GrantItems::Max(16));
}

fn refused(reason: Refusal, abilities: &[&str]) -> GrantResult {
    GrantResult::Refused {
        reason,
        abilities: abilities.iter().map(|name| (*name).to_owned()).collect(),
    }
}

/// The check's text couldn't name all four abilities, so nobody was asked.
/// A limit that isn't about the abilities, or none at all, claims no number.
#[test]
fn a_grant_too_long_for_one_check_says_how_many_fit() {
    let recorded = items_sample("titles-too-long");
    let read = |body: &str| granted_items(&ASKED, body.as_bytes());
    assert_eq!(read(recorded), refused(Refusal::TooMany(3), &[]));
    for (from, to) in [
        ("\"/items\"", "\"/picks\""),
        ("\"max\":3", "\"max\":0"),
        ("\"max\":3,", ""),
    ] {
        let other = recorded.replacen(from, to, 1);
        assert_ne!(other, recorded, "{from}");
        assert_eq!(read(&other), refused(Refusal::Invalid, &[]), "{to}");
    }
}

/// Each sample answer, read for the abilities the grant named in its order.
#[test]
fn each_recorded_answer_covers_the_whole_grant() {
    for (name, expected) in [
        ("accepted", GrantResult::Granted(vec![None; 3])),
        ("declined", refused(Refusal::Declined, &[])),
        ("invalid-item", refused(Refusal::Changed, &[REMINDERS])),
        ("changed", refused(Refusal::Changed, &[CALENDAR])),
        (
            "several-changed",
            refused(Refusal::Changed, &[CALENDAR, REMINDERS]),
        ),
    ] {
        assert_eq!(
            granted_items(&ASKED, items_sample(name).as_bytes()),
            expected,
            "{name}"
        );
    }
    // The same answers bare, as a paired route may give them.
    let accepted: Value = serde_json::from_str(items_sample("accepted")).unwrap();
    let bare = serde_json::to_vec(&accepted["result"]).unwrap();
    assert_eq!(
        granted_items(&ASKED, &bare),
        granted_items(&ASKED, items_sample("accepted").as_bytes())
    );
}

/// An answer that doesn't match the grant item for item says nothing of
/// any ability: each may or may not have been saved, and none reads as
/// saved.
#[test]
fn an_answer_that_doesnt_match_the_grant_saves_nothing_it_names() {
    let accepted: Value = serde_json::from_str(items_sample("accepted")).unwrap();
    let items = accepted["result"]["items"].as_array().unwrap().clone();
    let with = |items: Vec<Value>| json!({"result": {"items": items}}).to_string();
    let (calendar, notes, reminders) = (items[0].clone(), items[1].clone(), items[2].clone());
    for (case, body) in [
        (
            "reordered",
            with(vec![notes.clone(), calendar.clone(), reminders.clone()]),
        ),
        ("missing", with(vec![calendar.clone(), notes.clone()])),
        (
            "duplicate",
            with(vec![calendar.clone(), calendar.clone(), reminders.clone()]),
        ),
        (
            "extra",
            with(vec![
                calendar.clone(),
                notes.clone(),
                reminders.clone(),
                reminders.clone(),
            ]),
        ),
        (
            "another ability",
            with(vec![
                calendar.clone(),
                json!({"ability": "@acme/ability-other", "state": "granted"}),
                reminders.clone(),
            ]),
        ),
        (
            "both a state and a refusal",
            with(vec![
                calendar.clone(),
                json!({"ability": NOTES, "state": "granted", "refusal": {"outcome": "ability_changed"}}),
                reminders.clone(),
            ]),
        ),
        (
            "neither",
            with(vec![
                calendar.clone(),
                json!({"ability": NOTES}),
                reminders.clone(),
            ]),
        ),
        (
            "an unreadable refusal",
            with(vec![
                calendar.clone(),
                json!({"ability": NOTES, "refusal": "no"}),
                reminders,
            ]),
        ),
        (
            "no items",
            json!({"result": {"state": "granted"}}).to_string(),
        ),
        ("not JSON", "granted".to_owned()),
        (
            "a refusal naming an ability not asked for",
            json!({"outcome": "ability_changed", "detail": {"ability": "@acme/ability-other"}})
                .to_string(),
        ),
        (
            "a refusal naming no ability readably",
            json!({"outcome": "ability_changed", "detail": {"ability": 3}}).to_string(),
        ),
    ] {
        assert_eq!(
            granted_items(&ASKED, body.as_bytes()),
            GrantResult::Unreadable,
            "{case}"
        );
    }
    // The positive control: the same items in the grant's order read.
    assert_eq!(
        granted_items(&ASKED, with(items).as_bytes()),
        GrantResult::Granted(vec![None; 3])
    );
}

/// A lost answer is not a refusal; a module error can still name rows.
#[test]
fn an_error_frame_is_a_whole_refusal_but_a_lost_answer_is_not() {
    let error = || CallError::NotSent(std::io::Error::other("cut off").into());
    let alone = switch_reply(Op::AbilityAccessGrant, Err(error()));
    assert!(matches!(alone, Err(Refusal::Unknown(_))), "{alone:?}");
    assert_eq!(grant_items_reply(&ASKED, Err(error())), GrantResult::Lost);
    let declined = ErrorBody::new("operator_confirmation_declined", "declined");
    assert_eq!(
        grant_items_reply(&ASKED, Err(CallError::Module(declined))),
        refused(Refusal::Declined, &[])
    );
    let mut named = ErrorBody::new("ability_changed", "changed");
    named.detail = Some(json!({"ability": CALENDAR}));
    assert_eq!(
        grant_items_reply(&ASKED, Err(CallError::Module(named))),
        refused(Refusal::Changed, &[CALENDAR])
    );
    assert_eq!(
        grant_items_reply(&ASKED, Ok(items_sample("accepted").as_bytes().to_vec())),
        GrantResult::Granted(vec![None; 3])
    );
}

/// The sample accepted answer with each item put through `edit`, by its
/// place.
fn accepted_with(edit: impl Fn(usize, &mut Value)) -> Value {
    let mut accepted: Value = serde_json::from_str(items_sample("accepted")).unwrap();
    for (at, item) in accepted["result"]["items"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        edit(at, item);
    }
    accepted
}

/// `granted` is the only state a grant can come to: an item with any other
/// state, one this app doesn't know included, leaves the whole answer
/// unread, so not even the items that say `granted` count as saved.
#[test]
fn a_state_other_than_granted_confirms_no_item() {
    for state in [json!("none"), json!("future"), json!(null), json!(5)] {
        let answer = accepted_with(|at, item| {
            if at == 1 {
                item["state"] = state.clone();
            }
        });
        assert_eq!(
            granted_items(&ASKED, answer.to_string().as_bytes()),
            GrantResult::Unreadable,
            "{state}"
        );
    }
}

/// A refusal of the whole grant beside items, at the top or inside the
/// result, wrapped or bare, is a contradiction: neither is read.
#[test]
fn a_refusal_beside_items_confirms_no_item() {
    let accepted: Value = serde_json::from_str(items_sample("accepted")).unwrap();
    let items = accepted["result"]["items"].clone();
    for (case, body) in [
        (
            "a refusal beside the result",
            json!({"outcome": "ability_changed", "result": {"items": items}}),
        ),
        (
            "a refusal inside the result",
            json!({"result": {"outcome": "ability_changed", "items": items}}),
        ),
        (
            "a bare refusal beside items",
            json!({"outcome": "operator_confirmation_declined", "items": items}),
        ),
    ] {
        assert_eq!(
            granted_items(&ASKED, body.to_string().as_bytes()),
            GrantResult::Unreadable,
            "{case}"
        );
    }
}

#[test]
fn a_grant_requires_one_result_and_one_answer_per_item() {
    let accepted: Value = serde_json::from_str(items_sample("accepted")).unwrap();
    let mut conflicting = accepted.clone();
    conflicting["items"] = json!([]);
    let mut ambiguous = accepted.clone();
    ambiguous["result"]["items"][1]["refusal"] = Value::Null;
    for reply in [conflicting, ambiguous] {
        assert_eq!(
            granted_items(&ASKED, reply.to_string().as_bytes()),
            GrantResult::Unreadable
        );
    }
    assert_eq!(
        granted_items(&ASKED, accepted.to_string().as_bytes()),
        GrantResult::Granted(vec![None; 3])
    );
}

/// An ability answered twice leaves the answer unread, even when the grant
/// named it twice and the items follow its order.
#[test]
fn an_ability_answered_twice_confirms_no_item_even_when_asked_twice() {
    let asked = [CALENDAR, CALENDAR, REMINDERS];
    let answer = accepted_with(|at, item| {
        if at == 1 {
            item["ability"] = json!(CALENDAR);
        }
    });
    assert_eq!(
        granted_items(&asked, answer.to_string().as_bytes()),
        GrantResult::Unreadable
    );
}

#[test]
fn a_refusal_in_one_item_is_not_an_answer_to_the_grant() {
    let answer = accepted_with(|at, item| {
        if at == 1 {
            *item = json!({"ability": NOTES, "refusal": {"outcome": "ability_changed"}});
        }
    });
    assert_eq!(
        granted_items(&ASKED, answer.to_string().as_bytes()),
        GrantResult::Unreadable,
        "a refusal in one item cannot confirm the batch"
    );
}
