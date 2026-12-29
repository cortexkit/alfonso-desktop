use serde_json::{Value, json};

use super::super::recorded::{self, first, listing, machine, row};
use super::*;
use crate::panes::permissions::revoke_operation;

/// The review of the first row of `reply` for `scope`, held by "Ada".
fn reviewed(reply: &Value, scope: RemovalScope) -> Option<Review> {
    reviewed_by(reply, "Ada", scope)
}

fn reviewed_by(reply: &Value, holder: &str, scope: RemovalScope) -> Option<Review> {
    let held = recorded::held(reply);
    let names = Machines::of(held.inventory.as_ref().unwrap(), &Default::default());
    review(
        &held,
        &Removals::default(),
        &names,
        &first(&held),
        holder,
        scope,
        true,
    )
}

/// Each choice's scope, description and whether it is chosen.
fn choices(review: &Review) -> Vec<(RemovalScope, &str, &str, bool)> {
    review
        .choices
        .iter()
        .map(|c| {
            (
                c.scope,
                c.title.as_str(),
                c.description.as_str(),
                c.selected,
            )
        })
        .collect()
}

/// The recorded row with `change` made to a copy, read alone.
fn changed(change: impl FnOnce(&mut Value)) -> Value {
    let mut row = row("applied");
    change(&mut row);
    listing(vec![row], "v")
}

const ALL: RemovalScope = RemovalScope::AllComputers;
const HERE: RemovalScope = RemovalScope::ThisComputer;

#[test]
fn one_target_names_that_computer_and_the_exact_actions_that_end() {
    let cases: Value = serde_json::from_slice(include_bytes!(
        "../../../../../../fixtures/permissions-github-links-v1-pretag/cases.json"
    ))
    .unwrap();
    let mut grants = cases[0]["reply"]["result"]["grants"]
        .as_array()
        .unwrap()
        .clone();
    // The provider lists machine ids. Approvals supplies the current
    // computer's name and state before the app can review the scope.
    grants[0]["fleet"]["computers"] = json!([{"machine_id":machine("a"),"name":"Studio","name_source":"paired","state":"applied","this_computer":true}]);
    grants[0]["fleet"]["revoke_all"] = true.into();
    let read = |grants: &[Value]| {
        reviewed(&json!({"version":"v","modules":[{"module":"claustrum","status":"ok","grants":grants}]}),ALL).unwrap()
    };
    let first = read(&grants);
    assert!(first.choices.is_empty());
    assert_eq!(first.confirm.as_deref(), Some("Revoke on Studio"));
    assert_eq!(first.operation().unwrap().choice, "all_computers");
    assert!(
        first
            .title
            .contains("example-one-alfonso in example-org/alpha")
    );
    let rows = &first.linked.as_ref().unwrap().rows;
    for action in &grants[1..] {
        let scope = action["scope_label"].as_str().unwrap();
        assert!(
            rows.also_ends
                .iter()
                .any(|(name, shown)| name == scope || shown.as_deref() == Some(scope))
        );
    }
    grants[1]["id"] = "a replacement".into();
    let next = read(&grants);
    assert_eq!(first.linked, next.linked);
    assert_ne!(first, next);
}

/// A made-up permission, because neither provider list serves a removal note yet.
fn with_note(note: Option<Value>, scope: RemovalScope) -> Review {
    let mut row = json!({
        "module":"plexus", "id":"team-rules-example", "subject_label":"Change messages and results",
        "holder":{"kind":"agent", "agent_id":"ada"}, "scope_label":"Change your messages and results",
        "fleet":{
            "grant_id":"000000000000000000000000000000a0", "record_digest":"a".repeat(64),
            "row_key":"team-rules-example", "revoke_all":true,
            "computers":[
                {"machine_id":machine("a"), "state":"applied", "this_computer":true},
                {"machine_id":machine("b"), "state":"applied"}
            ]
        }
    });
    if let Some(note) = note {
        row["removal_note"] = note;
    }
    reviewed(&listing(vec![row], "made-up note"), scope).unwrap()
}

#[test]
fn permissions_removal_note_is_a_separate_paragraph_for_either_scope() {
    let note = "From now on, your Fonsos see your messages and results without it.";
    for scope in [HERE, ALL] {
        let review = with_note(Some(json!(note)), scope);
        assert_eq!(review.removal_note.as_deref(), Some(note));
        assert_eq!(review.body, with_note(None, scope).body);
        assert_ne!(
            review,
            with_note(Some(json!("A different consequence.")), scope)
        );
    }
}

#[test]
fn permissions_without_a_readable_removal_note_keep_the_same_question() {
    let without_note = with_note(None, HERE);
    assert_eq!(without_note.removal_note, None);
    for note in [Value::Null, json!(5), json!(""), json!(" \n\u{2066} ")] {
        assert_eq!(with_note(Some(note), HERE), without_note);
    }
}

#[test]
fn permissions_removal_note_omits_invisible_text_and_stops_at_200_characters() {
    let visible = "é".repeat(200);
    let long = format!("\u{2066}{}\u{200b}\n{}extra", "é".repeat(199), "é");
    let review = with_note(Some(json!(long)), HERE);
    assert_eq!(review.removal_note.as_deref(), Some(visible.as_str()));
}

#[test]
fn the_review_names_the_holder_the_permission_its_scope_and_each_computer() {
    let (a, b) = (machine("a"), machine("b"));
    let everywhere = reviewed(&recorded::reply("applied"), ALL).unwrap();
    assert_eq!(everywhere.header, "Permissions");
    assert_eq!(everywhere.title, "Revoke this permission?");
    assert_eq!(
        everywhere.body,
        [
            "For: Ada",
            "Permission: Hire helpers",
            "Scope: Hire helpers without asking again",
        ]
    );
    let here_line = "My Computer. Juniper keeps this permission.";
    let all_line = "My Computer and Juniper.";
    assert_eq!(
        choices(&everywhere),
        [
            (HERE, "On this computer", here_line, false),
            (ALL, "On all computers", all_line, true),
        ]
    );
    assert_eq!(
        everywhere.warning,
        Some(
            "An offline computer may still have access until it reconnects. The removal never expires."
        )
    );
    assert_eq!(everywhere.footer, None, "nobody is asked on this computer");
    assert_eq!(everywhere.cancel, "Cancel");
    assert_eq!(
        everywhere.confirm.as_deref(),
        Some("Revoke on all computers")
    );
    assert_eq!(everywhere.frozen, BTreeSet::from([a.clone(), b.clone()]));

    let here = reviewed(&recorded::reply("applied"), HERE).unwrap();
    assert_eq!(here.warning, None);
    assert_eq!(here.confirm.as_deref(), Some("Revoke on My Computer"));
    assert_eq!(here.frozen, BTreeSet::from([a]));
    assert!(here.choices[0].selected && !here.choices[1].selected);
    assert_ne!(here, everywhere, "another review page");

    assert_eq!(INVALIDATED, "This permission changed. Review it again.");
    assert_eq!(CLOSE, "Close");
}

#[test]
fn the_body_lines_keep_the_rows_words_and_drop_only_blank_ones() {
    let body = |reply: &Value, holder: &str| reviewed_by(reply, holder, ALL).unwrap().body;
    assert_eq!(
        body(
            &changed(|row| {
                row["subject_label"] = "https://github.com/orchard/website".into();
                row["scope_label"] = "https://example.com/hooks may post".into();
            }),
            "Ada"
        ),
        [
            "For: Ada",
            "Permission: github.com/orchard/website",
            "Scope: https://example.com/hooks may post",
        ]
    );
    assert_eq!(
        body(
            &changed(|row| {
                row["scope_label"] = "clio-example[bot] can hire helpers".into();
            }),
            " "
        ),
        [
            "For: Unknown holder",
            "Permission: Hire helpers",
            "Scope: clio-example[bot] can hire helpers",
        ]
    );
    assert_eq!(
        body(&changed(|row| row["subject_label"] = "".into()), "Ada"),
        ["For: Ada", "Scope: Hire helpers without asking again"]
    );
    assert_eq!(
        body(&changed(|row| row["scope_label"] = "  ".into()), ""),
        ["For: Unknown holder", "Permission: Hire helpers"]
    );
    let long = "a very long permission subject ".repeat(40);
    assert_eq!(
        body(
            &changed(|row| row["subject_label"] = long.trim().into()),
            "Ada"
        )[1],
        format!("Permission: {}", long.trim())
    );

    // Neither line: the row is incomplete, and nothing can be sent.
    let incomplete = reviewed(
        &changed(|row| {
            row["subject_label"] = "".into();
            row["scope_label"] = "".into();
        }),
        ALL,
    )
    .unwrap();
    assert_eq!(
        incomplete.body,
        [
            "For: Ada",
            "This permission couldn\u{2019}t be read completely."
        ]
    );
    assert!(incomplete.choices.is_empty() && incomplete.confirm.is_none());
    assert_eq!(incomplete.operation(), None);
}

/// A row sent to computers sharing the recorded computers' names.
fn namesakes() -> Value {
    let mut row = recorded::neighbour();
    row["fleet"]["computers"] = json!([
        {"machine_id": "1111111111111111", "name": "My Computer", "name_source": "paired",
         "state": "applied"},
        {"machine_id": "2222222222222222", "name": "Juniper", "name_source": "paired",
         "state": "applied"},
    ]);
    row
}

#[test]
fn a_computer_whose_name_cant_stand_alone_is_named_by_its_label_once() {
    let (a, b) = (machine("a"), machine("b"));
    let clashing = listing(vec![row("applied"), namesakes()], "v");
    let here = reviewed(&clashing, HERE).unwrap();
    let here_line = format!("My Computer \u{b7} {a}. Juniper \u{b7} {b} keeps this permission.");
    let all_line = format!("My Computer \u{b7} {a} and Juniper \u{b7} {b}.");
    assert_eq!(
        choices(&here),
        [
            (HERE, "On this computer", here_line.as_str(), true),
            (ALL, "On all computers", all_line.as_str(), false),
        ]
    );
    assert_eq!(here.confirm.as_deref(), Some("Revoke on this computer"));

    let unknown = changed(|row| row["fleet"]["computers"][0]["name_source"] = "unknown".into());
    let here = reviewed(&unknown, HERE).unwrap();
    assert_eq!(here.confirm.as_deref(), Some("Revoke on this computer"));
    assert!(
        here.choices[0]
            .description
            .starts_with(&format!("Unknown computer \u{b7} {a}."))
    );
}

#[test]
fn this_computer_alone_names_only_the_computers_that_keep_it_applied() {
    for name in ["removed", "superseded", "refused", "status-unavailable"] {
        let here = reviewed(&recorded::reply(name), HERE).unwrap();
        assert_eq!(here.choices[0].description, "My Computer.", "{name}");
    }
}

#[test]
fn after_a_local_removal_only_every_computer_remains() {
    let kept = recorded::reply("kept-local-removal");
    assert_eq!(reviewed(&kept, HERE), None);
    let everywhere = reviewed(&kept, ALL).unwrap();
    let line = "Juniper. Access was already removed on My Computer.";
    assert_eq!(
        choices(&everywhere),
        [(ALL, "On all computers", line, true)]
    );
}

#[test]
fn no_review_opens_where_revoke_is_not_offered() {
    for name in [
        "kept-removal-in-progress",
        "kept-awaiting-removal-record",
        "removal-applied",
    ] {
        for scope in [ALL, HERE] {
            assert_eq!(reviewed(&recorded::reply(name), scope), None, "{name}");
        }
    }
    // One computer only: there is no other to keep it.
    assert_eq!(reviewed(&recorded::reply("queued"), HERE), None);
    assert!(reviewed(&recorded::reply("queued"), ALL).is_some());
}

#[test]
fn sixty_four_computers_are_each_named_in_the_review() {
    let computers: Vec<Value> = (1..=64)
        .map(|n| {
            json!({"machine_id": format!("c0ffee00c0ffee00c0ff{n:012x}"),
                   "name": format!("Computer {n}"), "name_source": "paired",
                   "state": "applied", "this_computer": n == 1})
        })
        .collect();
    let many = changed(|row| row["fleet"]["computers"] = Value::Array(computers));
    let here = reviewed(&many, HERE).unwrap();
    assert!(
        here.choices[0]
            .description
            .ends_with("Computer 63 keeps this permission. Computer 64 keeps this permission.")
    );
    assert!(here.choices[1].description.ends_with(" and Computer 64."));
    assert_eq!(here.choices[1].description.matches(" and ").count(), 63);
    assert_eq!(reviewed(&many, ALL).unwrap().frozen.len(), 64);
}

#[test]
fn the_red_button_names_the_exact_permission_and_computers_to_the_gate() {
    let everywhere = reviewed(&recorded::reply("applied"), ALL).unwrap();
    let operation = everywhere.operation().unwrap();
    assert_eq!(operation.kind, "permissions.revoke");
    assert_eq!(
        operation.target,
        concat!(
            "6:plexus",
            "12:provider-row",
            "32:00000000000000000000000000000002",
            "64:e52972b1e32512dee2762015727bed85737863b01f1f50a54f2fb7a03c321963",
            "29:computer|connection:example|*",
            "32:0000000000000000000000000000000a",
            "32:0000000000000000000000000000000b",
        )
    );
    assert_eq!(operation.choice, "all_computers");
    let here = reviewed(&recorded::reply("applied"), HERE)
        .unwrap()
        .operation()
        .unwrap();
    assert_eq!(here.choice, "this_computer");
    assert!(
        here.target
            .ends_with("29:computer|connection:example|*32:0000000000000000000000000000000a")
    );

    // The single-target revoke keeps its own operation.
    let grant = recorded::first(&recorded::held(&recorded::reply("applied")));
    assert_eq!(revoke_operation(&grant).target, "plexus/provider-row");
}

#[test]
fn values_that_would_join_alike_frame_to_different_targets() {
    let identity = |module: &str, id: &str, row_key: &str| Identity {
        module: module.into(),
        id: id.into(),
        grant_id: "g".into(),
        record_digest: "d".into(),
        row_key: row_key.into(),
        occurrence: 0,
    };
    let set = |ids: &[&str]| {
        ids.iter()
            .map(|id| (*id).to_owned())
            .collect::<BTreeSet<_>>()
    };
    let target = |identity: &Identity, frozen: &BTreeSet<String>| {
        shared_revoke_operation(identity, frozen, ALL).target
    };
    let one = set(&["m1"]);
    // Slashes that would join "a/b" + "c" and "a" + "b/c" alike.
    assert_ne!(
        target(&identity("a/b", "c", "k"), &one),
        target(&identity("a", "b/c", "k"), &one)
    );
    assert_ne!(
        target(&identity("plexus", "row", "k/m1"), &set(&[])),
        target(&identity("plexus", "row", "k"), &set(&["m1"]))
    );
    // Machine sets that would run together alike.
    let same = identity("plexus", "row", "k");
    assert_ne!(
        target(&same, &set(&["ab", "c"])),
        target(&same, &set(&["a", "bc"]))
    );
    assert_ne!(
        target(&same, &set(&["m1"])),
        target(&same, &set(&["m1", "m2"]))
    );
    // Sorted, whatever order the set was built in, and framed by bytes.
    assert_eq!(
        target(&same, &set(&["m2", "m1"])),
        target(&same, &set(&["m1", "m2"]))
    );
    assert!(target(&identity("é", "row", "k"), &one).starts_with("2:é3:row"));
}

/// A permission that also covers signing in with a saved login is named on its
/// row and in the question before it is revoked by the words the vault's list
/// has for it, as one that only fills the login in is. The row is made up: no
/// sample of such a list exists yet.
#[test]
fn a_permission_to_sign_in_keeps_the_lists_words_when_it_is_revoked() {
    for (words, shown) in [
        (
            "sign in to https://login.example.test with example-login",
            "Sign in to https://login.example.test with example-login",
        ),
        (
            "use example-login on https://login.example.test",
            "Use example-login on https://login.example.test",
        ),
    ] {
        let reply = changed(|row| {
            row["scope"] = "site_login".into();
            row["subject_label"] = "example-login".into();
            row["scope_label"] = words.into();
        });
        let grant = first(&recorded::held(&reply));
        assert_eq!(super::super::about::covers(&grant), shown);
        assert_eq!(
            reviewed(&reply, ALL).unwrap().body,
            [
                "For: Ada".to_owned(),
                "Permission: example-login".to_owned(),
                format!("Scope: {shown}"),
            ]
        );
    }
}
