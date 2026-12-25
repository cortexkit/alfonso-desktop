//! Daemon control requests and reply decoders for the status page.

use std::cmp::Reverse;

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::Value;
use subc_control::{
    ChildMemoryKind, ClientControlRequest, LiveSpawn, ResourceBound, SpawnCursor,
    SupervisorDaemonProvenance, SupervisorEntry, SupervisorLogOptions, SupervisorModuleProvenance,
    SupervisorProcessRole, TerminalDisposition, TerminalExitKind, TreeSource,
};
use subc_protocol::session::HealthStatus;

use crate::status_page::{
    demand::ReadRequest,
    log_buffer::{LogLine, LogPage, LogRequest, LogSource},
};

pub const PROCESS_LIMIT: usize = 256;

/// Window and delivery tags are local; only the question goes to the daemon.
pub fn control_request(request: ReadRequest) -> Result<ClientControlRequest, String> {
    Ok(match request {
        ReadRequest::List => ClientControlRequest::SupervisorList {},
        ReadRequest::Describe => ClientControlRequest::ServerDescribe {},
        ReadRequest::SpawnSnapshot => ClientControlRequest::SupervisorSpawnSnapshot {},
        ReadRequest::Provenance => ClientControlRequest::SupervisorProvenance { module_id: None },
        ReadRequest::HealthProbe(module_id) => {
            ClientControlRequest::SupervisorHealthProbe { module_id }
        }
        ReadRequest::Terminals(module_id) => {
            ClientControlRequest::SupervisorTerminals { module_id }
        }
        ReadRequest::Processes(module_id) => {
            ClientControlRequest::SupervisorProcesses { module_id }
        }
        ReadRequest::Logs {
            request,
            before,
            limit,
        } => {
            let (module_id, options) = log_options(request, Some(limit))?;
            ClientControlRequest::SupervisorLogs {
                module_id,
                options,
                before,
            }
        }
    })
}

pub fn log_watch_request(
    request: LogRequest,
    limit: Option<u32>,
) -> Result<ClientControlRequest, String> {
    let (module_id, options) = log_options(request, limit)?;
    Ok(ClientControlRequest::SupervisorLogsSubscribe { module_id, options })
}

/// The module and filters a log read or watch sends, for daemon client calls
/// that take them as arguments rather than as a whole request.
pub fn log_options(
    request: LogRequest,
    limit: Option<u32>,
) -> Result<(String, SupervisorLogOptions), String> {
    let levels = request
        .levels
        .map(|levels| {
            levels
                .into_iter()
                .map(|level| {
                    serde_json::from_value(Value::String(level))
                        .map_err(|error| format!("log level: {error}"))
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    Ok((
        request.module_id,
        SupervisorLogOptions {
            levels,
            text: request.text,
            limit,
        },
    ))
}

/// A read may fail without making the previous answer unusable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastGood<T> {
    pub value: Option<T>,
    pub failed: Option<String>,
}

impl<T> Default for LastGood<T> {
    fn default() -> Self {
        Self {
            value: None,
            failed: None,
        }
    }
}

impl<T: PartialEq> LastGood<T> {
    pub fn apply(&mut self, read: Result<T, String>) -> bool {
        match read {
            Ok(value) => {
                let recovered = self.failed.take().is_some();
                if self.value.as_ref() == Some(&value) {
                    return recovered;
                }
                self.value = Some(value);
            }
            Err(reason) => {
                if self.failed.as_ref() == Some(&reason) {
                    return false;
                }
                self.failed = Some(reason);
            }
        }
        true
    }
}

fn body(bytes: &[u8], operation: &str) -> Result<Value, String> {
    let body =
        crate::wire::result_or_bare(bytes).map_err(|error| format!("{operation}: {error}"))?;
    if !body.is_object() {
        return Err(format!("{operation}: expected a reply object"));
    }
    // Wrapped replies can leave the operation outside the result object.
    if let Some(op) = body.get("op")
        && op.as_str() != Some(operation)
    {
        return Err(format!("{operation}: unexpected reply operation {op}"));
    }
    Ok(body)
}

fn decode<T: DeserializeOwned>(bytes: &[u8], operation: &str) -> Result<T, String> {
    serde_json::from_value(body(bytes, operation)?).map_err(|error| format!("{operation}: {error}"))
}

fn row<T: DeserializeOwned>(value: Value, label: &str) -> Option<T> {
    serde_json::from_value(value)
        .inspect_err(|error| log_line!("{label}: unreadable row: {error}"))
        .ok()
}

fn rows<T: DeserializeOwned>(values: Vec<Value>, label: &str) -> Vec<T> {
    values
        .into_iter()
        .filter_map(|value| row(value, label))
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RootResources {
    pub status: Option<String>,
    pub reason: Option<String>,
    pub cpu_user_ms: Option<u64>,
    pub cpu_system_ms: Option<u64>,
    pub memory_bytes: Option<u64>,
    pub memory_kind: Option<ChildMemoryKind>,
    pub swap_bytes: Option<u64>,
}

impl RootResources {
    pub fn cpu_ms(&self) -> Option<u64> {
        self.cpu_user_ms?.checked_add(self.cpu_system_ms?)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CpuLastHour {
    pub cpu_ms: Option<u64>,
    pub covered_ms: Option<u64>,
    pub bound: Option<ResourceBound>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ProcessGroup {
    pub name: String,
    pub count: Option<u64>,
    pub cpu_ms: Option<u64>,
    pub memory_bytes: Option<u64>,
    pub bound: Option<ResourceBound>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct TreeOwn {
    pub cpu_ms: Option<u64>,
    pub memory_bytes: Option<u64>,
    pub bound: Option<ResourceBound>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ProcessTree {
    pub measured_at_ms: Option<u64>,
    pub cpu_ms: Option<u64>,
    pub memory_bytes: Option<u64>,
    pub memory_kind: Option<ChildMemoryKind>,
    pub process_count: Option<u64>,
    pub source: Option<TreeSource>,
    pub bound: Option<ResourceBound>,
    pub own: Option<TreeOwn>,
    // Absent means the daemon gave no per-name breakdown for this tree.
    #[serde(default, deserialize_with = "tree_groups")]
    pub groups: Option<Vec<ProcessGroup>>,
}

fn tree_groups<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<ProcessGroup>>, D::Error> {
    let groups = Option::<Vec<Value>>::deserialize(deserializer)?;
    Ok(groups.map(|groups| rows(groups, "supervisor.list tree group")))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DaemonResources {
    pub measured_at_ms: Option<u64>,
    pub pid: Option<u32>,
    pub start_time_ms: Option<i64>,
    pub version: Option<String>,
    pub resources: Option<RootResources>,
    pub cpu_last_hour: Option<CpuLastHour>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModuleResources {
    pub module_id: String,
    pub resources: Option<RootResources>,
    pub tree: Option<ProcessTree>,
    pub tree_unavailable: Option<String>,
    // The daemon puts history beside the current tree reading, not inside it.
    pub cpu_last_hour: Option<CpuLastHour>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListFields {
    pub modules: Vec<ModuleResources>,
    pub daemon: Option<DaemonResources>,
}

#[derive(Deserialize)]
struct ListBody {
    modules: Vec<Value>,
    daemon: Option<Value>,
}

#[derive(Deserialize)]
struct ListRow {
    resources: Option<RootResources>,
    tree: Option<ProcessTree>,
    tree_unavailable: Option<String>,
    cpu_last_hour: Option<CpuLastHour>,
    #[serde(flatten)]
    roster: SupervisorEntry,
}

/// Separate the roster used by Health from the measurements the page holds.
pub fn decode_list(bytes: &[u8]) -> Result<(Vec<SupervisorEntry>, ListFields), String> {
    let ListBody { modules, daemon } = decode(bytes, "supervisor.list")?;
    let (roster, modules) = rows::<ListRow>(modules, "supervisor.list module")
        .into_iter()
        .map(|entry| {
            let fields = ModuleResources {
                module_id: entry.roster.module_id.clone(),
                resources: entry.resources,
                tree: entry.tree,
                tree_unavailable: entry.tree_unavailable,
                cpu_last_hour: entry.cpu_last_hour,
            };
            (entry.roster, fields)
        })
        .unzip();
    Ok((
        roster,
        ListFields {
            modules,
            daemon: daemon.and_then(|daemon| row(daemon, "supervisor.list daemon")),
        },
    ))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Describe {
    pub pid: Option<u32>,
    pub uptime_ms: Option<u64>,
    pub protocol_ver: u8,
    pub connected_clients: Option<u64>,
    pub build_git_sha: Option<String>,
    pub build_lock_digest: Option<String>,
}

pub fn decode_describe(bytes: &[u8]) -> Result<Describe, String> {
    decode(bytes, "server.describe")
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct HealthProbe {
    pub module_id: String,
    pub status: HealthStatus,
    pub summary: Option<String>,
    pub detail: Option<String>,
    pub metrics: Option<Value>,
}

impl HealthProbe {
    pub fn command(&self) -> Option<&str> {
        crate::wire::health::reported_command(self.summary.as_deref()?)
    }
}

pub fn decode_health_probe(bytes: &[u8]) -> Result<HealthProbe, String> {
    decode(bytes, "supervisor.health_probe")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpawnSnapshot {
    pub cursor: SpawnCursor,
    pub ring_bound: Option<u64>,
    pub live: Vec<LiveSpawn>,
}

pub fn decode_spawn_snapshot(bytes: &[u8]) -> Result<SpawnSnapshot, String> {
    #[derive(Deserialize)]
    struct Body {
        cursor: SpawnCursor,
        ring_bound: Option<u64>,
        live: Vec<Value>,
    }
    let reply: Body = decode(bytes, "supervisor.spawn_snapshot")?;
    Ok(SpawnSnapshot {
        cursor: reply.cursor,
        ring_bound: reply.ring_bound,
        live: rows(reply.live, "supervisor.spawn_snapshot process"),
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Provenance {
    pub daemon: Option<SupervisorDaemonProvenance>,
    pub modules: Vec<SupervisorModuleProvenance>,
}

pub fn decode_provenance(bytes: &[u8]) -> Result<Provenance, String> {
    #[derive(Deserialize)]
    struct Body {
        daemon: Option<Value>,
        modules: Vec<Value>,
    }
    let reply: Body = decode(bytes, "supervisor.provenance")?;
    Ok(Provenance {
        daemon: reply
            .daemon
            .and_then(|value| row(value, "supervisor.provenance daemon")),
        modules: rows(reply.modules, "supervisor.provenance module"),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Terminal {
    pub at_ms: Option<i64>,
    pub daemon_incarnation: Option<String>,
    pub disposition: TerminalDisposition,
    pub disposition_detail: Option<String>,
    pub exit_kind: Option<TerminalExitKind>,
    pub exit_code: Option<i32>,
    pub exit_signal: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terminals {
    pub module_id: String,
    pub daemon_started_at_ms: Option<i64>,
    pub dropped: Option<u64>,
    pub entries: Vec<Terminal>,
}

pub fn decode_terminals(bytes: &[u8]) -> Result<Terminals, String> {
    #[derive(Deserialize)]
    struct Body {
        module_id: String,
        daemon_started_at_ms: Option<i64>,
        dropped: Option<u64>,
        entries: Vec<Value>,
    }
    let reply: Body = decode(bytes, "supervisor.terminals")?;
    Ok(Terminals {
        module_id: reply.module_id,
        daemon_started_at_ms: reply.daemon_started_at_ms,
        dropped: reply.dropped,
        entries: rows(reply.entries, "supervisor.terminals entry"),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Process {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub role: SupervisorProcessRole,
    pub start_time_ms: Option<u64>,
    pub cpu_ms: Option<u64>,
    pub memory_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Processes {
    pub module_id: String,
    pub measured_at_ms: Option<u64>,
    pub memory_kind: Option<ChildMemoryKind>,
    pub state: Option<String>,
    pub processes: Vec<Process>,
    pub truncated: bool,
}

pub fn decode_processes(bytes: &[u8]) -> Result<Processes, String> {
    #[derive(Deserialize)]
    struct Body {
        module_id: String,
        measured_at_ms: Option<u64>,
        memory_kind: Option<ChildMemoryKind>,
        state: Option<String>,
        processes: Vec<Value>,
        truncated: bool,
    }
    let reply: Body = decode(bytes, "supervisor.processes")?;
    let mut processes = rows::<Process>(reply.processes, "supervisor.processes process");
    processes.sort_by_key(|row| {
        (
            row.role != SupervisorProcessRole::Root,
            Reverse(row.memory_bytes),
        )
    });
    let truncated = reply.truncated || processes.len() > PROCESS_LIMIT;
    processes.truncate(PROCESS_LIMIT);
    Ok(Processes {
        module_id: reply.module_id,
        measured_at_ms: reply.measured_at_ms,
        memory_kind: reply.memory_kind,
        state: reply.state,
        processes,
        truncated,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum WireLogSource {
    Log,
    Stderr,
}

#[derive(Deserialize)]
struct WireLogLine {
    at_ms: Option<u64>,
    level: Option<String>,
    source: WireLogSource,
    text: String,
    cut: Option<bool>,
}

impl From<WireLogLine> for LogLine {
    fn from(line: WireLogLine) -> Self {
        Self {
            at_ms: line.at_ms,
            level: line.level,
            source: match line.source {
                WireLogSource::Log => LogSource::Log,
                WireLogSource::Stderr => LogSource::Stderr,
            },
            text: line.text,
            cut: line.cut.unwrap_or(false),
        }
    }
}

#[derive(Deserialize)]
struct LogPageBody {
    lines: Vec<Value>,
    before: Option<String>,
}

impl LogPageBody {
    fn into_page(self, label: &str) -> LogPage {
        // The daemon orders the lines, including lines with no timestamp.
        LogPage {
            lines: rows::<WireLogLine>(self.lines, label)
                .into_iter()
                .map(LogLine::from)
                .collect(),
            before: self.before,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logs {
    pub module_id: String,
    pub page: LogPage,
}

pub fn decode_logs(bytes: &[u8]) -> Result<Logs, String> {
    #[derive(Deserialize)]
    struct Body {
        module_id: String,
        #[serde(flatten)]
        page: LogPageBody,
    }
    let reply: Body = decode(bytes, "supervisor.logs")?;
    Ok(Logs {
        module_id: reply.module_id,
        page: reply.page.into_page("supervisor.logs line"),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogUpdate {
    Snapshot(LogPage),
    Line(LogLine),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEvent {
    pub module_id: String,
    pub update: LogUpdate,
}

/// A malformed line is omitted without ending the watch. Watch-end errors
/// arrive on the control stream's error path, not as line events.
pub fn decode_log_event(bytes: &[u8]) -> Result<Option<LogEvent>, String> {
    #[derive(Deserialize)]
    struct Body {
        module_id: String,
        #[serde(flatten)]
        event: Event,
    }
    #[derive(Deserialize)]
    #[serde(tag = "event", rename_all = "snake_case")]
    enum Event {
        Snapshot(LogPageBody),
        Line { line: Value },
    }
    let reply: Body = decode(bytes, "supervisor.logs_subscribe")?;
    let update = match reply.event {
        Event::Snapshot(page) => Some(LogUpdate::Snapshot(
            page.into_page("supervisor.logs_subscribe snapshot line"),
        )),
        Event::Line { line } => row::<WireLogLine>(line, "supervisor.logs_subscribe line")
            .map(|line| LogUpdate::Line(line.into())),
    };
    Ok(update.map(|update| LogEvent {
        module_id: reply.module_id,
        update,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample(tag: &str) -> Value {
        include_str!("../../../../fixtures/supervisor-reads-v1/samples.jsonl")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .find(|row| row["tag"] == tag)
            .unwrap_or_else(|| panic!("no supervisor sample named {tag}"))
    }

    fn bytes(body: &Value) -> Vec<u8> {
        serde_json::to_vec(body).unwrap()
    }

    fn shapes(tag: &str) -> [Vec<u8>; 2] {
        let body = sample(tag)["body"].clone();
        let mut inner = body.clone();
        let op = inner.as_object_mut().unwrap().remove("op").unwrap();
        [bytes(&body), bytes(&json!({"op": op, "result": inner}))]
    }

    #[test]
    fn supervisor_description_keeps_reading_when_control_operations_are_added() {
        for bytes in shapes("describe") {
            let described = decode_describe(&bytes).unwrap();
            assert_eq!(described.pid, Some(4200));
        }
        let body = sample("describe");
        assert!(
            body["body"]["subc_ops"]
                .as_array()
                .unwrap()
                .iter()
                .any(|op| op == "operator.review_watch")
        );
    }

    fn filter() -> LogRequest {
        LogRequest {
            module_id: "reed-reader".into(),
            levels: Some(vec!["warn".into()]),
            text: Some("TIMEOUT".into()),
        }
    }

    #[test]
    fn status_reads_encode_as_the_daemons_typed_control_requests() {
        for (request, tag) in [
            (ReadRequest::List, "list"),
            (ReadRequest::Describe, "describe"),
            (ReadRequest::SpawnSnapshot, "spawn_snapshot"),
            (
                ReadRequest::HealthProbe("reed-vault".into()),
                "health_probe",
            ),
            (
                ReadRequest::Terminals("reed-clean".into()),
                "terminals_clean",
            ),
            (
                ReadRequest::Processes("reed-reader".into()),
                "processes_running",
            ),
            (
                ReadRequest::Logs {
                    request: filter(),
                    before: sample("logs_filtered_cut")["body"]["before"]
                        .as_str()
                        .map(str::to_owned),
                    limit: 1,
                },
                "logs_before",
            ),
        ] {
            assert_eq!(
                serde_json::to_value(control_request(request).unwrap()).unwrap(),
                sample(tag)["request"],
                "{tag}"
            );
        }
        // The sample narrows to one module; the page reads the whole fleet.
        let mut expected = sample("provenance")["request"].clone();
        expected.as_object_mut().unwrap().remove("module_id");
        assert_eq!(
            serde_json::to_value(control_request(ReadRequest::Provenance).unwrap()).unwrap(),
            expected
        );
        assert_eq!(
            serde_json::to_value(log_watch_request(filter(), Some(2)).unwrap()).unwrap(),
            sample("logs_subscribe_snapshot")["request"]
        );
    }

    #[test]
    fn list_decodes_roster_process_trees_and_daemon_measurements() {
        for bytes in shapes("list") {
            let (roster, fields) = decode_list(&bytes).unwrap();
            assert_eq!(roster.len(), 5);
            assert!(!roster[2].enabled);
            assert_eq!(roster[2].state, "disabled");
            assert!(roster[0].tree.is_none());
            let kinds: Vec<_> = fields
                .modules
                .iter()
                .filter_map(|row| row.tree.as_ref()?.memory_kind.as_ref())
                .map(|kind| serde_json::to_value(kind).unwrap())
                .collect();
            assert_eq!(
                kinds,
                [
                    "cgroup_memory",
                    "phys_footprint",
                    "resident_set",
                    "windows_working_set"
                ]
            );
            let module = &fields.modules[0];
            assert_eq!(module.module_id, "reed-cgroup");
            let resources = module.resources.as_ref().unwrap();
            assert_eq!(resources.cpu_ms(), Some(4));
            assert_eq!(resources.memory_bytes, Some(1_048_576));
            assert_eq!(resources.swap_bytes, Some(0));
            let tree = module.tree.as_ref().unwrap();
            assert_eq!(tree.cpu_ms, Some(700));
            assert_eq!(tree.memory_bytes, Some(2_097_152));
            let group = &tree.groups.as_ref().unwrap()[0];
            assert_eq!(
                (&*group.name, group.count, group.cpu_ms),
                ("sleep", Some(1), Some(200))
            );
            let hour = module.cpu_last_hour.as_ref().unwrap();
            assert_eq!((hour.cpu_ms, hour.covered_ms), (Some(600), Some(60_000)));
            let off = &fields.modules[2];
            assert!(off.tree.is_none());
            assert!(off.cpu_last_hour.is_none());
            assert_eq!(off.resources.as_ref().unwrap().cpu_ms(), None);
            assert_eq!(off.resources.as_ref().unwrap().memory_bytes, None);
            let daemon = fields.daemon.unwrap();
            assert_eq!(daemon.pid, Some(4200));
            assert_eq!(daemon.version.as_deref(), Some("fixture-version"));
            assert_eq!(daemon.resources.unwrap().cpu_ms(), Some(125));
            assert_eq!(daemon.cpu_last_hour.unwrap().covered_ms, Some(60_000));
        }
    }

    #[test]
    fn bad_list_rows_and_groups_leave_their_neighbors_readable() {
        let mut reply = sample("list")["body"].clone();
        let modules = reply["modules"].as_array_mut().unwrap();
        modules[0]["tree"]["groups"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!({"name": 42}));
        modules[0]["resources"] = json!({"cpu_system_ms": 0, "memory_bytes": 0, "extra": 17});
        modules.insert(1, json!({"module_id": 8}));
        reply["daemon"] = json!(false);
        let (roster, fields) = decode_list(&bytes(&reply)).unwrap();
        assert_eq!(roster.len(), 5);
        assert_eq!(fields.modules.len(), roster.len());
        assert!(fields.daemon.is_none());
        let resource = fields.modules[0].resources.as_ref().unwrap();
        assert_eq!(resource.cpu_ms(), None);
        assert_eq!(resource.cpu_system_ms, Some(0));
        assert_eq!(resource.memory_bytes, Some(0));
        let groups = fields.modules[0]
            .tree
            .as_ref()
            .unwrap()
            .groups
            .as_ref()
            .unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].name, "sleep");
    }

    #[test]
    fn describe_keeps_daemon_identity_and_zero_clients() {
        for bytes in shapes("describe") {
            let daemon = decode_describe(&bytes).unwrap();
            assert_eq!(daemon.pid, Some(4200));
            assert_eq!(daemon.protocol_ver, 2);
            assert_eq!(daemon.connected_clients, Some(0));
            assert_eq!(daemon.build_git_sha, Some("a".repeat(40)));
            assert_eq!(daemon.build_lock_digest, Some("b".repeat(64)));
        }
    }

    #[test]
    fn probe_keeps_health_facts_and_the_supplied_command() {
        for bytes in shapes("health_probe") {
            let probe = decode_health_probe(&bytes).unwrap();
            assert_eq!(probe.module_id, "reed-vault");
            assert_eq!(probe.status, HealthStatus::Degraded);
            assert_eq!(probe.detail.as_deref(), Some("signin_pending"));
            assert_eq!(probe.metrics, Some(json!({"requests_pending": 2})));
            assert_eq!(probe.command(), Some("ck auth login"));
        }
    }

    #[test]
    fn spawn_snapshot_keeps_root_identity_and_start_time() {
        for bytes in shapes("spawn_snapshot") {
            let spawn = decode_spawn_snapshot(&bytes).unwrap();
            assert_eq!(spawn.ring_bound, Some(4096));
            assert_eq!(spawn.cursor.seq, 1);
            assert_eq!(spawn.live.len(), 1);
            let root = &spawn.live[0];
            assert_eq!(root.module_id, "reed-reader");
            assert_eq!(root.pid, 4201);
            assert_eq!(root.spawned_at_ms, 1_793_600_000_000);
        }
    }

    #[test]
    fn provenance_keeps_declared_and_observed_evidence_separate() {
        for bytes in shapes("provenance") {
            let reply = decode_provenance(&bytes).unwrap();
            let daemon = reply.daemon.unwrap();
            assert_eq!(daemon.daemon_build.build_git_sha, None);
            let module = &reply.modules[0];
            assert_eq!(module.module_id, "reed-reader");
            assert_eq!(module.daemon_observed.pid, Some(4201));
            assert!(matches!(
                module.module_declared,
                subc_control::ModuleDeclaredProvenance::Unverifiable
            ));
        }
    }

    #[test]
    fn terminals_decode_clean_and_signaled_exits_and_dropped_count() {
        for (tag, code, signal, dropped) in [
            ("terminals_clean", Some(0), None, None),
            ("terminals_signal", None, Some(15), None),
            ("terminals_dropped", Some(0), None, Some(1)),
        ] {
            for bytes in shapes(tag) {
                let reply = decode_terminals(&bytes).unwrap();
                assert_eq!(reply.daemon_started_at_ms, Some(1_793_600_000_000));
                assert_eq!(reply.dropped, dropped);
                assert_eq!(reply.entries.len(), 1);
                assert_eq!(reply.entries[0].at_ms, Some(1_793_600_000_000));
                assert_eq!(reply.entries[0].exit_code, code);
                assert_eq!(reply.entries[0].exit_signal, signal);
            }
        }
    }

    #[test]
    fn processes_decode_roles_and_distinguish_a_disabled_module() {
        for bytes in shapes("processes_running") {
            let reply = decode_processes(&bytes).unwrap();
            assert!(!reply.truncated);
            assert_eq!(reply.processes.len(), 3);
            let root = &reply.processes[0];
            assert_eq!(root.role, SupervisorProcessRole::Root);
            assert_eq!(root.pid, 4201);
            assert_eq!(root.parent_pid, Some(4200));
            assert_eq!(root.name, "sh");
            assert_eq!(root.start_time_ms, Some(1_793_600_000_000));
            assert_eq!(root.cpu_ms, Some(500));
            assert_eq!(root.memory_bytes, Some(1_048_576));
            assert_eq!(reply.processes[1].role, SupervisorProcessRole::Child);
            assert_eq!(reply.processes[2].role, SupervisorProcessRole::AgentCommand);
        }
        for bytes in shapes("processes_off") {
            let reply = decode_processes(&bytes).unwrap();
            assert_eq!(reply.state.as_deref(), Some("disabled"));
            assert_eq!(reply.memory_kind, None);
            assert!(reply.processes.is_empty());
        }
    }

    #[test]
    fn process_cap_keeps_the_root_and_largest_children_instead_of_input_order() {
        let mut reply = sample("processes_running")["body"].clone();
        let mut processes = vec![json!({"pid": "broken"})];
        for pid in 1..=270 {
            processes
                .push(json!({"pid": pid, "name": "worker", "role": "child", "memory_bytes": pid}));
        }
        processes.push(json!({"pid": 999, "name": "root", "role": "root", "memory_bytes": 0}));
        reply["processes"] = json!(processes);
        let limited = decode_processes(&bytes(&reply)).unwrap();
        assert!(limited.truncated);
        assert_eq!(limited.processes.len(), 256);
        assert_eq!(limited.processes[0].pid, 999);
        assert_eq!(limited.processes[0].memory_bytes, Some(0));
        assert_eq!(limited.processes[0].cpu_ms, None);
        assert_eq!(limited.processes[1].pid, 270);
        assert_eq!(limited.processes[255].pid, 16);

        reply["processes"] = json!([]);
        reply["truncated"] = json!(true);
        assert!(decode_processes(&bytes(&reply)).unwrap().truncated);
    }

    #[test]
    fn log_page_keeps_cut_lines_and_an_opaque_before_cursor() {
        for bytes in shapes("logs_filtered_cut") {
            let reply = decode_logs(&bytes).unwrap();
            assert_eq!(reply.module_id, "reed-reader");
            let expected = sample("logs_before")["request"]["before"].clone();
            assert_eq!(reply.page.before.as_deref(), expected.as_str());
            let line = &reply.page.lines[0];
            assert_eq!(line.at_ms, Some(1_793_577_603_000));
            assert_eq!(line.level.as_deref(), Some("warn"));
            assert_eq!(line.source, LogSource::Log);
            assert_eq!(line.text.len(), 4096);
            assert!(line.cut);
        }
        for bytes in shapes("logs_before") {
            let reply = decode_logs(&bytes).unwrap();
            assert_eq!(reply.page.before, None);
            assert_eq!(reply.page.lines[0].text, "timeout older");
        }
    }

    #[test]
    fn log_watch_decodes_oldest_first_snapshot_then_live_line() {
        for bytes in shapes("logs_subscribe_snapshot") {
            let reply = decode_log_event(&bytes).unwrap().unwrap();
            assert_eq!(reply.module_id, "reed-reader");
            let LogUpdate::Snapshot(page) = reply.update else {
                panic!("wanted the opening snapshot");
            };
            assert_eq!(page.lines.len(), 2);
            assert_eq!(page.lines[0].text, "timeout older");
            assert!(page.lines[0].at_ms < page.lines[1].at_ms);
            assert!(page.lines[1].cut);
        }
        for bytes in shapes("logs_subscribe_line") {
            let reply = decode_log_event(&bytes).unwrap().unwrap();
            let LogUpdate::Line(line) = reply.update else {
                panic!("wanted one live line");
            };
            assert_eq!(line.text, "timeout live");
            assert!(!line.cut);
        }
    }

    #[test]
    fn unreadable_log_rows_are_omitted_without_sorting_timestamp_free_lines() {
        let mut reply = sample("logs_subscribe_snapshot")["body"].clone();
        let lines = reply["lines"].as_array_mut().unwrap();
        lines.insert(1, json!({"source": "log", "text": ["not a line"]}));
        lines.insert(
            1,
            json!({"source": "stderr", "text": "no time", "extra": true}),
        );
        let decoded = decode_log_event(&bytes(&reply)).unwrap().unwrap();
        let LogUpdate::Snapshot(page) = decoded.update else {
            panic!("wanted the opening snapshot");
        };
        assert_eq!(page.lines.len(), 3);
        assert_eq!(page.lines[1].text, "no time");
        assert_eq!(page.lines[1].source, LogSource::Stderr);
        assert_eq!(page.lines[1].at_ms, None);
        assert_eq!(page.lines[1].level, None);

        let mut reply = sample("logs_subscribe_line")["body"].clone();
        reply["line"]["source"] = json!(null);
        assert_eq!(decode_log_event(&bytes(&reply)).unwrap(), None);
    }

    #[test]
    fn a_failed_reply_keeps_the_last_answer_and_shows_why() {
        let sample = &shapes("processes_running")[0];
        let mut held = LastGood::default();
        assert!(held.apply(Err("not checked yet".into())));
        assert_eq!(held.value, None);
        assert!(held.apply(decode_processes(sample)));
        assert_eq!(held.failed, None);
        assert!(!held.apply(decode_processes(sample)));
        // A missing array must not be mistaken for an answered, empty list.
        let bad = br#"{"op":"supervisor.processes","module_id":"reed-reader","truncated":false}"#;
        assert!(held.apply(decode_processes(bad)));
        assert!(held.failed.as_deref().unwrap().contains("processes"));
        assert_eq!(held.value.as_ref().unwrap().processes.len(), 3);
        assert!(!held.apply(decode_processes(bad)));
        assert!(held.apply(decode_processes(sample)));
        assert_eq!(held.failed, None);
    }
}
