//! Cards on which Service Connections asks the person to keep what Fonsos may
//! already do with plugins. They are made here from the permissions it records
//! for signing, one of each kind it may ask about.

use serde_json::json;

use super::bundle_tests::{offers, recorded, rendering};
use super::*;
use crate::permission_sign::samples::{plugins, rules};
use crate::permission_words::project;

/// One card for a plugin that is on, a tool and an address, each used without
/// asking.
fn three() -> Value {
    let mut outer = recorded();
    outer["requesterLabel"] = json!("reserved:plexus");
    outer["requesterName"] = json!("Service Connections");
    let records = [
        plugins::recorded("prepare"),
        rules::recorded("prepare-tool"),
        rules::recorded("prepare-email"),
    ];
    // A record to sign also says how to sign it and in which words, which a
    // card's record doesn't carry.
    let on_a_card = |one: &Value| {
        let record = &one["reply"]["result"]["records"][0];
        ["card", "payload_b64url", "record_b64url"]
            .into_iter()
            .map(|member| (member.to_owned(), record[member].clone()))
            .collect::<Value>()
    };
    outer["grant"][RECORDS] = records.iter().map(on_a_card).collect();
    for index in 0..records.len() {
        let id = format!("{:032x}", index + 1);
        edit_listed_fixture(&mut outer, index, |payload, _, record| {
            payload["decision"] = json!("keep_existing");
            payload["grant_id"] = json!(id);
            record["id"] = json!(id);
        });
    }
    outer
}

/// [`edit`] for this card. It is served without anybody's name then, as a
/// computer has one name on the whole card or none.
fn edit(outer: &mut Value, index: usize, change: impl FnOnce(&mut Value, &mut Value)) {
    super::bundle_tests::edit(outer, index, change);
    for entry in outer["grant"][RECORDS].as_array_mut().unwrap() {
        entry["card"] = rendering(entry).expect("a record that can be read");
    }
}

/// Record `index` of the card, on a card of its own.
fn alone(index: usize) -> Value {
    let mut outer = three();
    outer["grant"] = outer["grant"][RECORDS][index].take();
    outer
}

#[test]
fn a_card_to_keep_what_fonsos_do_with_plugins_is_answered_here() {
    let outer = three();
    assert_eq!(offers(&outer), "both");
    let review = GrantReview::decode(&outer).unwrap();
    assert!(review.is_bundle() && review.in_answer_scope());
    let view = project(Some(&review), &chrono::Utc).unwrap();
    assert_eq!(view.title, "Keep these permissions?");
    assert_eq!(view.service_name, "Service Connections");
    assert_eq!(view.grant_label, "Keep all 3 permissions");
    let rows: Vec<_> = view
        .rows
        .iter()
        .map(|row| {
            let scope = row.resource.as_ref();
            (
                row.heading.as_str(),
                scope.map(|fact| (fact.label, fact.value.as_ref())),
            )
        })
        .collect();
    // A plugin's row names no scope: its actions say whether it's the whole
    // plugin or one tool.
    assert_eq!(
        rows,
        [
            ("Ada · Notes (@example)", None),
            ("Cedar · Mail", None),
            (
                "Cedar · Mail (me@example.com)",
                Some(("Email", "anna@example.com"))
            ),
        ]
    );
    for index in 0..3 {
        assert_eq!(offers(&alone(index)), "both", "record {index} by itself");
    }
}

/// The card that Service Connections recorded, as Approvals serves it: with
/// the reading of each record beside it.
fn filed(file: &str) -> Value {
    let filing: Value = serde_json::from_str(file).unwrap();
    let mut outer = recorded();
    outer["requesterLabel"] = json!("reserved:plexus");
    outer["requesterName"] = json!("Service Connections");
    outer["grant"] = filing["request"]["params"]["grant"].clone();
    let grant = &mut outer["grant"];
    // The names the service gives go into each record's reading.
    let names = grant.as_object_mut().unwrap().remove("subject_names");
    let read = |entry: &Value| {
        let mut card = rendering(entry).expect("a record that can be read");
        for row in card["rows"].as_array_mut().unwrap() {
            let subject = &mut row["subject"];
            let id = subject["id"].as_str().unwrap();
            if let Some(name) = names.as_ref().and_then(|names| names.get(id)).cloned() {
                subject["name"] = name;
                subject["name_source"] = json!("guard");
            }
        }
        card
    };
    // Looked up by `get_mut`: an index would add the member to a card without it.
    if let Some(records) = grant.get_mut(RECORDS).and_then(Value::as_array_mut) {
        for entry in records {
            entry["card"] = read(entry);
        }
    } else {
        let card = read(grant);
        grant["card"] = card.clone();
        outer["title"] = card["title"].clone();
    }
    outer
}

/// What Service Connections really files, for several permissions and for one,
/// also when the card is filed again and when a record takes the place of an
/// earlier one.
#[test]
fn the_recorded_cards_to_keep_plugin_permissions_are_answered_here() {
    let post = (
        "Post",
        &["Change things after asking you", "Read"][..],
        "agent_cedar",
    );
    let note = ("Mail", &["Always use save_note"][..], "agent_cedar");
    let mail = (
        "Mail (me@example.com)",
        &["Always send email"][..],
        "agent_birch",
    );
    for (what, file, expected) in [
        (
            "three",
            fixture!("keep-permissions-v1/card-three.json"),
            vec![mail, note, post],
        ),
        (
            "one ended",
            fixture!("keep-permissions-v1/card-after-one-ended.json"),
            vec![mail, note],
        ),
        (
            "one",
            fixture!("keep-permissions-v1/card-one.json"),
            vec![post],
        ),
        (
            "after an update",
            fixture!("keep-permissions-v1/card-after-update.json"),
            vec![post],
        ),
    ] {
        let outer = filed(file);
        assert_eq!(offers(&outer), "both", "{what}");
        let review = GrantReview::decode(&outer).unwrap();
        assert!(review.in_answer_scope(), "{what}");
        let view = project(Some(&review), &chrono::Utc).unwrap();
        assert_eq!(view.service_name, "Service Connections", "{what}");
        assert_eq!(view.rows.len(), expected.len(), "{what}");
        for (row, (subject, actions, agent)) in view.rows.iter().zip(expected) {
            assert!(
                row.heading.ends_with(subject) && row.heading.contains(agent),
                "{what}: {} is about {agent} and {subject}",
                row.heading
            );
            let shown: Vec<_> = row.actions.iter().map(|fact| fact.value.as_ref()).collect();
            for action in actions {
                assert!(
                    shown.iter().any(|said| said.contains(action)),
                    "{what}: {shown:?} has {action}"
                );
            }
        }
    }
}

/// The same card as Approvals serves it, with its names: every row says who,
/// with what, and for an email permission also the address it is for.
#[test]
fn the_served_card_to_keep_plugin_permissions_names_each_row() {
    let book: Value =
        serde_json::from_str(fixture!("grant-card-batch-v2.1-pretag/plugins.json")).unwrap();
    let outer = &book["get"]["reply"];
    assert_eq!(offers(outer), "both");
    let review = GrantReview::decode(outer).unwrap();
    let view = project(Some(&review), &chrono::Utc).unwrap();
    assert_eq!(view.title, "Keep these permissions?");
    assert_eq!(view.grant_label, "Keep all 3 permissions");
    let rows: Vec<_> = view
        .rows
        .iter()
        .map(|row| {
            let resource = row.resource.as_ref();
            (
                row.heading.as_str(),
                resource.map(|fact| (fact.label, fact.value.as_ref())),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "Birch \u{b7} Mail (me@example.com)",
                Some(("Email", "anna@example.com"))
            ),
            ("Cedar \u{b7} Mail", None),
            ("Cedar \u{b7} Post", None),
        ]
    );
}

/// The longest card there is, as Approvals serves it.
#[test]
fn the_served_card_with_the_most_plugin_permissions_shows_every_row() {
    let book: Value =
        serde_json::from_str(fixture!("grant-card-batch-v2.1-pretag/most-records.json")).unwrap();
    let outer = &book["get"]["reply"];
    assert_eq!(offers(outer), "both");
    let review = GrantReview::decode(outer).unwrap();
    assert!(review.in_answer_scope());
    let view = project(Some(&review), &chrono::Utc).unwrap();
    assert_eq!(view.title, "Keep these permissions?");
    assert_eq!(view.grant_label, "Keep all 64 permissions");
    assert_eq!(view.rows.len(), 64);
}

/// New access is given where a plugin is turned on and on a call's own card.
/// A card like this one never gives it, and neither does it keep anything for
/// a holder or about a thing that Service Connections has no such permission
/// for.
#[test]
fn a_plugin_card_that_gives_something_new_is_not_answered_here() {
    for index in 0..3 {
        let mut outer = alone(index);
        edit_fixture(&mut outer, |payload, _, _| {
            payload["decision"] = json!("use")
        });
        assert_eq!(offers(&outer), "nothing", "record {index}");
    }
    for holder in [
        json!({"kind": "project", "project_root": "/work"}),
        json!({"kind": "computer"}),
    ] {
        let mut outer = three();
        edit(&mut outer, 1, |payload, _| {
            payload["rows"][0]["holder"] = holder.clone();
        });
        assert!(GrantReview::decode(&outer).is_ok(), "{holder} can be read");
        assert_eq!(offers(&outer), "nothing", "{holder}");
    }
    // The person's own account at a service, without an address it is for.
    let mut outer = three();
    edit(&mut outer, 2, |payload, _| {
        payload["rows"][0]
            .as_object_mut()
            .unwrap()
            .remove("resource");
    });
    assert!(GrantReview::decode(&outer).is_ok());
    assert_eq!(offers(&outer), "nothing");
}

/// Each service only asks about its own permissions, whoever's name stands on
/// the card or in the record.
#[test]
fn a_service_answers_for_its_own_permissions_only() {
    // What Service Connections may ask about, signed by the vault's name.
    let mut outer = three();
    outer["requesterLabel"] = json!("reserved:claustrum");
    for index in 0..3 {
        edit(&mut outer, index, |payload, record| {
            payload["issuer"] = json!("claustrum");
            record["issuer"] = json!("claustrum");
        });
    }
    assert_eq!(offers(&outer), "nothing");
    // A secret of the vault, under the name of Service Connections.
    let mut outer = recorded();
    outer["requesterLabel"] = json!("reserved:plexus");
    for index in 0..5 {
        edit_listed_fixture(&mut outer, index, |payload, _, record| {
            payload["issuer"] = json!("plexus");
            record["issuer"] = json!("plexus");
        });
    }
    assert_eq!(offers(&outer), "nothing");
    // The card names one service and its record the other.
    let mut outer = three();
    outer["requesterLabel"] = json!("reserved:claustrum");
    assert_eq!(
        GrantReview::decode(&outer).err(),
        Some(ReviewError::RequesterMismatch)
    );
    assert_eq!(offers(&outer), "nothing");
}

/// Declining signs nothing, so a card whose records can't stand together can
/// still be declined, as one of the vault can.
#[test]
fn a_plugin_card_that_cannot_be_checked_can_be_declined() {
    let mut outer = three();
    let id = format!("{:032x}", 1);
    edit_listed_fixture(&mut outer, 1, |payload, _, record| {
        payload["grant_id"] = json!(id);
        record["id"] = json!(id);
    });
    assert_eq!(GrantReview::decode(&outer).err(), Some(ReviewError::Bundle));
    assert_eq!(offers(&outer), "decline");
}
