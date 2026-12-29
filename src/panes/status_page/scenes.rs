//! Pictures of the page without a daemon, each with the code that sets it up.
//! Every scene is drawn from the scene reading below: its modules, their
//! health, Credential Vault degraded, and their figures. The reading gives each
//! read the page makes as Subconscious answers it, in the shapes of the pinned
//! samples (`fixtures/supervisor-reads-v1/` for the page's and the details'
//! reads, `fixtures/supervisor-health-v1/` for health), and the scenes put
//! those replies through the app's own decoders. No decoder is built or tested
//! on this reading: the decoders' samples are the pinned ones.

use std::time::{Duration, Instant};

use alfonso_core::model::Source;
use alfonso_core::status_page::demand::ReadRequest;
use alfonso_core::status_page::log_buffer::{LogPage, LogRequest};
use alfonso_core::status_page::log_watch::SectionNotice;
use alfonso_core::status_page::supervisor_reads::{
    decode_logs, decode_processes, decode_terminals,
};
use alfonso_core::wire::Link;
use alfonso_core::wire::health::ModuleNames;
use serde_json::{Value, json};
use subc_client_rs::CatalogList;

use super::{Over, open_details, point, shown_pane, sync};
use crate::shown::Shown;
use crate::source::status_page::WindowReads;
use crate::state::{App, WindowId};

pub(crate) const SCENES: &[crate::Scene] = &[
    ("status-page", degraded),
    ("status-page-hover", hover),
    ("status-page-turn", turn),
    ("status-page-healthy", healthy),
    ("status-page-no-link", no_link),
    ("status-page-details", details),
    ("status-page-details-busy", details_busy),
    ("status-page-details-older", details_older),
    ("status-page-no-device", no_device),
    ("status-page-warm", warm),
    ("status-page-sign-in", sign_in),
    ("status-page-sign-ins", sign_ins),
    ("status-page-paid-key", paid_key),
];

// The scene reading. Values a module might not report are set for every module
// (the small modules' memory and CPU, Agent Foundational Toolkit's pid), so
// each scene shows them.

/// One module as the sample reads it.
#[derive(Clone, Copy)]
pub(super) struct Sample {
    name: &'static str,
    /// CPU now, in percent of one core.
    cpu: f64,
    /// Whether the sample gives CPU now as at least `cpu`: some of the
    /// module's processes went unmeasured, which Subconscious reports by
    /// marking the module's figures a lower bound.
    at_least: bool,
    /// Cores used on average over the last hour.
    cores: f64,
    megabytes: u64,
    /// How long it has been running, in minutes.
    running: i64,
}

impl Sample {
    const fn new(name: &'static str, cpu: f64, cores: f64, megabytes: u64) -> Sample {
        Sample {
            name,
            cpu,
            at_least: false,
            cores,
            megabytes,
            running: RUNNING_MINUTES,
        }
    }

    const fn at_least(self) -> Sample {
        Sample {
            at_least: true,
            ..self
        }
    }

    const fn running(self, minutes: i64) -> Sample {
        Sample {
            running: minutes,
            ..self
        }
    }
}

/// The modules, by id, in the sample's order.
pub(super) const MODULES: [(&str, Sample); 27] = [
    (
        "prefrontal",
        Sample::new("Agent Coordination", 433., 2.1, 866).at_least(),
    ),
    (
        "entorhinal",
        Sample::new("Fonsos and Projects", 0.6, 0.03, 142),
    ),
    (
        "thalamus-harness",
        Sample::new("Third-Party Harnesses", 136., 0.95, 667)
            .at_least()
            .running(68),
    ),
    (
        "basal",
        Sample::new("Automations", 0.4, 0.02, 96).running(36),
    ),
    (
        "magic-context",
        Sample::new("Context and Memory Manager", 1.1, 0.03, 330),
    ),
    ("striatum", Sample::new("AI Model Routing", 26., 0.29, 816)),
    ("fusiform", Sample::new("Model Catalog", 0.3, 0.02, 64)),
    (
        "broca",
        Sample::new("Model Runner", 28., 0.31, 682).running(3 * 60 + 27),
    ),
    ("synapse", Sample::new("Local AI Engine", 0., 0., 4_800)),
    ("insula", Sample::new("Usage Limits", 0.2, 0.01, 38)),
    ("astrocyte", Sample::new("Spending Tracker", 4.8, 0.06, 282)),
    ("occipital", Sample::new("Chat Views", 0.9, 0.04, 188)),
    ("wernicke", Sample::new("Chat Delivery", 0.7, 0.03, 121)),
    ("colliculus", Sample::new("Voice and Media", 0.1, 0.01, 57)),
    (
        "aft",
        Sample::new("Agent Foundational Toolkit", 73., 0.88, 9_800).at_least(),
    ),
    (
        "cerebellum",
        Sample::new("Browser and Computer Use", 0.5, 0.02, 211),
    ),
    ("motor", Sample::new("Remote Builds", 0.3, 0.02, 74)),
    ("inspect", Sample::new("Process Inspector", 1.4, 0.04, 46)),
    ("claustrum", Sample::new("Credential Vault", 0.2, 0.01, 48)),
    ("cingulate", Sample::new("Approvals", 0.2, 0.01, 33)),
    ("engram", Sample::new("Backup and Restore", 0.1, 0.01, 29)),
    ("plexus", Sample::new("Service Connections", 0.2, 0.01, 61)),
    ("callosum", Sample::new("Connected Devices", 0.4, 0.02, 72)),
    ("subc-mcp", Sample::new("MCP Gateway", 0.6, 0.03, 54)),
    ("ckbus", Sample::new("Message Bus", 2.1, 0.06, 118)),
    (
        "nats-hub",
        Sample::new("Message transport (hub)", 1.2, 0.04, 23),
    ),
    (
        "nats-server",
        Sample::new("Message transport (server)", 1.6, 0.04, 19),
    ),
];

/// Credential Vault's health summary when the sample reads it degraded,
/// with the command its health report gives.
const VAULT: &str = "1 login needs signing in again: oauth:anthropic:ada-home. Signing in \
                     again usually fixes it: run `ck auth login --provider anthropic --id \
                     oauth:anthropic:ada-home --replace`";

/// Credential Vault's health summary when two of its logins need signing
/// in again, written in the shape of [`VAULT`].
const VAULT_TWO: &str = "2 logins need signing in again: oauth:anthropic:ada-home, \
                         oauth:anthropic:work. Signing in again usually fixes it: run `ck auth \
                         login --provider anthropic --id oauth:anthropic:ada-home --replace`";

/// Most modules have run this long in the sample: 6h 54m.
const RUNNING_MINUTES: i64 = 6 * 60 + 54;

/// Subconscious's version in the sample. It has run as long as most modules;
/// the sample gives no reading of what it uses itself.
const DAEMON_VERSION: &str = "0.56.22";

/// Agent Foundational Toolkit's build, the only one the sample read: its
/// builds for the other modules are placeholders no picture shows, so the
/// reading leaves them unreported, as a daemon may.
const AFT_BUILD: &str = "6b178e0e";

/// Agent Foundational Toolkit's pid in the sample.
const AFT_PID: u32 = 48_213;

/// Agent Foundational Toolkit's processes as the sample names them: its own,
/// then its children and its agents' commands, each with a pid of its own (its
/// pid plus this offset), its role and its memory in megabytes where the sample
/// gives it.
const AFT_PROCESSES: [(u32, &str, &str, Option<u64>); 7] = [
    (0, "Agent Foundational Toolkit", "root", Some(5_200)),
    (27, "rust-analyzer", "child", Some(2_100)),
    (28, "rust-analyzer", "child", Some(2_000)),
    (89, "tsc", "agent_command", Some(445)),
    (97, "biome", "agent_command", None),
    (98, "biome", "agent_command", None),
    (117, "node", "child", None),
];

/// The design sample's recent starts and exits: the module, how many
/// minutes before the reading it ended, and the signal that stopped it,
/// if one did; otherwise it exited cleanly. Each was started again.
const RECENT: [(&str, i64, Option<i32>); 4] = [
    ("basal", 36, None),
    ("thalamus-harness", 69, None),
    ("thalamus-harness", 99, None),
    ("broca", 3 * 60 + 27, Some(9)),
];

/// Agent Foundational Toolkit's log as the sample has it, newest first: the
/// time of day, the level and the words.
const AFT_LOG: [(&str, &str, &str); 16] = [
    (
        "18:30:19.575",
        "info",
        "scope.watch opened scope /Users/ada/Work/Projects/bakery-orders",
    ),
    (
        "18:30:19.102",
        "warn",
        "[ses_alfonso:sidekick-0\u{2026}] search ran past its 1.5 s budget (1.72 s), returning \
         partial results",
    ),
    ("18:30:18.664", "info", "index.refresh 640 files in 118 ms"),
    (
        "18:30:17.930",
        "info",
        "snapshot.write 12 actors, 0 warming roots",
    ),
    (
        "18:30:16.412",
        "info",
        "lsp.request rust-analyzer textDocument/hover 25 ms",
    ),
    (
        "18:30:15.877",
        "debug",
        "scope.watch 2 changes coalesced in src/pages",
    ),
    (
        "18:30:14.205",
        "info",
        "edit.apply src/basket.rs 3 hunks, formatted",
    ),
    (
        "18:30:12.991",
        "info",
        "lsp.request tsc diagnostics 8 files, 0 errors",
    ),
    (
        "18:30:11.506",
        "warn",
        "[ses_alfonso:mason-3\u{2026}] callgraph cache miss for packages/menu, rebuilding",
    ),
    (
        "18:30:09.338",
        "info",
        "scope.watch closed scope /Users/ada/Work/Projects/phrasebook",
    ),
    ("18:30:07.720", "info", "search.semantic 17 hits in 64 ms"),
    (
        "18:30:05.004",
        "info",
        "snapshot.write 12 actors, 0 warming roots",
    ),
    ("18:30:03.381", "info", "biome.format 4 files"),
    (
        "18:30:01.902",
        "info",
        "lsp.request rust-analyzer workspace/symbol 90 ms",
    ),
    (
        "18:29:58.640",
        "info",
        "scope.watch opened scope /Users/ada/Work/Projects/phrasebook",
    ),
    ("18:29:55.117", "info", "index.refresh 52 files in 24 ms"),
];

/// Credential Vault's log while it is degraded, newest first.
const VAULT_LOG: [(&str, &str, &str); 4] = [
    (
        "18:30:02.118",
        "warn",
        "refresh failed for oauth:anthropic:ada-home: the provider refused the saved sign-in \
         (invalid_grant)",
    ),
    (
        "18:29:02.104",
        "info",
        "health: 1 login needs signing in again",
    ),
    ("18:25:02.097", "info", "5 logins checked, 4 fresh"),
    (
        "18:20:01.986",
        "warn",
        "refresh failed for oauth:anthropic:ada-home: the provider refused the saved sign-in \
         (invalid_grant)",
    ),
];

/// Every other module's log in the sample, newest first.
const QUIET_LOG: [(&str, &str, &str); 3] = [
    ("18:30:12.400", "info", "health check passed"),
    ("18:29:12.390", "info", "health check passed"),
    ("18:28:12.410", "info", "health check passed"),
];

/// The number the sample makes up each module's pid and last health check
/// from, from its id and its name.
fn seed(id: &str, sample: &Sample) -> u64 {
    (id.len() * 7 + sample.name.len()) as u64
}

/// A module's pid: Agent Foundational Toolkit's from the sample, and for
/// the others the one the sample makes up.
fn pid(id: &str, sample: &Sample) -> u32 {
    if id == "aft" {
        AFT_PID
    } else {
        40_000 + seed(id, sample) as u32 * 131
    }
}

/// How long before the reading the module's health was last checked:
/// 33 seconds for Agent Foundational Toolkit, and for the others the time
/// the sample makes up.
fn checked_ago_ms(id: &str, sample: &Sample) -> i64 {
    let seconds = if id == "aft" {
        33
    } else {
        seed(id, sample) % 50 + 4
    };
    seconds as i64 * 1_000
}

/// How many times the module was started again since Subconscious started.
fn restarts(id: &str) -> usize {
    RECENT.iter().filter(|(module, ..)| *module == id).count()
}

fn sample(id: &str) -> &'static Sample {
    &MODULES
        .iter()
        .find(|(module, _)| *module == id)
        .unwrap_or_else(|| panic!("the design's sample has no {id}"))
        .1
}

/// The catalog's names for the modules: the name each is shown by.
fn catalog_reply() -> Value {
    json!({
        "op": "catalog.list",
        "generation": 1,
        "modules": MODULES
            .iter()
            .map(|(id, sample)| json!({
                "module_id": id, "display_name": sample.name, "roles": [], "control_ops": [],
            }))
            .collect::<Vec<_>>(),
    })
}

/// The `supervisor.list` reply `seconds` after the scene's first read of
/// it, at `now`: every module running, with its health word (Credential
/// Vault's degraded when `vault_degraded`), its memory, its CPU over the
/// last hour and its CPU counter, with Subconscious's own row. The counter
/// grows by `seconds` of the module's CPU now since that first read, so
/// two replies a second apart give the sample's CPU now.
fn list_reply(now: i64, vault_degraded: bool, seconds: f64) -> Value {
    const HOUR_MS: u64 = 3_600_000;
    let modules: Vec<Value> = MODULES
        .iter()
        .map(|(id, sample)| {
            let running_ms = sample.running * 60_000;
            // The CPU used since the module started, at its average over
            // the last hour, and then at its CPU now.
            let cpu_ms =
                (sample.cores * running_ms as f64 + sample.cpu * 10. * seconds).round() as u64;
            let memory = sample.megabytes * 1_000_000;
            let processes = if *id == "aft" { AFT_PROCESSES.len() } else { 1 };
            let mut tree = json!({
                "measured_at_ms": now, "cpu_ms": cpu_ms, "memory_bytes": memory,
                "memory_kind": "phys_footprint", "process_count": processes,
                "source": "process_tree",
            });
            if sample.at_least {
                tree["bound"] = "lower".into();
            }
            // The module's own process. The sample splits only Agent
            // Foundational Toolkit's memory between its processes, and no
            // module's CPU, so the rest is the module's own.
            let own_memory = AFT_PROCESSES[0]
                .3
                .filter(|_| *id == "aft")
                .map_or(memory, |megabytes| megabytes * 1_000_000);
            let health = if *id == "claustrum" && vault_degraded {
                "degraded"
            } else {
                "ok"
            };
            json!({
                "module_id": id, "state": "running", "enabled": true, "live": true,
                "protocol": "subc", "launch_nonce_env": false, "health": health,
                "pending_reload": {
                    "path": {"status": "match"},
                    "image": {"status": "unavailable", "reason": "not_yet_measured"},
                    "spec": {"status": "match"},
                },
                "last_probe_ms": now - checked_ago_ms(id, sample),
                "restart_count": restarts(id), "max_restarts": 5,
                "lifetime_restarts": restarts(id), "spawn_generation": 1 + restarts(id),
                "restart_window_secs": 600, "drain_timeout_ms": 30_000,
                "restart_backoff_ms": 0, "restart_max_backoff_ms": 30_000,
                "resources": {
                    "status": "measured", "cpu_user_ms": cpu_ms, "cpu_system_ms": 0,
                    "memory_bytes": own_memory, "memory_kind": "phys_footprint", "swap_bytes": 0,
                },
                "tree": tree,
                "cpu_last_hour": {
                    "cpu_ms": (sample.cores * HOUR_MS as f64).round() as u64,
                    "covered_ms": HOUR_MS,
                },
            })
        })
        .collect();
    json!({
        "op": "supervisor.list",
        "generation": 1,
        "agent_commands": [],
        "modules": modules,
        "daemon": {
            "version": DAEMON_VERSION,
            "start_time_ms": now - RUNNING_MINUTES * 60_000,
        },
    })
}

/// The `supervisor.health` reply at `now`: every module healthy, apart from
/// Credential Vault, degraded with `vault` when that is given. Agent
/// Foundational Toolkit reports what it is doing.
pub(super) fn health_reply(now: i64, vault: Option<&str>) -> Value {
    let modules: Vec<Value> = MODULES
        .iter()
        .map(|(id, sample)| {
            let checked = now - checked_ago_ms(id, sample);
            let mut entry = json!({
                "module_id": id, "status": "ok", "consecutive_failures": 0,
                "late_answer_count": 0, "last_action": null, "last_action_ms": null,
                "last_probe_ms": checked,
            });
            match (*id, vault) {
                ("claustrum", Some(summary)) => {
                    entry["status"] = "degraded".into();
                    entry["summary"] = summary.into();
                    entry["last_action"] = "report".into();
                    entry["last_action_ms"] = checked.into();
                }
                ("aft", _) => {
                    entry["metrics"] =
                        json!({"actor_count": 12, "warming_roots": 0, "snapshot_age_ms": 5_003});
                }
                _ => {}
            }
            entry
        })
        .collect();
    json!({"op": "supervisor.health", "generation": 1, "modules": modules})
}

/// The `supervisor.spawn_snapshot` reply at `now`: each module's own
/// process, with its pid and when it started.
fn spawn_snapshot_reply(now: i64) -> Value {
    json!({
        "op": "supervisor.spawn_snapshot",
        "cursor": {"daemon_incarnation": "design-sample", "seq": 1},
        "ring_bound": 4096,
        "live": MODULES
            .iter()
            .map(|(id, sample)| json!({
                "module_id": id, "pid": pid(id, sample), "spawn_generation": 1 + restarts(id),
                "spawned_at_ms": now - sample.running * 60_000,
            }))
            .collect::<Vec<_>>(),
    })
}

/// The `supervisor.provenance` reply: the build Agent Foundational Toolkit
/// reports for itself.
fn provenance_reply() -> Value {
    json!({
        "op": "supervisor.provenance",
        "modules": [{
            "module_id": "aft",
            "module_declared": {"status": "reported", "build": {"build_git_sha": AFT_BUILD}},
            "daemon_observed": {"running_image": {"status": "unavailable",
                                                  "reason": "not_yet_measured"}},
        }],
    })
}

/// The `supervisor.processes` reply for `id` at `now`: Agent Foundational
/// Toolkit's processes as the sample names them, and every other module's
/// own process alone.
fn processes_reply(id: &str, now: i64) -> Value {
    let sample = sample(id);
    let started = now - sample.running * 60_000;
    let parent = pid(id, sample);
    let process = |pid: u32, name: &str, role: &str, megabytes: Option<u64>| {
        json!({
            "pid": pid, "parent_pid": (role != "root").then_some(parent),
            "name": name, "role": role,
            "start_time_ms": started,
            "memory_bytes": megabytes.map(|megabytes| megabytes * 1_000_000),
        })
    };
    let processes: Vec<Value> = if id == "aft" {
        AFT_PROCESSES
            .iter()
            .map(|(offset, name, role, megabytes)| {
                process(AFT_PID + offset, name, role, *megabytes)
            })
            .collect()
    } else {
        vec![process(parent, sample.name, "root", Some(sample.megabytes))]
    };
    json!({
        "op": "supervisor.processes", "module_id": id, "measured_at_ms": now,
        "memory_kind": "phys_footprint", "truncated": false, "processes": processes,
    })
}

/// The `supervisor.terminals` reply for `id` at `now`: the times the
/// sample saw it end and start again.
fn terminals_reply(id: &str, now: i64) -> Value {
    let entries: Vec<Value> = RECENT
        .iter()
        .filter(|(module, ..)| *module == id)
        .map(|(_, minutes, signal)| {
            let mut entry = json!({
                "at_ms": now - minutes * 60_000, "daemon_incarnation": "design-sample",
                "disposition": "restarting",
            });
            match signal {
                Some(signal) => {
                    entry["exit_kind"] = "crash".into();
                    entry["exit_signal"] = (*signal).into();
                }
                None => {
                    entry["exit_kind"] = "clean".into();
                    entry["exit_code"] = 0.into();
                }
            }
            entry
        })
        .collect();
    json!({
        "op": "supervisor.terminals", "module_id": id,
        "daemon_started_at_ms": now - RUNNING_MINUTES * 60_000, "entries": entries,
    })
}

/// The `supervisor.logs` reply for `id`'s newest lines, oldest first, read
/// on the scene's day: Credential Vault's own while it is degraded
/// (`vault_degraded`).
fn logs_reply(s: &App, id: &str, vault_degraded: bool) -> Value {
    let log: &[(&str, &str, &str)] = match id {
        "aft" => &AFT_LOG,
        "claustrum" if vault_degraded => &VAULT_LOG,
        _ => &QUIET_LOG,
    };
    json!({
        "op": "supervisor.logs",
        "module_id": id,
        "lines": log
            .iter()
            .rev()
            .map(|(time, level, words)| json!({
                "at_ms": today_at(s, time), "level": level, "source": "log", "text": words,
            }))
            .collect::<Vec<_>>(),
    })
}

/// The time `time` ("18:30:19.575") on the scene's day, in the window's zone,
/// as the sample was read at 18:30.
fn today_at(s: &App, time: &str) -> u64 {
    use chrono::TimeZone;
    let zone = s.zone();
    let now = s.fleet_model().now;
    chrono::NaiveTime::parse_from_str(time, "%H:%M:%S%.3f")
        .ok()
        .and_then(|time| Some(zone.at(now)?.date_naive().and_time(time)))
        .and_then(|at| zone.from_local_datetime(&at).single())
        .map_or(now, |at| at.timestamp_millis())
        .try_into()
        .unwrap_or_default()
}

fn body(reply: &Value) -> Vec<u8> {
    reply.to_string().into_bytes()
}

// The scenes.

pub(super) fn degraded(s: &mut App) {
    show(s, Some(VAULT), 2);
}

pub(super) fn healthy(s: &mut App) {
    show(s, None, 2);
}

/// The connection has just gone. After two seconds a page takes the window.
pub(super) fn no_link(s: &mut App) {
    healthy(s);
    s.data
        .health
        .connection_changed(subc_client_rs::ConnectionState::Dropped);
}

/// Pointing at Credential Vault in the list: its part lights, the brain
/// turns to show it and its card comes up.
pub(super) fn hover(s: &mut App) {
    degraded(s);
    point_from_list(s, "claustrum");
}

/// Pointing at Chat Views, at the back of the brain, turns the brain round.
pub(super) fn turn(s: &mut App) {
    degraded(s);
    point_from_list(s, "occipital");
}

/// The degraded page on a computer where no graphics device could be made
/// to draw the brain: its rectangle stays empty and the list beside it is
/// the same.
pub(super) fn no_device(s: &mut App) {
    degraded(s);
    s.brain_device.hold_lost();
}

/// The degraded page in the warm appearance, the other look the person can
/// pick, from whose sheet and ink every part of the page takes its colours.
pub(super) fn warm(s: &mut App) {
    s.pick_theme(alfonso_core::appearance::Theme::Warm);
    degraded(s);
}

/// The healthy page while no task can run by itself, because nobody has said
/// whether Fonsos may use the one paid key by themselves.
pub(super) fn paid_key(s: &mut App) {
    healthy(s);
    crate::dialog::paid_choice::scenes::hold(s, crate::dialog::paid_choice::scenes::Keys::One);
}

/// The degraded page while Fonsos need the permissions `open` names on this
/// Mac: their hints stand in the strip and count with the modules.
pub(crate) fn hinted(
    s: &mut App,
    open: &[crate::panes::settings::computer_permissions::scenes::Asked],
) {
    degraded(s);
    let requests = crate::panes::settings::computer_permissions::scenes::requests(open);
    s.data.permission_setup.hints.take(Some(&requests));
}

/// Credential Vault degraded, with the vault's list read on its open
/// connection holding the one login its summary names: the strip offers
/// Sign in again for it in place of the command.
pub(super) fn sign_in(s: &mut App) {
    degraded(s);
    crate::panes::sign_ins::scenes::hold_logins(
        s,
        &[
            ("oauth:openai:work", "ok"),
            ("oauth:anthropic:ada-home", "needs_sign_in"),
        ],
    );
}

/// Credential Vault degraded with two logins needing a new sign-in, both
/// in the vault's list: the strip offers to open Sign-ins & keys on the
/// first.
pub(super) fn sign_ins(s: &mut App) {
    show(s, Some(VAULT_TWO), 2);
    crate::panes::sign_ins::scenes::hold_logins(
        s,
        &[
            ("oauth:anthropic:ada-home", "needs_sign_in"),
            ("oauth:openai:work", "ok"),
            ("oauth:anthropic:work", "needs_sign_in"),
        ],
    );
}

/// Puts the scene reading in place of the sample fleet's and shows the page:
/// the link to Subconscious, the modules' names, `list_reads` replies to the
/// page's list read a second apart (which carry the roster too), its spawn
/// snapshot and builds, and every module's health, with Credential Vault
/// degraded with `vault` when that is given. The window has its rail of
/// creatures alone.
fn show(s: &mut App, vault: Option<&str>, list_reads: u32) {
    s.model.source = Source::Live;
    link(s);
    let catalog: CatalogList =
        serde_json::from_value(catalog_reply()).expect("the catalog's names");
    *s.data.module_names = ModuleNames::from_catalog(&catalog);
    let now = s.fleet_model().now;
    let first = Instant::now();
    for read in 0..list_reads {
        let seconds = f64::from(read);
        let at = first + Duration::from_secs(u64::from(read));
        read_list(s, vault.is_some(), at, seconds);
    }
    page_reply(
        s,
        &ReadRequest::SpawnSnapshot,
        &spawn_snapshot_reply(now),
        first,
    );
    page_reply(s, &ReadRequest::Provenance, &provenance_reply(), first);
    vault_says(s, vault);
    let window = s.windows.first_id();
    *s.windows.get_mut(window).rail_open = false;
    s.show_view(alfonso_core::views::STATUS_PAGE_PLACE);
}

fn link(s: &mut App) {
    *s.data.link = Link::Connected {
        modules: MODULES.len(),
        ready: MODULES.len(),
    };
}

/// Links another page's scene to a CortexKit whose modules are all healthy,
/// which the status bar then says.
pub(crate) fn linked(s: &mut App) {
    link(s);
    vault_says(s, None);
}

/// Gives the page the reading's `supervisor.list` reply `seconds` after a
/// scene's first, received at `at`, with Credential Vault's health word
/// degraded when `vault_degraded`. CPU now is the counters' growth since
/// the reply before, over the time between the two.
pub(crate) fn read_list(s: &mut App, vault_degraded: bool, at: Instant, seconds: f64) {
    let now = s.fleet_model().now;
    let reply = list_reply(now, vault_degraded, seconds);
    page_reply(s, &ReadRequest::List, &reply, at);
}

/// Applies `reply` as the daemon's answer to the page's read `request`,
/// received at `at`, as the app applies the daemon's own.
fn page_reply(s: &mut App, request: &ReadRequest, reply: &Value, at: Instant) {
    s.data
        .status_page
        .hold_page_reply(&mut s.data.health, request, &body(reply), at);
}

/// Every module healthy, or Credential Vault degraded with `summary`: the
/// reading's health reply, as the status bar's health read applies it.
pub(super) fn vault_says(s: &mut App, summary: Option<&str>) {
    let reply = health_reply(s.fleet_model().now, summary);
    s.data.health.set_entries(Ok(
        serde_json::from_value(reply["modules"].clone()).expect("the health entries")
    ));
}

/// Points at `module`'s row as the pointer would, with the brain's turn
/// already over: a picture is one frame.
fn point_from_list(s: &mut App, module: &str) {
    at_once(s, |s, window, _| {
        point(s, window, Over::List, module, true, Duration::ZERO);
    });
}

/// Does `act` to the first window's page with the brain turning and fading
/// at once, so a picture, which is one frame, shows where it ends.
fn at_once(s: &mut App, act: impl FnOnce(&mut App, WindowId, u64)) {
    let window = s.windows.first_id();
    let Some(pane) = shown_pane(s, window) else {
        return;
    };
    let reduced = &Shown::peek(&s.windows.get(window).panes.status_page).reduced_motion;
    reduced.set(true);
    sync(s, window, pane, Duration::ZERO);
    act(s, window, pane);
    // The window's next poll gives the brain back its motion, from the
    // angle it now rests at.
    Shown::peek(&s.windows.get(window).panes.status_page)
        .reduced_motion
        .set(false);
}

/// Agent Foundational Toolkit's details open: its facts, its processes, its
/// build, its starts and its log.
pub(super) fn details(s: &mut App) {
    let now = open_aft(s);
    let log = decode_logs(&body(&logs_reply(s, "aft", true)))
        .expect("the log")
        .page;
    let reads = hold(s);
    reads.processes.apply(Ok(
        decode_processes(&body(&processes_reply("aft", now))).expect("the processes")
    ));
    reads.terminals.apply(Ok(
        decode_terminals(&body(&terminals_reply("aft", now))).expect("the starts and exits")
    ));
    hold_log(reads, log);
}

/// Agent Foundational Toolkit's details at their busiest, beyond the sample: as
/// many processes as the daemon sends, which cuts the list at 256, a full log
/// of 5,000 lines, some long, some cut short, and a run of restarts.
pub(super) fn details_busy(s: &mut App) {
    let now = open_aft(s);
    let started = now - RUNNING_MINUTES * 60_000;
    let processes: Vec<Value> = (0..alfonso_core::status_page::supervisor_reads::PROCESS_LIMIT
        as u32)
        .map(|at| {
            let (name, role) = match at {
                0 => ("Agent Foundational Toolkit".to_owned(), "root"),
                at if at % 7 == 0 => (format!("worker-{at}"), "agent_command"),
                at => (format!("worker-{at}"), "child"),
            };
            json!({
                "pid": AFT_PID + at, "parent_pid": AFT_PID, "name": name, "role": role,
                "start_time_ms": started, "cpu_ms": 1_000 * u64::from(at),
                "memory_bytes": 4_000_000_000_u64 - 15_000_000 * u64::from(at),
            })
        })
        .collect();
    let lines: Vec<Value> = (0..alfonso_core::status_page::log_buffer::LINE_LIMIT as u64)
        .map(|at| {
            let level = ["info", "info", "debug", "info", "warn", "info", "error"][at as usize % 7];
            let text = if at % 11 == 0 {
                format!(
                    "request {at} waited on scope /Users/ada/Work/Projects/\
                     bakery-orders/packages/menu/src/pickup_times for {} ms before it was answered",
                    at % 900
                )
            } else {
                format!("request {at} handled in {} ms", at % 300)
            };
            json!({
                "at_ms": u64::try_from(now).unwrap_or_default() - 5_000_000 + at * 1_000,
                "level": level, "source": "log", "text": text, "cut": at % 250 == 249,
            })
        })
        .collect();
    let restarts: Vec<Value> = (1..=6)
        .map(|at: i64| {
            json!({
                "at_ms": started - at * 1_800_000, "disposition": "restarting",
                "exit_kind": "crash", "exit_signal": 9,
            })
        })
        .collect();
    let log = decode_logs(&body(&json!({
        "op": "supervisor.logs", "module_id": "aft", "lines": lines,
    })))
    .expect("the log")
    .page;
    let reads = hold(s);
    reads.processes.apply(Ok(decode_processes(&body(&json!({
        "op": "supervisor.processes", "module_id": "aft", "memory_kind": "phys_footprint",
        "truncated": true, "processes": processes,
    })))
    .expect("the processes")));
    reads.terminals.apply(Ok(decode_terminals(&body(&json!({
        "op": "supervisor.terminals", "module_id": "aft", "entries": restarts, "dropped": 3,
    })))
    .expect("the starts and exits")));
    hold_log(reads, log);
}

/// Agent Foundational Toolkit's details from a Subconscious that doesn't
/// report a module's processes or log yet: those sections say so, and the
/// others are as before.
pub(super) fn details_older(s: &mut App) {
    let now = open_aft(s);
    let reads = hold(s);
    reads.terminals.apply(Ok(
        decode_terminals(&body(&terminals_reply("aft", now))).expect("the starts and exits")
    ));
    reads.processes_notice = Some(SectionNotice::NotOffered);
    reads.log_notice = Some(SectionNotice::NotOffered);
}

/// The degraded page with Agent Foundational Toolkit's details open, its
/// part lit and the brain turned to show it, as a picture shows it once the
/// turn is over. Returns the scene's clock.
fn open_aft(s: &mut App) -> i64 {
    degraded(s);
    at_once(s, |s, window, pane| {
        open_details(s, window, "aft");
        sync(s, window, pane, Duration::ZERO);
    });
    s.fleet_model().now
}

/// The details reading for Agent Foundational Toolkit in the first window.
fn hold(s: &mut App) -> &mut WindowReads<WindowId> {
    let window = s.windows.first_id();
    s.data.status_page.hold_details(window, "aft")
}

/// Holds `page` as the newest page of the module's unfiltered log.
fn hold_log(reads: &mut WindowReads<WindowId>, page: LogPage) {
    let request = LogRequest {
        module_id: "aft".into(),
        levels: None,
        text: None,
    };
    reads.log.set_request(Some(request), Instant::now());
    let session = reads.log.session().cloned().expect("the log is open");
    let read = reads
        .log
        .request_newest(&session)
        .expect("its first page is wanted");
    reads.log.apply_page(&read, page);
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use alfonso_core::status_page::StatusPage;
    use alfonso_core::status_page::supervisor_reads::{
        decode_list, decode_provenance, decode_spawn_snapshot,
    };
    use alfonso_core::wire::health::SupervisorHealthEntry;
    use rune::{Key, KeyEvent, Mods, Runtime};

    use super::super::{list, parts};
    use super::*;
    use crate::holder::pane_key;
    use crate::screen_tests::{settle, top_of, window_of};

    /// A window `size` points wide and high showing the page as `scene`
    /// sets it up, and the page's pane.
    fn page(size: (f32, f32), scene: fn(&mut App)) -> (Runtime<App>, u64) {
        let mut rt = window_of(size);
        rt.update(move |s, _| scene(s));
        settle(&mut rt, 4);
        let pane = shown_pane(&rt.state, rt.state.windows.first_id()).expect("the page is shown");
        (rt, pane)
    }

    fn ids() -> Vec<&'static str> {
        MODULES.iter().map(|(id, _)| *id).collect()
    }

    fn row(rt: &Runtime<App>, pane: u64, module: &str) -> rune::ElementInfo {
        let key = list::button_key(pane, module);
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key.as_str()) && !element.exiting)
            .unwrap_or_else(|| panic!("{module}'s row"))
    }

    fn press(rt: &mut Runtime<App>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt, 2);
    }

    /// A fixed clock for replies read outside a window.
    const NOW: i64 = 1_796_581_800_000;

    #[test]
    fn every_read_in_the_reading_names_the_same_modules() {
        let (roster, fields) = decode_list(&body(&list_reply(NOW, true, 0.))).unwrap();
        assert_eq!(
            roster
                .iter()
                .map(|row| row.module_id.as_str())
                .collect::<Vec<_>>(),
            ids(),
            "the roster lists every module, none left unread"
        );
        assert_eq!(
            fields
                .modules
                .iter()
                .map(|row| row.module_id.as_str())
                .collect::<Vec<_>>(),
            ids()
        );
        let health: Vec<SupervisorHealthEntry> =
            serde_json::from_value(health_reply(NOW, Some(VAULT))["modules"].clone()).unwrap();
        assert_eq!(
            health
                .iter()
                .map(|entry| entry.module_id.as_str())
                .collect::<Vec<_>>(),
            ids()
        );
        let catalog: CatalogList = serde_json::from_value(catalog_reply()).unwrap();
        let names = ModuleNames::from_catalog(&catalog);
        for (id, sample) in MODULES {
            assert_eq!(names.display_name(id), Some(sample.name), "{id}'s name");
        }
        let spawns = decode_spawn_snapshot(&body(&spawn_snapshot_reply(NOW))).unwrap();
        assert_eq!(
            spawns
                .live
                .iter()
                .map(|root| root.module_id.as_str())
                .collect::<Vec<_>>(),
            ids()
        );
        let provenance = decode_provenance(&body(&provenance_reply())).unwrap();
        assert_eq!(
            provenance.modules.len(),
            1,
            "Agent Foundational Toolkit's build"
        );
        let app = window_of((800., 600.));
        for id in ids() {
            let processes = decode_processes(&body(&processes_reply(id, NOW))).unwrap();
            assert_eq!(processes.module_id, id);
            assert!(!processes.processes.is_empty(), "{id} has its own process");
            let terminals = decode_terminals(&body(&terminals_reply(id, NOW))).unwrap();
            assert_eq!(terminals.module_id, id);
            let log = decode_logs(&body(&logs_reply(&app.state, id, true))).unwrap();
            assert_eq!(log.module_id, id);
            assert!(!log.page.lines.is_empty(), "{id} has a log");
        }
    }

    /// Every field path in `value`, `[]` standing for an array's rows: the
    /// reply's shape without its values. What a module reports about
    /// itself (`metrics`) is free-form, so the fields inside it are left
    /// out.
    fn shape(value: &Value, at: &str, into: &mut BTreeSet<String>) {
        match value {
            Value::Object(fields) => {
                for (key, field) in fields {
                    let path = format!("{at}.{key}");
                    into.insert(path.clone());
                    if key != "metrics" {
                        shape(field, &path, into);
                    }
                }
            }
            Value::Array(rows) => {
                for row in rows {
                    shape(row, &format!("{at}[]"), into);
                }
            }
            _ => {}
        }
    }

    /// The shape of every pinned reply among `bodies` whose operation is
    /// `op`.
    fn pinned(bodies: impl IntoIterator<Item = Value>, op: &str) -> BTreeSet<String> {
        let mut paths = BTreeSet::new();
        for body in bodies {
            if body["op"] == op {
                shape(&body, "", &mut paths);
            }
        }
        assert!(!paths.is_empty(), "the pinned samples answer {op}");
        paths
    }

    fn reads_v1(op: &str) -> BTreeSet<String> {
        let samples = include_str!("../../../fixtures/supervisor-reads-v1/samples.jsonl");
        pinned(
            samples
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap()["body"].clone()),
            op,
        )
    }

    fn health_v1() -> BTreeSet<String> {
        let samples = [
            include_str!("../../../fixtures/supervisor-health-v1/health-ok-degraded.jsonl"),
            include_str!("../../../fixtures/supervisor-health-v1/health-summary.jsonl"),
            include_str!("../../../fixtures/supervisor-health-v1/health-failing-unknown.jsonl"),
            include_str!("../../../fixtures/supervisor-health-v1/health-disabled.jsonl"),
        ];
        pinned(
            samples.iter().map(|sample| {
                // Each sample is the request, then the reply.
                serde_json::from_str::<Value>(sample.lines().nth(1).expect("a reply")).unwrap()
            }),
            "supervisor.health",
        )
    }

    /// The fields of `reply` that no pinned reply has, apart from the ones
    /// `typed` names.
    fn unpinned(reply: &Value, pinned: &BTreeSet<String>, typed: &[&str]) -> Vec<String> {
        let mut paths = BTreeSet::new();
        shape(reply, "", &mut paths);
        paths
            .into_iter()
            .filter(|path| !pinned.contains(path) && !typed.iter().any(|t| path.starts_with(t)))
            .collect()
    }

    #[test]
    fn the_readings_replies_have_the_shapes_of_the_pinned_samples() {
        let app = window_of((800., 600.));
        // Fields the pinned samples never fill where the reading has them,
        // which the decoders take from Subconscious's own reply types: a
        // tree whose figures are a lower bound (the sample marks three
        // modules' CPU "at least"), a build a module reports for itself, and
        // a running image Subconscious hasn't checked yet, a shape the
        // samples pin only for Subconscious's own row.
        let lower_bound = [".modules[].tree.bound"];
        let provenance_fields = [
            ".modules[].module_declared.build",
            ".modules[].daemon_observed.running_image.reason",
        ];
        let replies = [
            (
                "supervisor.list",
                list_reply(NOW, true, 1.),
                &lower_bound[..],
            ),
            (
                "supervisor.spawn_snapshot",
                spawn_snapshot_reply(NOW),
                &[][..],
            ),
            (
                "supervisor.provenance",
                provenance_reply(),
                &provenance_fields[..],
            ),
            ("supervisor.processes", processes_reply("aft", NOW), &[][..]),
            (
                "supervisor.processes",
                processes_reply("basal", NOW),
                &[][..],
            ),
            (
                "supervisor.terminals",
                terminals_reply("basal", NOW),
                &[][..],
            ),
            (
                "supervisor.terminals",
                terminals_reply("broca", NOW),
                &[][..],
            ),
            (
                "supervisor.logs",
                logs_reply(&app.state, "aft", true),
                &[][..],
            ),
        ];
        for (op, reply, typed) in replies {
            assert_eq!(reply["op"], op);
            assert_eq!(
                unpinned(&reply, &reads_v1(op), typed),
                Vec::<String>::new(),
                "{op}: fields supervisor-reads-v1 doesn't have"
            );
        }
        for vault in [Some(VAULT), None] {
            assert_eq!(
                unpinned(&health_reply(NOW, vault), &health_v1(), &[]),
                Vec::<String>::new(),
                "fields supervisor-health-v1 doesn't have"
            );
        }
    }

    /// How many modules the strip says need attention.
    fn strip_lines(rt: &Runtime<App>) -> usize {
        rt.elements()
            .iter()
            .filter(|element| {
                !element.exiting
                    && element
                        .text
                        .as_deref()
                        .is_some_and(|said| said.contains(" needs attention \u{b7} "))
            })
            .count()
    }

    #[test]
    fn in_every_scene_the_strip_lists_what_the_status_bar_counts() {
        for (name, scene) in SCENES {
            let (rt, _) = page((1440., 900.), *scene);
            let counted = rt
                .state
                .data
                .health
                .summary()
                .map_or(0, |summary| summary.attention.len());
            assert_eq!(strip_lines(&rt), counted, "{name}");
            let bar = if counted == 1 {
                "1 needs attention".to_owned()
            } else {
                format!("{counted} need attention")
            };
            assert_eq!(top_of(&rt, &bar).is_some(), counted > 0, "{name}: {bar}");
        }
        let (rt, _) = page((1440., 900.), degraded);
        assert_eq!(strip_lines(&rt), 1, "Credential Vault needs attention");
    }

    #[test]
    fn after_one_list_read_cpu_now_is_a_dash_in_the_row_and_the_heading() {
        let once: fn(&mut App) = |s| show(s, Some(VAULT), 1);
        let (rt, pane) = page((1440., 1200.), once);
        let said = row(&rt, pane, "claustrum").label.unwrap_or_default();
        assert!(said.contains("CPU not reported"), "{said}");
        assert!(
            top_of(
                &rt,
                "Memory \u{2265}19.7 GB \u{b7} CPU now \u{2014} \u{b7} last hour \u{2265}5.09 cores"
            )
            .is_some(),
            "CPU now needs two reads"
        );

        let (rt, pane) = page((1440., 1200.), degraded);
        let said = row(&rt, pane, "claustrum").label.unwrap_or_default();
        assert!(said.contains("CPU 0.2%"), "{said}");
    }

    #[test]
    fn without_a_graphics_device_no_brain_is_laid_out_and_the_whole_list_works() {
        for width in [1440., 900.] {
            let (mut rt, pane) = page((width, 1400.), no_device);
            assert!(
                Shown::peek(&rt.state.windows.first().panes.status_page).no_device,
                "{width}: the page knows"
            );
            assert!(
                rt.effect_slot(crate::brain::MARK).is_none(),
                "{width}: no brain is laid out"
            );
            assert!(
                !rt.elements().iter().any(|element| element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("status-pill-"))),
                "{width}: no pill over the brain"
            );
            for (module, _) in MODULES {
                assert!(
                    row(&rt, pane, module).label.is_some(),
                    "{width}: {module} is listed"
                );
            }
            rt.update(move |_, tx| tx.focus(pane_key(pane), true));
            settle(&mut rt, 3);
            press(&mut rt, Key::End);
            press(&mut rt, Key::Enter);
            assert_eq!(
                Shown::peek(&rt.state.windows.first().panes.status_page)
                    .details
                    .as_deref(),
                Some("nats-server"),
                "{width}: the keys reach the last module and open it"
            );
        }
    }

    #[test]
    fn in_the_warm_look_every_part_takes_the_warm_palettes_colours() {
        let (rt, pane) = page((1440., 900.), warm);
        let p = *rt.state.palette;
        assert_eq!(
            p,
            crate::palette::Palette::with(
                &crate::palette::Theme::WARM_LIGHT,
                rt.state.appearance.accent
            )
        );
        let page = StatusPage::new(&rt.state.data.health, &rt.state.data.module_names);
        let lights = parts(&page, &p);
        assert!(!lights.is_empty());
        assert_eq!(
            Shown::peek(&rt.state.windows.first().panes.status_page).parts,
            lights,
            "the brain is lit in the warm palette's colours"
        );
        let sheet = [p.sheet.r, p.sheet.g, p.sheet.b];
        for (module, style) in &lights {
            assert_ne!(style.colour, sheet, "{module}'s part stands out");
        }
        assert_eq!(row(&rt, pane, "claustrum").fill, p.warn.alpha(0.1));
        let key = format!("status-strip-{pane}");
        let strip = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key.as_str()))
            .expect("the strip");
        assert_eq!(strip.fill, p.warn.alpha(0.1));
    }
}
