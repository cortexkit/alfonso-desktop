//! What a module's details say beyond its list row and hover card: the
//! words beside its health word, its six figures with the kind of memory
//! measured, what its health report says about itself, its processes, its
//! recent starts and exits, and its live log's filters and the lines that
//! stand at the log's ends.
//!
//! Each is worked out from one daemon read. A figure, pid or build the
//! daemon didn't give is a dash, never 0 ([`Figure`]).

use serde_json::Value;
use subc_control::{
    ChildMemoryKind, ModuleDeclaredProvenance, SupervisorProcessRole, TerminalDisposition,
    TerminalExitKind,
};

use super::card::RUNNING_NORMALLY;
use super::figures::Figure;
use super::rows::HealthWord;
use crate::clock::Zone;
use crate::model::{ago_phrase, clock_seconds, number};
use crate::status_page::supervisor_reads::{
    ModuleResources, PROCESS_LIMIT, Process, Provenance, SpawnSnapshot, Terminal, Terminals,
};

/// What stands in for a pid or a build the daemon didn't give, as a
/// missing [`Figure`] does.
const DASH: &str = "\u{2014}";

/// The button that closes the details in a narrow window, where they cover
/// the list.
pub const BACK: &str = "All modules";
/// What a screen reader says for the cross that closes the details.
pub const CLOSE: &str = "Close the details";
/// The words before the command a health report gives.
pub const RUN_THIS: &str = "Run this in a terminal:";
/// The button beside that command, which copies it.
pub const COPY: &str = "Copy";
/// The labels of the six figures under the module's name, in their order.
pub const FIGURES: [&str; 6] = [
    "CPU now",
    "Last hour",
    "Memory",
    "Running for",
    "Build",
    "Process",
];
pub const WHAT_IT_REPORTS: &str = "What it reports";
pub const ITS_PROCESSES: &str = "Its processes";
pub const STARTS_AND_EXITS: &str = "Recent starts and exits";
pub const LOG: &str = "Log";
/// The mark beside the log's heading while new lines are added as they come.
pub const LIVE: &str = "Live";
/// The text filter's placeholder and spoken name.
pub const FILTER: &str = "Filter";
/// The longest text filter the daemon takes, in characters.
pub const FILTER_LIMIT: usize = 200;
pub const NO_PROCESSES: &str = "No processes are running.";
pub const NO_STARTS_OR_EXITS: &str = "No starts or exits yet.";
/// At the top of the log once its oldest lines were let go to keep it short.
pub const OLDER_NOT_KEPT: &str = "Older lines aren\u{2019}t kept.";
/// At the bottom of the log once paging back let go of its newest lines.
pub const NEWER_HIDDEN: &str = "Newer lines are hidden while you read older ones.";
pub const NOTHING_LOGGED: &str = "Nothing logged yet.";
/// In place of the log when a level or text filter left no line.
pub const NO_LINES_MATCH: &str = "No lines match.";
/// After the text of a line the daemon cut short.
pub const CUT: &str = " \u{2026} cut short";

/// The words after a module's health word under its name: "Running
/// normally" for a healthy module, then how long ago its health was last
/// checked, on the model's minute clock `now`. None when there is neither.
pub fn health_aside(word: HealthWord, last_probe_ms: Option<u64>, now: i64) -> Option<String> {
    let normal = (word == HealthWord::Healthy).then(|| RUNNING_NORMALLY.to_owned());
    let checked = last_probe_ms
        .and_then(|ms| i64::try_from(ms).ok())
        .map(|at| format!("health checked {}", ago_phrase(now, at)));
    let parts: Vec<String> = normal.into_iter().chain(checked).collect();
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

/// The kind of memory the module's memory figure measures: its tree's where
/// the daemon measures the module with its children, otherwise its own
/// process's, as [`super::card::memory`] picks the figure.
pub fn memory_kind(module: Option<&ModuleResources>) -> Option<&ChildMemoryKind> {
    let module = module?;
    match &module.tree {
        Some(tree) => tree.memory_kind.as_ref(),
        None => module.resources.as_ref()?.memory_kind.as_ref(),
    }
}

/// The memory figure's label, with the kind of memory measured where the
/// daemon names one: each system counts memory its own way.
pub fn memory_label(kind: Option<&ChildMemoryKind>) -> String {
    let kind = match kind {
        Some(ChildMemoryKind::PhysFootprint) => "footprint",
        Some(ChildMemoryKind::ResidentSet) => "resident",
        Some(ChildMemoryKind::WindowsWorkingSet) => "working set",
        Some(ChildMemoryKind::Unknown(_)) | None => return FIGURES[2].to_owned(),
    };
    format!("{} \u{b7} {kind}", FIGURES[2])
}

/// The build the module says it was made from: a commit by its first eight
/// characters, and any other name whole.
pub fn build(provenance: Option<&Provenance>, module_id: &str) -> String {
    provenance
        .and_then(|provenance| {
            provenance
                .modules
                .iter()
                .find(|module| module.module_id == module_id)
        })
        .and_then(|module| match &module.module_declared {
            ModuleDeclaredProvenance::Reported { build } => build.build_git_sha.as_deref(),
            _ => None,
        })
        .map(str::trim)
        .filter(|build| !build.is_empty())
        .map_or_else(
            || DASH.to_owned(),
            |build| {
                if build.len() > 8 && build.chars().all(|c| c.is_ascii_hexdigit()) {
                    build[..8].to_owned()
                } else {
                    build.to_owned()
                }
            },
        )
}

/// The pid of the module's own running process, by the spawn snapshot.
pub fn root_pid(spawns: Option<&SpawnSnapshot>, module_id: &str) -> String {
    spawns
        .and_then(|spawns| spawns.live.iter().find(|root| root.module_id == module_id))
        .map_or_else(|| DASH.to_owned(), |root| root.pid.to_string())
}

/// What the module's health report says about itself, its metrics, as
/// names and values: `actor_count` 152 reads "Actor count" "152", and a
/// count of milliseconds reads in seconds. A value the report left empty is
/// a dash; a nested list or object is no single fact and is left out.
pub fn facts(metrics: Option<&Value>) -> Vec<(String, String)> {
    let Some(Value::Object(metrics)) = metrics else {
        return Vec::new();
    };
    metrics
        .iter()
        .filter_map(|(key, value)| Some((fact_name(key), fact_value(key, value)?)))
        .collect()
}

fn fact_name(key: &str) -> String {
    let spaced = key.strip_suffix("_ms").unwrap_or(key).replace('_', " ");
    let mut chars = spaced.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn fact_value(key: &str, value: &Value) -> Option<String> {
    Some(match value {
        Value::Null => DASH.to_owned(),
        Value::Bool(yes) => if *yes { "yes" } else { "no" }.to_owned(),
        Value::Number(figure) => {
            let figure = figure.as_f64()?;
            if key.ends_with("_ms") {
                format!("{:.1} s", figure / 1_000.)
            } else {
                plain_number(figure)
            }
        }
        Value::String(words) => words.clone(),
        Value::Array(_) | Value::Object(_) => return None,
    })
}

/// A number with thousands separators and at most three decimals.
fn plain_number(figure: f64) -> String {
    let rounded = format!("{:.3}", figure.abs());
    let (whole, decimals) = rounded.split_once('.').unwrap_or((&rounded, ""));
    let decimals = decimals.trim_end_matches('0');
    let whole = number(whole.parse().unwrap_or(0.));
    let sign = if figure < 0. && (whole != "0" || !decimals.is_empty()) {
        "-"
    } else {
        ""
    };
    if decimals.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{decimals}")
    }
}

/// The words after a process's name that say what it is to the module:
/// the module's own process, or a command an agent ran through it.
pub fn process_note(role: &SupervisorProcessRole) -> Option<&'static str> {
    match role {
        SupervisorProcessRole::Root => Some("its own process"),
        SupervisorProcessRole::AgentCommand => Some("a Fonso\u{2019}s command"),
        _ => None,
    }
}

pub fn pid(pid: u32) -> String {
    format!("pid {pid}")
}

/// Under a process list the daemon cut at its limit.
pub fn first_shown() -> String {
    format!("Only the first {PROCESS_LIMIT} are shown.")
}

/// What a screen reader says for a process's row.
pub fn process_spoken(process: &Process, cpu: &Figure, memory: &Figure) -> String {
    let mut said = process.name.clone();
    if let Some(note) = process_note(&process.role) {
        said.push_str(", ");
        said.push_str(note);
    }
    format!(
        "{said}, {}, CPU {}, memory {}",
        pid(process.pid),
        cpu.spoken(),
        memory.spoken()
    )
}

/// One of the module's recent starts and exits: when, and what happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Happening {
    pub at_ms: Option<i64>,
    pub words: String,
}

/// The module's recent starts and exits, newest first: the start of its
/// running process, by the spawn snapshot, and each exit the daemon kept.
/// An exit without a time goes last.
pub fn starts_and_exits(
    spawns: Option<&SpawnSnapshot>,
    terminals: Option<&Terminals>,
    module_id: &str,
) -> Vec<Happening> {
    let start = spawns
        .and_then(|spawns| spawns.live.iter().find(|root| root.module_id == module_id))
        .map(|root| Happening {
            at_ms: i64::try_from(root.spawned_at_ms).ok(),
            words: "started".to_owned(),
        });
    let exits = terminals
        .filter(|terminals| terminals.module_id == module_id)
        .into_iter()
        .flat_map(|terminals| &terminals.entries)
        .map(|exit| Happening {
            at_ms: exit.at_ms,
            words: exit_words(exit),
        });
    let mut happenings: Vec<Happening> = start.into_iter().chain(exits).collect();
    happenings.sort_by_key(|happening| std::cmp::Reverse(happening.at_ms.unwrap_or(i64::MIN)));
    happenings
}

/// How the process ended and what the daemon did next.
pub fn exit_words(exit: &Terminal) -> String {
    let how = match (&exit.exit_kind, exit.exit_signal, exit.exit_code) {
        (_, Some(signal), _) => format!("was stopped by the system (signal {signal})"),
        (Some(TerminalExitKind::Clean), None, _) => "exited".to_owned(),
        (_, None, Some(code)) => format!("stopped with exit code {code}"),
        _ => "stopped".to_owned(),
    };
    match &exit.disposition {
        TerminalDisposition::Restarting => format!("{how} and started again"),
        TerminalDisposition::Failed => format!("{how} and wasn\u{2019}t started again"),
        TerminalDisposition::Stopped => "was stopped".to_owned(),
        TerminalDisposition::Disabled => "was turned off".to_owned(),
        TerminalDisposition::DaemonShutdown => "stopped when CortexKit shut down".to_owned(),
        TerminalDisposition::Unknown(_) => how,
    }
}

/// Under the starts and exits, how many older ones the daemon let go.
pub fn dropped(terminals: &Terminals) -> Option<String> {
    match terminals.dropped? {
        0 => None,
        1 => Some("1 older start or exit wasn\u{2019}t kept".to_owned()),
        count => Some(format!(
            "{} older starts and exits weren\u{2019}t kept",
            number(count as f64)
        )),
    }
}

/// Which of the log's lines the daemon sends, by level: the log's chips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Levels {
    #[default]
    All,
    /// Warnings and errors.
    Warnings,
    Errors,
}

impl Levels {
    /// The chips, in the order they stand.
    pub const EVERY: [Levels; 3] = [Levels::All, Levels::Warnings, Levels::Errors];

    pub fn label(self) -> &'static str {
        match self {
            Levels::All => "All",
            Levels::Warnings => "Warnings",
            Levels::Errors => "Errors",
        }
    }

    /// The levels the log read and watch send to the daemon, which does the
    /// filtering; none sends every line, those with no level included.
    pub fn sent(self) -> Option<Vec<String>> {
        let levels: &[&str] = match self {
            Levels::All => return None,
            Levels::Warnings => &["warn", "error"],
            Levels::Errors => &["error"],
        };
        Some(levels.iter().map(|level| (*level).to_owned()).collect())
    }
}

/// The text filter the log read and watch send for what the person typed:
/// none while the field is empty, and at most [`FILTER_LIMIT`] characters.
pub fn text_filter(typed: &str) -> Option<String> {
    (!typed.is_empty()).then(|| typed.chars().take(FILTER_LIMIT).collect())
}

/// What stands in the log while no line is held: no line logged, or none
/// left by a filter.
pub fn empty_log(filtered: bool) -> &'static str {
    if filtered {
        NO_LINES_MATCH
    } else {
        NOTHING_LOGGED
    }
}

/// The colour a log line's level is written in, and a warning's or an
/// error's line is washed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Ordinary lines, and lines with a level no one named.
    Quiet,
    /// Debugging and tracing.
    Faint,
    Warn,
    Danger,
}

pub fn level_tone(level: Option<&str>) -> Tone {
    match level.map(str::to_ascii_lowercase).as_deref() {
        Some("warn" | "warning") => Tone::Warn,
        Some("error" | "err" | "fatal" | "critical") => Tone::Danger,
        Some("debug" | "trace") => Tone::Faint,
        _ => Tone::Quiet,
    }
}

/// A line's level as the log's column shows it: in capitals, and nothing
/// for a line with no level, such as one the module wrote straight to its
/// error output.
pub fn level_word(level: Option<&str>) -> String {
    level.map(str::to_ascii_uppercase).unwrap_or_default()
}

/// A line's time of day with its seconds, in the computer's time zone, or
/// nothing for a line with no time.
pub fn line_time(at_ms: Option<u64>, zone: Zone) -> String {
    at_ms
        .and_then(|ms| i64::try_from(ms).ok())
        .map(|ms| clock_seconds(ms, zone))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use subc_control::SupervisorProcessRole;

    use super::*;
    use crate::status_page::figures;
    use crate::status_page::supervisor_reads::{
        decode_processes, decode_provenance, decode_spawn_snapshot, decode_terminals,
    };

    const MINUTE: i64 = 60_000;

    fn module(tree: Option<Value>, resources: Option<Value>) -> ModuleResources {
        ModuleResources {
            module_id: "aft".into(),
            resources: resources.map(|value| serde_json::from_value(value).unwrap()),
            tree: tree.map(|value| serde_json::from_value(value).unwrap()),
            tree_unavailable: None,
            cpu_last_hour: None,
        }
    }

    fn exit(disposition: &str, kind: &str, code: Option<i32>, signal: Option<i32>) -> Terminal {
        serde_json::from_value(json!({
            "at_ms": 1_000,
            "disposition": disposition,
            "exit_kind": kind,
            "exit_code": code,
            "exit_signal": signal,
        }))
        .unwrap()
    }

    fn terminals(entries: Value, dropped: Option<u64>) -> Terminals {
        decode_terminals(
            json!({
                "op": "supervisor.terminals", "module_id": "aft",
                "entries": entries, "dropped": dropped,
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap()
    }

    fn spawns(started: u64) -> SpawnSnapshot {
        decode_spawn_snapshot(
            json!({
                "cursor": {"daemon_incarnation": "d", "seq": 1},
                "live": [{"module_id": "aft", "pid": 48_213, "spawn_generation": 1,
                          "spawned_at_ms": started}],
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap()
    }

    #[test]
    fn the_health_word_is_followed_by_normal_running_and_the_last_check() {
        let now = 10 * MINUTE;
        assert_eq!(
            health_aside(HealthWord::Healthy, Some(6 * MINUTE as u64), now).as_deref(),
            Some("Running normally \u{b7} health checked 4m ago")
        );
        assert_eq!(
            health_aside(HealthWord::Degraded, Some(now as u64), now).as_deref(),
            Some("health checked just now")
        );
        assert_eq!(
            health_aside(HealthWord::Healthy, None, now).as_deref(),
            Some("Running normally"),
            "a module never checked says nothing of a check"
        );
        assert_eq!(health_aside(HealthWord::NotReported, None, now), None);
    }

    #[test]
    fn memory_names_the_kind_its_figure_measures() {
        let tree = json!({"memory_bytes": 9_800_000_000_u64, "memory_kind": "phys_footprint"});
        let root = json!({"memory_bytes": 5, "memory_kind": "resident_set"});
        let both = module(Some(tree), Some(root.clone()));
        assert_eq!(
            memory_label(memory_kind(Some(&both))),
            "Memory \u{b7} footprint",
            "the tree's kind, as the figure is the tree's"
        );
        let own = module(None, Some(root));
        assert_eq!(
            memory_label(memory_kind(Some(&own))),
            "Memory \u{b7} resident"
        );
        let windows = module(
            None,
            Some(json!({"memory_bytes": 1, "memory_kind": "windows_working_set"})),
        );
        assert_eq!(
            memory_label(memory_kind(Some(&windows))),
            "Memory \u{b7} working set"
        );
        let unnamed = module(None, Some(json!({"memory_kind": "paged_pool"})));
        assert_eq!(memory_label(memory_kind(Some(&unnamed))), "Memory");
        assert_eq!(memory_label(memory_kind(None)), "Memory");
    }

    #[test]
    fn the_build_is_a_commits_first_eight_characters_or_a_dash() {
        let provenance = decode_provenance(
            json!({
                "op": "supervisor.provenance",
                "modules": [
                    {"module_id": "aft",
                     "module_declared": {"status": "reported", "build": {
                         "build_git_sha": "6b178e0e4c2a9f00112233445566778899aabbcc"}},
                     "daemon_observed": {"running_image": {"status": "unavailable",
                                                           "reason": "not_running"}}},
                    {"module_id": "nats-hub",
                     "module_declared": {"status": "reported", "build": {
                         "build_git_sha": "2.10.22"}},
                     "daemon_observed": {"running_image": {"status": "unavailable",
                                                           "reason": "not_running"}}},
                    {"module_id": "reed",
                     "module_declared": {"status": "unverifiable"},
                     "daemon_observed": {"running_image": {"status": "unavailable",
                                                           "reason": "not_running"}}},
                ],
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(build(Some(&provenance), "aft"), "6b178e0e");
        assert_eq!(build(Some(&provenance), "nats-hub"), "2.10.22");
        assert_eq!(build(Some(&provenance), "reed"), DASH, "no build declared");
        assert_eq!(build(Some(&provenance), "gone"), DASH);
        assert_eq!(build(None, "aft"), DASH, "before the read answers");
    }

    #[test]
    fn the_process_figure_is_the_running_roots_pid_or_a_dash() {
        assert_eq!(root_pid(Some(&spawns(0)), "aft"), "48213");
        assert_eq!(root_pid(Some(&spawns(0)), "basal"), DASH);
        assert_eq!(root_pid(None, "aft"), DASH);
    }

    #[test]
    fn what_it_reports_names_each_metric_and_reads_milliseconds_as_seconds() {
        let metrics = json!({
            "actor_count": 152, "warming_roots": 0, "snapshot_age_ms": 5_003,
            "queue_depth": 12_345, "ratio": 0.25, "mode": "warm", "ready": true,
            "last_error": null, "roots": ["a"], "nested": {"a": 1},
        });
        assert_eq!(
            facts(Some(&metrics)),
            [
                ("Actor count", "152"),
                ("Warming roots", "0"),
                ("Snapshot age", "5.0 s"),
                ("Queue depth", "12,345"),
                ("Ratio", "0.25"),
                ("Mode", "warm"),
                ("Ready", "yes"),
                ("Last error", DASH),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned())),
            "in the report's order; zero stays zero; a missing value is a dash"
        );
        assert!(facts(None).is_empty());
        assert!(facts(Some(&json!("not an object"))).is_empty());
        assert_eq!(plain_number(-1_234.5), "-1,234.5");
    }

    #[test]
    fn a_process_row_says_what_it_is_its_pid_and_dashes_for_what_is_missing() {
        let reply = decode_processes(
            json!({
                "op": "supervisor.processes", "module_id": "aft", "truncated": false,
                "processes": [
                    {"pid": 4201, "name": "sh", "role": "root", "memory_bytes": 1_000_000},
                    {"pid": 4203, "name": "biome", "role": "agent_command"},
                    {"pid": 4202, "name": "sleep", "role": "child"},
                ],
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        let [root, command, child] = &reply.processes[..] else {
            panic!("three processes")
        };
        assert_eq!(process_note(&root.role), Some("its own process"));
        assert_eq!(
            process_note(&command.role),
            Some("a Fonso\u{2019}s command")
        );
        assert_eq!(process_note(&child.role), None);
        assert_eq!(
            process_note(&SupervisorProcessRole::Unknown("helper".into())),
            None
        );
        assert_eq!(
            process_spoken(
                root,
                &Figure::default(),
                &figures::memory(root.memory_bytes)
            ),
            "sh, its own process, pid 4201, CPU not reported, memory 1 MB"
        );
        assert_eq!(
            process_spoken(
                command,
                &Figure::default(),
                &figures::memory(command.memory_bytes)
            ),
            "biome, a Fonso\u{2019}s command, pid 4203, CPU not reported, memory not reported"
        );
        assert_eq!(first_shown(), "Only the first 256 are shown.");
    }

    #[test]
    fn exits_say_how_the_process_ended_and_what_followed() {
        assert_eq!(
            exit_words(&exit("restarting", "crash", None, Some(9))),
            "was stopped by the system (signal 9) and started again"
        );
        assert_eq!(
            exit_words(&exit("restarting", "crash", Some(1), None)),
            "stopped with exit code 1 and started again"
        );
        assert_eq!(
            exit_words(&exit("restarting", "clean", Some(0), None)),
            "exited and started again"
        );
        assert_eq!(
            exit_words(&exit("failed", "crash", Some(1), None)),
            "stopped with exit code 1 and wasn\u{2019}t started again"
        );
        assert_eq!(
            exit_words(&exit("stopped", "clean", Some(0), None)),
            "was stopped"
        );
        assert_eq!(
            exit_words(&exit("disabled", "clean", Some(0), None)),
            "was turned off"
        );
        assert_eq!(
            exit_words(&exit("daemon_shutdown", "crash", None, Some(15))),
            "stopped when CortexKit shut down"
        );
    }

    #[test]
    fn starts_and_exits_come_newest_first_with_what_was_let_go() {
        let read = terminals(
            json!([
                {"at_ms": 2 * MINUTE, "disposition": "restarting", "exit_kind": "crash",
                 "exit_signal": 9},
                {"disposition": "stopped", "exit_kind": "clean", "exit_code": 0},
                {"at_ms": 5 * MINUTE, "disposition": "restarting", "exit_kind": "clean",
                 "exit_code": 0},
            ]),
            Some(3),
        );
        let held = starts_and_exits(Some(&spawns(6 * MINUTE as u64)), Some(&read), "aft");
        let words: Vec<&str> = held
            .iter()
            .map(|happening| happening.words.as_str())
            .collect();
        assert_eq!(
            words,
            [
                "started",
                "exited and started again",
                "was stopped by the system (signal 9) and started again",
                "was stopped",
            ]
        );
        assert_eq!(held[3].at_ms, None, "an exit with no time goes last");
        assert_eq!(
            figures::terminal_age(10 * MINUTE, held[3].at_ms).text(),
            DASH
        );
        assert_eq!(
            dropped(&read).as_deref(),
            Some("3 older starts and exits weren\u{2019}t kept")
        );
        assert_eq!(
            dropped(&terminals(json!([]), Some(1))).as_deref(),
            Some("1 older start or exit wasn\u{2019}t kept")
        );
        assert_eq!(dropped(&terminals(json!([]), Some(0))), None);
        assert!(
            starts_and_exits(None, Some(&read), "other").is_empty(),
            "another module's exits are not this one's"
        );
        assert!(starts_and_exits(None, None, "aft").is_empty());
    }

    #[test]
    fn the_level_chips_send_their_levels_and_the_text_filter_its_words() {
        assert_eq!(Levels::All.sent(), None, "every line, unlevelled ones too");
        assert_eq!(
            Levels::Warnings.sent(),
            Some(vec!["warn".to_owned(), "error".to_owned()])
        );
        assert_eq!(Levels::Errors.sent(), Some(vec!["error".to_owned()]));
        assert_eq!(
            Levels::EVERY.map(Levels::label),
            ["All", "Warnings", "Errors"]
        );
        assert_eq!(text_filter(""), None);
        assert_eq!(text_filter(" timeout").as_deref(), Some(" timeout"));
        let long = "\u{e9}".repeat(FILTER_LIMIT + 5);
        assert_eq!(
            text_filter(&long).map(|text| text.chars().count()),
            Some(FILTER_LIMIT)
        );
        assert_eq!(empty_log(false), NOTHING_LOGGED);
        assert_eq!(empty_log(true), NO_LINES_MATCH);
    }

    #[test]
    fn a_log_line_shows_its_level_in_capitals_and_colour_and_its_time() {
        assert_eq!(level_word(Some("warn")), "WARN");
        assert_eq!(level_word(None), "", "a line with no level shows none");
        assert_eq!(level_tone(Some("warn")), Tone::Warn);
        assert_eq!(level_tone(Some("ERROR")), Tone::Danger);
        assert_eq!(level_tone(Some("debug")), Tone::Faint);
        assert_eq!(level_tone(Some("info")), Tone::Quiet);
        assert_eq!(level_tone(None), Tone::Quiet);
        assert_eq!(line_time(Some(3_723_000), Zone::Utc), "01:02:03");
        assert_eq!(line_time(None, Zone::Utc), "");
    }
}
