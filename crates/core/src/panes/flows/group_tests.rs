use crate::wire::flows::{self, StateFilter};
use serde_json::{Value, json};

use super::*;

const AT: NameClock = NameClock {
    now: 1_777_593_600_002,
    zone: Zone::Utc,
};

/// A `flow.overview` reply holding a flow for each `(id, owner, audience)`
/// and `removed` removed flows, read through the live decoder.
fn reply(rows: &[(&str, &str, Value)], removed: u64) -> Result<(Overview, Vec<String>), String> {
    let rows = rows
        .iter()
        .map(|(id, owner, audience)| {
            json!({
                "flow_id": id,
                "title": format!("Flow {id}"),
                "state": "enabled",
                "owner": owner,
                "audience": audience,
            })
        })
        .collect::<Vec<_>>();
    flows::overview(&json!({"as_of_ms": AT.now, "flows": rows, "removed_count": removed}))
}

fn own() -> Value {
    json!({"kind": "agent", "id": "$self"})
}

/// What Basal answered for the whole computer, for Mae, and for Theodore:
/// Mae's read holds its own two flows and the one for every Alfonso, and
/// counts only Mae's removed flows. The Flows place's picker holds Theodore.
fn fleet() -> Flows {
    let everyone = ("everyone", "Abel", json!({"kind": "global"}));
    let mc = [("mc-tidy", "Mae", own()), ("mc-remind", "Mae", own())];
    let thalamus = [
        ("thalamus-watch", "Theodore", own()),
        ("thalamus-digest", "Theodore", own()),
    ];
    let mut every = Vec::new();
    every.extend(mc.iter().cloned());
    every.extend(thalamus.iter().cloned());
    every.push(("aft-ci", "Abel", own()));
    every.push(everyone.clone());
    let mut held = Flows::default();
    held.apply_list(None, reply(&every, 485));
    held.apply_list(
        Some("Mae".into()),
        reply(&[mc[0].clone(), mc[1].clone(), everyone.clone()], 3),
    );
    held.apply_list(
        Some("Theodore".into()),
        reply(&[thalamus[0].clone(), thalamus[1].clone(), everyone], 7),
    );
    held.scope = Some("Theodore".into());
    held
}

fn ids(list: &List) -> Vec<&str> {
    list.items
        .iter()
        .filter_map(|item| match item {
            ListItem::Flow(card) => Some(card.id.as_str()),
            _ => None,
        })
        .collect()
}

fn removed(list: &List) -> Option<u64> {
    list.items.iter().find_map(|item| match item {
        ListItem::Removed { count, .. } => Some(*count),
        _ => None,
    })
}

#[test]
fn a_group_pane_lists_and_counts_only_its_alfonsos_flows_whatever_the_place_picked() {
    let held = fleet();
    let model = Model::sample(0);
    let modules = ModuleNames::default();
    let group = group_list(&held, "Mae", &model, &modules, Some(""), AT).unwrap();
    assert_eq!(ids(&group), ["mc-tidy", "mc-remind", "everyone"]);
    assert_eq!(group.count, 3, "the head counts Mae's flows alone");
    assert_eq!(removed(&group), Some(3), "Removed counts Mae's alone");

    // The place keeps its own pick, Theodore, and with none picked lists
    // every Alfonso's flows.
    let place = list(&held, &model, &modules, "", AT).unwrap();
    assert_eq!(
        ids(&place),
        ["thalamus-watch", "thalamus-digest", "everyone"]
    );
    let mut every = fleet();
    every.scope = None;
    let place = list(&every, &model, &modules, "", AT).unwrap();
    assert_eq!(
        ids(&place),
        [
            "mc-tidy",
            "mc-remind",
            "thalamus-watch",
            "thalamus-digest",
            "aft-ci",
            "everyone"
        ]
    );
    assert_eq!((place.count, removed(&place)), (6, Some(485)));
}

#[test]
fn a_group_pane_reads_until_its_alfonsos_own_list_has_answered() {
    let mut held = fleet();
    held.lists.remove(&Some("Mae".into()));
    held.scope = None;
    let shown = group_list(
        &held,
        "Mae",
        &Model::sample(0),
        &ModuleNames::default(),
        Some(""),
        AT,
    );
    assert!(
        matches!(shown, Err(Notice::Reading)),
        "the whole computer's list never stands in for Mae's"
    );
}

#[test]
fn a_group_pane_with_no_flows_says_so_in_the_empty_look_naming_its_alfonso() {
    let mut held = fleet();
    held.apply_list(Some("Mae".into()), reply(&[], 0));
    let shown = group_list(
        &held,
        "Mae",
        &Model::sample(0),
        &ModuleNames::default(),
        Some(""),
        AT,
    )
    .unwrap();
    assert_eq!(shown.count, 0);
    let [ListItem::Empty(empty)] = &shown.items[..] else {
        panic!("one empty look and no Removed row");
    };
    assert_eq!(
        (&*empty.title, &*empty.line, &*empty.short),
        (
            "No flows yet",
            "Flows that run for Mae show here.",
            "Mae has no flows."
        )
    );
}

#[test]
fn a_group_pane_too_short_for_its_controls_is_not_narrowed_by_them() {
    let mut held = fleet();
    held.filter = StateFilter::Failed;
    let (model, modules) = (Model::sample(0), ModuleNames::default());
    let narrowed = group_list(&held, "Mae", &model, &modules, Some("tidy"), AT).unwrap();
    assert!(matches!(
        &narrowed.items[..],
        [ListItem::Note(words)] if words == "No matching flows."
    ));
    let short = group_list(&held, "Mae", &model, &modules, None, AT).unwrap();
    assert_eq!(ids(&short), ["mc-tidy", "mc-remind", "everyone"]);
    assert_eq!(removed(&short), Some(3));
    assert!(group_controls(None), "drawn whole before its first frame");
    assert!(group_controls(Some(GROUP_CONTROLS_FROM)));
    assert!(!group_controls(Some(GROUP_CONTROLS_FROM - 1.)));
}
