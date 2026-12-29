//! Settings pictured over a roster like a real fleet's: AFT's pinned schema,
//! every pinned census schema, modules that declare no settings and one not
//! yet on CortexKit's settings. Modules are named the way the daemon names
//! them: some settings declarations give no name, and the daemon's catalog
//! names only some modules. Agent coordination carries a project settings
//! file the daemon refused, for a project the project registry names.

use alfonso_core::panes::settings::Page;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{Schema, decode_modules, decode_schema};
use serde_json::{Value, json};
use subc_client_rs::CatalogList;

use super::super::sample;
use super::{census, set, set_keys};
use crate::source::settings_reads::take_registry;
use crate::state::App;
use crate::views::SETTINGS_PLACE;

/// Where a pictured module's settings come from.
enum Settings {
    /// A schema pinned in `fixtures/settings-census`.
    Census(&'static [u8]),
    /// AFT's schema pinned in `fixtures/aft-config-schema`.
    Aft,
    /// On CortexKit's settings with nothing a person sets.
    Empty,
    /// Not on CortexKit's settings yet.
    NotManaged,
}

/// One module: its id, the name its settings declaration gives, the name
/// and icon the daemon's catalog gives, and its settings.
type Module = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
    Settings,
);

macro_rules! census {
    ($name:literal) => {
        Settings::Census(include_bytes!(concat!(
            "../../../../fixtures/settings-census/",
            $name,
            ".schema.json"
        )))
    };
}

/// In the order the daemon lists them, by id.
fn fleet() -> [Module; 19] {
    [
        (
            "aft",
            Some("AFT configuration"),
            None,
            Some("wrench"),
            Settings::Aft,
        ),
        ("basal", None, None, Some("workflow"), census!("basal")),
        ("broca", None, None, None, census!("broca")),
        (
            "callosum",
            Some("Connected Devices"),
            None,
            Some("monitor-smartphone"),
            Settings::NotManaged,
        ),
        (
            "cerebellum",
            Some("Browser and desktop control"),
            None,
            Some("scan-eye"),
            census!("cerebellum"),
        ),
        (
            "cingulate",
            Some("Approvals"),
            None,
            Some("shield-check"),
            census!("cingulate"),
        ),
        ("ckbus", Some("Message bus"), None, None, census!("ckbus")),
        (
            "claustrum",
            Some("Credential Vault"),
            None,
            Some("key-round"),
            census!("claustrum"),
        ),
        (
            "engram",
            Some("Backup and Restore"),
            None,
            Some("archive"),
            census!("engram"),
        ),
        (
            "entorhinal",
            Some("Fonsos and Projects"),
            None,
            Some("folder-tree"),
            Settings::Empty,
        ),
        ("inspect", None, None, None, census!("inspect")),
        (
            "magic-context",
            Some("Magic Context"),
            None,
            Some("brain"),
            census!("magic-context"),
        ),
        (
            "occipital",
            Some("Chat Views"),
            None,
            Some("messages-square"),
            Settings::Empty,
        ),
        (
            "plexus",
            None,
            Some("Service Connections"),
            None,
            census!("plexus"),
        ),
        (
            "prefrontal",
            Some("Agent coordination"),
            None,
            Some("network"),
            census!("prefrontal"),
        ),
        (
            "striatum",
            Some("AI Model Routing"),
            None,
            Some("route"),
            census!("striatum"),
        ),
        (
            "subc-mcp",
            Some("MCP Gateway"),
            None,
            None,
            census!("subc-mcp"),
        ),
        ("synapse", None, None, None, census!("synapse")),
        (
            "thalamus-harness",
            None,
            None,
            None,
            census!("thalamus-harness"),
        ),
    ]
}

/// The project whose Agent coordination settings file the daemon refused.
const REFUSED_PROJECT: &str = "pj-0f1e2d3c4b5a6978";
/// The one project the scenes' registry names.
pub(super) const PROJECT: &str = REFUSED_PROJECT;

/// The modules a CortexKit release lists today, by the names it gives them.
const TODAY: [(&str, &str); 17] = [
    ("aft", "Agent Foundational Toolkit"),
    ("prefrontal", "Agent Coordination"),
    ("broca", "Model Runner"),
    ("basal", "Automations"),
    ("magic-context", "Context and Memory Manager"),
    ("cerebellum", "Browser and Computer Use"),
    ("plexus", "Service Connections"),
    ("thalamus-harness", "Third-Party Harnesses"),
    ("fusiform", "Model Catalog"),
    ("striatum", "AI Model Routing"),
    ("cingulate", "Approvals"),
    ("claustrum", "Credential Vault"),
    ("callosum", "Connected Devices"),
    ("engram", "Backup and Restore"),
    ("astrocyte", "Spending Tracker"),
    ("occipital", "Chat Views"),
    ("colliculus", "Voice and Media"),
];

/// The ids of [`TODAY`]'s modules.
pub(in crate::panes::settings) fn today() -> impl Iterator<Item = &'static str> {
    TODAY.iter().map(|(id, _)| *id)
}

/// Lists the fleet's modules by the names they have today, without those a
/// release no longer lists. The other scenes keep names a module had before.
pub(in crate::panes::settings) fn named_today(s: &mut App) {
    let Some(Ok(modules)) = &mut s.data.settings.modules else {
        return;
    };
    let name = |id: &str| TODAY.iter().find(|(module, _)| *module == id);
    modules
        .modules
        .retain(|row| row.module_id == sample::DAEMON || name(&row.module_id).is_some());
    for row in &mut modules.modules {
        if let Some((_, today)) = name(&row.module_id) {
            row.display_name = Some((*today).to_owned());
        }
    }
}

/// The fleet on one of Settings' own pages.
pub(in crate::panes::settings) fn page(s: &mut App, page: Page) {
    open(s, page);
}

/// The fleet's modules in the list down the left, beside Appearance.
pub(in crate::panes::settings) fn modules(s: &mut App) {
    open(s, Page::Appearance);
}

pub(in crate::panes::settings) fn daemon(s: &mut App) {
    open(s, Page::Module(sample::DAEMON.into()));
}

/// AFT's General group.
pub(in crate::panes::settings) fn aft(s: &mut App) {
    open(s, Page::Module("aft".into()));
}

/// Magic Context's General group.
pub(in crate::panes::settings) fn magic_context(s: &mut App) {
    open(s, Page::Module("magic-context".into()));
}

/// A card can open outside Settings after the app has read this module.
/// Give the card the same schema and title without opening a page.
pub(crate) fn context_card_schema(s: &mut App) {
    let id = "magic-context";
    let (_, _, _, _, Settings::Census(body)) =
        fleet().into_iter().find(|module| module.0 == id).unwrap()
    else {
        unreachable!("Context and Memory Manager has a pinned schema");
    };
    let (_, title) = TODAY.iter().find(|module| module.0 == id).unwrap();
    s.data.settings.modules = Some(Ok(decode_modules(json!({
        "stamped": true,
        "modules": [{"module_id": id, "display_name": title, "status": "adopted", "gated": true}],
    }).to_string().as_bytes()).unwrap()));
    crate::source::settings_reads::take_schema(&mut s.data, id.to_owned(), Ok(census(id, body)));
}

/// Broca's General group.
pub(in crate::panes::settings) fn broca(s: &mut App) {
    open(s, Page::Module("broca".into()));
}

/// Agent coordination's General group, under the notice of its refused
/// project file.
pub(in crate::panes::settings) fn prefrontal(s: &mut App) {
    open(s, Page::Module("prefrontal".into()));
}

/// Chat Views, which declares no settings.
pub(in crate::panes::settings) fn chat_views(s: &mut App) {
    open(s, Page::Module("occipital".into()));
}

fn open(s: &mut App, page: Page) {
    open_with(s, page, false);
}

/// The fleet with AI Model Routing as the running routing provider, over
/// the schema Routing serves now, on `page`.
pub(in crate::panes::settings) fn routing(s: &mut App, page: Page) {
    open_with(s, page, true);
}

/// The module that routes when the fleet pictures a running provider.
pub(in crate::panes::settings) const ROUTING: &str = "striatum";

fn open_with(s: &mut App, page: Page, routing: bool) {
    s.show_view_keyed(SETTINGS_PLACE);
    s.windows.scene_mut().panes.settings.page = page;
    let fleet = fleet();
    let catalog: CatalogList = serde_json::from_value(json!({
        "generation": 1,
        "modules": fleet.iter().map(|(id, _, name, icon, _)| {
            let mut entry = json!({"module_id": id, "roles": [], "control_ops": [], "origin":"release"});
            if let Some(name) = name {
                entry["display_name"] = json!(name);
            }
            if let Some(icon) = icon {
                entry["icon"] = json!(icon);
            }
            let own = match *id {
                "aft" => Some("AFT"),
                "magic-context" => Some("Magic Context"),
                _ => None,
            };
            if let Some(own) = own {
                entry["module_name"] = json!(own);
            }
            if routing && *id == ROUTING {
                entry["nonce_verified"] = json!(true);
                entry["ready"] = json!(true);
                entry["capabilities"] = json!({
                    "provides": ["routing/v1"], "requires": [], "must_never_reach": []
                });
            }
            entry
        }).collect::<Vec<_>>()
    }))
    .unwrap();
    s.data
        .apply_module_names(ModuleNames::from_catalog(&catalog));
    let mut rows: Vec<Value> = fleet
        .iter()
        .map(|(id, declared, _, _, settings)| {
            let managed = !matches!(settings, Settings::NotManaged);
            let mut row = json!({
                "module_id": id, "gated": managed, "approved_generation": 0,
                "status": if managed { "adopted" } else { "ungated" },
            });
            if let Some(name) = declared {
                row["display_name"] = json!(name);
            }
            row
        })
        .collect();
    rows.push(json!({
        "module_id": "prefrontal", "project_id": REFUSED_PROJECT, "workspace_id": "ws-bakehouse",
        "gated": true, "status": "adopted", "approved_generation": 0,
        "file_error": {
            "code": "value_invalid",
            "message": format!("prefrontal/{REFUSED_PROJECT}: /substrates is not allowed"),
            "layer": "project",
            "path": "/home/example/repos/trail-club/.cortexkit/prefrontal.jsonc",
            "pointer": "/substrates"
        }
    }));
    let mut roster = decode_modules(
        json!({"stamped": true, "modules": rows})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    roster.modules.extend(
        sample::pinned_roster()
            .modules
            .into_iter()
            .filter(|row| row.module_id == sample::DAEMON),
    );
    s.data.settings.modules = Some(Ok(roster));
    sample::install(s, sample::daemon());
    for (id, _, _, _, settings) in fleet {
        let schema = match settings {
            Settings::Census(_) if routing && id == ROUTING => census(
                id,
                include_bytes!("../../../../fixtures/route-settings-schema-v1.2/served.json"),
            ),
            Settings::Census(body) => census(id, body),
            Settings::Aft => sample::aft().0,
            Settings::Empty => empty(id),
            Settings::NotManaged => continue,
        };
        let (schema, mut show) = sample::with_defaults(schema);
        values(id, &mut show);
        sample::install(s, (schema, show));
    }
    take_registry(
        &mut s.data,
        Some(
            serde_json::from_value(json!({
                "workspaces": [{"workspaceId": "ws-bakehouse", "name": "Bakehouse"}],
                "projects": [{"projectId": REFUSED_PROJECT, "workspaceId": "ws-bakehouse", "name": "trail-club"}]
            }))
            .unwrap(),
        ),
    );
}

fn empty(id: &str) -> Schema {
    decode_schema(
        json!({"module_id": id, "schema_digest": "fleet", "schema": {"type": "object", "properties": {}}})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// The person's own settings the pictures show.
fn values(id: &str, show: &mut alfonso_core::wire::settings::Show) {
    match id {
        "aft" => {
            set(show, "/restrict_to_project_root", json!(true));
            set(show, "/disabled_tools", json!([]));
        }
        "broca" => set(show, "/bus_run_events_enabled", json!(true)),
        "magic-context" => {
            set_keys(
                show,
                "/execute_threshold_percentage",
                json!({"default": 65, "anthropic/claude-sonnet": 62, "openai/gpt": 70}),
            );
            set_keys(
                show,
                "/execute_threshold_tokens",
                json!({"anthropic/claude-opus": 500000}),
            );
        }
        _ => {}
    }
}
