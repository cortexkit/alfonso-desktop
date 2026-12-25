//! Settings scenes of a set of pages (one page per module, levels, search),
//! drawn by the app from the pinned module schemas: a module as one page at
//! Expert and at Simple, a setting with a value per model on its own page
//! before and after a model goes, a change that applies after a restart, a
//! search, a narrow pane, and an installation that applies files without
//! approval.
//!
//! Two things are the scene's own, not the modules': Magic Context's four
//! maps of a value per model are given `x-ck-key-kind: model_ref`, as the
//! daemon now serves them and the pinned schema doesn't yet; and the
//! technical levels (`x-ck-level`) are made up for these scenes until the
//! modules tag their settings. Model Catalog's schema is written here for
//! these scenes, since no sample of it is pinned.

use alfonso_core::panes::settings::Page;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::settings::{
    DraftKey, EditAction, Level, Schema, decode_modules, decode_schema,
};
use serde_json::{Value, json};
use subc_client_rs::CatalogList;

use super::super::sample;
use super::{set, set_keys};
use crate::state::App;
use crate::views::SETTINGS_PLACE;

pub(crate) const CAPY_SCENES: &[crate::Scene] = &[
    ("settings-capy-module", module),
    ("settings-capy-simple", simple),
    ("settings-capy-table", table),
    ("settings-capy-removed", removed),
    ("settings-capy-changed", changed),
    ("settings-capy-search", search),
    ("settings-capy-narrow", module),
    ("settings-capy-unstamped", unstamped),
];

/// The sample modules, with their names and icons as the catalog would
/// declare them, and the module's own name where the page shows one under
/// its title.
pub(super) const ROSTER: [(&str, &str, &str, Option<&str>); 20] = [
    ("prefrontal", "Agent Coordination", "users", None),
    ("aft", "Agent Foundational Toolkit", "wrench", Some("AFT")),
    ("striatum", "AI Model Routing", "route", None),
    ("basal", "Automations", "zap", None),
    ("engram", "Backup and Restore", "database-backup", None),
    ("cerebellum", "Browser and Computer Use", "globe", None),
    (
        "magic-context",
        "Context and Memory Manager",
        "brain",
        Some("Magic Context"),
    ),
    ("claustrum", "Credential Vault", "key-round", None),
    ("synapse", "Local AI Engine", "cpu", None),
    ("subc-mcp", "MCP Gateway", "plug", None),
    ("ckbus", "Message Bus", "network", None),
    ("fusiform", "Model Catalog", "library", Some("Fusiform")),
    ("broca", "Model Runner", "bot", None),
    ("inspect", "Process Inspector", "activity", None),
    ("motor", "Remote Builds", "hammer", None),
    ("plexus", "Service Connections", "link", None),
    ("astrocyte", "Spending Tracker", "chart-line", None),
    ("thalamus-harness", "Third-Party Harnesses", "blocks", None),
    ("insula", "Usage Limits", "gauge", None),
    ("colliculus", "Voice and Media", "mic", None),
];

macro_rules! census {
    ($id:literal) => {
        (
            $id,
            include_bytes!(concat!(
                "../../../../fixtures/settings-census/",
                $id,
                ".schema.json"
            ))
            .as_slice(),
        )
    };
}

/// The pinned schemas of those sample modules that have one.
fn pinned() -> [(&'static str, &'static [u8]); 14] {
    [
        census!("prefrontal"),
        census!("striatum"),
        census!("basal"),
        census!("engram"),
        census!("cerebellum"),
        census!("claustrum"),
        census!("synapse"),
        census!("subc-mcp"),
        census!("ckbus"),
        census!("broca"),
        census!("inspect"),
        census!("plexus"),
        census!("thalamus-harness"),
        census!("magic-context"),
    ]
}

pub(in crate::panes::settings) fn decode(id: &str, raw: Value) -> Schema {
    decode_schema(
        json!({"module_id": id, "schema_digest": "capy", "schema": raw})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// Magic Context's pinned schema, with technical levels given here, the
/// model hint the daemon now serves on its per-model maps, and, when
/// `trimmed`, only the top rows of the module's page.
pub(in crate::panes::settings) fn magic_context(trimmed: bool) -> Schema {
    let mut raw: Value = serde_json::from_slice(census!("magic-context").1).unwrap();
    let properties = raw["properties"].as_object_mut().unwrap();
    for map in [
        "execute_threshold_percentage",
        "execute_threshold_tokens",
        "keep_reasoning_tokens",
    ] {
        properties[map]["x-ck-key-kind"] = json!("model_ref");
    }
    properties["prompt_surface"]["properties"]["models"]["x-ck-key-kind"] = json!("model_ref");
    properties["clock_note"]["x-ck-level"] = json!("simple");
    properties["compaction"]["properties"]["enabled"]["x-ck-level"] = json!("simple");
    properties["dreamer"]["properties"]["enabled"]["x-ck-level"] = json!("simple");
    properties["memory"]["properties"]["auto_promote"]["x-ck-level"] = json!("simple");
    for expert in [
        "embedding",
        "prompt_surface",
        "rerank_backend",
        "protected_tokens",
    ] {
        properties[expert]["x-ck-level"] = json!("expert");
    }
    if trimmed {
        let keep = [
            "clock_note",
            "execute_threshold_percentage",
            "execute_threshold_tokens",
            "history_budget_percentage",
            "keep_subagents",
            "compaction",
            "rerank",
            "dreamer",
            "memory",
        ];
        // In the sample roster's order: Search reranking comes right after Context
        // management.
        let mut ordered = serde_json::Map::new();
        for name in keep {
            if let Some(field) = properties.remove(name) {
                ordered.insert(name.into(), field);
            }
        }
        *properties = ordered;
    }
    decode("magic-context", raw)
}

/// Magic Context's pinned schema from before the daemon served its model
/// hint: the same maps, none declared as keyed by models.
#[cfg(test)]
pub(in crate::panes::settings) fn unhinted_magic_context() -> Schema {
    decode(
        "magic-context",
        serde_json::from_slice(census!("magic-context").1).unwrap(),
    )
}

fn model_catalog() -> Schema {
    decode(
        "fusiform",
        json!({"type": "object", "properties": {"catalog": {
            "type": "object", "title": "Catalog source",
            "description": "The signed catalog to read and the release keys to trust",
            "properties": {
                "signing_keys": {
                    "type": "array", "title": "Signing keys",
                    "description": "Complete list of trusted release signing keys; key IDs must be unique",
                    "items": {"type": "object", "properties": {
                        "key_id": {"type": "string"}, "public_key": {"type": "string"}
                    }},
                    "default": [{"key_id": "release-2026", "public_key": "ed25519:4f1c…9a2e"}],
                    "x-ck-apply": "module_restart"
                },
                "mode": {
                    "type": "string", "title": "Mode", "description": "Read releases from a signed store",
                    "oneOf": [{"const": "store", "title": "Store"}, {"const": "folder", "title": "Local folder"}],
                    "default": "store", "x-ck-apply": "module_restart"
                },
                "store_url": {
                    "type": "string", "title": "Store URL",
                    "description": "HTTP or HTTPS base URL without credentials, query, or fragment",
                    "default": "https://models.example.org", "x-ck-apply": "module_restart"
                }
            }
        }}}),
    )
}

/// Opens Settings on `page` with the sample roster, every module's defaults
/// read, and the switch at `depth`.
pub(in crate::panes::settings) fn open(
    s: &mut App,
    page: Page,
    depth: Depth,
    stamped: bool,
    trimmed: bool,
) {
    s.show_view_keyed(SETTINGS_PLACE);
    s.windows.scene_mut().panes.settings.page = page;
    s.panes.settings.depth = Some(depth);
    let catalog: CatalogList = serde_json::from_value(json!({
        "generation": 1,
        "modules": ROSTER.map(|(id, name, icon, own)| {
            let mut entry = json!({"module_id": id, "display_name": name, "icon": icon, "roles": [], "control_ops": []});
            if let Some(own) = own {
                entry["module_name"] = json!(own);
            }
            entry
        })
    }))
    .unwrap();
    s.data
        .apply_module_names(ModuleNames::from_catalog(&catalog));
    let rows = ROSTER.map(|(id, _, _, _)| {
        json!({"module_id": id, "gated": true, "status": "adopted", "approved_generation": 3})
    });
    s.data.settings.modules = Some(Ok(decode_modules(
        json!({"stamped": stamped, "modules": rows})
            .to_string()
            .as_bytes(),
    )
    .unwrap()));
    for (id, body) in pinned() {
        let schema = if id == "magic-context" {
            magic_context(trimmed)
        } else {
            decode(id, serde_json::from_slice(body).unwrap())
        };
        let (schema, mut show) = sample::with_defaults(schema);
        if id == "magic-context" {
            values(&mut show);
        }
        sample::install(s, (schema, show));
    }
    sample::install(s, sample::with_defaults(model_catalog()));
    let (aft, aft_show) = sample::aft();
    sample::install(s, (aft, aft_show));
}

/// The sample's own Magic Context values: a threshold for every model and a
/// history budget off its default.
pub(super) fn values(show: &mut alfonso_core::wire::settings::Show) {
    let mut thresholds = serde_json::Map::new();
    thresholds.insert("default".into(), json!(75));
    for model in [
        "openai/gpt-5.5",
        "openai/gpt-5.5-fast",
        "openai/gpt-5.6-luna",
        "openai/gpt-5.6-luna-fast",
        "openai/gpt-5.6-sol",
        "openai/gpt-5.6-sol-fast",
        "openai/gpt-5.6-terra",
        "openai/gpt-5.6-terra-fast",
    ] {
        thresholds.insert(model.into(), json!(90));
    }
    thresholds.insert("openai/gpt-6-astra".into(), json!(60));
    set_keys(
        show,
        "/execute_threshold_percentage",
        Value::Object(thresholds),
    );
    set(show, "/history_budget_percentage", json!(0.2));
}

fn module(s: &mut App) {
    open(
        s,
        Page::Module("magic-context".into()),
        Depth::Expert,
        true,
        true,
    );
}

fn simple(s: &mut App) {
    open(
        s,
        Page::Module("magic-context".into()),
        Depth::Simple,
        true,
        false,
    );
}

fn thresholds() -> Page {
    Page::Values(
        "magic-context".into(),
        "/execute_threshold_percentage".into(),
    )
}

fn table(s: &mut App) {
    open(s, thresholds(), Depth::Expert, true, true);
}

fn removed(s: &mut App) {
    open(s, thresholds(), Depth::Expert, true, true);
    let key = DraftKey::new("magic-context", Level::User);
    s.data.settings.draft_forms(&key).unwrap().stage(
        "/execute_threshold_percentage/openai~1gpt-5.5",
        EditAction::Remove,
    );
}

fn changed(s: &mut App) {
    open(
        s,
        Page::Module("fusiform".into()),
        Depth::Expert,
        true,
        true,
    );
    let key = DraftKey::new("fusiform", Level::User);
    s.data
        .settings
        .draft_forms(&key)
        .unwrap()
        .type_value("/catalog/store_url", "https://models.example.org");
}

fn search(s: &mut App) {
    open(s, Page::Appearance, Depth::Expert, true, false);
    s.windows.scene_mut().panes.settings.search = "threshold".into();
}

fn unstamped(s: &mut App) {
    open(
        s,
        Page::Module("magic-context".into()),
        Depth::Expert,
        false,
        true,
    );
}
