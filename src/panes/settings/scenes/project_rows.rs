//! Magic Context's nightly maintenance for one project, on that project's
//! Settings page: the person's own settings for the project, kept in a map
//! keyed by project ids that the module marks (`x-ck-key-kind:
//! project_ref`), drawn by the app's own rows for such maps.
//!
//! The declaration is the one Magic Context serves with its bundled memory
//! packs (`fixtures/mc-settings-tasks-v2`), with the map's mark and the
//! task schedules' kind the module serves today, and every object's
//! members in name order, as the daemon serves Magic Context's schema (see
//! [`served`]). The registry, the settings read at each scope and the
//! watch are recorded replies held in memory; nothing is sent or saved.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::editing;
use alfonso_core::wire::settings::{DraftKey, Level, Schema, Show, WatchEvent};
use serde_json::{Value, json};

use super::super::sample;
use super::capy;
use crate::source::settings_reads::{Driver, take_registry, take_watch};
use crate::state::App;

pub(in crate::panes::settings) const MODULE: &str = "magic-context";
/// The map of each project's own maintenance settings.
pub(in crate::panes::settings) const MAP: &str = "/dreamer/project_settings";
/// The pattern the map's keys take, as the module declares it.
const KEYS: &str = "^pj-[0-9a-f]{16}$";
/// Atlas Web's project id, in the form the map's keys take.
pub(in crate::panes::settings) const ATLAS: &str = "pj-a71a5c0e2b9d4f63";
pub(in crate::panes::settings) const ATLAS_NAME: &str = "Atlas Web";
/// Another project of the same workspace.
pub(in crate::panes::settings) const BILLING: &str = "pj-0c4e9b2d7a15f386";
pub(in crate::panes::settings) const STUDIO: &str = "w-studio";
/// The generation of the sample roster, which every read here is made at.
const GENERATION: u64 = 3;

/// One picture.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::panes::settings) enum State {
    /// Everywhere's page: the stack-wide choice, and no project's rows.
    Everywhere,
    /// Atlas Web's page with nothing of its own saved: both rows show the
    /// module's defaults.
    Follow,
    /// Atlas Web's page with its own maintenance on and two branches.
    Override,
    /// The page of Atlas Web's branches, opened from its row.
    Branches,
}

/// The pointer of one member of `project`'s own entry.
pub(in crate::panes::settings) fn member(project: &str, name: &str) -> String {
    editing::join(&editing::join(MAP, project), name)
}

pub(in crate::panes::settings) fn show(s: &mut App, state: State) {
    show_declared(s, state, served());
}

/// The picture of `state` drawn over the declaration `schema`.
pub(in crate::panes::settings) fn show_declared(s: &mut App, state: State, schema: Schema) {
    let page = match state {
        State::Branches => Page::Values(MODULE.into(), member(ATLAS, "branches")),
        _ => Page::Module(MODULE.into()),
    };
    capy::open(s, page, Depth::Advanced, true, false);
    let saved = match state {
        State::Everywhere | State::Follow => json!({}),
        State::Override | State::Branches => json!({"dreamer": {"project_settings": {
            (ATLAS): {"maintenance": "on", "branches": ["stable", "release"]}
        }}}),
    };
    install(s, schema, saved);
    if state != State::Everywhere {
        let first = s.windows.first_id();
        super::super::opening_level(s, first, Some((ATLAS.into(), ATLAS_NAME.into())));
        project_pair(s, MODULE, ATLAS);
    }
}

/// Magic Context's declaration with the map's mark, in the order of the
/// module's bundled file except that the entry lists its branches before
/// its maintenance, as the module serves it; each task schedule says it is
/// one. [`served`] gives every member in the order the daemon serves it.
pub(in crate::panes::settings) fn declaration() -> Schema {
    let mut raw: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/mc-settings-tasks-v2/settings-schema.json"
    ))
    .expect("the pinned declaration");
    let dreamer = &mut raw["properties"]["dreamer"]["properties"];
    dreamer["project_settings"]["x-ck-key-kind"] = json!("project_ref");
    let entry = dreamer["project_settings"]["patternProperties"][KEYS]["properties"]
        .as_object_mut()
        .expect("the entry's members");
    if let Some(maintenance) = entry.remove("maintenance") {
        entry.insert("maintenance".into(), maintenance);
    }
    for task in dreamer["tasks"]["properties"]
        .as_object_mut()
        .expect("the tasks")
        .values_mut()
    {
        task["properties"]["schedule"]["x-ck-kind"] = json!("schedule");
    }
    decode(raw)
}

/// [`declaration`] as the daemon serves it: the same members, with every
/// object's members in name order. The live read of Magic Context's
/// schema (`fixtures/settings-census/magic-context.schema.json`) and the
/// Background maintenance section the module emits list their members that
/// way, whatever order the module's bundled file gives them. The app
/// itself reorders nothing: this is the order it is handed.
pub(in crate::panes::settings) fn served() -> Schema {
    decode(in_name_order(declaration().raw))
}

/// `value` with the members of each object in it in name order; lists
/// keep their own order.
fn in_name_order(value: Value) -> Value {
    match value {
        Value::Object(members) => {
            let mut members: Vec<(String, Value)> = members.into_iter().collect();
            members.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(
                members
                    .into_iter()
                    .map(|(name, value)| (name, in_name_order(value)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.into_iter().map(in_name_order).collect()),
        other => other,
    }
}

/// `raw` as the module's declaration.
pub(in crate::panes::settings) fn decode(raw: Value) -> Schema {
    alfonso_core::wire::settings::decode_schema(
        json!({"module_id": MODULE, "schema_digest": "project-rows", "schema": raw})
            .to_string()
            .as_bytes(),
    )
    .expect("the declaration decodes")
}

/// The registry's listing: the workspace Studio with Atlas Web and
/// Billing.
pub(in crate::panes::settings) fn listing() -> alfonso_core::wire::projects::Listing {
    serde_json::from_value(json!({
        "workspaces": [{"workspaceId": STUDIO, "name": "Studio"}],
        "projects": [
            {"projectId": ATLAS, "workspaceId": STUDIO, "name": ATLAS_NAME},
            {"projectId": BILLING, "workspaceId": STUDIO, "name": "Billing"}
        ]
    }))
    .expect("a registry listing")
}

/// Installs `schema` with the person's own file saving `saved`, then a
/// live watch and the registry's listing: what proves a project's rows.
pub(in crate::panes::settings) fn install(s: &mut App, schema: Schema, saved: Value) {
    let (schema, mut user) = sample::with_user(schema, saved);
    capy::values(&mut user);
    user.base_generation = GENERATION;
    sample::install(s, (schema, user));
    let roster = s
        .data
        .settings
        .modules
        .clone()
        .and_then(Result::ok)
        .expect("the roster");
    take_watch(&mut s.data, WatchEvent::Resync(roster));
    take_registry(&mut s.data, Some(listing()));
}

/// The reads of `project`'s page of `module`: its project file's level
/// over the workspace's, and the person's own file, which holds the
/// project's own rows, as Everywhere reads it, all at the generation
/// Everywhere's read was made at.
pub(in crate::panes::settings) fn project_pair(s: &mut App, module: &str, project: &str) {
    let schema = s.data.settings.schemas[module]
        .as_ref()
        .expect("the declaration")
        .clone();
    let user = Driver::level_reads(&s.data)
        .shown(&s.data.settings, &DraftKey::new(module, Level::User))
        .expect("Everywhere's read")
        .clone();
    let generation = user.base_generation;
    let at = |show: &mut Show, through: &str| {
        show.base_generation = generation;
        show.through = Some(through.into());
    };
    let (_, mut shown) = sample::with_defaults(schema.clone());
    shown.project_id = Some(project.into());
    shown.base_generation = generation;
    let mut above = shown.clone();
    at(&mut above, "workspace");
    let key = DraftKey::new(module, Level::Project(project.into()));
    Driver::sample_shows(&mut s.data, &key, shown, above);
    let (_, mut above) = sample::with_defaults(schema);
    at(&mut above, "fleet");
    let personal = DraftKey::personal_project(module, project);
    Driver::sample_shows(&mut s.data, &personal, user, above);
}

#[cfg(all(test, tests_in = "settings"))]
mod tests;
