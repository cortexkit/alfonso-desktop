//! The record of confirmed media changes and the typed check of the list
//! Budgets' draft holds: the list must be the saved list with exactly the
//! confirmed changes, against the published declaration and the published
//! rules at every scope and in every mode.

use serde_json::{Value, json};

use super::record::{Record, RuleChange, action, apply, check, draft_fits, fits};
use super::test_data::{self, WITH_START};
use super::{Bar, Covers, MediaKind, PATH, RuleTarget, Saved, editable, supported};
use crate::panes::spending::settings;
use crate::wire::settings::{Edit, EditAction, ShowPair};

/// The published rules: a one-off amount for an Alfonso, a monthly
/// allowance for a project, a daily one for a workspace, and three
/// overall rules that ask.
fn sample() -> Value {
    test_data::published_rules(WITH_START)
}

fn entry(list: &Value, id: &str) -> Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == id)
        .unwrap()
        .clone()
}

fn without(list: &Value, id: &str) -> Value {
    Value::Array(
        list.as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["id"] != id)
            .cloned()
            .collect(),
    )
}

fn pair_with(media: Option<Value>) -> ShowPair {
    test_data::pair(1, &test_data::with_media(media))
}

fn set(list: Value) -> Edit {
    settings::key().edit(PATH.into(), EditAction::Set(list))
}

fn agent(id: &str) -> RuleTarget {
    RuleTarget::Alfonso(id.into())
}

fn project_media(limit: Value) -> Value {
    json!({"id": "project-media", "kind": "all", "mode": {"limit": limit, "period": "month"},
        "scope": {"project": "example-project"}})
}

fn update_project(limit: Value) -> RuleChange {
    RuleChange {
        id: "project-media".into(),
        target: RuleTarget::Project("example-project".into()),
        covers: Covers::AllMedia,
        after: Some(project_media(limit)),
    }
}

fn remove(list: &Value, id: &str) -> RuleChange {
    let rule = super::rule_of(&entry(list, id)).unwrap();
    RuleChange {
        id: id.into(),
        target: rule.target,
        covers: rule.covers,
        after: None,
    }
}

fn new_images() -> RuleChange {
    RuleChange {
        id: "desktop-new".into(),
        target: agent("example-agent"),
        covers: Covers::Only(MediaKind::Image),
        after: Some(json!({"id": "desktop-new", "kind": "image",
            "mode": {"limit": 5, "period": "day"}, "scope": {"alfonso": "example-agent"}})),
    }
}

#[test]
fn the_published_declaration_takes_the_list_only_at_the_user_level() {
    let schema = test_data::tagged_schema();
    assert!(supported(&schema));
    let mut declared = test_data::declared();
    let media = &mut declared["properties"]["spend_limits"]["properties"]["media"];
    media["x-ck-layers"] = json!(["user", "project"]);
    assert!(
        !supported(&test_data::schema_of(declared, "sha256:layers")),
        "a list a project may set too is not this computer's alone"
    );
    let mut declared = test_data::declared();
    declared["properties"]["spend_limits"]["properties"]["media"]["items"]["properties"]["kind"]
        ["enum"]
        .as_array_mut()
        .unwrap()
        .push(json!("3d"));
    assert!(
        !supported(&test_data::schema_of(declared, "sha256:kinds")),
        "a kind this app doesn't know could be misread"
    );
    let mut declared = test_data::declared();
    declared["properties"]["spend_limits"]["properties"]
        .as_object_mut()
        .unwrap()
        .shift_remove("media");
    assert!(!supported(&test_data::schema_of(declared, "sha256:none")));
}

#[test]
fn the_list_is_the_saved_list_with_exactly_the_confirmed_changes() {
    let list = sample();
    let pair = pair_with(Some(list.clone()));
    let schema = test_data::tagged_schema();
    let saved = Saved::of(&pair);
    assert!(saved.familiar());
    assert_eq!(saved.rules().count(), 6, "every scope and mode reads");
    let record = Record::new(vec![
        update_project(json!(4)),
        remove(&list, "speech"),
        new_images(),
    ]);
    let after = apply(&saved, &record).unwrap();
    let expected = json!([
        entry(&list, "agent-videos"),
        project_media(json!(4)),
        entry(&list, "workspace-images"),
        entry(&list, "transcription"),
        entry(&list, "music"),
        new_images().after.unwrap(),
    ]);
    assert_eq!(
        Value::Array(after),
        expected,
        "updated in place, added last"
    );
    assert!(fits(&pair, &schema, &set(expected.clone()), Some(&record)));

    let changed = |change: &dyn Fn(&mut Vec<Value>)| {
        let mut list = expected.as_array().unwrap().clone();
        change(&mut list);
        set(Value::Array(list))
    };
    for (why, held) in [
        ("reordered", changed(&|list| list.swap(0, 2))),
        (
            "an untouched rule overwritten",
            changed(&|list| list[2]["mode"]["limit"] = json!(7)),
        ),
        (
            "a field injected",
            changed(&|list| list[1]["mode"]["note"] = json!("x")),
        ),
        (
            "a member reordered in an untouched rule",
            changed(&|list| {
                let members = list[0].as_object_mut().unwrap();
                let scope = members.shift_remove("scope").unwrap();
                members.shift_insert(0, "scope".into(), scope);
            }),
        ),
        (
            "a confirmed change left out",
            changed(&|list| list[1] = entry(&sample(), "project-media")),
        ),
        (
            "an unconfirmed rule added",
            changed(&|list| {
                list.push(json!({"id": "hidden", "kind": "music", "mode": "ask",
                    "scope": {"alfonso": "other-agent"}}))
            }),
        ),
        (
            "a removed rule kept",
            changed(&|list| list.insert(3, entry(&sample(), "speech"))),
        ),
    ] {
        assert!(!fits(&pair, &schema, &held, Some(&record)), "{why}");
    }
    // The same list with no record, or a record naming less, is refused.
    assert!(!fits(&pair, &schema, &set(expected.clone()), None));
    let partial = Record::new(vec![update_project(json!(4))]);
    assert!(!fits(&pair, &schema, &set(expected), Some(&partial)));
}

#[test]
fn an_amount_update_keeps_its_start_and_never_changes_identity() {
    let list = sample();
    let pair = pair_with(Some(list.clone()));
    let schema = test_data::tagged_schema();
    let saved = Saved::of(&pair);
    let mut topped = entry(&list, "agent-videos");
    topped["mode"]["limit"] = json!(3);
    let top_up = |after: Value| RuleChange {
        id: "agent-videos".into(),
        target: agent("example-agent"),
        covers: Covers::Only(MediaKind::Video),
        after: Some(after),
    };
    let record = Record::new(vec![top_up(topped.clone())]);
    assert_eq!(check(&saved, &record), Ok(()));
    assert!(
        record.fresh_starts(&saved).is_empty(),
        "a top-up keeps its start"
    );
    let mut moved = topped.clone();
    moved["mode"]["since_ms"] = json!(1_767_400_000_000_i64);
    assert_eq!(
        check(&saved, &Record::new(vec![top_up(moved)])),
        Err(Bar::Mismatch),
        "an amount-only update can't change its start"
    );
    let mut renamed = topped.clone();
    renamed["scope"] = json!({"alfonso": "other-agent"});
    assert_eq!(
        check(&saved, &Record::new(vec![top_up(renamed)])),
        Err(Bar::Mismatch),
        "another target is a removal and an addition"
    );
    // A rule that becomes a one-off amount starts anew.
    let mut daily = entry(&list, "workspace-images");
    daily["mode"] = json!({"limit": 6, "period": "once", "since_ms": 1_767_400_000_000_i64});
    let becomes = Record::new(vec![RuleChange {
        id: "workspace-images".into(),
        target: RuleTarget::Workspace("example-workspace".into()),
        covers: Covers::Only(MediaKind::Image),
        after: Some(daily),
    }]);
    assert_eq!(becomes.fresh_starts(&saved), ["workspace-images"]);
    let EditAction::Set(held) = action(&saved, &becomes).unwrap().unwrap() else {
        panic!("a list is set")
    };
    assert!(fits(&pair, &schema, &set(held), Some(&becomes)));
}

#[test]
fn a_saved_amount_with_more_than_cents_stays_unless_replaced() {
    let mut list = sample();
    list[1]["mode"]["limit"] = json!(1.234);
    let pair = pair_with(Some(list.clone()));
    let schema = test_data::tagged_schema();
    let saved = Saved::of(&pair);
    assert!(saved.familiar());
    // An unrelated sibling's update keeps the number exactly.
    let mut workspace = entry(&list, "workspace-images");
    workspace["mode"]["limit"] = json!(7);
    let sibling = Record::new(vec![RuleChange {
        id: "workspace-images".into(),
        target: RuleTarget::Workspace("example-workspace".into()),
        covers: Covers::Only(MediaKind::Image),
        after: Some(workspace),
    }]);
    let EditAction::Set(held) = action(&saved, &sibling).unwrap().unwrap() else {
        panic!("a list is set")
    };
    assert_eq!(held[1]["mode"]["limit"], json!(1.234));
    assert_eq!(
        serde_json::to_string(&held[1]).unwrap(),
        serde_json::to_string(&list[1]).unwrap()
    );
    assert!(fits(&pair, &schema, &set(held), Some(&sibling)));
    // An explicit replacement in cents is a change; an amount with more
    // than cents that isn't the saved one is not one a person entered.
    let replaced = Record::new(vec![update_project(json!(1.23))]);
    assert_eq!(check(&saved, &replaced), Ok(()));
    let invented = Record::new(vec![update_project(json!(1.235))]);
    assert_eq!(check(&saved, &invented), Err(Bar::Mismatch));
    // Writing the saved number back is no change at all.
    let mut same = Record::new(vec![update_project(json!(1.234))]);
    same.settle(&saved);
    assert!(same.is_empty());
}

#[test]
fn an_empty_list_is_written_only_for_removing_the_last_saved_rule() {
    let schema = test_data::tagged_schema();
    let one = json!([entry(&sample(), "music")]);
    let pair = pair_with(Some(one.clone()));
    let saved = Saved::of(&pair);
    let last = Record::new(vec![remove(&one, "music")]);
    assert_eq!(action(&saved, &last), Ok(Some(EditAction::Set(json!([])))));
    assert!(fits(&pair, &schema, &set(json!([])), Some(&last)));
    // With nothing confirmed nothing is written, whatever the saved list.
    for media in [None, Some(json!([])), Some(one)] {
        let pair = pair_with(media.clone());
        let saved = Saved::of(&pair);
        assert_eq!(action(&saved, &Record::default()), Ok(None), "{media:?}");
        assert!(!fits(
            &pair,
            &schema,
            &set(json!([])),
            Some(&Record::default())
        ));
        assert!(!fits(&pair, &schema, &set(json!([])), None));
    }
}

#[test]
fn an_entry_this_app_cant_read_bars_every_change_and_is_kept() {
    let schema = test_data::tagged_schema();
    for (why, odd) in [
        (
            "an unknown kind",
            json!({"id": "x", "kind": "3d", "mode": "ask", "scope": {"overall": true}}),
        ),
        (
            "an extra member",
            json!({"id": "x", "kind": "music", "mode": "ask", "scope": {"overall": true}, "note": 1}),
        ),
        (
            "a one-off amount with no start",
            json!({"id": "x", "kind": "music", "mode": {"limit": 1, "period": "once"}, "scope": {"overall": true}}),
        ),
        (
            "a repeated id",
            json!({"id": "music", "kind": "video", "mode": "ask", "scope": {"overall": true}}),
        ),
        (
            "a repeated target and kind",
            json!({"id": "x", "kind": "music", "mode": "ask", "scope": {"overall": true}}),
        ),
    ] {
        let mut list = sample();
        list.as_array_mut().unwrap().push(odd);
        let pair = pair_with(Some(list.clone()));
        let saved = Saved::of(&pair);
        assert!(!saved.familiar(), "{why}");
        assert_eq!(saved.entries.len(), 7, "{why}: nothing is dropped");
        assert_eq!(editable(&pair, &schema), Err(Bar::Unfamiliar), "{why}");
        let record = Record::new(vec![new_images()]);
        assert_eq!(apply(&saved, &record), Err(Bar::Unfamiliar), "{why}");
        let mut held = list.clone();
        held.as_array_mut()
            .unwrap()
            .push(new_images().after.unwrap());
        assert!(!fits(&pair, &schema, &set(held), Some(&record)), "{why}");
    }
    // A saved value that isn't a list at all.
    let pair = pair_with(Some(json!({"rules": []})));
    assert_eq!(
        editable(&pair, &test_data::tagged_schema()),
        Err(Bar::Unfamiliar)
    );
}

#[test]
fn ids_and_targets_stay_unique() {
    let list = sample();
    let pair = pair_with(Some(list.clone()));
    let saved = Saved::of(&pair);
    let twin = RuleChange {
        id: "desktop-twin".into(),
        target: RuleTarget::Overall,
        covers: Covers::Only(MediaKind::Music),
        after: Some(json!({"id": "desktop-twin", "kind": "music", "mode": "ask",
            "scope": {"overall": true}})),
    };
    assert_eq!(
        check(&saved, &Record::new(vec![twin.clone()])),
        Err(Bar::Collides)
    );
    // A saved id given to a rule for another target and kind is not that
    // rule.
    let mut again = new_images();
    again.id = "music".into();
    again.after.as_mut().unwrap()["id"] = json!("music");
    assert_eq!(check(&saved, &Record::new(vec![again])), Err(Bar::Mismatch));
    let twice = Record::new(vec![new_images(), new_images()]);
    assert_eq!(check(&saved, &twice), Err(Bar::Mismatch));
}

#[test]
fn the_draft_holds_a_media_edit_exactly_when_it_records_changes() {
    let list = sample();
    let pair = pair_with(Some(list.clone()));
    let schema = test_data::tagged_schema();
    let record = Record::new(vec![update_project(json!(4))]);
    let EditAction::Set(held) = action(&Saved::of(&pair), &record).unwrap().unwrap() else {
        panic!("a list is set")
    };
    let media = set(held);
    let ordinary = settings::key().edit(
        "/spend_limits/overall".into(),
        EditAction::Set(json!({"month_usd": 90})),
    );
    assert!(draft_fits(
        &pair,
        &schema,
        &[ordinary.clone(), media.clone()],
        Some(&record)
    ));
    assert!(draft_fits(
        &pair,
        &schema,
        std::slice::from_ref(&ordinary),
        None
    ));
    assert!(!draft_fits(
        &pair,
        &schema,
        std::slice::from_ref(&ordinary),
        Some(&record)
    ));
    assert!(!draft_fits(
        &pair,
        &schema,
        &[ordinary, media.clone()],
        None
    ));
    assert!(!draft_fits(
        &pair,
        &schema,
        &[media.clone(), media],
        Some(&record)
    ));
}

/// A new id for the target and kind of a saved one-off amount, beside the
/// removal of that saved rule in the same record.
fn replaced_by_a_new_id(start: i64) -> Record {
    let list = sample();
    Record::new(vec![
        remove(&list, "agent-videos"),
        RuleChange {
            id: "desktop-fresh".into(),
            target: agent("example-agent"),
            covers: Covers::Only(MediaKind::Video),
            after: Some(json!({"id": "desktop-fresh", "kind": "video",
                "mode": {"limit": 2, "period": "once", "since_ms": start},
                "scope": {"alfonso": "example-agent"}})),
        },
    ])
}

#[test]
fn a_saved_target_and_kind_comes_back_only_as_the_saved_rule_until_its_removal_is_applied() {
    let schema = test_data::tagged_schema();
    let list = sample();
    let pair = pair_with(Some(list.clone()));
    let saved = Saved::of(&pair);
    // Removed and added again under a new id in one record: the list the
    // record makes is refused, whatever the new start.
    for start in [1_767_340_860_000_i64, 1_767_340_800_000] {
        let record = replaced_by_a_new_id(start);
        let held = Value::Array(apply(&saved, &record).unwrap());
        assert_eq!(check(&saved, &record), Err(Bar::Mismatch), "{start}");
        assert!(!fits(&pair, &schema, &set(held), Some(&record)), "{start}");
        assert_eq!(action(&saved, &record), Err(Bar::Mismatch), "{start}");
    }
    // The same with another period, and for a saved rule that asks.
    let mut daily = replaced_by_a_new_id(0);
    daily.put(RuleChange {
        after: Some(json!({"id": "desktop-fresh", "kind": "video",
            "mode": {"limit": 2, "period": "day"}, "scope": {"alfonso": "example-agent"}})),
        ..daily.changes()[1].clone()
    });
    assert_eq!(check(&saved, &daily), Err(Bar::Mismatch));
    let asks = Record::new(vec![
        remove(&list, "music"),
        RuleChange {
            id: "desktop-music".into(),
            target: RuleTarget::Overall,
            covers: Covers::Only(MediaKind::Music),
            after: Some(
                json!({"id": "desktop-music", "kind": "music", "mode": "ask",
                "scope": {"overall": true}}),
            ),
        },
    ]);
    assert_eq!(check(&saved, &asks), Err(Bar::Mismatch));
    // A saved rule the record leaves in place is still a collision.
    let mut kept = replaced_by_a_new_id(1_767_340_860_000);
    kept.take("agent-videos");
    assert_eq!(check(&saved, &kept), Err(Bar::Collides));

    // The saved rule brought back as itself, with its id and start.
    let mut topped = entry(&list, "agent-videos");
    topped["mode"]["limit"] = json!(3);
    let itself = Record::new(vec![RuleChange {
        id: "agent-videos".into(),
        target: agent("example-agent"),
        covers: Covers::Only(MediaKind::Video),
        after: Some(topped),
    }]);
    let held = Value::Array(apply(&saved, &itself).unwrap());
    assert!(fits(&pair, &schema, &set(held), Some(&itself)));
    // A removal beside a new rule for another target or kind.
    let mut elsewhere = replaced_by_a_new_id(1_767_340_860_000);
    elsewhere.put(RuleChange {
        covers: Covers::Only(MediaKind::Music),
        after: Some(json!({"id": "desktop-fresh", "kind": "music",
            "mode": {"limit": 2, "period": "once", "since_ms": 1_767_340_860_000_i64},
            "scope": {"alfonso": "example-agent"}})),
        ..elsewhere.changes()[1].clone()
    });
    let held = Value::Array(apply(&saved, &elsewhere).unwrap());
    assert!(fits(&pair, &schema, &set(held), Some(&elsewhere)));
    // Once the removal has been applied, the saved list no longer holds the
    // target and kind, and a new rule with a new start may take them.
    let applied = without(&list, "agent-videos");
    let pair = pair_with(Some(applied.clone()));
    let saved = Saved::of(&pair);
    let mut fresh = replaced_by_a_new_id(1_767_340_860_000);
    fresh.take("agent-videos");
    assert_eq!(check(&saved, &fresh), Ok(()));
    let held = Value::Array(apply(&saved, &fresh).unwrap());
    assert_eq!(held.as_array().unwrap().len(), 6);
    assert!(fits(&pair, &schema, &set(held), Some(&fresh)));
}

/// A list that all computers share counts until this computer has its own,
/// which then counts alone.
#[test]
fn a_shared_list_bars_a_first_rule_here_and_not_a_list_of_this_computers_own() {
    let with_shared = |own: Option<Value>| {
        let mut pair = pair_with(own);
        pair.above.effective = test_data::with_media(Some(sample()));
        pair
    };
    let schema = test_data::tagged_schema();
    assert_eq!(editable(&with_shared(None), &schema), Err(Bar::Shared));
    assert!(editable(&with_shared(Some(json!([]))), &schema).is_ok());
}
