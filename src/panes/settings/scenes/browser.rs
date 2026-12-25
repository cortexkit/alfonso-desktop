//! Browser and Computer Use's page with the Fonso browser setting's line, in
//! each thing it can say, drawn from the module's pinned settings schema
//! and its pinned answers without asking the module.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::browser::{Answer, MODULE};
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::wire::browser_detect::{Status, decode_detection};
use alfonso_core::wire::settings::{DraftKey, EditAction, Level};
use serde_json::{Value, json};

use super::super::browser::scene_visit;
use super::super::sample;
use super::capy;
use crate::source::settings_reads::{Driver, take_registry};
use crate::state::App;

/// The module's pinned answer of that name, through the app's decoder.
macro_rules! answer {
    ($name:literal) => {
        found(include_bytes!(concat!(
            "../../../../fixtures/cerebellum-browser-detect-v1/",
            $name,
            ".json"
        )))
    };
}

pub(crate) const BROWSER_SCENES: &[crate::Scene] = &[
    ("settings-browser-found", |s| {
        open(s, "automatic", answer!("detected"))
    }),
    ("settings-browser-missing", |s| {
        open(s, "automatic", answer!("not_installed"))
    }),
    ("settings-browser-unverified", |s| {
        open(s, "automatic", answer!("unverified"))
    }),
    ("settings-browser-off", |s| open(s, "off", answer!("off"))),
    ("settings-browser-turning-on", |s| {
        open(s, "automatic", answer!("off"))
    }),
    ("settings-browser-turning-off", |s| {
        open(s, "off", answer!("detected"))
    }),
    ("settings-browser-unsupported", |s| {
        open(s, "automatic", answer!("unsupported"))
    }),
    ("settings-browser-unreachable", |s| {
        open(s, "automatic", Answer::Failed)
    }),
    ("settings-source-everywhere", |s| everywhere(s, None)),
    ("settings-source-tooltip", |s| {
        everywhere(s, Some("/computer_use/app_use"))
    }),
    ("settings-source-workspace", |s| workspace(s, None)),
    ("settings-source-workspace-tooltip", |s| {
        workspace(s, Some("/computer_use/app_use"))
    }),
    ("settings-source-attention", attention),
];

/// What the sample person saved under Everywhere on the source-mark
/// pages: a choice, a menu and two numbers; every other row keeps the
/// module's default.
fn everywhere_values() -> Value {
    json!({
        "browser": {"mode": "automatic", "browser_idle_timeout_ms": 900000},
        "computer_use": {"app_use": "foreground"},
        "health": {"queue_age_stale_ms": 60000}
    })
}

/// What the sample workspace sets for itself over Everywhere's values.
fn workspace_values() -> Value {
    json!({
        "computer_use": {"agent_cursor": false}
    })
}

/// Browser and Computer Use's whole page under Everywhere, with
/// [`everywhere_values`] saved and the browser found, and the keyboard on
/// the control of `focus` when one is named.
pub(in crate::panes::settings) fn everywhere(s: &mut App, focus: Option<&str>) {
    capy::open(s, Page::Module(MODULE.into()), Depth::Advanced, true, false);
    let schema = capy::decode(MODULE, schema());
    sample::install(s, sample::with_user(schema, everywhere_values()));
    scene_visit(s, Some(answer!("detected")), false);
    s.panes.settings.scene_focus = focus.map(str::to_owned);
}

/// The same page with one setting changed and not yet approved, and a
/// number typed below its smallest allowed value.
pub(in crate::panes::settings) fn attention(s: &mut App) {
    everywhere(s, None);
    let key = DraftKey::new(MODULE, Level::User);
    let mut forms = s.data.settings.draft_forms(&key).unwrap();
    forms.stage(
        "/browser/website_approval",
        EditAction::Set(json!("all_sites")),
    );
    forms.type_value("/browser/browser_idle_timeout_ms", "0");
}

/// The page of a sample workspace, Atlas, whose values come from three
/// places: [`workspace_values`] set for the workspace, the rest of
/// [`everywhere_values`] from Everywhere, and the module's defaults. The
/// module's schema lets only Everywhere change these settings, so the
/// scene lets every level change them, as a module's own schema can.
pub(in crate::panes::settings) fn workspace(s: &mut App, focus: Option<&str>) {
    everywhere(s, focus);
    take_registry(
        &mut s.data,
        Some(
            serde_json::from_value(json!({
                "workspaces": [{"workspaceId": "w-atlas", "name": "Atlas"}],
                "projects": [{"projectId": "p-atlas", "workspaceId": "w-atlas", "name": "Atlas Web"}]
            }))
            .expect("a registry listing"),
        ),
    );
    let first = s.windows.first_id();
    super::super::set_level(s, first, Level::Workspace("w-atlas".into()));
    let mut raw = schema();
    any_level(&mut raw);
    let schema = capy::decode(MODULE, raw);
    let (_, mut above) = sample::with_user(schema.clone(), everywhere_values());
    for path in [
        "/browser/mode",
        "/browser/browser_idle_timeout_ms",
        "/computer_use/app_use",
        "/health/queue_age_stale_ms",
    ] {
        above.sources.insert(path.into(), "user".into());
    }
    above.project_id = Some("p-atlas".into());
    above.through = Some("user".into());
    let mut shown = above.clone();
    shown.through = Some("workspace".into());
    let own = workspace_values();
    for (group, values) in own.as_object().unwrap() {
        for (name, value) in values.as_object().unwrap() {
            shown.effective[group][name] = value.clone();
            shown
                .sources
                .insert(format!("/{group}/{name}"), "workspace".into());
        }
    }
    shown.layers.push(
        serde_json::from_value(json!({
            "layer": "workspace", "workspace_id": "w-atlas", "document": own
        }))
        .expect("the workspace's layer"),
    );
    let key = DraftKey::new(MODULE, Level::Workspace("w-atlas".into()));
    s.data.settings.schemas.insert(MODULE.into(), Ok(schema));
    Driver::sample_shows(&mut s.data, &key, shown, above);
}

/// Takes out every setting's list of the levels that may change it, so
/// every level may.
fn any_level(node: &mut Value) {
    if let Some(members) = node.as_object_mut() {
        members.remove("x-ck-layers");
        for member in members.values_mut() {
            any_level(member);
        }
    }
}

fn found(bytes: &[u8]) -> Answer {
    Answer::Found(decode_detection(bytes).map_or(Status::Unknown, |found| found.status))
}

/// The module's pinned settings schema, with its newer browser group, which
/// adds the Fonso browser setting.
fn schema() -> Value {
    let mut raw: Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/settings-census/cerebellum.schema.json"
    ))
    .unwrap();
    raw["properties"]["browser"] = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/cerebellum-browser-settings-9941736a/browser-settings-schema-9941736a.json"
    ))
    .unwrap();
    raw
}

/// Opens Browser and Computer Use's page at Simple with the Fonso browser
/// setting saved as `mode`, with no read made.
pub(in crate::panes::settings) fn page(s: &mut App, mode: &str) {
    capy::open(s, Page::Module(MODULE.into()), Depth::Simple, true, false);
    let schema = capy::decode(MODULE, schema());
    sample::install(
        s,
        sample::with_user(schema, json!({"browser": {"mode": mode}})),
    );
}

/// [`page`], with the window's read answered with `answer`.
fn open(s: &mut App, mode: &str, answer: Answer) {
    page(s, mode);
    scene_visit(s, Some(answer), false);
}
