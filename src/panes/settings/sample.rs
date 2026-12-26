//! Settings scenes made from the pinned daemon replies, without a connection.

use std::collections::BTreeMap;

use alfonso_core::panes::settings::{
    self as rules, Page, editing, forms, review, setup as features,
};
use alfonso_core::wire::settings::{
    DraftKey, EditAction, Level, Modules, PlanView, Schema, Show, decode_modules, decode_plan,
    decode_schema, decode_show, decode_watch,
};
use serde_json::{Value, json};

use crate::{source::settings_reads::Driver, state::App, views::SETTINGS_PLACE};

pub(super) const DAEMON: &str = "daemon";
pub(super) const READER: &str = "sample-reader";
pub(super) const EMPTY: &str = "sample-empty";
pub(super) const FLEXIBLE: &str = "sample-flexible";
pub(super) const REFUSED: &str = "a";

macro_rules! sample {
    ($name:literal) => {
        include_bytes!(concat!("../../../fixtures/config-settings-v1/", $name))
    };
}

pub(super) fn pinned_roster() -> Modules {
    decode_modules(sample!("modules.reply.json")).unwrap()
}

pub(super) fn roster() -> Modules {
    let mut modules = pinned_roster();
    let more = decode_modules(&serde_json::to_vec(&json!({
        "stamped": true,
        "modules": [
            {"module_id": "aft", "display_name": "AFT configuration", "status": "adopted", "gated": true, "approved_generation": 1},
            {"module_id": FLEXIBLE, "display_name": "Flexible settings", "status": "adopted", "gated": true},
            {"module_id": EMPTY, "display_name": "Sample module without settings", "status": "adopted", "gated": true},
            {"module_id": "magic-context", "display_name": "Magic Context", "status": "ungated", "gated": false}
        ]
    })).unwrap()).unwrap();
    modules.modules.extend(more.modules);
    modules
}

pub(super) fn reader() -> (Schema, Show) {
    (
        decode_schema(sample!("schema.reply.json")).unwrap(),
        decode_show(sample!("show.reply.json")).unwrap(),
    )
}

#[cfg(test)]
pub(super) fn unreadable() -> Show {
    decode_show(sample!("show.file-error.reply.json")).unwrap()
}

/// A setting's default as the module's default layer holds it: its own,
/// and inside a group, each member's own default over what the group's
/// own default object gives that member.
fn defaults(raw: &Value) -> Option<Value> {
    let own = raw.get("default").cloned();
    let members = raw
        .get("properties")
        .and_then(Value::as_object)
        .map(|properties| {
            properties
                .iter()
                .filter_map(|(key, field)| defaults(field).map(|value| (key.clone(), value)))
                .collect::<serde_json::Map<_, _>>()
        });
    match (own, members) {
        (Some(Value::Object(mut own)), Some(members)) => {
            own.extend(members);
            Some(Value::Object(own))
        }
        (Some(own), _) => Some(own),
        (None, members) => members.map(Value::Object),
    }
}

/// A source for every setting a page draws that holds a value, as the
/// daemon reports them: one per key for a map that holds keys, and none at
/// the map's own pointer then; one at its own pointer for anything else.
/// `layer` names the layer that sets a pointer.
pub(super) fn sources(
    schema: &Schema,
    effective: &Value,
    layer: impl Fn(&str) -> String,
) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for field in rules::form_sections(&schema.fields)
        .into_iter()
        .flat_map(|section| section.fields)
    {
        let Some(value) = effective.pointer(&field.pointer) else {
            continue;
        };
        let keyed = matches!(
            forms::form(field, forms::Position::Row),
            forms::Form::Map(_)
        );
        match value.as_object().filter(|keys| keyed && !keys.is_empty()) {
            Some(keys) => {
                for name in keys.keys() {
                    let path = editing::join(&field.pointer, name);
                    found.insert(path.clone(), layer(&path));
                }
            }
            None => {
                found.insert(field.pointer.clone(), layer(&field.pointer));
            }
        }
    }
    found
}

pub(super) fn with_defaults(schema: Schema) -> (Schema, Show) {
    with_user(schema, json!({}))
}

/// As [`with_defaults`], with `user` saved over the defaults in this
/// computer's own layer, so a draft is measured against what it holds.
pub(super) fn with_user(schema: Schema, user: Value) -> (Schema, Show) {
    let defaults = defaults(&schema.raw).unwrap_or_else(|| json!({}));
    let mut effective = defaults.clone();
    over(&mut effective, &user);
    let sources = sources(&schema, &effective, |_| "default".into());
    let mut layers = vec![json!({"layer": "default", "document": defaults})];
    if user.as_object().is_some_and(|members| !members.is_empty()) {
        layers.push(json!({"layer": "user", "document": user}));
    }
    let show = serde_json::from_value(json!({
        "module_id": schema.module_id, "base_generation": 1, "stamped": true,
        "effective": effective, "sources": sources,
        "layers": layers
    }))
    .unwrap();
    (schema, show)
}

/// Lays `top` over `under`: objects merge member by member, and any other
/// value of `top` replaces what is under it.
fn over(under: &mut Value, top: &Value) {
    match (under, top) {
        (Value::Object(under), Value::Object(top)) => {
            for (name, value) in top {
                over(under.entry(name.clone()).or_insert(Value::Null), value);
            }
        }
        (under, top) => *under = top.clone(),
    }
}

pub(super) fn aft() -> (Schema, Show) {
    with_defaults(
        decode_schema(include_bytes!(
            "../../../fixtures/aft-config-schema/config.schema.aft.json"
        ))
        .unwrap(),
    )
}

pub(super) fn daemon() -> (Schema, Show) {
    let (schema, mut show) =
        with_defaults(decode_schema(sample!("schema-safety-marks.reply.json")).unwrap());
    show.base_generation = 0;
    (schema, show)
}

pub(super) fn flexible() -> (Schema, Show) {
    with_defaults(decode_schema(sample!("schema-flexible.reply.json")).unwrap())
}

pub(super) fn empty() -> (Schema, Show) {
    with_defaults(decode_schema(sample!("schema-empty.reply.json")).unwrap())
}

pub(super) fn install(s: &mut App, (schema, show): (Schema, Show)) {
    let key = DraftKey::new(&schema.module_id, Level::User);
    install_at(s, &key, (schema, show));
}

/// Installs a module's schema and the settings `key`'s page reads, for a
/// page that keeps its own draft of the module (as Spending does).
pub(super) fn install_at(s: &mut App, key: &DraftKey, (schema, show): (Schema, Show)) {
    let (_, mut above) = with_defaults(schema.clone());
    above.base_generation = show.base_generation;
    above.through = Some("fleet".into());
    s.data
        .settings
        .schemas
        .insert(key.module_id.clone(), Ok(schema));
    Driver::sample_shows(&mut s.data, key, show, above);
}

pub(super) fn setup(s: &mut App, page: Page) {
    s.show_view_keyed(SETTINGS_PLACE);
    s.windows.scene_mut().panes.settings.page = page;
    s.data.settings.modules = Some(Ok(roster()));
    for reply in [daemon(), reader(), aft(), flexible(), empty()] {
        install(s, reply);
    }
}

pub(super) fn feature_scene(s: &mut App, on: bool) {
    setup(s, Page::Module("aft".into()));
    let key = DraftKey::new("aft", Level::User);
    if on {
        let mut fold = features::FeatureFold::default();
        let schema = s.data.settings.schemas["aft"].as_ref().unwrap();
        let feature = features::group_features(&schema.fields)
            .find(|feature| feature.group == "/github")
            .unwrap();
        if Driver::press_feature(&mut s.data, &feature, &mut fold, &key, true) {
            s.panes.settings.feature_turned_on = Some(feature.id.clone());
        }
        s.panes.settings.feature_folds.insert(feature.id, fold);
    }
}

pub(super) fn plan(refused: bool) -> PlanView {
    if !refused {
        // The edits the review scenes make: the group's switch off and the
        // limit from 4 to 5, both in this computer's own settings.
        return everywhere_plan(
            READER,
            json!([
                row(
                    READER,
                    "/group/enabled",
                    (json!(true), "user"),
                    (json!(false), "user")
                ),
                row(READER, "/limit", (json!(4), "user"), (json!(5), "user")),
            ]),
        );
    }
    let body: Value = serde_json::from_slice(sample!("plan-refused.json")).unwrap();
    let mut plan = decode_plan(&serde_json::to_vec(&body["reply"]).unwrap()).unwrap();
    for refusal in &mut plan.refusals {
        refusal.module_id = READER.into();
    }
    plan
}

/// The pinned Everywhere edit plan (`plan-edit.json`) made over to
/// `module`: its one write is that module's own settings file and its rows
/// are `rows`; the reply's other members stay as pinned.
pub(super) fn everywhere_plan(module: &str, rows: Value) -> PlanView {
    let mut body: Value = serde_json::from_slice(sample!("plan-edit.json")).unwrap();
    let changeset = &mut body["reply"]["view"]["plan"]["changeset"];
    changeset["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(module);
    changeset["fields"] = rows;
    decode_plan(&serde_json::to_vec(&body["reply"]).unwrap()).unwrap()
}

/// One row of an Everywhere plan, each side a value and its source. A null
/// value is an absent side.
pub(super) fn row(module: &str, path: &str, old: (Value, &str), new: (Value, &str)) -> Value {
    json!({
        "module_id": module, "project_id": null, "path": path,
        "old": {"kind": "value", "value": old.0}, "old_source": old.1,
        "new": {"kind": "value", "value": new.0}, "new_source": new.1,
        "apply": "live", "reasons": []
    })
}

/// The plan for a sample reader draft that sets its limit alone, from the
/// 4 it holds to `value`.
#[cfg(test)]
pub(super) fn limit_plan(value: i64) -> PlanView {
    everywhere_plan(
        READER,
        json!([row(
            READER,
            "/limit",
            (json!(4), "user"),
            (json!(value), "user")
        )]),
    )
}

pub(super) fn editing(s: &mut App, scene: super::Scene) {
    use super::Scene::*;
    setup(s, Page::Module(READER.into()));
    let key = DraftKey::new(READER, Level::User);
    if matches!(scene, Invalid) {
        s.data
            .settings
            .draft_forms(&key)
            .unwrap()
            .type_value("/limit", "not a number");
        return;
    }
    if matches!(scene, Changed) {
        s.data
            .settings
            .draft_forms(&key)
            .unwrap()
            .stage("/limit", EditAction::Set(json!(5)));
        return;
    }
    let state = &mut s.data.settings;
    let long = "extraordinarily_long_name_for_workspace_settings_".repeat(6);
    // The long review changes a text setting whose name is long, so its
    // path and its value are long too; the others turn the group's switch
    // off.
    let (first, value) = if matches!(scene, ReviewLong) {
        let mut properties = serde_json::Map::new();
        properties.insert(long.clone(), json!({"type": "string"}));
        let named = decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": READER, "schema_digest": "",
                "schema": {"properties": properties}
            }))
            .unwrap(),
        )
        .unwrap();
        let schema = state.schemas.get_mut(READER).unwrap().as_mut().unwrap();
        schema.fields.extend(named.fields);
        (editing::join("", &long), json!(long))
    } else {
        ("/group/enabled".to_owned(), json!(false))
    };
    let mut draft = state.draft_forms(&key).unwrap();
    draft.stage(&first, EditAction::Set(value.clone()));
    draft.stage("/limit", EditAction::Set(json!(5)));
    let mut plan = if matches!(scene, ReviewLong) {
        everywhere_plan(
            READER,
            json!([
                row(READER, &first, (Value::Null, "default"), (value, "user")),
                row(READER, "/limit", (json!(4), "user"), (json!(5), "user")),
            ]),
        )
    } else {
        plan(matches!(scene, ReviewRefused))
    };
    let outcome = match scene {
        ReviewWaiting => {
            plan.unstamped = false;
            Some(review::ApplyAnswer::Applied)
        }
        ReviewFailed => Some(review::ApplyAnswer::Refused(
            alfonso_core::wire::settings::refusal_sentence("config_changed_since_review")
                .unwrap()
                .into(),
        )),
        ReviewLong => {
            let row = state
                .modules
                .as_mut()
                .unwrap()
                .as_mut()
                .unwrap()
                .modules
                .iter_mut()
                .find(|row| row.module_id == READER)
                .unwrap();
            row.display_name = Some(long.clone());
            let limit = state
                .schemas
                .get_mut(READER)
                .unwrap()
                .as_mut()
                .unwrap()
                .fields
                .iter_mut()
                .find(|field| field.pointer == "/limit")
                .unwrap();
            limit.title = Some(long.clone());
            plan.fields[1].reasons.push(long.clone());
            Some(review::ApplyAnswer::Refused(long))
        }
        _ => None,
    };
    show_review(s, &key, plan, outcome);
}

pub(super) fn show_review(
    s: &mut App,
    key: &DraftKey,
    plan: PlanView,
    outcome: Option<review::ApplyAnswer>,
) {
    // The sample opens directly on its review, before the first window poll.
    // Record the drawn level now so the poll keeps the review visible.
    *s.windows.scene_mut().panes.settings.drawn.get_mut() = Some(key.clone());
    let window = s.windows.first_id();
    let owner = Driver::owner(s, window);
    Driver::sample_review(&mut s.data, owner, key, plan, outcome);
    if let Some(pane) = super::settings_pane(s, window) {
        crate::dialog::settings_review::open(s, window, pane, key);
    }
}

pub(super) fn refused(s: &mut App) {
    s.show_view_keyed(SETTINGS_PLACE);
    s.windows.scene_mut().panes.settings.page = Page::Module(REFUSED.into());
    for bytes in [
        sample!("project-watch.resync.json").as_slice(),
        sample!("project-watch.change.json").as_slice(),
    ] {
        rules_watch(s, bytes);
    }
    // One workspace file can be refused for all the projects that inherit it.
    let mut change: Value = serde_json::from_slice(sample!("project-watch.change.json")).unwrap();
    change["file_error"]["layer"] = json!("workspace");
    change["file_error"]["path"] = json!("/home/example/repos/workspace/.cortexkit/a.jsonc");
    rules_watch(s, &serde_json::to_vec(&change).unwrap());
    change["project_id"] = json!("A");
    change["file_error"]["message"] = json!("a/A: /limit");
    rules_watch(s, &serde_json::to_vec(&change).unwrap());
    let (mut schema, mut show) = reader();
    schema.module_id = REFUSED.into();
    show.module_id = REFUSED.into();
    install(s, (schema, show));
    install(s, daemon());
}

/// The page of the project `A` while its settings file holds a change that
/// waits for approval.
pub(super) fn project_waits(s: &mut App) {
    use alfonso_core::wire::settings::{Level, Status};
    refused(s);
    let modules = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
    for row in &mut modules.projects {
        row.file_error = None;
        if row.project_id.as_deref() == Some("A") {
            row.status = Status::PendingProposal;
        }
    }
    s.windows.scene_mut().panes.settings.level = Level::Project("A".into());
}

fn rules_watch(s: &mut App, bytes: &[u8]) {
    crate::source::settings_reads::take_watch(&mut s.data, decode_watch(bytes).unwrap().unwrap());
}

pub(super) fn long(s: &mut App) {
    setup(s, Page::Module(FLEXIBLE.into()));
    let long = "extraordinarily_long_name_for_a_workspace_settings_profile_".repeat(7);
    let modules = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
    modules
        .modules
        .iter_mut()
        .find(|row| row.module_id == "aft")
        .unwrap()
        .display_name = Some(long.clone());
    let row = modules
        .modules
        .iter_mut()
        .find(|row| row.module_id == FLEXIBLE)
        .unwrap();
    row.display_name = Some(long.clone());
    row.status_reason = Some(long.clone());
    let schema = s
        .data
        .settings
        .schemas
        .get_mut(FLEXIBLE)
        .unwrap()
        .as_mut()
        .unwrap();
    let field = schema
        .fields
        .iter_mut()
        .find(|field| field.pointer == "/language_server")
        .unwrap();
    field.title = Some(long.clone());
    field.description = Some(long.clone());
    let (schema, mut show) = with_defaults(schema.clone());
    show.effective["language_server"] = json!({"profile": long});
    install(s, (schema, show));
}
