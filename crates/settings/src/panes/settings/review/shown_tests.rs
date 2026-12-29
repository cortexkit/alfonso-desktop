//! The changes the review dialog shows: both sides written out whole, the
//! setting's parents, where each side comes from, the projects a plan
//! names, and the comparison of a draft with the settings saved since.

use serde_json::{Value, json};

use super::level_tests::{HERE, setup, start};
use super::test_plans::{Synthetic, row};
use super::*;
use crate::panes::settings::levels::{Half, test_data};
use crate::wire::settings::{EditAction, Level, decode_schema};

fn schema(properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": "demo", "schema_digest": "shown",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The card `plan` gets for a one-edit draft of `demo` at `level`, over
/// `schema`.
fn card(schema: Schema, level: Level, plan: &PlanView) -> Card {
    let mut state = SettingsState::default();
    state.schemas.insert("demo".into(), Ok(schema));
    card_in(&state, level, plan)
}

fn card_in(state: &SettingsState, level: Level, plan: &PlanView) -> Card {
    plan_card(
        state,
        plan,
        CardContext {
            plan: &PlanId {
                key: DraftKey::new("demo", level),
                owner: HERE,
                serial: 1,
            },
            module: "demo",
            edits: 1,
            sent: false,
            failure: None,
        },
    )
}

/// A reordered list under a map entry whose key holds a slash and a tilde:
/// each side lists every item in order, numbered, and the change names the
/// settings and entries over it (Rules, then the a/b~c entry).
#[test]
fn a_reordered_list_reads_whole_on_both_sides_under_its_parents() {
    let schema = schema(json!({"rules": {
        "type": "object", "title": "Rules",
        "patternProperties": {"^.+$": {"type": "object", "properties": {
            "hosts": {"type": "array", "title": "Allowed hosts", "items": {"type": "string"}}
        }}}
    }}));
    let plan = Synthetic::everywhere()
        .fields(json!([row(
            "demo",
            None,
            "/rules/a~1b~0c/hosts",
            (
                Some(json!(["x", "y", "a host name long enough to wrap"])),
                "user"
            ),
            (
                Some(json!(["a host name long enough to wrap", "y", "x"])),
                "user"
            ),
        )]))
        .plan("reorder");
    let card = card(schema, Level::User, &plan);
    let [change] = card.changes.as_slice() else {
        panic!("one change")
    };
    assert_eq!(change.label, "Allowed hosts");
    assert_eq!(change.trail, ["Rules", "a/b~c"]);
    assert_eq!(change.path, "/rules/a~1b~0c/hosts");
    assert_eq!(
        change.saved.lines,
        ["1. x", "2. y", "3. a host name long enough to wrap"]
    );
    assert_eq!(
        change.draft.lines,
        ["1. a host name long enough to wrap", "2. y", "3. x"]
    );
    assert_eq!(change.saved.source.as_deref(), Some("Set here"));
    assert_eq!(change.draft.source.as_deref(), Some("Set here"));
    assert_eq!(change.reader, None);
    assert!(card.readers.is_empty());
}

fn interval(project: Option<&str>) -> Value {
    row(
        "demo",
        project,
        "/interval",
        (Some(json!("45m")), "user"),
        (Some(json!("40m")), "user"),
    )
}

#[test]
fn an_everywhere_edit_names_each_inheriting_project_once_under_its_setting() {
    let plan = Synthetic::everywhere()
        .fields(json!([
            interval(Some("A")),
            interval(None),
            row(
                "demo",
                None,
                "/limit",
                (Some(json!(4)), "user"),
                (Some(json!(5)), "user")
            ),
            interval(Some("B")),
            row(
                "demo",
                Some("B"),
                "/limit",
                (Some(json!(4)), "user"),
                (Some(json!(5)), "user")
            ),
        ]))
        .set("/affected_projects", json!(["B", "C"]))
        .plan("inherited");
    let shown = card_in(&SettingsState::default(), Level::User, &plan);
    assert_eq!(shown.changes.len(), 2);
    assert_eq!(shown.changes[0].inherited_by, ["A", "B"]);
    assert_eq!(shown.changes[1].inherited_by, ["B"]);
    assert_eq!(shown.readers, ["A", "B", "C"]);
    assert_eq!(plan.fields.len(), 5);
}

#[test]
fn differences_in_the_actual_effect_keep_the_project_row() {
    let plan = Synthetic::everywhere()
        .fields(json!([interval(None), interval(Some("A"))]))
        .plan("different");
    for (field, value) in [
        ("old", json!({"kind":"value", "value":"35m"})),
        ("new", json!({"kind":"value", "value":"55m"})),
        ("old_source", json!("project")),
        ("new_source", json!("workspace")),
        ("module_id", json!("different")),
        ("path", json!("/other")),
        ("apply", json!("restart")),
        ("reasons", json!(["A project-specific limit applies."])),
    ] {
        let mut project = interval(Some("A"));
        project[field] = value;
        let different = Synthetic::everywhere()
            .fields(json!([interval(None), project]))
            .plan("different");
        let shown = card_in(&SettingsState::default(), Level::User, &different);
        assert_eq!(shown.changes.len(), 2, "{field}");
        assert!(shown.changes[0].inherited_by.is_empty());
        assert_eq!(shown.changes[1].reader.as_deref(), Some("A"));
    }
    assert_eq!(
        shown::effects(&plan, &Level::Workspace("W".into())).count(),
        2
    );
    let mut warned = plan;
    warned.fields[0]
        .reasons
        .push("Only for new sessions.".into());
    assert_eq!(shown::effects(&warned, &Level::User).count(), 2);
}

/// A workspace removing its own value: the project row says the value it
/// would inherit and that it comes from Everywhere, and an absent side
/// reads "Not set" with no source, never a literal null.
#[test]
fn an_inherited_reset_names_the_value_and_where_it_would_come_from() {
    let schema = schema(json!({
        "limit": {"type": "integer", "title": "Limit"},
        "label": {"type": "string", "title": "Label"}
    }));
    let level = Level::Workspace("W".into());
    let plan = Synthetic::scoped("demo", &level)
        .fields(json!([
            row(
                "demo",
                Some("A"),
                "/limit",
                (Some(json!(12000)), "workspace"),
                (Some(json!(4)), "user")
            ),
            row(
                "demo",
                Some("A"),
                "/label",
                (Some(json!("")), "workspace"),
                (None, "default")
            ),
        ]))
        .set("/affected_projects", json!(["A", "B"]))
        .plan("reset");
    let card = card(schema, level, &plan);
    let [limit, label] = card.changes.as_slice() else {
        panic!("two changes")
    };
    assert_eq!(limit.saved.lines, ["12,000"]);
    assert_eq!(limit.saved.source.as_deref(), Some("Set here"));
    assert_eq!(limit.draft.lines, ["4"]);
    assert_eq!(limit.draft.source.as_deref(), Some("From Everywhere"));
    assert_eq!(limit.reader.as_deref(), Some("A"));
    assert_eq!(label.saved.lines, ["empty"]);
    assert_eq!(label.draft.lines, ["Not set"]);
    assert_eq!(label.draft.source, None);
    // B is affected but has no row of its own: it is named, and no change
    // is made up for it.
    assert_eq!(card.readers, ["A", "B"]);
    assert_eq!(card.changes.len(), 2);
}

/// A reset can change only who supplies a value. Even then the project
/// that inherits it and the one with a closer override both matter.
#[test]
fn a_reset_to_the_same_value_still_shows_its_new_source_and_affected_projects() {
    let level = Level::Workspace("W".into());
    let plan = Synthetic::scoped("demo", &level)
        .fields(json!([row(
            "demo",
            Some("A"),
            "/limit",
            (Some(json!(4)), "workspace"),
            (Some(json!(4)), "user")
        )]))
        .set("/affected_projects", json!(["A", "B"]))
        .plan("reset-equal");
    let card = card(
        schema(json!({"limit": {"type":"integer", "title":"Limit"}})),
        level,
        &plan,
    );
    let [change] = card.changes.as_slice() else {
        panic!("expected one source change")
    };
    assert_eq!(change.saved.lines, ["4"]);
    assert_eq!(change.draft.lines, ["4"]);
    assert_eq!(change.saved.source.as_deref(), Some("Set here"));
    assert_eq!(change.draft.source.as_deref(), Some("From Everywhere"));
    assert_eq!(change.reader.as_deref(), Some("A"));
    assert_eq!(card.readers, ["A", "B"]);
}

/// A credential, alone or inside an entry, reads by what its row calls the
/// key, never by the reference the settings store.
#[test]
fn a_credential_reads_by_its_key_never_by_its_reference() {
    let schema = schema(json!({
        "key": {"type": "object", "x-ck-kind": "credential_ref", "title": "API key"},
        "provider": {"type": "object", "title": "Provider"}
    }));
    let plan = Synthetic::everywhere()
        .fields(json!([
            row(
                "demo",
                None,
                "/key",
                (None, "default"),
                (Some(json!({"vault_ref": "private-reference"})), "user")
            ),
            row(
                "demo",
                None,
                "/provider",
                (None, "default"),
                (
                    Some(json!({"name": "Work", "key": {"vault_ref": "private-reference"}})),
                    "user"
                )
            ),
        ]))
        .plan("keys");
    let card = card(schema, Level::User, &plan);
    let lines: Vec<&String> = card
        .changes
        .iter()
        .flat_map(|change| change.saved.lines.iter().chain(&change.draft.lines))
        .collect();
    assert!(
        lines.iter().all(|line| !line.contains("private-reference")),
        "{lines:?}"
    );
    assert_eq!(card.changes[0].draft.lines, [words::KEY_LOADING]);
    assert!(
        card.changes[1]
            .draft
            .lines
            .contains(&format!("key: {}", words::KEY_LOADING)),
        "{:?}",
        card.changes[1].draft.lines
    );
}

/// The projects a plan names come once each, rows first, then the ones it
/// says it affects.
#[test]
fn the_projects_a_plan_names_come_once_each_in_its_order() {
    let level = Level::Workspace("W".into());
    let plan = Synthetic::scoped("demo", &level)
        .fields(json!([
            row(
                "demo",
                Some("B"),
                "/limit",
                (Some(json!(1)), "default"),
                (Some(json!(2)), "workspace")
            ),
            row(
                "demo",
                Some("A"),
                "/limit",
                (Some(json!(1)), "default"),
                (Some(json!(2)), "workspace")
            ),
        ]))
        .set("/affected_projects", json!(["A", "C", "B"]))
        .plan("readers");
    assert_eq!(shown::readers(&plan), ["B", "A", "C"]);
}

/// The comparison after the saved settings changed: Now saved is the
/// latest complete read, and Your draft is the edit, or for a removal the
/// value and source the scope would inherit from that same read.
#[test]
fn the_comparison_sets_the_settings_saved_now_beside_the_draft() {
    let (mut state, mut reads, _, key, _) = setup();
    let read = start(&mut reads, &key);
    for (half, effective, sources) in [
        (
            Half::Shown,
            json!({"limit": 7}),
            json!({"/limit": "workspace"}),
        ),
        (
            Half::Above,
            json!({"limit": 1}),
            json!({"/limit": "default"}),
        ),
    ] {
        let mut show = test_data::show(&read, half, 3, effective, sources);
        if matches!(half, Half::Shown) {
            // The workspace's own file holds the 7, so taking it out is a
            // change of its own.
            test_data::layer(&mut show, "workspace", Some("W"), None, json!({"limit": 7}));
        }
        assert!(reads.receive(&mut state, &read, half, Some(show)));
    }
    let [set] = compared(&state, &reads, &key).try_into().ok().unwrap();
    assert_eq!(set.path, "/limit");
    assert_eq!(set.saved.lines, ["7"]);
    assert_eq!(set.saved.source.as_deref(), Some("Set here"));
    assert_eq!(set.draft.lines, ["4"]);
    assert_eq!(set.draft.source.as_deref(), Some("Set here"));
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage("/limit", EditAction::Remove)
    );
    let [removed] = compared(&state, &reads, &key).try_into().ok().unwrap();
    assert_eq!(removed.draft.lines, ["1"]);
    assert_eq!(removed.draft.source.as_deref(), Some("Default"));
}

/// Without a complete read there is nothing to compare: no side is made up.
#[test]
fn nothing_is_compared_before_the_level_is_read() {
    let (state, _, _, key, _) = setup();
    assert!(compared(&state, &levels::Reads::default(), &key).is_empty());
}
