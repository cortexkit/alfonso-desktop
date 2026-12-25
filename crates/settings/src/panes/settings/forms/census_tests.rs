use std::{fs, path::Path};

use serde_json::{Value, json};

use super::{Form, Position, Scalar, form, table_at, table_columns};
use crate::panes::settings::editing::complete_add::{Opener, Refused, opener, row_columns};
use crate::panes::settings::editing::entry_rules::rule_at;
use crate::panes::settings::editing::join;
use crate::panes::settings::{Section, form_sections};
use crate::wire::settings::{DraftKey, Field, FieldKind, Level, Schema, decode_schema};

#[derive(Clone, Copy, Debug)]
enum Shape {
    Scalar(Scalar),
    List(Scalar),
    Map(&'static Shape),
    Object,
    Switches,
    Json,
    Key,
    ReadOnly,
}

use Shape::{
    Json as JSON, Key as KEY, Object as OBJECT, ReadOnly as READ_ONLY, Switches as SWITCHES,
};

const SWITCH: Shape = Shape::Scalar(Scalar::Switch);
const NUMBER: Shape = Shape::Scalar(Scalar::Number);
const TEXT: Shape = Shape::Scalar(Scalar::Text);
const MENU: Shape = Shape::Scalar(Scalar::Menu);
const TEXT_LIST: Shape = Shape::List(Scalar::Text);
const MENU_LIST: Shape = Shape::List(Scalar::Menu);
const SWITCH_MAP: Shape = Shape::Map(&SWITCH);
const NUMBER_MAP: Shape = Shape::Map(&NUMBER);
const TEXT_MAP: Shape = Shape::Map(&TEXT);
const MENU_MAP: Shape = Shape::Map(&MENU);
const OBJECT_MAP: Shape = Shape::Map(&OBJECT);

type Row = (&'static str, Shape);
type Group = (&'static str, &'static [Row]);

struct Module {
    id: &'static str,
    general: &'static [Row],
    groups: &'static [Group],
}

const CENSUS: &[Module] = &[
    // Agent Foundational Toolkit: the captured reply has 90 settings, excluding $schema.
    Module {
        id: "aft",
        general: &[
            ("auto_update", SWITCH),
            ("checker", MENU_MAP),
            ("configure_warnings_delivery", MENU),
            ("disabled_tools", TEXT_LIST),
            ("edit_mode", TEXT),
            ("format_on_edit", SWITCH),
            ("formatter", MENU_MAP),
            ("formatter_timeout_secs", NUMBER),
            ("harnesses", OBJECT_MAP),
            ("memory", MENU),
            ("restrict_to_project_root", SWITCH),
            ("revision_reads", SWITCH),
            ("type_checker_timeout_secs", NUMBER),
            ("url_fetch_allow_private", SWITCH),
            ("validate_on_edit", MENU),
        ],
        groups: &[
            (
                "/backup",
                &[
                    ("enabled", SWITCH),
                    ("max_depth", NUMBER),
                    ("max_file_size", NUMBER),
                ],
            ),
            (
                "/bash",
                &[
                    ("background", SWITCH),
                    ("changed_files", MENU),
                    ("compress", SWITCH),
                    ("db_schema_hints", SWITCH),
                    ("detach_on_user_message", SWITCH),
                    ("disclaim_privacy", SWITCH),
                    ("enabled", SWITCH),
                    ("env", TEXT_MAP),
                    ("foreground_wait_window_ms", NUMBER),
                    ("host_fallback", SWITCH),
                    ("linux_scope", SWITCH),
                    ("linux_scope_max_runtime_secs", NUMBER),
                    ("long_running_reminder_enabled", SWITCH),
                    ("long_running_reminder_interval_ms", NUMBER),
                    ("memory_limit_mib", NUMBER),
                    ("powershell_tool", SWITCH),
                    ("rewrite", SWITCH),
                    ("runon_env", TEXT_LIST),
                    ("subagent_background", SWITCH),
                    ("watch_sync_max_ms", NUMBER),
                    ("worker_wait_max_ms", NUMBER),
                ],
            ),
            ("/bridge", &[("request_timeout_ms", NUMBER)]),
            ("/durability", &[("macos_full_sync", SWITCH)]),
            ("/experimental", &[("lsp_ty", SWITCH)]),
            ("/gh_shim", &[("binary_path", TEXT)]),
            ("/git", &[("co_author", TEXT)]),
            (
                "/github",
                &[("read", SWITCH), ("shim", SWITCH), ("write", SWITCH)],
            ),
            (
                "/idle",
                &[("checkout_hours", NUMBER), ("root_ttl_minutes", NUMBER)],
            ),
            // Folder objects aren't scalar items, so the list is read-only.
            ("/index", &[("roots", READ_ONLY)]),
            (
                "/indexes",
                &[
                    ("callgraph", SWITCH),
                    ("semantic", SWITCH),
                    ("trigram", SWITCH),
                ],
            ),
            (
                "/inspect",
                &[
                    ("categories", SWITCHES),
                    ("diagnostics_timeout_ms", NUMBER),
                    ("duplicates", OBJECT),
                    ("enabled", SWITCH),
                    ("tier2_pass_timeout_ms", NUMBER),
                ],
            ),
            (
                "/lsp",
                &[
                    ("auto_install", SWITCH),
                    ("diagnostics_on_edit", SWITCH),
                    ("disabled", TEXT_LIST),
                    ("grace_days", NUMBER),
                    ("idle_minutes", NUMBER),
                    ("idle_shutdown", SWITCH),
                    ("max_servers", NUMBER),
                    ("python", MENU),
                    ("servers", OBJECT_MAP),
                    ("versions", TEXT_MAP),
                    ("worker_rust_analyzers", NUMBER),
                ],
            ),
            (
                "/pi",
                &[("external_access_ask", SWITCH), ("tool_presentation", TEXT)],
            ),
            (
                "/remote_exec",
                &[("default_demand", TEXT), ("enabled", SWITCH)],
            ),
            (
                "/sandbox",
                &[
                    ("profile", OBJECT),
                    ("read_deny", TEXT_LIST),
                    ("write_allow", TEXT_LIST),
                ],
            ),
            ("/search", &[("rerank", OBJECT)]),
            (
                "/semantic",
                &[
                    ("api_key_env", TEXT),
                    ("backend", MENU),
                    ("base_url", TEXT),
                    ("max_batch_size", NUMBER),
                    ("max_files", NUMBER),
                    ("max_input_tokens", NUMBER),
                    ("model", TEXT),
                    ("query_instruction", TEXT),
                    ("query_timeout_ms", NUMBER),
                    ("timeout_ms", NUMBER),
                ],
            ),
            ("/shell", &[("env_provider", OBJECT)]),
            // The explicit JSON mark is what makes this object union editable.
            ("/storage", &[("cache_dir", JSON)]),
            (
                "/subc",
                &[("client_reaper", SWITCH), ("connection_file", TEXT)],
            ),
        ],
    },
    // Automations: the flow-install settings all live on one page.
    Module {
        id: "basal",
        general: &[],
        groups: &[(
            "/flow_install",
            &[
                ("net_hosts", TEXT_LIST),
                ("self", MENU),
                ("workspace", MENU),
            ],
        )],
    },
    // AI request routing: object unions without an explicit mark stay read-only.
    Module {
        id: "broca",
        general: &[
            ("backup_classes", TEXT_LIST),
            ("bus_run_events_enabled", SWITCH),
            ("chatgpt_force_https", SWITCH),
            ("max_same_account_wait", READ_ONLY),
            ("private_content_providers", TEXT_LIST),
            ("providers", OBJECT_MAP),
            ("tool_name_aliases", READ_ONLY),
        ],
        groups: &[
            ("/account_selection", &[("routing_module", TEXT)]),
            (
                "/anthropic_fallbacks",
                &[
                    ("mode", MENU),
                    ("refusal_resend", OBJECT),
                    ("server_side", SWITCH),
                ],
            ),
            // Each provider's charge basis is another pattern map, not a named object.
            ("/billing", &[("charge_basis", Shape::Map(&MENU_MAP))]),
            ("/cache", &[("provider_ttl", READ_ONLY)]),
            (
                "/context_management",
                &[("default", READ_ONLY), ("projects", READ_ONLY)],
            ),
            ("/import", &[("roots", TEXT_LIST)]),
            (
                "/llm_tools",
                &[("advertise_tags", SWITCH), ("image_references", SWITCH)],
            ),
            ("/service_tier", &[("enabled", SWITCH)]),
            (
                "/session_storage",
                &[("deployment_key_id", NUMBER), ("encryption", MENU)],
            ),
            ("/storage_sync", &[("full_flush", SWITCH)]),
        ],
    },
    // Browser and Desktop Control: the executable path is a text field.
    Module {
        id: "cerebellum",
        general: &[],
        groups: &[
            (
                "/browser",
                &[
                    ("browser_exit_observation_deadline_ms", NUMBER),
                    ("browser_idle_timeout_ms", NUMBER),
                    ("executable_path", TEXT),
                    ("expected_identity", TEXT),
                    ("launch_handshake_deadline_ms", NUMBER),
                    ("navigation_settle_deadline_ms", NUMBER),
                    ("termination_grace_period_ms", NUMBER),
                ],
            ),
            (
                "/computer_use",
                &[("agent_cursor", SWITCH), ("app_use", MENU)],
            ),
            (
                "/health",
                &[
                    ("dispatch_heartbeat_stale_ms", NUMBER),
                    ("queue_age_stale_ms", NUMBER),
                ],
            ),
        ],
    },
    // Approvals: the schema declares no settings.
    Module {
        id: "cingulate",
        general: &[],
        groups: &[],
    },
    // Message bus: the schema declares no settings.
    Module {
        id: "ckbus",
        general: &[],
        groups: &[],
    },
    // Credentials vault: the login-sharing switch is a loose setting.
    Module {
        id: "claustrum",
        general: &[("login_sharing", SWITCH)],
        groups: &[],
    },
    // Voice and Media: privacy per kind of media is a map of objects, and the
    // batch request limits are numbers keyed by provider id.
    Module {
        id: "colliculus",
        general: &[
            ("call_model", MENU),
            ("gemini_call_voice", MENU),
            ("interactive_max_s", NUMBER),
            ("pack_max_bytes", NUMBER),
            ("privacy", OBJECT_MAP),
            ("provider_rate_per_min", NUMBER_MAP),
            ("queue_depth", NUMBER),
            ("queue_full_retry_ms", NUMBER),
            ("realtime_concurrency", NUMBER),
            ("renewal_retry_ms", NUMBER),
            ("transcribe_concurrency", NUMBER),
            ("vendor_timeout_s", NUMBER),
            ("voice_front_voice", MENU),
        ],
        groups: &[],
    },
    // Backup & Restore: restore kinds are a list of objects, not scalars.
    Module {
        id: "engram",
        general: &[
            ("meteredUploadOptin", SWITCH),
            ("restoreKinds", READ_ONLY),
            ("workerUrl", TEXT),
        ],
        groups: &[],
    },
    // Inspect: the schema declares no settings.
    Module {
        id: "inspect",
        general: &[],
        groups: &[],
    },
    // Context and Memory Manager: default is a map key, not a named member.
    Module {
        id: "magic-context",
        general: &[
            ("clock_note", TEXT),
            ("execute_threshold_percentage", NUMBER_MAP),
            ("execute_threshold_tokens", NUMBER_MAP),
            ("history_budget_percentage", NUMBER),
            ("keep_reasoning_tokens", NUMBER_MAP),
            ("keep_subagents", SWITCH),
            ("language", TEXT),
            ("protected_tokens", READ_ONLY),
            ("protected_tools", NUMBER_MAP),
        ],
        groups: &[
            (
                "/caveman_text_compression",
                &[("enabled", SWITCH), ("min_chars", NUMBER)],
            ),
            (
                "/commit_cluster_trigger",
                &[("enabled", SWITCH), ("min_clusters", NUMBER)],
            ),
            ("/compaction", &[("enabled", SWITCH)]),
            (
                "/dreamer",
                &[
                    // Each branch key has a scalar list; the map can draw those lists.
                    ("branches", Shape::Map(&TEXT_LIST)),
                    ("enabled", SWITCH),
                    ("max_tokens", NUMBER),
                    ("projects", READ_ONLY),
                    ("tasks", OBJECT),
                ],
            ),
            (
                "/embedding",
                &[
                    // The key mark is inside one branch, not on the setting itself.
                    ("api_key", READ_ONLY),
                    ("dimensions", NUMBER),
                    ("document_prefix", READ_ONLY),
                    ("endpoint", TEXT),
                    ("input_type", TEXT),
                    ("max_input_tokens", NUMBER),
                    ("model", TEXT),
                    ("module", TEXT),
                    ("provider", MENU),
                    ("query_input_type", TEXT),
                    ("query_instruction", READ_ONLY),
                    ("truncate", TEXT),
                ],
            ),
            (
                "/memory",
                &[
                    ("auto_promote", SWITCH),
                    ("auto_search", OBJECT),
                    ("enabled", SWITCH),
                    ("git_commit_indexing", OBJECT),
                    ("injection_budget_tokens", NUMBER),
                ],
            ),
            ("/mural", &[("enabled", SWITCH)]),
            (
                "/prompt_surface",
                &[
                    ("default", MENU),
                    ("guidance_override_path", TEXT),
                    ("guidance_override_text", TEXT),
                    ("models", MENU_MAP),
                    ("tool_descriptions", TEXT_MAP),
                ],
            ),
            (
                "/rerank",
                &[
                    ("enabled", SWITCH),
                    ("timeout_ms", NUMBER),
                    ("top_n", NUMBER),
                ],
            ),
            (
                "/rerank_backend",
                &[
                    // Like the embedding key, this is an unmarked object union.
                    ("api_key", READ_ONLY),
                    ("endpoint", TEXT),
                    ("model", TEXT),
                    ("module", TEXT),
                    ("provider", MENU),
                ],
            ),
        ],
    },
    // Catalog storage: both settings are loose, and the directory is text.
    Module {
        id: "plexus",
        general: &[("audit_retention_days", NUMBER), ("catalog_dir", TEXT)],
        groups: &[],
    },
    // Agent Coordination: the explicit knowhow key is a credential reference.
    Module {
        id: "prefrontal",
        general: &[
            ("disabled_agents", SWITCH_MAP),
            ("disabled_tools", SWITCH_MAP),
            ("release_branches", TEXT_LIST),
            ("websearch", MENU),
        ],
        groups: &[
            ("/artifacts", &[("max_bytes", NUMBER)]),
            ("/athena", &[("gather", OBJECT), ("rigor", OBJECT)]),
            ("/attachments", &[("max_bytes", NUMBER)]),
            (
                "/autonomy",
                &[
                    ("block_threshold", NUMBER),
                    ("danger_zone_floor", NUMBER),
                    ("fyi_threshold", NUMBER),
                    ("k", NUMBER),
                    ("preset", MENU),
                    ("quiet_hours", OBJECT),
                    ("wait_max_ms", NUMBER),
                ],
            ),
            ("/board", &[("enabled", SWITCH)]),
            ("/cache", &[("hours", OBJECT), ("keep_warm", MENU)]),
            ("/experimental", &[("max_tools", NUMBER)]),
            ("/flows", &[("install", OBJECT)]),
            ("/harness", &[("attach", OBJECT)]),
            ("/hires", &[("enabled", SWITCH)]),
            ("/initiation", &[("enabled", SWITCH)]),
            (
                "/knowhow",
                &[
                    ("api_key", KEY),
                    ("endpoint", TEXT),
                    ("max_input_tokens", NUMBER),
                    ("model", TEXT),
                    ("provider", MENU),
                    ("rerank_endpoint", TEXT),
                    ("rerank_model", TEXT),
                    ("semantic_ranking", SWITCH),
                ],
            ),
            ("/notices", &[("decision_wait_minutes", NUMBER)]),
            ("/phone_push", &[("sender_keys", TEXT_LIST)]),
            ("/recovery", &[("parked_owner_backstop_ms", NUMBER)]),
            (
                "/remote_exec",
                &[("default_demand", TEXT), ("enabled", SWITCH)],
            ),
            ("/remote_tools", &[("enabled", SWITCH)]),
            (
                "/retention",
                &[
                    ("dead_session_board_days", NUMBER),
                    ("enabled", SWITCH),
                    ("llm_attempt_payload_days", NUMBER),
                    ("persona_revision_days", NUMBER),
                    ("persona_served_material_days", NUMBER),
                    ("task_blob_days", NUMBER),
                    ("wake_fire_days", NUMBER),
                ],
            ),
            (
                "/session_retention",
                &[
                    ("athena", NUMBER),
                    ("masons", NUMBER),
                    ("sidekicks", NUMBER),
                ],
            ),
            ("/sidekick", &[("map_inline_tokens", NUMBER)]),
            ("/tools", &[("compat", SWITCHES), ("meetings", SWITCH)]),
            (
                "/workers",
                &[
                    ("build_jobs", NUMBER),
                    ("compaction", SWITCH),
                    ("max_depth", NUMBER),
                    ("max_running", NUMBER),
                    ("no_edits_since_launch_after_ms", NUMBER),
                    ("silent_stall_consecutive_probes", NUMBER),
                    ("silent_stall_probe_interval_ms", NUMBER),
                    ("silent_stall_resume_check_ms", NUMBER),
                    ("silent_stall_stale_after_ms", NUMBER),
                    ("silent_stall_terminalize_after_ms", NUMBER),
                    ("stall", OBJECT),
                    ("test_threads", NUMBER),
                    ("unbound_launch_timeout_ms", NUMBER),
                ],
            ),
            (
                "/worktrees",
                &[
                    ("cleanup", OBJECT),
                    ("enabled", SWITCH),
                    ("hydrate", OBJECT),
                    ("pool", OBJECT),
                    ("prepare", TEXT_LIST),
                    ("review_grace_ms", NUMBER),
                    ("root", TEXT),
                ],
            ),
        ],
    },
    // AI Model Routing: object maps get entries; lists of objects are read-only.
    Module {
        id: "striatum",
        general: &[
            ("consecutive_terminal_failure_threshold", NUMBER),
            ("consumer_priorities", MENU_MAP),
            ("consumers", OBJECT_MAP),
            ("demand_exponent", NUMBER),
            ("head_agents", TEXT_LIST),
            ("min_best_effort_adequacy", NUMBER),
            ("models", OBJECT_MAP),
            ("pin_origin_callers", TEXT_LIST),
            ("providers", OBJECT_MAP),
            ("quota_model_pools", READ_ONLY),
            ("runners", READ_ONLY),
            ("subscription_multipliers", NUMBER_MAP),
        ],
        groups: &[
            (
                "/accounts",
                &[
                    ("floors", READ_ONLY),
                    ("hold_when_reset_within", TEXT),
                    ("max_hold", TEXT),
                    ("metered_fallback", SWITCH),
                    ("order", TEXT_LIST),
                    // This member's name doesn't make any list reorderable.
                    ("ordered", TEXT),
                    ("paid_credits", SWITCH),
                    ("soft_quota_remaining_percent", NUMBER),
                    ("spend_budget_reset_at_ms", NUMBER),
                    ("spend_budget_usd", NUMBER),
                    ("strategy", TEXT),
                    ("unknown_reset_retry", TEXT),
                ],
            ),
            ("/catalog", &[("poll_ms", NUMBER)]),
            (
                "/concurrency",
                &[
                    ("accounts", OBJECT_MAP),
                    ("enforcement_enabled", SWITCH),
                    ("models", OBJECT_MAP),
                    ("plans", OBJECT_MAP),
                    ("providers", OBJECT_MAP),
                ],
            ),
            (
                "/overqualification",
                &[
                    ("base", NUMBER),
                    ("doubling", NUMBER),
                    ("mode", MENU),
                    ("threshold", NUMBER),
                ],
            ),
            (
                "/panels",
                &[
                    ("audit", OBJECT),
                    ("design_review", OBJECT),
                    ("diagnose", OBJECT),
                    ("evaluate", OBJECT),
                    ("explain", OBJECT),
                    ("lab", OBJECT),
                    ("spec", OBJECT),
                ],
            ),
            (
                "/retention",
                &[
                    ("account_observation_days", NUMBER),
                    ("account_selection_days", NUMBER),
                    ("model_route_decisions_days", NUMBER),
                    ("model_route_decisions_full_detail_days", NUMBER),
                    ("model_route_decisions_full_detail_sample_one_in", NUMBER),
                    ("model_route_usage_days", NUMBER),
                ],
            ),
        ],
    },
    // Tool server: a prompt override is an object containing a switch.
    Module {
        id: "subc-mcp",
        general: &[
            ("harness", OBJECT_MAP),
            ("providers", OBJECT_MAP),
            ("refresh", MENU),
            ("surface_mode", MENU),
        ],
        groups: &[(
            "/prompts",
            &[
                ("default_enabled", SWITCH),
                ("overrides", Shape::Map(&SWITCHES)),
            ],
        )],
    },
    // Inference: model preload takes object items, so it has no editable list form.
    Module {
        id: "synapse",
        general: &[
            ("cache_max_bytes", NUMBER),
            ("certify_observation", SWITCH),
            ("hf_endpoint", TEXT),
            ("microllm_max_tokens", NUMBER),
            ("preload_models", READ_ONLY),
        ],
        groups: &[
            ("/ane_direct", &[("tight_packing", SWITCH)]),
            (
                "/inline",
                &[
                    ("byte_budget", NUMBER),
                    ("deadline_ms", NUMBER),
                    ("estimated_execution_ms", NUMBER),
                    ("max_concurrent_workers", NUMBER),
                    ("max_items", NUMBER),
                    ("max_queue_ms", NUMBER),
                    ("max_tokens", NUMBER),
                ],
            ),
            (
                "/jobs",
                &[
                    ("bulk_quantum_tokens", NUMBER),
                    ("execution_ttl_ms", NUMBER),
                    ("result_page_bytes", NUMBER),
                    ("result_retention_ttl_ms", NUMBER),
                ],
            ),
            (
                "/log",
                &[
                    ("perf_interval_secs", NUMBER),
                    ("worker_forward_lines_per_sec", NUMBER),
                ],
            ),
            ("/worker", &[("load_timeout_ms", NUMBER)]),
        ],
    },
    // Harnesses: payer declarations choose from an enum for each list item.
    Module {
        id: "thalamus-harness",
        general: &[("carry_containment", SWITCH)],
        groups: &[
            (
                "/claude_code",
                &[("enabled", SWITCH), ("fork_tools", SWITCH)],
            ),
            (
                "/opencode2",
                &[
                    ("drain_max_minutes", NUMBER),
                    ("enabled", SWITCH),
                    ("enabled_providers", TEXT_LIST),
                    ("env", TEXT_MAP),
                    ("fork_tools", SWITCH),
                    ("worker_server", SWITCH),
                ],
            ),
            ("/payer", &[("declare", MENU_LIST)]),
            (
                "/pi",
                &[
                    ("drain_max_minutes", NUMBER),
                    ("enabled", SWITCH),
                    ("env", TEXT_MAP),
                    ("fork_tools", SWITCH),
                    ("idle_stop_minutes", NUMBER),
                    ("sessions_max", NUMBER),
                ],
            ),
        ],
    },
];

fn census_schema(root: &Path, module: &str) -> Schema {
    let reply = if module == "aft" {
        fs::read(root.join("aft-config-schema/config.schema.aft.json")).unwrap()
    } else {
        // The census stores the raw schema, not the config.schema reply envelope.
        let body = fs::read(root.join(format!("settings-census/{module}.schema.json"))).unwrap();
        let schema: Value = serde_json::from_slice(&body).unwrap();
        serde_json::to_vec(
            &json!({"module_id": module, "schema_digest": "census", "schema": schema}),
        )
        .unwrap()
    };
    decode_schema(&reply).unwrap_or_else(|error| panic!("{module}: {error}"))
}

fn matches_shape(actual: Form<'_>, expected: Shape) -> bool {
    match (actual, expected) {
        (Form::Scalar(actual), Shape::Scalar(expected))
        | (Form::List(actual), Shape::List(expected)) => actual == expected,
        (Form::Map(actual), Shape::Map(expected)) => {
            actual.key_pattern.is_some() && matches_shape(actual.entry(), *expected)
        }
        (Form::Object, OBJECT)
        | (Form::Switches, SWITCHES)
        | (Form::Json, JSON)
        | (Form::Key, KEY)
        | (Form::ReadOnly(_), READ_ONLY) => true,
        _ => false,
    }
}

fn check_page(module: &str, page: &str, rows: &[Row], pages: &mut Vec<Section<'_>>) {
    let index = pages
        .iter()
        .position(|section| section.key == page)
        .unwrap_or_else(|| panic!("{module}: missing page {page:?}"));
    let mut remaining = pages.remove(index).fields;
    for (name, expected) in rows {
        let pointer = format!("{page}/{name}");
        let index = remaining
            .iter()
            .position(|field| field.pointer == pointer)
            .unwrap_or_else(|| panic!("{module}: missing {pointer} on page {page:?}"));
        let actual = form(remaining.remove(index), Position::Row);
        assert!(
            matches_shape(actual, *expected),
            "{module}{pointer}: expected {expected:?}, got {actual:?}"
        );
    }
    assert!(
        remaining.is_empty(),
        "{module}: unexpected rows on page {page:?}: {:?}",
        remaining
            .iter()
            .map(|field| &field.pointer)
            .collect::<Vec<_>>()
    );
}

#[test]
fn every_pinned_census_row_has_its_expected_page_and_form() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut pinned: Vec<_> = fs::read_dir(fixtures.join("settings-census"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter_map(|name| name.strip_suffix(".schema.json").map(str::to_owned))
        .collect();
    pinned.push("aft".into());
    pinned.sort();
    assert_eq!(
        CENSUS.iter().map(|module| module.id).collect::<Vec<_>>(),
        pinned
    );

    let mut rows = 0;
    for module in CENSUS {
        let schema = census_schema(&fixtures, module.id);
        let mut pages = form_sections(&schema.fields);
        if !module.general.is_empty() {
            check_page(module.id, "", module.general, &mut pages);
            rows += module.general.len();
        }
        for (page, settings) in module.groups {
            check_page(module.id, page, settings, &mut pages);
            rows += settings.len();
        }
        assert!(
            pages.is_empty(),
            "{}: unexpected pages: {:?}",
            module.id,
            pages.iter().map(|page| &page.key).collect::<Vec<_>>()
        );
    }
    assert_eq!(rows, 355);
}

/// What the Add under a list or map of a pinned module's settings does at
/// Everywhere, as a settings page draws it: one of the Add sheet's kinds,
/// a chooser of the setting's own, the Add drawn disabled because the new
/// entry needs a separate editor, or no Add at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Adds {
    /// The sheet's free-text or choice item for a list.
    Item,
    /// The list whose items keep the website rule (`entry_rules`).
    Website,
    /// The sheet's name and one value, for a map.
    Keyed,
    /// The sheet's name and the entry's fields, for a map of objects.
    Entry,
    /// The sheet's name and a value for each column, for a table.
    Row,
    /// The setting's own chooser: models, or files and folders.
    Chooser,
    /// Drawn disabled: "This item needs a separate editor."
    Separate,
    /// No Add.
    Nothing,
}

use Adds::{
    Chooser as CHOOSER, Entry as ENTRY, Item as ITEM, Keyed as KEYED, Nothing as NOTHING,
    Row as ROW, Separate as SEPARATE, Website as WEBSITE,
};

/// Every list and map a settings page may draw an Add under, at the
/// address the page shows it: each named entry of a map of objects takes
/// the first sample name the map accepts, and its own lists and maps open
/// pages of their own. A list whose items are only read (objects, for
/// one) is here too, with no Add. Nothing inside a list's items, or
/// inside a map's entries that are lists or maps themselves, is reached:
/// those are only read.
fn add_places<'f>(fields: &'f [Field], base: &str, out: &mut Vec<(String, &'f Field)>) {
    for field in fields {
        let path = format!("{base}{}", field.pointer);
        match form(field, Position::Row) {
            Form::List(_) => out.push((path, field)),
            Form::ReadOnly(_) if field.kind == FieldKind::Array => out.push((path, field)),
            Form::Map(map) => {
                out.push((path.clone(), field));
                let name = ["e", "p/m"].into_iter().find(|name| map.accepts_key(name));
                if let Some(name) = name
                    && matches!(map.entry(), Form::Object | Form::Switches)
                {
                    add_places(&map.value.children, &join(&path, name), out);
                }
            }
            _ => add_places(&field.children, base, out),
        }
    }
}

/// What the Add under the setting `field`, drawn at `path`, does: as the
/// settings page decides it, through core's opener for the sheet, with a
/// table's Add made once for all its columns.
fn adds(schema: &Schema, key: &DraftKey, path: &str, field: &Field) -> Adds {
    let model_keyed =
        |field: &Field| matches!(form(field, Position::Row), Form::Map(map) if map.model_keys);
    if let Some(id) = table_at(&schema.fields, field, path) {
        let columns = table_columns(&schema.fields, id);
        if columns.iter().all(|column| model_keyed(column)) {
            return CHOOSER;
        }
        let pointers: Vec<String> = columns
            .iter()
            .map(|column| column.pointer.clone())
            .collect();
        return match row_columns(schema, key, &pointers) {
            Ok(_) => ROW,
            Err(Refused::SeparateEditor) => SEPARATE,
            Err(_) => NOTHING,
        };
    }
    match opener(schema, key, path) {
        Opener::List(_) if rule_at(schema, key, path).is_some() => WEBSITE,
        Opener::List(_) => ITEM,
        Opener::Keyed(_) => KEYED,
        Opener::Entry(_) => ENTRY,
        Opener::Table => ROW,
        Opener::Specialist => CHOOSER,
        Opener::SeparateEditor => SEPARATE,
        Opener::Unavailable => NOTHING,
    }
}

/// Each pinned module's lists and maps, by the address a page shows them
/// at, with what their Add does at Everywhere. A module with none has an
/// empty row, so every pinned module is named.
const ADD_CENSUS: &[(&str, &[(&str, Adds)])] = &[
    (
        "aft",
        &[
            ("/bash/env", KEYED),
            ("/bash/runon_env", ITEM),
            ("/checker", KEYED),
            ("/disabled_tools", ITEM),
            ("/formatter", KEYED),
            ("/harnesses", ENTRY),
            ("/harnesses/e/bash/env", KEYED),
            ("/harnesses/e/bash/runon_env", ITEM),
            ("/harnesses/e/checker", KEYED),
            ("/harnesses/e/disabled_tools", ITEM),
            ("/harnesses/e/formatter", KEYED),
            // A list of objects is only read.
            ("/harnesses/e/inspect/duplicates/expected_mirrors", NOTHING),
            ("/harnesses/e/sandbox/read_deny", ITEM),
            ("/harnesses/e/sandbox/write_allow", ITEM),
            ("/harnesses/e/shell/env_provider/command", ITEM),
            ("/harnesses/e/shell/env_provider/watch", ITEM),
            ("/index/roots", NOTHING),
            ("/inspect/duplicates/expected_mirrors", NOTHING),
            ("/lsp/disabled", ITEM),
            ("/lsp/servers", ENTRY),
            ("/lsp/servers/e/args", ITEM),
            ("/lsp/servers/e/env", KEYED),
            ("/lsp/servers/e/extensions", ITEM),
            ("/lsp/servers/e/root_markers", ITEM),
            ("/lsp/versions", KEYED),
            ("/sandbox/read_deny", ITEM),
            ("/sandbox/write_allow", ITEM),
            ("/shell/env_provider/command", ITEM),
            ("/shell/env_provider/watch", ITEM),
        ],
    ),
    // The one list whose items keep the website rule.
    ("basal", &[("/flow_install/net_hosts", WEBSITE)]),
    (
        "broca",
        &[
            ("/anthropic_fallbacks/refusal_resend/models", KEYED),
            ("/backup_classes", ITEM),
            // Each new entry is a map of its own.
            ("/billing/charge_basis", SEPARATE),
            ("/import/roots", ITEM),
            ("/private_content_providers", ITEM),
            ("/providers", ENTRY),
        ],
    ),
    ("cerebellum", &[]),
    ("cingulate", &[]),
    ("ckbus", &[]),
    ("claustrum", &[]),
    // Voice and Media: a new privacy entry, and a request limit keyed by
    // provider (the app's sheet for that map picks the provider; core's
    // Add for it is the keyed one).
    (
        "colliculus",
        &[("/privacy", ENTRY), ("/provider_rate_per_min", KEYED)],
    ),
    ("engram", &[("/restoreKinds", NOTHING)]),
    ("inspect", &[]),
    (
        "magic-context",
        &[
            // Each new entry is a list of its own.
            ("/dreamer/branches", SEPARATE),
            ("/execute_threshold_percentage", KEYED),
            ("/execute_threshold_tokens", KEYED),
            ("/keep_reasoning_tokens", KEYED),
            ("/prompt_surface/models", KEYED),
            ("/prompt_surface/tool_descriptions", KEYED),
            ("/protected_tools", KEYED),
        ],
    ),
    ("plexus", &[]),
    (
        "prefrontal",
        &[
            ("/disabled_agents", KEYED),
            ("/disabled_tools", KEYED),
            // The same pointer in another module than basal, Automations'
            // module, keeps the generic sheet: the website rule is basal's.
            ("/flows/install/net_hosts", ITEM),
            ("/harness/attach/attach_sessions", ITEM),
            ("/phone_push/sender_keys", ITEM),
            // Only a project's own file holds release branches.
            ("/release_branches", NOTHING),
            ("/worktrees/hydrate/copy", ITEM),
            ("/worktrees/hydrate/exclude", ITEM),
            ("/worktrees/prepare", ITEM),
        ],
    ),
    (
        "striatum",
        &[
            ("/accounts/floors", NOTHING),
            ("/accounts/order", ITEM),
            ("/concurrency/accounts", ENTRY),
            ("/concurrency/models", ENTRY),
            ("/concurrency/plans", ENTRY),
            ("/concurrency/providers", ENTRY),
            ("/consumer_priorities", KEYED),
            ("/consumers", ENTRY),
            ("/consumers/e/ladder", ITEM),
            ("/consumers/e/projects", ENTRY),
            ("/consumers/e/runners", NOTHING),
            ("/consumers/e/service_tiers", KEYED),
            ("/consumers/e/tool_capabilities", ITEM),
            ("/head_agents", ITEM),
            ("/models", ENTRY),
            // A model's entry is named provider/model.
            ("/models/p~1m/not_for", ITEM),
            ("/models/p~1m/only_for", ITEM),
            ("/models/p~1m/pin_only_for", ITEM),
            ("/pin_origin_callers", ITEM),
            ("/providers", ENTRY),
            ("/providers/e/accounts/floors", NOTHING),
            ("/providers/e/accounts/order", ITEM),
            ("/providers/e/models", ITEM),
            ("/providers/e/not_for", ITEM),
            ("/providers/e/only_for", ITEM),
            ("/providers/e/pin_only_for", ITEM),
            ("/quota_model_pools", NOTHING),
            ("/runners", NOTHING),
            ("/subscription_multipliers", KEYED),
        ],
    ),
    (
        "subc-mcp",
        &[
            ("/harness", ENTRY),
            ("/harness/e/prompts/overrides", ENTRY),
            ("/harness/e/providers", ENTRY),
            ("/harness/e/providers/e/tools/overrides", ENTRY),
            ("/prompts/overrides", ENTRY),
            ("/providers", ENTRY),
            ("/providers/e/tools/overrides", ENTRY),
        ],
    ),
    ("synapse", &[("/preload_models", NOTHING)]),
    (
        "thalamus-harness",
        &[
            ("/opencode2/enabled_providers", ITEM),
            ("/opencode2/env", KEYED),
            ("/payer/declare", ITEM),
            ("/pi/env", KEYED),
        ],
    ),
];

/// Every list and map of every pinned module resolves its Add as the
/// census says: the sheet's kind, a chooser of its own, or the Add drawn
/// disabled for a separate editor. Only this census is read: no record of
/// Add places kept outside the code decides anything, here or in the app.
#[test]
fn every_pinned_list_and_map_resolves_its_add_as_the_census_says() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut actual = Vec::new();
    for module in CENSUS {
        let schema = census_schema(&fixtures, module.id);
        let key = DraftKey::new(module.id, Level::User);
        let mut places = Vec::new();
        add_places(&schema.fields, "", &mut places);
        let rows: Vec<(String, Adds)> = places
            .into_iter()
            .map(|(path, field)| {
                let resolved = adds(&schema, &key, &path, field);
                (path, resolved)
            })
            .collect();
        actual.push((module.id, rows));
    }
    let expected: Vec<(&str, Vec<(String, Adds)>)> = ADD_CENSUS
        .iter()
        .map(|(module, rows)| {
            (
                *module,
                rows.iter()
                    .map(|(path, resolved)| ((*path).to_owned(), *resolved))
                    .collect(),
            )
        })
        .collect();
    let listed = |census: &[(&str, Vec<(String, Adds)>)]| {
        census
            .iter()
            .map(|(module, rows)| {
                let rows: Vec<String> = rows
                    .iter()
                    .map(|(path, resolved)| format!("        ({path:?}, {resolved:?}),"))
                    .collect();
                format!("    ({module:?}, &[\n{}\n    ]),", rows.join("\n"))
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(
        actual == expected,
        "the Add census differs; every pinned module resolves as:\n{}",
        listed(&actual)
    );
}
