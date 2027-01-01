//! Settings scenes drawn from AFT's schema as pinned in `fixtures/`, showing
//! some of the person's own settings, a group picked in the list, structured
//! per-agent overrides, and a narrow pane.

use alfonso_core::panes::settings::{Page, scenes::SCENES};
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{DraftKey, Level, Schema, Show, decode_schema};
use serde_json::{Value, json};
use subc_client_rs::CatalogList;

use super::sample;
use crate::source::settings_reads::{Driver, take_registry};
use crate::state::App;

/// Which of the AFT page's pictures a scene draws.
#[derive(Clone, Copy)]
pub(crate) enum Aft {
    /// AFT's General group, with AFT's groups listed under it.
    Rest,
    /// The Meaning search group alone, with its providers as a menu.
    Search,
    /// The General group with a per-agent override expanded.
    Edit,
}

pub(super) fn aft(s: &mut App, scene: Aft) {
    sample::setup(s, Page::Module("aft".into()));
    let (mut schema, mut show) = sample::aft();
    // The person's own settings, as the pictures show them.
    set(&mut show, "/disabled_tools", json!([]));
    set(&mut show, "/restrict_to_project_root", json!(true));
    set(&mut show, "/semantic/backend", json!("synapse"));
    set(
        &mut show,
        "/semantic/model",
        json!("qwen3-embedding-0.6b-ane"),
    );
    // A per-agent override sets one key inside the table, not the table.
    show.effective["harnesses"] =
        json!({"opencode": {"bash": {"env": {"CARGO_INCREMENTAL": "1"}}}});
    show.sources.insert(
        "/harnesses/opencode/bash/env/CARGO_INCREMENTAL".into(),
        "user".into(),
    );
    if matches!(scene, Aft::Edit) {
        // Put the expanded entry in the pictured viewport without changing
        // the order used by the live module page.
        schema
            .fields
            .sort_by_key(|field| field.pointer != "/harnesses");
    }
    sample::install(s, (schema, show));
    let state = &mut s.windows.scene_mut().panes.settings;
    match scene {
        // Every section shows on the one page, so the search section is
        // further down the same page as the rest.
        Aft::Rest | Aft::Search => {}
        Aft::Edit => {
            state.open_entries.insert((
                alfonso_core::wire::settings::DraftKey::new(
                    "aft",
                    alfonso_core::wire::settings::Level::User,
                ),
                "/harnesses/opencode".into(),
            ));
        }
    }
}

/// Sets a value in the person's own settings: in what the module sees, and
/// in the person's own file, which is what a removal takes it out of.
pub(super) fn set(show: &mut Show, pointer: &str, value: Value) {
    let parts: Vec<&str> = pointer.trim_start_matches('/').split('/').collect();
    fn put(mut at: &mut Value, parts: &[&str], value: Value) {
        for part in &parts[..parts.len() - 1] {
            at = &mut at[*part];
        }
        at[parts[parts.len() - 1]] = value;
    }
    put(&mut show.effective, &parts, value.clone());
    if !show.layers.iter().any(|layer| layer.layer == "user") {
        show.layers.push(
            serde_json::from_value(json!({"layer": "user", "document": {}}))
                .expect("a layer of the person's own settings"),
        );
    }
    if let Some(layer) = show.layers.iter_mut().find(|layer| layer.layer == "user") {
        put(&mut layer.document, &parts, value);
    }
    show.sources.insert(pointer.into(), "user".into());
}

/// Sets a map in the person's own settings, with one source for each key
/// and none for the map itself, as the daemon reports a map's sources.
pub(super) fn set_keys(show: &mut Show, pointer: &str, value: Value) {
    let names: Vec<String> = value
        .as_object()
        .map(|keys| keys.keys().cloned().collect())
        .unwrap_or_default();
    set(show, pointer, value);
    show.sources.remove(pointer);
    show.sources
        .retain(|path, _| !path.starts_with(&format!("{pointer}/")));
    for name in names {
        show.sources.insert(
            alfonso_core::panes::settings::editing::join(pointer, &name),
            "user".into(),
        );
    }
}

macro_rules! story {
    ($name:literal, $at:literal, $run:expr) => {
        (concat!("settings-story-", $name), |s| {
            let scene = &SCENES[$at];
            debug_assert_eq!(scene.picture, concat!("story-", $name, ".png"));
            ($run)(s);
            story_roster(s);
        })
    };
}

macro_rules! rework {
    ($name:literal, $state:ident) => {
        (concat!("settings-rework-", $name), |s| {
            rework::show(s, rework::State::$state)
        })
    };
}

/// A scene of the Add sheet: `$kind` in `$state`, in the warm appearance
/// when the last word is `warm`.
macro_rules! add_sheet {
    ($name:literal, $kind:ident, $state:ident) => {
        (concat!("settings-add-", $name), |s| {
            add_sheets::show(s, add_sheets::Kind::$kind, add_sheets::State::$state, false)
        })
    };
    ($name:literal, $kind:ident, $state:ident, warm) => {
        (concat!("settings-add-", $name, "-warm"), |s| {
            add_sheets::show(s, add_sheets::Kind::$kind, add_sheets::State::$state, true)
        })
    };
}

mod accounts;
/// A scene of the Settings model choice, by its name in
/// [`model_choice::NAMED`].
macro_rules! model {
    ($name:literal) => {
        (concat!("settings-model-", $name), |s| {
            model_choice::named(s, $name)
        })
    };
}

mod add_sheets;
mod app_icon;
mod approval;
pub(super) mod browser;
pub(super) mod capy;
mod check;
pub(super) mod dependencies;
pub(super) mod file_change;
mod program_change;
#[cfg(test)]
pub(in crate::panes::settings) use program_change::recording as program_recording;
pub(super) mod fleet;
pub(super) mod hints;
mod input;
pub(super) mod licenses;
pub(crate) mod model_choice;
pub(crate) mod model_kinds;
pub(super) mod project_rows;
pub(super) mod review_dialog;
pub(crate) mod rework;
mod safety;
pub(super) mod schedule;
pub(super) mod units;
pub(crate) mod update_all;
pub(crate) mod updates;
pub(crate) use app_icon::APP_ICON_SCENES;
pub(crate) use approval::{APPROVAL_SCENES, offer as protection_offer_scene};
#[cfg(test)]
pub(super) use approval::{CARD_NOT_SENT_SAMPLE, card_not_sent};
pub(crate) use browser::BROWSER_SCENES;
pub(crate) use capy::CAPY_SCENES;
pub(crate) use input::INPUT_SCENES;
pub(crate) use licenses::LICENSES_SCENES;
pub(crate) use model_kinds::MODEL_KINDS_SCENES;
pub(crate) use safety::SAFETY_SCENES;
#[cfg(test)]
pub(super) use safety::left_out_plans;
pub(crate) use update_all::UPDATE_ALL_SCENES;
pub(crate) use updates::UPDATES_SCENES;

/// Appearance beside a whole list of modules, each with its name and icon.
pub(crate) fn appearance_among_modules(s: &mut crate::state::App) {
    let depth = alfonso_core::panes::settings::depth::Depth::Advanced;
    capy::open(s, Page::Appearance, depth, true, true);
}

pub(crate) const STORY_SCENES: &[crate::Scene] = &[
    story!("nav", 0, |s| context(s, Context::Nav)),
    story!("levels", 1, |s| context(s, Context::Levels)),
    story!("switches", 2, switches),
    story!("object", 3, object),
    story!("list", 4, |s| context(s, Context::Tools)),
    story!("per-model", 5, |s| context(s, Context::Models)),
    story!("entries", 6, entries),
    story!("key", 7, |s| context(s, Context::Key)),
    story!("invalid", 8, |s| context(s, Context::Invalid)),
    ("settings-mc-tasks-v2", mc_tasks_v2),
    ("settings-project-rows-everywhere", |s| {
        project_rows::show(s, project_rows::State::Everywhere)
    }),
    ("settings-project-rows-follow", |s| {
        project_rows::show(s, project_rows::State::Follow)
    }),
    ("settings-project-rows-override", |s| {
        project_rows::show(s, project_rows::State::Override)
    }),
    ("settings-project-rows-branches", |s| {
        project_rows::show(s, project_rows::State::Branches)
    }),
    story!("features", 9, |s| sample::feature_scene(s, true)),
    story!("feature-off", 10, |s| sample::feature_scene(s, false)),
    ("settings-hints-table", |s| {
        hints::show(s, hints::Scene::Table)
    }),
    ("settings-hints-per-model", |s| {
        hints::show(s, hints::Scene::PerModel)
    }),
    ("settings-hints-picker", |s| {
        hints::show(s, hints::Scene::Picker)
    }),
    ("settings-hints-folders", |s| {
        hints::show(s, hints::Scene::Folders)
    }),
    ("settings-hints-ordered", |s| {
        hints::show(s, hints::Scene::Ordered)
    }),
    ("settings-schedule-off", |s| {
        schedule::show(s, schedule::Scene::Off)
    }),
    ("settings-schedule-daily", |s| {
        schedule::show(s, schedule::Scene::Daily)
    }),
    ("settings-schedule-weekly", |s| {
        schedule::show(s, schedule::Scene::Weekly)
    }),
    ("settings-schedule-custom", |s| {
        schedule::show(s, schedule::Scene::Custom)
    }),
    ("settings-schedule-bad-time", |s| {
        schedule::show(s, schedule::Scene::BadTime)
    }),
    // Not a picture: long words where the title and the schedule go.
    ("settings-schedule-long", |s| {
        schedule::show(s, schedule::Scene::Long)
    }),
    ("settings-units-plain", |s| {
        units::show(s, units::Scene::Plain)
    }),
    ("settings-units", |s| units::show(s, units::Scene::Units)),
    ("settings-units-typing", |s| {
        units::show(s, units::Scene::Typing)
    }),
    ("settings-units-invalid", |s| {
        units::show(s, units::Scene::Invalid)
    }),
    ("settings-fleet-modules", fleet::modules),
    ("settings-fleet-daemon", fleet::daemon),
    ("settings-fleet-aft", fleet::aft),
    ("settings-fleet-magic-context", fleet::magic_context),
    ("settings-fleet-broca", fleet::broca),
    ("settings-fleet-refused", fleet::prefrontal),
    ("settings-link-dropped", |s| {
        use subc_client_rs::ConnectionState::Dropped;
        fleet::daemon(s);
        s.data.settings.schemas.remove(sample::DAEMON);
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 28,
            ready: 28,
        };
        s.data.health.connection_changed(Dropped);
    }),
    ("settings-fleet-chat-views", fleet::chat_views),
    ("settings-file-waiting", |s| {
        file_change::show(s, file_change::Scene::Waiting)
    }),
    ("settings-file-review", |s| {
        file_change::show(s, file_change::Scene::Review)
    }),
    ("settings-file-checking", |s| {
        file_change::show(s, file_change::Scene::Checking)
    }),
    ("settings-file-changed", |s| {
        file_change::show(s, file_change::Scene::Changed)
    }),
    ("settings-file-review-long", |s| {
        file_change::show(s, file_change::Scene::Long)
    }),
    ("settings-file-review-fonso", |s| {
        file_change::show(s, file_change::Scene::Cedars)
    }),
    ("settings-file-review-nobody", |s| {
        file_change::show(s, file_change::Scene::Nobodys)
    }),
    ("settings-file-review-came-in", |s| {
        file_change::show(s, file_change::Scene::CameIn)
    }),
    ("settings-file-review-several", |s| {
        file_change::show(s, file_change::Scene::Several)
    }),
    ("settings-program-added", |s| {
        program_change::show(s, "added")
    }),
    ("settings-program-path", |s| {
        program_change::show(s, "path-changed")
    }),
    ("settings-program-file", |s| {
        program_change::show(s, "file-changed")
    }),
    ("settings-program-options", |s| {
        program_change::show(s, "options-changed")
    }),
    ("settings-program-removed", |s| {
        program_change::show(s, "removed")
    }),
    ("settings-program-two", |s| {
        program_change::show(s, "two-at-once")
    }),
    ("settings-program-other", |s| {
        program_change::show(s, "reserved-capabilities-changed")
    }),
    ("settings-program-incomplete", |s| {
        program_change::show(s, "incomplete")
    }),
    ("settings-dependencies-unmet", |s| {
        dependencies::show(s, dependencies::Scene::Unmet)
    }),
    ("settings-dependencies-menu", |s| {
        dependencies::show(s, dependencies::Scene::Menu)
    }),
    ("settings-dependencies-shown", |s| {
        dependencies::show(s, dependencies::Scene::Shown)
    }),
    ("settings-dependencies-review", |s| {
        dependencies::show(s, dependencies::Scene::Review)
    }),
    ("settings-dependencies-satisfied", |s| {
        dependencies::show(s, dependencies::Scene::Satisfied)
    }),
    ("settings-dependencies-long", |s| {
        dependencies::show(s, dependencies::Scene::Long)
    }),
    ("settings-scope-project", |s| scope(s, false)),
    ("settings-scope-picker", |s| scope(s, true)),
    ("settings-check-routing", check::routing),
    ("settings-check-task", check::task),
    ("settings-check-rule", check::rule),
    ("settings-check-no-pick", check::no_pick),
    ("settings-check-failed", check::failed),
    ("settings-check-changed", check::changed),
    ("settings-check-long", check::long),
    ("settings-check-titled", check::titled),
    ("settings-file-changes-apply", |s| {
        scope(s, false);
        file_changes_apply(s);
    }),
    ("settings-review-dialog", |s| {
        review_dialog::show(s, review_dialog::Scene::Review)
    }),
    ("settings-review-inherited", |s| {
        review_dialog::show(s, review_dialog::Scene::Inherited)
    }),
    ("settings-review-changed", |s| {
        review_dialog::show(s, review_dialog::Scene::Changed)
    }),
    ("settings-review-dialog-long", |s| {
        review_dialog::show(s, review_dialog::Scene::Long)
    }),
    // The Settings states that have reference pictures, one scene per state;
    // `rework::pictures` pairs each picture with its scene and size.
    rework!("routing", Routing),
    rework!("providers", Providers),
    rework!("anthropic", Anthropic),
    rework!("strategy", Strategy),
    rework!("order", Order),
    rework!("edited", Edited),
    rework!("review", Review),
    rework!("changed", Changed),
    rework!("technical", Technical),
    rework!("models", Models),
    rework!("allowed", Allowed),
    rework!("empty", Empty),
    rework!("tasks", Tasks),
    rework!("simple", Simple),
    rework!("expert", Expert),
    rework!("project", Project),
    rework!("scope", Scope),
    rework!("invalid", Invalid),
    rework!("search", Search),
    rework!("mic", Mic),
    rework!("appearance", Appearance),
    rework!("protection", Protection),
    rework!("unknown", Unknown),
    rework!("menu", Menu),
    // Not a picture: long names wherever a name goes.
    rework!("long", Long),
    // The Add sheet of each kind: just opened, refusing its input, and
    // ready to add, in both appearances. `add_sheets` says what each shows.
    add_sheet!("website-empty", Website, Empty),
    add_sheet!("website-empty", Website, Empty, warm),
    add_sheet!("website-invalid", Website, Invalid),
    add_sheet!("website-invalid", Website, Invalid, warm),
    add_sheet!("website-success", Website, Success),
    add_sheet!("website-success", Website, Success, warm),
    add_sheet!("list-empty", List, Empty),
    add_sheet!("list-empty", List, Empty, warm),
    add_sheet!("list-invalid", List, Invalid),
    add_sheet!("list-invalid", List, Invalid, warm),
    add_sheet!("list-success", List, Success),
    add_sheet!("list-success", List, Success, warm),
    add_sheet!("keyed-empty", Keyed, Empty),
    add_sheet!("keyed-empty", Keyed, Empty, warm),
    add_sheet!("keyed-invalid", Keyed, Invalid),
    add_sheet!("keyed-invalid", Keyed, Invalid, warm),
    add_sheet!("keyed-success", Keyed, Success),
    add_sheet!("keyed-success", Keyed, Success, warm),
    add_sheet!("table-empty", Table, Empty),
    add_sheet!("table-empty", Table, Empty, warm),
    add_sheet!("table-invalid", Table, Invalid),
    add_sheet!("table-invalid", Table, Invalid, warm),
    add_sheet!("table-success", Table, Success),
    add_sheet!("table-success", Table, Success, warm),
    add_sheet!("entry-empty", Entry, Empty),
    add_sheet!("entry-empty", Entry, Empty, warm),
    add_sheet!("entry-invalid", Entry, Invalid),
    add_sheet!("entry-invalid", Entry, Invalid, warm),
    add_sheet!("entry-success", Entry, Success),
    add_sheet!("entry-success", Entry, Success, warm),
    add_sheet!("defaults-empty", Defaults, Empty),
    add_sheet!("defaults-empty", Defaults, Empty, warm),
    add_sheet!("defaults-invalid", Defaults, Invalid),
    add_sheet!("defaults-invalid", Defaults, Invalid, warm),
    add_sheet!("defaults-success", Defaults, Success),
    add_sheet!("defaults-success", Defaults, Success, warm),
    ("settings-add-revealed", add_sheets::revealed),
    ("settings-add-separate-editor", add_sheets::separate_editor),
    ("settings-add-refused", add_sheets::refused),
    ("settings-add-long", add_sheets::long),
    ("settings-mcp-servers", add_sheets::servers),
    // The reference pictures of a preferred account order on Routing's pages,
    // and the states they leave out (see `accounts`).
    ("settings-accounts-route", |s| {
        accounts::show(s, accounts::State::Route)
    }),
    ("settings-accounts-none", |s| {
        accounts::show(s, accounts::State::NoPreference)
    }),
    ("settings-accounts-pick", |s| {
        accounts::show(s, accounts::State::Pick)
    }),
    ("settings-accounts-set", |s| {
        accounts::show(s, accounts::State::Set)
    }),
    ("settings-accounts-rows", |s| {
        accounts::show(s, accounts::State::Rows)
    }),
    ("settings-accounts-refused", |s| {
        accounts::show(s, accounts::State::Refused)
    }),
    // The Settings model choice: the states with reference pictures, then the
    // states they don't draw.
    model!("all"),
    model!("search"),
    model!("error"),
    model!("page"),
    model!("preset"),
    model!("tokens"),
    model!("table"),
    model!("table-workspace"),
    model!("refused"),
    model!("loading"),
    model!("empty"),
    model!("no-match"),
    model!("partial"),
    model!("partial-preset"),
    model!("partial-tokens"),
    model!("partial-table"),
    model!("partial-table-workspace"),
    model!("long"),
    model!("narrow-search"),
    model!("narrow-provider"),
    model!("unavailable"),
];

/// The same page on an installation Subconscious says has no release
/// stamp, with the explanation its bar's lock opens.
fn file_changes_apply(s: &mut App) {
    if let Some(Ok(modules)) = &mut s.data.settings.modules {
        modules.stamped = false;
    }
    let window = s.windows.first_id();
    if let Some(pane) = super::settings_pane(s, window) {
        s.open_dialog(
            window,
            crate::dialog::Dialog::SettingsProtection(super::protection::key(pane)),
        );
    }
}

/// A project's page under many workspaces and projects, some of whose
/// names repeat, with the scope picker open when `open`.
fn scope(s: &mut App, open: bool) {
    context(s, Context::Levels);
    let mut workspaces = vec![json!({"workspaceId": "bakehouse", "name": "Bakehouse"})];
    let mut projects =
        vec![json!({"projectId": "desktop", "workspaceId": "bakehouse", "name": "bakery-orders"})];
    for (w, name) in [
        "Studio",
        "Research",
        "Archive",
        "Website",
        "Notebook",
        "Design",
        "Operations",
        "An unusually long workspace name that runs past the picker’s edge",
    ]
    .into_iter()
    .enumerate()
    {
        workspaces.push(json!({"workspaceId": format!("w{w}"), "name": name}));
        for p in 0..6 {
            let project = if p == 0 {
                "Billing".to_owned()
            } else {
                format!("{name} {p}")
            };
            projects.push(json!({
                "projectId": format!("p{w}-{p}"), "workspaceId": format!("w{w}"), "name": project
            }));
        }
    }
    projects.push(json!({"projectId": "loose", "name": "Billing"}));
    take_registry(
        &mut s.data,
        Some(
            serde_json::from_value(json!({"workspaces": workspaces, "projects": projects}))
                .expect("a registry listing"),
        ),
    );
    if open {
        super::scope_picker::scene(s, "");
    }
}

fn story_roster(s: &mut App) {
    // The disconnected pictures use sample catalog declarations for their roster.
    let rows = [
        ("prefrontal", "Agent Coordination", "network"),
        ("aft", "Agent Foundational Toolkit", "wrench"),
        ("entorhinal", "Fonsos and Projects", "folder-tree"),
        ("striatum", "AI Model Routing", "route"),
        ("cingulate", "Approvals", "shield-check"),
        ("basal", "Automations", "workflow"),
        ("engram", "Backup & Restore", "archive"),
        ("cerebellum", "Browser and Desktop Control", "scan-eye"),
        ("occipital", "Chat Views", "messages-square"),
        ("callosum", "Connected Devices", "monitor-smartphone"),
        ("magic-context", "Context and Memory Manager", "brain"),
        ("claustrum", "Credential Vault", "key-round"),
    ];
    let catalog: CatalogList = serde_json::from_value(json!({
        "generation": 1,
        "modules": rows.map(|(id, name, icon)| {
            let mut entry = json!({
                "module_id": id, "display_name": name, "icon": icon, "roles": [], "control_ops": []
            });
            let own = match id {
                "aft" => Some("AFT"),
                "magic-context" => Some("Magic Context"),
                _ => None,
            };
            if let Some(own) = own {
                entry["module_name"] = json!(own);
            }
            entry
        })
    }))
    .unwrap();
    s.data
        .apply_module_names(ModuleNames::from_catalog(&catalog));
    let fixtures: &[(&str, &[u8])] = &[
        (
            "prefrontal",
            include_bytes!("../../../fixtures/settings-census/prefrontal.schema.json"),
        ),
        (
            "striatum",
            include_bytes!("../../../fixtures/settings-census/striatum.schema.json"),
        ),
        (
            "cerebellum",
            include_bytes!("../../../fixtures/settings-census/cerebellum.schema.json"),
        ),
        (
            "magic-context",
            include_bytes!("../../../fixtures/settings-census/magic-context.schema.json"),
        ),
        (
            "claustrum",
            include_bytes!("../../../fixtures/settings-census/claustrum.schema.json"),
        ),
    ];
    for (id, body) in fixtures {
        s.data
            .settings
            .schemas
            .entry((*id).into())
            .or_insert_with(|| Ok(census(id, body)));
    }
    let groups = s
        .data
        .settings
        .schemas
        .keys()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    let modules = rows.map(|(id, name, _)| {
        json!({
            "module_id": id, "display_name": name, "gated": groups.contains(id), "status":"adopted"
        })
    });
    s.data.settings.modules = Some(Ok(alfonso_core::wire::settings::decode_modules(
        json!({"stamped":true, "modules":modules})
            .to_string()
            .as_bytes(),
    )
    .unwrap()));
}

enum Context {
    Nav,
    Levels,
    Tools,
    Models,
    Key,
    Invalid,
}

fn census(id: &str, bytes: &[u8]) -> Schema {
    let raw: Value = serde_json::from_slice(bytes).unwrap();
    decode_schema(
        json!({"module_id": id, "schema_digest": "story", "schema": raw})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

fn open_story_module(s: &mut App, id: &str, title: &str) {
    sample::setup(s, Page::Module(id.into()));
    let modules = &mut s
        .data
        .settings
        .modules
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .modules;
    let sample = serde_json::from_value(
        json!({"module_id": id, "display_name": title, "gated": true, "status":"adopted"}),
    )
    .unwrap();
    if let Some(row) = modules.iter_mut().find(|row| row.module_id == id) {
        *row = sample;
    } else {
        modules.push(sample);
    }
}

/// Magic Context's Dreamer settings with the bundled memory packs installed.
/// Only the Dreamer section and its task group are in this picture; both come
/// from the pinned declared schema without rewriting any task declaration.
pub(super) fn mc_tasks_v2(s: &mut App) {
    let id = "magic-context";
    open_story_module(s, id, "Context and Memory Manager");
    let mut schema = census(
        id,
        include_bytes!("../../../fixtures/mc-settings-tasks-v2/settings-schema.json"),
    );
    schema.fields.retain(|field| field.pointer == "/dreamer");
    schema.fields[0]
        .children
        .retain(|field| field.pointer == "/dreamer/tasks");
    sample::install(s, sample::with_defaults(schema));
}

fn context(s: &mut App, scene: Context) {
    let id = "magic-context";
    open_story_module(s, id, "Context and Memory Manager");
    let mut schema = census(
        id,
        include_bytes!("../../../fixtures/settings-census/magic-context.schema.json"),
    );
    let names = match scene {
        Context::Nav | Context::Invalid => &[
            "/clock_note",
            "/history_budget_percentage",
            "/keep_subagents",
        ][..],
        Context::Levels => &[
            "/history_budget_percentage",
            "/protected_tokens",
            "/execute_threshold_percentage",
            "/clock_note",
        ],
        Context::Tools => &["/protected_tools"],
        Context::Models => &["/execute_threshold_percentage"],
        Context::Key => &[],
    };
    if !names.is_empty() {
        // Keep the module's groups for the navigation, but show only the
        // loose settings illustrated on this page.
        schema.fields.retain(|field| {
            names.contains(&field.pointer.as_str())
                || alfonso_core::panes::settings::forms::form(
                    field,
                    alfonso_core::panes::settings::forms::Position::TopLevel,
                ) == alfonso_core::panes::settings::forms::Form::Group
        });
        schema.fields.sort_by_key(|field| {
            names
                .iter()
                .position(|name| field.pointer == *name)
                .unwrap_or(names.len())
        });
    }
    if matches!(scene, Context::Key) {
        // The producer puts the hint on only one branch in its pinned schema,
        // which is read-only. This picture illustrates the form a producer
        // gets when it puts the same hint as Sample reader on the setting.
        let embedding = schema
            .fields
            .iter_mut()
            .find(|field| field.pointer == "/embedding")
            .expect("Embeddings group");
        embedding.children.retain(|field| {
            matches!(
                field.pointer.as_str(),
                "/embedding/provider" | "/embedding/api_key" | "/embedding/model"
            )
        });
        let (reader, _) = sample::reader();
        let mut shape = reader
            .fields
            .into_iter()
            .find(|field| field.ck_kind.as_deref() == Some("credential_ref"))
            .expect("the key example");
        for field in &mut embedding.children {
            if field.pointer == "/embedding/api_key" {
                shape.pointer.clone_from(&field.pointer);
                shape.title.clone_from(&field.title);
                shape.description.clone_from(&field.description);
                *field = shape;
                break;
            }
        }
        embedding
            .children
            .sort_by_key(|field| match field.pointer.as_str() {
                "/embedding/provider" => 0,
                "/embedding/api_key" => 1,
                _ => 2,
            });
    }
    let (schema, mut shown) = sample::with_defaults(schema);
    match scene {
        Context::Tools => {
            shown.effective["protected_tools"] =
                json!({"aft_read":40,"mcp__aft__search":64,"subc__inspect":24})
        }
        Context::Models | Context::Levels => {
            shown.effective["execute_threshold_percentage"] = json!({
                "default": 65, "anthropic/claude-sonnet": 62, "google/gemini-pro": 70, "openai/gpt": 65,
                "anthropic/claude-haiku": 72, "google/gemini-flash": 76, "openai/gpt-mini": 68
            })
        }
        Context::Key => {
            shown.effective["embedding"]["api_key"] = json!({"vault_ref":"apikey:openai"});
            let inventory = alfonso_core::wire::connectors::decode_list(include_bytes!(
                "../../../fixtures/connectors-v1/inventory.json"
            ));
            s.data.settings.credential_keys.receive(inventory);
        }
        _ => {}
    }
    if matches!(scene, Context::Levels) {
        let (_, mut upper) = sample::with_defaults(schema.clone());
        upper.project_id = Some("desktop".into());
        upper.through = Some("workspace".into());
        shown.project_id = upper.project_id.clone();
        shown.effective["history_budget_percentage"] = json!(0.2);
        shown
            .sources
            .insert("/history_budget_percentage".into(), "project".into());
        // The daemon gives a source for each key of a map, and none for the
        // map itself.
        for name in [
            "default",
            "anthropic~1claude-sonnet",
            "google~1gemini-pro",
            "openai~1gpt",
            "anthropic~1claude-haiku",
            "google~1gemini-flash",
            "openai~1gpt-mini",
        ] {
            shown.sources.insert(
                format!("/execute_threshold_percentage/{name}"),
                "user".into(),
            );
        }
        take_registry(&mut s.data, Some(serde_json::from_value(json!({"workspaces":[{"workspaceId":"bakehouse","name":"Bakehouse"}],"projects":[{"projectId":"desktop","workspaceId":"bakehouse","name":"bakery-orders"}]})).unwrap()));
        let first = s.windows.first_id();
        super::opening_level(s, first, Some(("desktop".into(), "bakery-orders".into())));
        let key = DraftKey::new(id, Level::Project("desktop".into()));
        s.data.settings.schemas.insert(id.into(), Ok(schema));
        Driver::sample_shows(&mut s.data, &key, shown, upper);
    } else {
        sample::install(s, (schema, shown));
    }
    if matches!(scene, Context::Invalid) {
        let key = DraftKey::new(id, Level::User);
        let mut form = s.data.settings.draft_forms(&key).unwrap();
        form.type_value("/clock_note", "not an interval");
        form.type_value("/history_budget_percentage", "0.9");
    }
    if matches!(scene, Context::Key)
        && let Some(pane) = s
            .windows
            .scene()
            .view
            .root
            .panes()
            .iter()
            .find(|(_, kind)| *kind == crate::views::Component::Settings)
            .map(|(id, _)| *id)
    {
        super::nav::scene_picker(
            s,
            pane,
            DraftKey::new(id, Level::User),
            "/embedding/api_key".into(),
        );
    }
}

fn switches(s: &mut App) {
    aft(s, Aft::Rest);
    let (schema, mut show) = sample::aft();
    if let Some(field) = schema
        .fields
        .iter()
        .find(|field| field.pointer == "/inspect")
        .and_then(|field| {
            field
                .children
                .iter()
                .find(|field| field.pointer == "/inspect/categories")
        })
        .and_then(|field| field.children.first())
    {
        set(&mut show, &field.pointer, json!(false));
        if let Some(pane) = s
            .windows
            .scene()
            .view
            .root
            .panes()
            .iter()
            .find(|(_, kind)| *kind == crate::views::Component::Settings)
            .map(|(id, _)| *id)
        {
            s.panes.settings.reset_focus = Some(super::fields::ResetTarget {
                key: DraftKey::new("aft", Level::User),
                pane,
                path: field.pointer.clone(),
            });
        }
    }
    sample::install(s, (schema, show));
}

fn object(s: &mut App) {
    aft(s, Aft::Rest);
}

fn entries(s: &mut App) {
    let id = "striatum";
    open_story_module(s, id, "AI Model Routing");
    let mut schema = census(
        id,
        include_bytes!("../../../fixtures/settings-census/striatum.schema.json"),
    );
    schema
        .fields
        .sort_by_key(|field| field.pointer != "/consumers");
    let (schema, mut shown) = sample::with_defaults(schema);
    shown.effective["consumers"] = json!({
        "magic-context.dream": {"mode":"ladder", "ladder":["google/antigravity-claude-sonnet", "google/gemini", "anthropic/claude-sonnet"], "projects":{}},
        "magic-context.summary": {"mode":"ladder"},
        "magic-context.historian": {"mode":"ladder"},
        "prefrontal.sidekick": {"mode":"route"}
    });
    sample::install(s, (schema, shown));
    let key = DraftKey::new(id, Level::User);
    s.windows
        .scene_mut()
        .panes
        .settings
        .open_entries
        .insert((key, "/consumers/magic-context.dream".into()));
}
