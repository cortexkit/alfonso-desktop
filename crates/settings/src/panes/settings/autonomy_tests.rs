//! The number Fonsos go by for unanswered questions, as Settings drafts it:
//! only that setting in its served shape gets the stricter box, an emptied
//! box holds back review without words, and its row never offers to save
//! the default at the level shown.

use serde_json::{Value, json};

use super::*;
use crate::panes::settings::editing::{Draft, known_field};
use crate::panes::settings::forms::Position;
use crate::panes::settings::levels::{Half, Reads, test_data as reply};
use crate::panes::settings::review::{LevelReview, Owner, Waiting};
use crate::panes::settings::rows::{LevelRows, RowRole, Tag};
use crate::panes::settings::state::SettingsState;
use crate::wire::settings::{
    DraftKey, EditAction, Level as Scope, Schema, decode_schema, plan_request,
};

/// The number as Agent Coordination serves it: written here, not copied
/// from a recording.
fn served() -> Value {
    json!({
        "type": "number", "minimum": 0, "maximum": 1, "default": 0,
        "title": "If you don\u{2019}t answer",
        "description": "At 0, the Fonso always waits.",
        "x-ck-layers": ["user", "workspace", "project"]
    })
}

fn schema_with(module: &str, digest: &str, level: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module, "schema_digest": digest,
            "schema": {"type": "object", "properties": {
                "autonomy": {"type": "object", "title": "Questions",
                    "properties": {"level": level}},
                "other": {"type": "integer", "default": 1}
            }}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn eligible_in(module: &str, level: Value) -> bool {
    let schema = schema_with(module, "test", level);
    eligible(module, known_field(&schema, PATH).unwrap())
}

/// A page of the module at `scope`, whose settings shown hold `shown` with
/// `sources`, `here` at the level shown, and `above` from the level above.
fn page(
    scope: Scope,
    level: Value,
    shown: Value,
    sources: Value,
    here: Value,
    above: Value,
) -> (SettingsState, Reads, DraftKey) {
    let key = DraftKey::new(MODULE, scope.clone());
    let mut state = SettingsState::default();
    crate::panes::settings::state::take_schema(
        &mut state,
        MODULE.into(),
        Ok(schema_with(MODULE, "first", level)),
    );
    let mut reads = Reads::default();
    let read = reads.begin(key.clone(), None, &[], 0).unwrap();
    let mut show = reply::show(&read, Half::Shown, 3, shown, sources.clone());
    let project = match &scope {
        Scope::Project(id) => Some(id.as_str()),
        _ => None,
    };
    reply::layer(&mut show, scope.layer(), None, project, here);
    let above = reply::show(&read, Half::Above, 3, above, sources);
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(show)));
    assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
    assert!(reads.pair(&state, &key).is_some());
    (state, reads, key)
}

/// Everywhere's page with nothing set: the number is the default 0.
fn fresh() -> (SettingsState, Reads, DraftKey) {
    page(
        Scope::User,
        served(),
        json!({"autonomy": {"level": 0}, "other": 1}),
        json!({}),
        json!({}),
        json!({"autonomy": {"level": 0}, "other": 1}),
    )
}

fn type_in(state: &mut SettingsState, key: &DraftKey, path: &str, text: &str) {
    assert!(state.draft_forms(key).unwrap().type_value(path, text));
}

fn draft<'a>(state: &'a SettingsState, key: &DraftKey) -> &'a Draft {
    &state.drafts[key]
}

fn edits(state: &SettingsState, key: &DraftKey) -> Value {
    plan_request(draft(state, key).held(), Default::default())["edits"].clone()
}

/// One Everywhere edit in a Settings review request.
fn set(path: &str, value: Value) -> Value {
    json!({"layer": "user", "module_id": MODULE, "path": path, "set": value})
}

fn line(
    state: &SettingsState,
    reads: &Reads,
    key: &DraftKey,
) -> crate::panes::settings::rows::LevelLine {
    let schema = state.schemas[MODULE].as_ref().unwrap();
    LevelRows::new(state, reads, key, &[]).unwrap().line(
        known_field(schema, PATH).unwrap(),
        PATH,
        RowRole::Field(Position::Row),
        "Agent Coordination",
    )
}

#[test]
fn only_the_served_number_from_0_to_1_is_drawn_as_the_level() {
    assert!(eligible_in(MODULE, served()));
    assert!(!eligible_in("demo", served()), "another module's setting");
    for (name, value) in [
        ("maximum", json!(100)),
        ("minimum", json!(-1)),
        ("type", json!("integer")),
        ("enum", json!([0, 0.4, 0.9, 1])),
        ("exclusiveMaximum", json!(1)),
        ("x-ck-kind", json!("percent")),
        ("x-ck-unit", json!("ms")),
    ] {
        let mut level = served();
        level[name] = value;
        assert!(!eligible_in(MODULE, level), "{name}");
    }
    let mut unbounded = served();
    unbounded.as_object_mut().unwrap().remove("maximum");
    assert!(!eligible_in(MODULE, unbounded), "no upper bound served");
}

#[test]
fn the_box_stages_the_exact_number_typed_and_keeps_partial_text() {
    let (mut state, _, key) = fresh();
    for (typed, kept, staged) in [
        ("0.372", None, json!([set(PATH, json!(0.372))])),
        ("0,350", Some("0,350"), json!([set(PATH, json!(0.35))])),
        (".4", Some(".4"), json!([set(PATH, json!(0.4))])),
        ("1", None, json!([set(PATH, json!(1))])),
        (
            "0.3723456789012345",
            None,
            json!([set(PATH, json!(0.3723456789012345))]),
        ),
    ] {
        type_in(&mut state, &key, PATH, typed);
        assert_eq!(draft(&state, &key).typed_text(PATH), kept, "{typed}");
        assert!(draft(&state, &key).issues().is_empty(), "{typed}");
        assert_eq!(edits(&state, &key), staged, "{typed}");
    }
    // "0." is on the way to a number, and reads as 0: the number shown, so
    // nothing is staged, but the box keeps the dot.
    type_in(&mut state, &key, PATH, "0.");
    assert_eq!(draft(&state, &key).typed_text(PATH), Some("0."));
    assert!(draft(&state, &key).held().is_empty());
}

#[test]
fn signs_exponents_groups_and_out_of_range_text_stage_nothing() {
    let (mut state, _, key) = fresh();
    type_in(&mut state, &key, PATH, "0.5");
    for typed in [
        "0,", "1,0001", "1,234", "-0", "+0.2", "1e-2", "1.5", "0. 4", "abc",
    ] {
        type_in(&mut state, &key, PATH, typed);
        let draft = draft(&state, &key);
        assert_eq!(draft.typed_text(PATH), Some(typed), "kept as typed");
        assert!(draft.held().is_empty(), "{typed} stages nothing");
        assert_eq!(draft.issues()[PATH].reason, INVALID, "{typed}");
    }
    // An ordinary number in the same draft still reads its digit groups.
    type_in(&mut state, &key, "/other", "1,000");
    assert_eq!(
        draft(&state, &key).held()[0].action,
        EditAction::Set(json!(1000))
    );
}

#[test]
fn an_emptied_box_holds_back_review_without_words_and_keeps_other_edits() {
    let (mut state, reads, key) = fresh();
    type_in(&mut state, &key, "/other", "5");
    type_in(&mut state, &key, PATH, "0.6");
    assert!(state.draft_plan_inputs(&key).is_some());
    type_in(&mut state, &key, PATH, "");
    let held = draft(&state, &key);
    assert_eq!(held.typed_text(PATH), Some(""));
    assert_eq!(held.issues()[PATH].reason, EMPTIED);
    assert_eq!(
        edits(&state, &key),
        json!([set("/other", json!(5))]),
        "the other setting stays staged; the emptied box stages nothing"
    );
    assert!(state.draft_plan_inputs(&key).is_none());
    assert!(matches!(
        LevelReview::default().begin(&state, &reads, &key, Owner(1)),
        Err(Waiting::Invalid(1))
    ));
    // The row reads as edited, never as a setting to fix.
    assert_eq!(line(&state, &reads, &key).tag, Some(Tag::Edited));

    type_in(&mut state, &key, PATH, "0.9");
    assert!(draft(&state, &key).issues().is_empty());
    assert_eq!(
        edits(&state, &key),
        json!([set("/other", json!(5)), set(PATH, json!(0.9))])
    );
    assert!(
        LevelReview::default()
            .begin(&state, &reads, &key, Owner(1))
            .is_ok()
    );
}

#[test]
fn the_slider_stages_its_stop_and_the_number_shown_changes_nothing() {
    use crate::panes::autonomy_level::{CHECKPOINT, Level};
    let (mut state, _, key) = fresh();
    let mut forms = state.draft_forms(&key).unwrap();
    assert!(forms.stage_level(PATH, Level::MIN));
    assert!(forms.draft().held().is_empty(), "0 is the number shown");
    assert!(forms.stage_level(PATH, CHECKPOINT));
    assert!(forms.stage_level(PATH, Level::MAX));
    assert_eq!(edits(&state, &key), json!([set(PATH, json!(1))]));
    let mut forms = state.draft_forms(&key).unwrap();
    assert!(forms.stage_level(PATH, Level::MIN), "changed back");
    assert!(forms.draft().held().is_empty());
    assert!(
        !forms.stage_level("/other", CHECKPOINT),
        "only the number takes a level"
    );
}

#[test]
fn typing_is_read_again_by_the_level_rules_once_a_new_schema_serves_the_number() {
    // An older shape keeps the ordinary box, which reads digit groups.
    let mut older = served();
    older["maximum"] = json!(10_000);
    let (mut state, _, key) = page(
        Scope::User,
        older,
        json!({"autonomy": {"level": 0}}),
        json!({}),
        json!({}),
        json!({"autonomy": {"level": 0}}),
    );
    type_in(&mut state, &key, PATH, "1,000.50");
    assert_eq!(
        draft(&state, &key).held()[0].action,
        EditAction::Set(json!(1000.5))
    );
    assert!(crate::panes::settings::state::take_schema(
        &mut state,
        MODULE.into(),
        Ok(schema_with(MODULE, "second", served())),
    ));
    let draft = draft(&state, &key);
    assert!(
        draft.held().is_empty(),
        "\"1,000.50\" is no number from 0 to 1"
    );
    assert_eq!(draft.typed_text(PATH), Some("1,000.50"));
    assert_eq!(draft.issues()[PATH].reason, INVALID);
}

#[test]
fn an_inherited_or_default_number_offers_no_reset_and_a_saved_one_is_taken_out() {
    // A project following Everywhere's 0.4: the row says where it comes
    // from, and has no arrow that would save 0 at the project.
    let project = Scope::Project("P".into());
    let (state, reads, key) = page(
        project.clone(),
        served(),
        json!({"autonomy": {"level": 0.4}}),
        json!({PATH: "user"}),
        json!({}),
        json!({"autonomy": {"level": 0.4}}),
    );
    let inherited = line(&state, &reads, &key);
    assert!(inherited.reset.is_none() && inherited.clear.is_none());
    assert!(matches!(inherited.tag, Some(Tag::Inherited { .. })));
    // The same row in another shape keeps its ordinary reset.
    let mut older = served();
    older["maximum"] = json!(100);
    let (state, reads, key) = page(
        project.clone(),
        older,
        json!({"autonomy": {"level": 0.4}}),
        json!({PATH: "user"}),
        json!({}),
        json!({"autonomy": {"level": 0.4}}),
    );
    assert_eq!(
        line(&state, &reads, &key).reset.map(|reset| reset.action),
        Some(EditAction::Set(json!(0)))
    );

    let (state, reads, key) = fresh();
    let default = line(&state, &reads, &key);
    assert!(default.reset.is_none() && default.clear.is_none());

    // A number saved here: its arrow takes it out.
    let (mut state, reads, key) = page(
        project,
        served(),
        json!({"autonomy": {"level": 0.372}}),
        json!({PATH: "project"}),
        json!({"autonomy": {"level": 0.372}}),
        json!({"autonomy": {"level": 0.4}}),
    );
    let saved = line(&state, &reads, &key);
    assert!(saved.reset.is_none());
    assert_eq!(saved.clear.unwrap().value, Some(json!(0.4)));
    assert!(
        state
            .draft_forms(&key)
            .unwrap()
            .stage(PATH, EditAction::Remove)
    );
    assert_eq!(
        edits(&state, &key),
        json!([{
            "layer": "project", "module_id": MODULE, "project_id": "P",
            "path": PATH, "remove": true
        }])
    );
}

/// The answer for a Fonso's project already has the levels over it, so one
/// read says which number holds. The person's own never stands in for a
/// project whose settings were refused, nor an old answer for a failed read.
#[test]
fn a_fonso_that_follows_settings_goes_by_its_projects_answer() {
    let level = |state: &SettingsState, reads: &Reads, key: &DraftKey| {
        standing(state, reads, key).map(|level| level.to_string())
    };
    assert_eq!(followed(None).level, Scope::User);
    assert_eq!(followed(Some("")).level, Scope::User);
    let key = followed(Some("P"));
    assert_eq!(key.level, Scope::Project("P".into()));
    assert_eq!(
        level(&SettingsState::default(), &Reads::default(), &key),
        None,
        "nothing was read yet"
    );

    let (mut state, mut reads, key) = page(
        Scope::Project("P".into()),
        served(),
        json!({"autonomy": {"level": 0.4}}),
        json!({PATH: "user"}),
        json!({}),
        json!({"autonomy": {"level": 0.4}}),
    );
    assert_eq!(level(&state, &reads, &key).as_deref(), Some("0.4"));

    let modules = |refused: Value| {
        let row = |project: Option<&str>, error: Value| {
            json!({
                "module_id": MODULE, "project_id": project, "gated": true,
                "status": "adopted", "file_error": error
            })
        };
        crate::wire::settings::decode_modules(
            &serde_json::to_vec(&json!({
                "stamped": false,
                "modules": [row(None, Value::Null), row(Some("P"), refused)]
            }))
            .unwrap(),
        )
        .unwrap()
    };
    state.modules = Some(Ok(modules(
        json!({"code": "invalid", "message": "It can\u{2019}t be read."}),
    )));
    assert_eq!(level(&state, &reads, &key), None, "refused in the project");
    state.modules = Some(Ok(modules(Value::Null)));
    assert_eq!(level(&state, &reads, &key).as_deref(), Some("0.4"));

    let again = reads.begin(key.clone(), None, &[], 0).unwrap();
    assert_eq!(
        level(&state, &reads, &key).as_deref(),
        Some("0.4"),
        "the number stands while it is read again"
    );
    reads.receive(&mut state, &again, Half::Shown, None);
    assert_eq!(level(&state, &reads, &key), None, "that read failed");
}
