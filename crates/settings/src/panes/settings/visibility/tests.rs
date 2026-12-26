use serde_json::{Value, json};

use super::*;
use crate::appearance::{Accent, Theme};
use crate::input::Keys;
use crate::panes::settings::levels::{Half, Reads, test_data};
use crate::panes::settings::review::test_plans::{Synthetic, row};
use crate::panes::settings::review::{LevelReview, Owner, PlanAnswer, Waiting};
use crate::panes::settings::{MODULES_HEADING, foot, form_sections, step_nav, validation};
use crate::wire::settings::{EditAction, Level, decode_modules, decode_schema};

const HERE: Owner = Owner(1);
const LIMIT: &str = "/remote_exec/max_parallel";
const WORKERS: &str = "/remote_exec/workers";
const EXTRA: &str = "/remote_exec_extra";

fn module(id: &str) -> Page {
    Page::Module(id.into())
}

fn setting(id: &str, path: &str) -> search::Goal {
    search::Goal::Setting {
        module: id.into(),
        path: path.into(),
    }
}

fn properties() -> Value {
    json!({
        "remote_exec": {"type":"object", "title":"Remote Execution", "properties":{
            "max_parallel":{"type":"integer", "title":"Maximum Parallel", "default":1},
            "workers":{"type":"array", "title":"Remote Worker Names", "items":{"type":"string"}}
        }},
        "remote_exec_extra":{"type":"integer", "title":"Extra Processes", "default":3},
        "local":{"type":"object", "title":"Local", "properties":{
            "remote_exec":{"type":"boolean", "title":"Nested Local Switch", "default":true}
        }}
    })
}

fn set_schema(state: &mut SettingsState, id: &str, properties: Value) {
    let schema = decode_schema(
        json!({"module_id": id, "schema_digest":"same-digest",
            "schema": {"properties": properties}})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    state.schemas.insert(id.into(), Ok(schema));
}

fn fixture() -> SettingsState {
    let mut state = SettingsState {
        modules: Some(Ok(decode_modules(
            br#"{"stamped":true,"modules":[
            {"module_id":"motor","display_name":"Build Tools","status":"adopted","gated":true},
            {"module_id":"other","display_name":"Build Tools","status":"adopted","gated":true},
            {"module_id":"aft","display_name":"Agent Tools","status":"adopted","gated":true},
            {"module_id":"prefrontal","display_name":"Task Tools","status":"adopted","gated":true}
        ]}"#,
        )
        .unwrap())),
        ..SettingsState::default()
    };
    for id in ["motor", "other", "aft", "prefrontal"] {
        set_schema(&mut state, id, properties());
    }
    state
}

#[test]
fn visibility_matches_components_and_module_ids_not_titles_or_prefixes() {
    let hidden = Visibility::default();
    let shown = Visibility::new(true);
    for id in ["aft", "prefrontal"] {
        assert!(hidden.module_allowed(id));
        assert!(!hidden.field_allowed(id, REMOTE_EXEC));
        assert!(!hidden.field_allowed(id, "/remote_exec/list/0/~1escaped~0name"));
        assert!(
            !hidden.edit_allowed(id, ""),
            "a root edit covers the hidden group"
        );
        assert!(hidden.edit_allowed(id, EXTRA));
        assert!(hidden.edit_allowed(id, "/local/remote_exec"));
        assert!(hidden.edit_allowed(id, "/remote_exec~1child"));
        assert!(shown.edit_allowed(id, LIMIT));
        assert_ne!(hidden.cache_key(id), shown.cache_key(id));
    }
    assert!(!hidden.module_allowed("motor"));
    assert!(!hidden.edit_allowed("motor", EXTRA));
    assert!(shown.module_allowed("motor"));
    assert_ne!(hidden.cache_key("motor"), shown.cache_key("motor"));
    for id in [
        "other",
        "motor-extra",
        "aft-extra",
        "Aft",
        "prefrontal-extra",
    ] {
        assert!(hidden.edit_allowed(id, LIMIT));
        assert_eq!(hidden.cache_key(id), shown.cache_key(id));
    }
}

#[test]
fn visibility_projects_before_grouping_without_rewriting_the_schema() {
    let state = fixture();
    let original = state.schemas["aft"].as_ref().unwrap();
    let hidden = Visibility::default();
    let visible = hidden.schema(original).unwrap();
    assert_eq!(
        form_sections(&visible.fields)
            .iter()
            .map(|section| (section.key.as_str(), section.fields[0].pointer.as_str()))
            .collect::<Vec<_>>(),
        [("", EXTRA), ("/local", "/local/remote_exec")]
    );
    let nested = editing::known_field(&visible, "/local/remote_exec").unwrap();
    assert_eq!(
        nested.default,
        Some(json!(true)),
        "the module still supplies its default"
    );
    let restored = Visibility::new(true).schema(original).unwrap();
    let rows: usize = form_sections(&restored.fields)
        .iter()
        .map(|section| section.fields.len())
        .sum();
    assert_eq!(rows, 4, "both hidden settings are back");
    assert!(editing::known_field(&restored, LIMIT).is_some());
    assert_eq!(visible.schema_digest, restored.schema_digest);
    assert_eq!(visible.raw, restored.raw);
    assert!(
        hidden
            .schema(state.schemas["motor"].as_ref().unwrap())
            .is_none()
    );
    assert!(matches!(
        hidden.schema(state.schemas["other"].as_ref().unwrap()),
        Some(Cow::Borrowed(_))
    ));
}

/// A module can keep a setting it marks hidden, as for a computer whose
/// file still holds it. With no other one it is listed like a module
/// without settings: not at all.
#[test]
fn a_module_with_only_hidden_settings_has_no_page() {
    let mut state = fixture();
    let old = json!({"type": "object", "title": "Source", "x-ck-hidden": true, "properties": {}});
    let names = ModuleNames::default();
    for (fields, listed) in [
        (json!({"source": old}), false),
        (
            json!({"source": old, "days": {"type": "integer", "title": "Days"}}),
            true,
        ),
    ] {
        set_schema(&mut state, "aft", fields);
        assert_eq!(super::super::has_settings(&state, "aft"), listed);
        let entries = super::super::ordered_modules(&state, &names);
        assert_eq!(
            entries.iter().any(|entry| entry.row.module_id == "aft"),
            listed
        );
        for eligible in [false, true] {
            let shown = Visibility::new(eligible);
            assert_eq!(shown.has_settings(&state, "aft"), listed, "{eligible}");
            assert_eq!(shown.page_allowed(&state, &module("aft")), listed);
            let pages = shown.form_navigation(&state, &names, false, Listed::default());
            assert_eq!(pages.iter().any(|row| row.page == module("aft")), listed);
        }
    }
}

#[test]
fn visibility_uses_the_empty_schema_rule_for_navigation_and_stale_links() {
    let mut state = fixture();
    let hidden = Visibility::default();
    let shown = Visibility::new(true);
    let names = ModuleNames::default();
    let mut fields = properties();
    set_schema(
        &mut state,
        "aft",
        json!({"remote_exec": fields["remote_exec"].take()}),
    );
    assert!(!hidden.has_settings(&state, "aft"));
    assert!(shown.has_settings(&state, "aft"));
    assert!(!hidden.page_allowed(&state, &module("aft")));
    assert!(!hidden.page_allowed(&state, &Page::Values("prefrontal".into(), WORKERS.into())));
    assert!(!hidden.goal_allowed(&state, &setting("prefrontal", WORKERS)));
    assert!(!hidden.goal_allowed(&state, &search::Goal::Page(module("motor"))));
    assert!(hidden.goal_allowed(&state, &setting("other", WORKERS)));
    assert!(hidden.goal_allowed(&state, &setting("prefrontal", EXTRA)));
    assert!(hidden.goal_allowed(&state, &search::Goal::Control(search::Control::Accent)));
    assert!(shown.page_allowed(&state, &Page::Values("prefrontal".into(), WORKERS.into())));
    let pages = hidden.form_navigation(&state, &names, false, Listed::default());
    assert_eq!(
        pages.iter().map(|row| row.page.clone()).collect::<Vec<_>>(),
        [module("other"), module("prefrontal")]
    );
    assert_eq!(pages[0].label, "Build Tools");
    assert_eq!(pages[0].heading, Some(MODULES_HEADING));
    assert_eq!(pages[1].heading, None);
    assert_eq!(step_nav(&pages, &module("prefrontal"), 1), module("other"));
    assert!(
        shown
            .form_navigation(&state, &names, false, Listed::default())
            .iter()
            .any(|row| row.page == module("aft"))
    );
    state.schemas.remove("aft");
    assert!(
        hidden.has_settings(&state, "aft"),
        "an unread schema stays listed"
    );
    assert_eq!(
        hidden.form_navigation(&state, &names, false, Listed::default())[0].page,
        module("aft")
    );
    assert!(
        !hidden.has_settings(&state, "motor"),
        "even an unread hidden module stays absent"
    );
}

#[test]
fn visibility_filters_search_before_indexing_the_page_and_nested_hits() {
    let state = fixture();
    let sources = search::Sources {
        state: &state,
        reads: &Reads::default(),
        names: &ModuleNames::default(),
        level: &Level::User,
        catalog: search::Catalog::Unavailable,
        app: search::AppValues {
            theme: Theme::Light,
            accent: Accent::Blue,
            icon: None,
            keys: Keys::default(),
            microphone: None,
            mac: false,
            own: Listed::default(),
        },
    };
    for eligible in [false, true, false] {
        let index = search::index_visible(&sources, Visibility::new(eligible));
        let goals = |query| {
            index
                .find(query)
                .found
                .into_iter()
                .map(|item| item.goal)
                .collect::<Vec<_>>()
        };
        let worker_hits = goals("remote worker names");
        let module_hits = goals("build tools");
        assert!(worker_hits.contains(&setting("other", WORKERS)));
        assert!(module_hits.contains(&search::Goal::Page(module("other"))));
        assert_eq!(
            module_hits.contains(&search::Goal::Page(module("motor"))),
            eligible
        );
        for id in ["aft", "prefrontal", "motor"] {
            assert_eq!(
                worker_hits.contains(&setting(id, WORKERS)),
                eligible,
                "{id}"
            );
        }
        assert!(goals("extra processes").contains(&setting("aft", EXTRA)));
        assert!(
            goals("nested local switch").contains(&setting("prefrontal", "/local/remote_exec"))
        );
    }
}

fn read(state: &mut SettingsState, reads: &mut Reads, id: &str) -> DraftKey {
    let key = DraftKey::new(id, Level::User);
    let read = reads.begin(key.clone(), None, &[], 0).unwrap();
    for half in [Half::Shown, Half::Above] {
        let show = test_data::show(
            &read,
            half,
            1,
            json!({"remote_exec":{"max_parallel":1,"workers":["before"]},"remote_exec_extra":3}),
            json!({LIMIT:"default",WORKERS:"default",EXTRA:"default"}),
        );
        assert!(reads.receive(state, &read, half, Some(show)));
    }
    key
}

fn stage(state: &mut SettingsState, key: &DraftKey, path: &str, value: Value) {
    assert!(
        state
            .draft_forms(key)
            .unwrap()
            .stage(path, EditAction::Set(value))
    );
}

#[test]
fn visibility_hides_the_motor_foot_but_retains_the_original_draft() {
    let mut state = fixture();
    let mut reads = Reads::default();
    let key = read(&mut state, &mut reads, "motor");
    stage(&mut state, &key, EXTRA, json!(5));
    let original = state.drafts[&key].clone();
    let hidden = Visibility::default();
    let shown = Visibility::new(true);
    let mut review = LevelReview::default();
    assert_eq!(hidden.draft_count(&state, &module("motor")), 0);
    assert!(
        !hidden.draft_page_allowed(&state, &key),
        "no foot or Discard surface"
    );
    assert_eq!(
        review.available_visible(&state, &reads, &key, HERE, hidden),
        Err(Waiting::NoEdits)
    );
    assert!(
        review
            .begin_visible(&state, &reads, &key, HERE, hidden)
            .is_err()
    );
    assert!(shown.draft_page_allowed(&state, &key));
    assert_eq!(shown.draft_count(&state, &module("motor")), 1);
    assert_eq!(state.drafts[&key], original);
    assert!(
        review
            .available_visible(&state, &reads, &key, HERE, shown)
            .is_ok()
    );
    assert!(review.discard_draft(&mut state, &key, HERE));
    assert!(!state.drafts.contains_key(&key));
}

#[test]
fn visibility_keeps_mixed_draft_counts_without_hidden_names_or_fix_links() {
    let mut state = fixture();
    let mut reads = Reads::default();
    let key = read(&mut state, &mut reads, "aft");
    stage(&mut state, &key, EXTRA, json!(5));
    stage(&mut state, &key, WORKERS, json!(["after"]));
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .type_value(LIMIT, "not a number")
    );
    let draft = &state.drafts[&key];
    let original = draft.clone();
    let schema = state.schemas["aft"].as_ref().unwrap();
    let hidden = Visibility::default();
    let shown = Visibility::new(true);
    assert!(
        hidden.draft_page_allowed(&state, &key),
        "Discard still acts on the entire draft"
    );
    assert!(!hidden.draft_edits_visible(&state, &key));
    assert_eq!(hidden.draft_count(&state, &module("aft")), 2);
    let fixes = validation::fixes_visible(schema, draft, hidden);
    assert!(fixes.first().is_none());
    assert_eq!(fixes.count(), 1);
    assert!(fixes.notice().is_some());
    assert_eq!(
        validation::fixes_visible(schema, draft, shown)
            .first()
            .unwrap()
            .issue
            .path,
        LIMIT
    );
    assert!(foot::other_pages_visible(schema, draft, None, hidden).is_none());
    assert!(
        foot::other_pages_visible(schema, draft, None, shown)
            .unwrap()
            .contains("Remote Worker Names")
    );
    let mut review = LevelReview::default();
    assert_eq!(
        review.available_visible(&state, &reads, &key, HERE, hidden),
        Err(Waiting::Invalid(1))
    );
    assert!(
        review
            .begin_visible(&state, &reads, &key, HERE, hidden)
            .is_err()
    );
    assert_eq!(state.drafts[&key], original);
    assert!(review.discard_draft(&mut state, &key, HERE));
    assert!(!state.drafts.contains_key(&key));
}

#[test]
fn visibility_blocks_an_invalid_only_edit_until_it_is_changed_back() {
    let mut state = fixture();
    let mut reads = Reads::default();
    let key = read(&mut state, &mut reads, "prefrontal");
    let hidden = Visibility::default();
    let mut review = LevelReview::default();
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .type_value(LIMIT, "not a number")
    );
    assert!(state.drafts[&key].held().is_empty());
    assert!(!hidden.draft_edits_visible(&state, &key));
    stage(&mut state, &key, EXTRA, json!(5));
    assert_eq!(state.drafts[&key].held().len(), 1);
    assert!(
        review
            .begin_visible(&state, &reads, &key, HERE, hidden)
            .is_err()
    );
    assert!(state.draft_forms(&key).unwrap().type_value(LIMIT, "01"));
    assert!(state.drafts[&key].issues().is_empty());
    assert_eq!(state.drafts[&key].typed_text(LIMIT), Some("01"));
    assert!(hidden.draft_edits_visible(&state, &key));
    let plan = review
        .begin_visible(&state, &reads, &key, HERE, hidden)
        .unwrap();
    assert_eq!(
        plan.edits.len(),
        1,
        "the first change was taken back by the person"
    );
    assert!(
        !review.retire_hidden(&state, hidden),
        "the surviving edit stays reviewable"
    );
}

#[test]
fn visibility_never_plans_a_visible_subset_of_valid_mixed_edits() {
    let mut state = fixture();
    let mut reads = Reads::default();
    let key = read(&mut state, &mut reads, "aft");
    stage(&mut state, &key, LIMIT, json!(4));
    stage(&mut state, &key, EXTRA, json!(5));
    let mut review = LevelReview::default();
    let hidden = Visibility::default();
    let shown = Visibility::new(true);
    assert!(
        review
            .begin_visible(&state, &reads, &key, HERE, hidden)
            .is_err()
    );
    assert!(review.unsent().is_none());
    let plan = review
        .begin_visible(&state, &reads, &key, HERE, shown)
        .unwrap();
    assert_eq!(plan.edits.len(), 2);
    assert!(review.retire_hidden(&state, hidden));
    assert!(review.unsent().is_none());
    assert_eq!(state.drafts[&key].held().len(), 2);
}

#[test]
fn visibility_blocks_stale_apply_but_does_not_recall_an_approval() {
    let mut state = fixture();
    let mut reads = Reads::default();
    let key = read(&mut state, &mut reads, "prefrontal");
    stage(&mut state, &key, LIMIT, json!(4));
    let mut review = LevelReview::default();
    let shown = Visibility::new(true);
    let hidden = Visibility::default();
    let open = |review: &mut LevelReview| {
        let plan = review
            .begin_visible(&state, &reads, &key, HERE, shown)
            .unwrap();
        review.receive_plan(
            &state,
            &reads,
            &plan.id,
            PlanAnswer::Plan(
                Synthetic::for_key(&key)
                    .fields(json!([row(
                        &key.module_id,
                        None,
                        LIMIT,
                        (Some(json!(1)), "default"),
                        (Some(json!(4)), "user"),
                    )]))
                    .plan("synthetic-remote-builds-plan"),
            ),
        );
        review
            .card_visible(&state, &reads, &key, HERE, shown)
            .unwrap()
            .approve
            .unwrap()
    };
    let pressed = open(&mut review);
    assert!(
        review
            .card_visible(&state, &reads, &key, HERE, hidden)
            .is_none()
    );
    assert!(
        review
            .apply_sent_visible(&state, &reads, &pressed.plan, &pressed.operation, hidden)
            .is_none()
    );
    assert!(review.retire_hidden(&state, hidden));
    assert!(
        review
            .apply_sent_visible(&state, &reads, &pressed.plan, &pressed.operation, shown)
            .is_none()
    );
    let renewed = open(&mut review);
    assert_eq!(renewed.operation, pressed.operation);
    assert!(
        review
            .apply_sent_visible(&state, &reads, &pressed.plan, &pressed.operation, shown)
            .is_none()
    );
    assert!(
        review
            .apply_sent_visible(&state, &reads, &renewed.plan, &renewed.operation, shown)
            .is_some()
    );
    assert!(
        review.retire_hidden(&state, hidden),
        "the review closes; what was already approved is not recalled"
    );
    assert!(
        review.locked(&key),
        "the already-sent approval still owns the draft"
    );
}
