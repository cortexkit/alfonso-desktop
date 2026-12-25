//! A list inside another list's item, as AI Model Routing's allowed
//! routes sit inside each runner of a task's runner list. The schema is
//! the module's own pinned `config.schema` reply from the settings census;
//! the layers read at a project are synthetic. The daemon writes a whole
//! value at a pointer and an index names a place, not an item, so the
//! outermost list is written whole, at its own pointer, with every other
//! item as it was; where that list holds settings the scope can't hold,
//! the change is refused and nothing is copied or stripped.

use std::path::Path;

use serde_json::json;

use super::*;
use crate::wire::settings::{decode_schema, decode_show, plan_request};

const TASK: &str = "/consumers/prefrontal.mason";

fn striatum() -> Schema {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/settings-census/striatum.schema.json");
    let schema: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    decode_schema(
        &serde_json::to_vec(
            &json!({"module_id": "striatum", "schema_digest": "census", "schema": schema}),
        )
        .unwrap(),
    )
    .unwrap()
}

/// Routing's settings at `level`, where Everywhere sets `runners` for the
/// task and one runner for another task.
fn routing_at(level: Level, runners: Value) -> (SettingsState, DraftKey) {
    let key = DraftKey::new("striatum", level);
    let effective = json!({"consumers": {
        "prefrontal.mason": {"runners": runners, "mode": "fast"},
        "other": {"runners": [{"module": "m3", "routes": ["z"]}]}
    }});
    let project_id = match &key.level {
        Level::Project(id) => Some(id.clone()),
        _ => None,
    };
    let reply = |effective: &Value, through: Option<&str>| {
        decode_show(
            &serde_json::to_vec(&json!({
                "module_id": "striatum", "base_generation": 3, "project_id": project_id,
                "through": through, "effective": effective, "stamped": true,
                "sources": {
                    "/consumers/prefrontal.mason/runners": "user",
                    "/consumers/prefrontal.mason/mode": "user",
                    "/consumers/other/runners": "user"
                },
                "layers": [{"layer": "user", "document": effective}]
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(&mut state, "striatum".into(), Ok(striatum()));
    assert!(state.accept_shows(
        key.clone(),
        ShowPair {
            shown: reply(&effective, None),
            above: reply(&effective, Some("workspace")),
        }
    ));
    (state, key)
}

fn routes(runner: usize) -> String {
    format!("{TASK}/runners/{runner}/routes")
}

/// At a project, adding a route to the first runner writes the task's
/// whole runner list at its own pointer, never at an index, with the other
/// runner as it was and nothing for the other task. A second change to the
/// other runner's routes joins the same edit.
#[test]
fn a_list_in_a_list_item_writes_the_whole_outer_list_at_its_own_pointer() {
    let (mut state, key) = routing_at(
        Level::Project("P".into()),
        json!([
            {"module": "m1", "routes": ["a"]},
            {"module": "m2", "routes": ["b", "c"]}
        ]),
    );
    let mut forms = state.draft_forms(&key).unwrap();
    assert_eq!(forms.list_refusal(&routes(0)), None);
    assert!(forms.list_edit(&routes(0), ListEdit::Append(json!("d"))));
    assert!(forms.list_edit(&routes(1), ListEdit::Remove(0)));
    let held = state.drafts[&key].held();
    assert_eq!(
        plan_request(held, BTreeMap::new())["edits"],
        json!([{
            "module_id": "striatum", "layer": "project", "project_id": "P",
            "path": format!("{TASK}/runners"),
            "set": [
                {"module": "m1", "routes": ["a", "d"]},
                {"module": "m2", "routes": ["c"]}
            ]
        }]),
        "one Set of the whole runner list, at its own pointer"
    );
}

/// Where the runner list holds a setting only Everywhere can hold (the
/// account credential a runner requires, or its tool capabilities),
/// writing it at a project would copy that setting there: the change is
/// refused, says why, and leaves the draft as it was. Under Everywhere the
/// same change writes the whole list, those settings kept as they are.
#[test]
fn a_list_in_a_list_item_is_refused_where_the_outer_list_holds_settings_the_scope_cannot() {
    let runners = json!([
        {"module": "m1", "routes": ["a"], "via_vault": true},
        {"module": "m2", "tool_capabilities": ["files"]}
    ]);
    let (mut state, key) = routing_at(Level::Project("P".into()), runners.clone());
    let mut forms = state.draft_forms(&key).unwrap();
    let why = words::list_holds_others(
        &[
            "Require an account credential".into(),
            "Available tool capabilities".into(),
        ],
        words::ONLY_EVERYWHERE,
    );
    assert_eq!(forms.list_refusal(&routes(0)), Some(why.clone()));
    assert_eq!(
        why,
        "This list is saved with the whole list around it, which also holds Require an account \
         credential and Available tool capabilities. Set only for everywhere. Change it under \
         Everywhere."
    );
    assert!(!forms.list_edit(&routes(0), ListEdit::Append(json!("b"))));
    assert!(!forms.list_edit(&routes(0), ListEdit::Remove(0)));
    assert!(
        forms.draft().is_empty(),
        "nothing is held, copied or stripped"
    );

    let (mut state, key) = routing_at(Level::User, runners);
    let mut forms = state.draft_forms(&key).unwrap();
    assert_eq!(forms.list_refusal(&routes(0)), None);
    assert!(forms.list_edit(&routes(0), ListEdit::Append(json!("b"))));
    let held = state.drafts[&key].held();
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].path, format!("{TASK}/runners"));
    assert_eq!(
        held[0].action,
        EditAction::Set(json!([
            {"module": "m1", "routes": ["a", "b"], "via_vault": true},
            {"module": "m2", "tool_capabilities": ["files"]}
        ]))
    );
}

/// A control drawn on a list's item acts only while that place still
/// holds the item as drawn, the draft it was drawn over hasn't ended, and
/// the schema is the one it was drawn with. Discarding a draft ends it: a
/// control drawn over it does nothing, even once a new draft is begun.
#[test]
fn a_control_acts_only_while_its_item_draft_and_schema_stand() {
    use super::super::review::{LevelReview, Owner};
    let (mut state, key) = routing_at(Level::User, json!([{"module": "m1", "routes": ["a"]}]));
    let mut review = LevelReview::default();
    let item = format!("{}/0", routes(0));
    let drawn = Target::new(&state, review.round(&key), &key, &item).item(Some(json!("a")));
    assert!(drawn.holds(&state, review.round(&key)));
    let mut forms = state.draft_forms(&key).unwrap();
    assert!(drawn.same_item(&forms));
    assert!(forms.list_edit(&routes(0), ListEdit::Append(json!("b"))));
    assert!(
        drawn.same_item(&forms),
        "an item added after it moves nothing"
    );
    assert!(forms.list_edit(&routes(0), ListEdit::Move { from: 1, to: 0 }));
    assert!(!drawn.same_item(&forms), "its place now holds another item");

    assert!(review.discard_draft(&mut state, &key, Owner(1)));
    assert_eq!(review.round(&key), 1);
    assert!(!drawn.holds(&state, review.round(&key)));
    let fresh = Target::new(&state, review.round(&key), &key, &item);
    assert!(fresh.holds(&state, review.round(&key)));

    let mut newer = striatum();
    newer.schema_digest = "newer".into();
    crate::panes::settings::state::take_schema(&mut state, "striatum".into(), Ok(newer));
    assert!(!fresh.holds(&state, review.round(&key)));
}
