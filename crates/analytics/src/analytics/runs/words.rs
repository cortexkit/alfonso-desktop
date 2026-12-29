//! The words of a Runs row and its detail: its status, runners, models,
//! Alfonso and kind of work, when it started and for how long, how much of
//! its prompt came from cache, and the names of the lines for calls that
//! belong to no execution.
//!
//! Every word comes from the row's own members. A member the service left
//! out reads as a dash or as "not named", never as zero or as a guess from
//! another member.

use std::collections::BTreeMap;

use crate::analytics::spend::{self, Names};
use crate::clock::Zone;
use crate::model::{harness_name, number, percent};
use crate::wire::analytics::report::{Grouping, Tokens};
use crate::wire::model_names;
use crate::wire::runs::v2::{
    EarlierReason, Execution, ModelFigures, Runner, RunnerKind, StartSource, Status,
};

pub use super::cost::DASH;

/// The colour a status is drawn in, by the palette's own names. The status
/// is always written out as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The palette's `info`.
    Info,
    /// The palette's `ok`.
    Ok,
    /// The palette's `danger`.
    Danger,
    /// The palette's `warn`.
    Warn,
    /// The palette's `ink_3`.
    Ink3,
}

/// A row's status in words and its colour. "Completed" is an ended run the
/// service didn't classify; a status this app doesn't know stays visible
/// as "Status unknown", neither running nor completed.
pub fn status(status: Status) -> (&'static str, Tone) {
    match status {
        Status::Running => ("Running", Tone::Info),
        Status::Succeeded => ("Succeeded", Tone::Ok),
        Status::CompletedUnclassified => ("Completed", Tone::Ok),
        Status::Failed => ("Failed", Tone::Danger),
        Status::Stopped => ("Stopped", Tone::Warn),
        Status::Unknown => ("Status unknown", Tone::Ink3),
    }
}

/// Said for a runner the row doesn't name, or names in a way this app
/// doesn't know. It is never taken for one of the two known ones.
pub const UNKNOWN_RUNNER: &str = "Unknown runner";

/// A runner by the name the person knows.
pub fn runner_name(runner: RunnerKind) -> &'static str {
    match runner {
        RunnerKind::Broca => crate::module_names::BROCA,
        RunnerKind::Thalamus => crate::module_names::THALAMUS,
    }
}

/// A runner's id on the wire, which a hosting program can repeat.
fn runner_id(runner: RunnerKind) -> &'static str {
    match runner {
        RunnerKind::Broca => "broca",
        RunnerKind::Thalamus => "thalamus",
    }
}

/// The program that hosted a runner, by its name, unless it is the runner
/// itself: Model Runner names its own runs `broca`.
pub(super) fn hosting_program(runner: Option<RunnerKind>, harness: Option<&str>) -> Option<String> {
    let harness = harness.filter(|harness| !harness.is_empty())?;
    let program = harness_name(harness);
    match runner {
        Some(runner) if harness == runner_id(runner) || program == runner_name(runner) => None,
        _ => Some(program),
    }
}

/// One runner an execution used: the program that hosted it, when given
/// and not the runner itself, and the runner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunnerName {
    pub program: Option<String>,
    pub runner: &'static str,
}

impl RunnerName {
    fn of(runner: &Runner) -> Self {
        RunnerName {
            program: hosting_program(runner.runner, runner.harness.as_deref()),
            runner: runner.runner.map_or(UNKNOWN_RUNNER, runner_name),
        }
    }

    /// The name on the first line: the program when given, else the runner.
    pub fn main(&self) -> &str {
        self.program.as_deref().unwrap_or(self.runner)
    }

    /// Both names, for the detail and for a screen reader.
    pub fn full(&self) -> String {
        match &self.program {
            Some(program) => format!("{program} \u{b7} {}", self.runner),
            None => self.runner.into(),
        }
    }
}

/// The distinct runners of an execution, in the service's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runners(pub Vec<RunnerName>);

/// "+N more" after the first of a list.
fn more(count: usize) -> Option<String> {
    (count > 1).then(|| format!("+{} more", count - 1))
}

impl Runners {
    pub fn of(row: &Execution) -> Self {
        let mut names: Vec<RunnerName> = Vec::new();
        for name in row.runners.iter().map(RunnerName::of) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        Runners(names)
    }

    /// The table's two lines: the first runner's program with its runner
    /// beneath, or the runner alone; with more runners, "+N more" beneath.
    pub fn cell(&self) -> (String, Option<String>) {
        match self.0.as_slice() {
            [] => (UNKNOWN_RUNNER.into(), None),
            [one] => (
                one.main().into(),
                one.program.is_some().then(|| one.runner.into()),
            ),
            [first, ..] => (first.main().into(), more(self.0.len())),
        }
    }

    /// One line, as the compact table's model subtitle says it:
    /// "{first} +N more".
    pub fn compact(&self) -> String {
        match self.0.first() {
            None => UNKNOWN_RUNNER.into(),
            Some(first) => match more(self.0.len()) {
                Some(more) => format!("{} {more}", first.main()),
                None => first.main().into(),
            },
        }
    }

    /// Every runner by both its names, for the detail and a screen reader.
    pub fn all(&self) -> Vec<String> {
        if self.0.is_empty() {
            return vec![UNKNOWN_RUNNER.into()];
        }
        self.0.iter().map(RunnerName::full).collect()
    }
}

/// A model by the catalog's name for it when one is held, else by the words
/// its id makes, as the model picker and a chat name it. A model the service
/// doesn't name reads as Explore says an unknown key.
pub fn model_name(model: &ModelFigures, names: &model_names::Names) -> String {
    named_model(model.model.as_deref(), model.provider.as_deref(), names)
}

pub(super) fn named_model(
    id: Option<&str>,
    provider: Option<&str>,
    names: &model_names::Names,
) -> String {
    let Some(id) = id else {
        return spend::Key::Unknown.label().into();
    };
    model_names::shown(id, provider, names)
}

/// The id a model's name stands for, which its tip shows: the service's own,
/// as a person looks it up in a provider's documents or on a bill.
pub fn model_id(model: &ModelFigures) -> Option<&str> {
    model.model.as_deref().filter(|id| !id.is_empty())
}

/// The models of an execution by name, in the service's order, and the ids
/// those names stand for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Models {
    pub names: Vec<String>,
    ids: Vec<String>,
}

impl Models {
    pub fn of(models: &[ModelFigures], names: &model_names::Names) -> Self {
        Models {
            names: models
                .iter()
                .map(|model| model_name(model, names))
                .collect(),
            ids: models
                .iter()
                .filter_map(model_id)
                .map(str::to_owned)
                .collect(),
        }
    }

    /// The exact ids of all the models, for the tip on their names; none
    /// where the service gave no id.
    pub fn tip(&self) -> Option<String> {
        (!self.ids.is_empty()).then(|| self.ids.join(", "))
    }

    /// The table's two lines: the first model, with "+N more" beneath when
    /// there are more; a dash when there is none.
    pub fn cell(&self) -> (String, Option<String>) {
        match self.names.first() {
            None => (DASH.into(), None),
            Some(first) => (first.clone(), more(self.names.len())),
        }
    }

    /// One line: "{first} +N more".
    pub fn inline(&self) -> String {
        match self.cell() {
            (first, Some(more)) => format!("{first} {more}"),
            (first, None) => first,
        }
    }
}

/// Said in place of the Alfonso of an execution that names none.
pub const NO_ALFONSO: &str = "No Fonso named";

/// Names of projects and workspaces from the registry, by exact id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registry {
    pub projects: BTreeMap<String, String>,
    pub workspaces: BTreeMap<String, String>,
}

impl Registry {
    /// The names the projects registry already read holds; empty before
    /// it has been read. Nothing is read for this.
    pub fn of(listing: Option<&crate::wire::projects::Listing>) -> Self {
        let mut registry = Registry::default();
        let Some(listing) = listing else {
            return registry;
        };
        for workspace in listing.workspaces.iter().flatten() {
            if let Some(id) = &workspace.workspace_id {
                registry
                    .workspaces
                    .insert(id.clone(), workspace.name.clone());
            }
        }
        for project in listing.projects.iter().flatten() {
            if let Some(id) = project.id() {
                registry.projects.insert(id.into(), project.name.clone());
            }
        }
        registry
    }
}

/// Where the names of ids come from: Analytics' names from the fleet, then
/// the registry, both by exact id. A known id with no name shows as the id.
#[derive(Clone, Copy)]
pub struct Labels<'a> {
    pub names: &'a Names,
    pub registry: &'a Registry,
}

impl Labels<'_> {
    pub fn alfonso(&self, id: &str) -> String {
        self.names
            .alfonsos
            .get(id)
            .map_or(id, String::as_str)
            .into()
    }

    pub fn project(&self, id: &str) -> String {
        self.names
            .projects
            .get(id)
            .or_else(|| self.registry.projects.get(id))
            .map_or(id, String::as_str)
            .into()
    }

    pub fn workspace(&self, id: &str) -> String {
        self.names
            .workspaces
            .get(id)
            .or_else(|| self.registry.workspaces.get(id))
            .map_or(id, String::as_str)
            .into()
    }
}

/// The Alfonso cell of a row.
pub fn alfonso(row: &Execution, labels: Labels) -> String {
    match row.attribution.alfonso.as_deref() {
        Some(id) if !id.is_empty() => labels.alfonso(id),
        _ => NO_ALFONSO.into(),
    }
}

/// A kind of work by its name: Chat, Mason and Sidekick for the three the
/// person knows, others as Analytics' reports name them.
pub fn workload_name(workload: &str) -> String {
    match workload {
        "interactive" => "Chat".into(),
        "mason" => "Mason".into(),
        "sidekick" => "Sidekick".into(),
        other => spend::display(
            Grouping::Workload,
            &spend::Key::Named(other.into()),
            &Names::default(),
        ),
    }
}

/// A task of a kind of work by its name: Gather for Sidekick's, every
/// other task by its exact id.
pub fn task_name(workload: &str, task: &str) -> String {
    match (workload, task) {
        ("sidekick", "prefrontal.sidekick.gather") => "Gather".into(),
        (_, task) => task.into(),
    }
}

/// Between a parent's name and its child's, where the child is shown away
/// from its parent: "Sidekick › Gather".
pub const CHILD_SEPARATOR: &str = " \u{203a} ";

/// A member that names something: neither missing nor empty.
fn named(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|value| !value.is_empty())
}

/// The line under a detail's `title`: its Alfonso, its kind of work unless
/// the title already is that kind, and its project and workspace when it
/// names them.
pub fn subtitle(row: &Execution, title: &str, labels: Labels) -> String {
    let attribution = &row.attribution;
    let mut parts = vec![alfonso(row, labels)];
    parts.extend(
        named(&attribution.workload)
            .map(workload_name)
            .filter(|kind| kind != title),
    );
    parts.extend(named(&attribution.project_id).map(|id| labels.project(id)));
    parts.extend(named(&attribution.workspace).map(|id| labels.workspace(id)));
    parts.join(" \u{b7} ")
}

/// A row's start: the time, and the date beneath it, which says "First
/// call" when the start is only the first call's time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartCell {
    pub time: String,
    pub date: Option<String>,
}

/// The row's start in the reporting time zone. A missing start reads "—",
/// never midnight; a start source this app doesn't know shows its time
/// without calling it the first call.
pub fn start_cell(row: &Execution, zone: Zone) -> StartCell {
    let Some(at) = row.started_at_ms.and_then(|ms| zone.at(ms)) else {
        return StartCell {
            time: DASH.into(),
            date: None,
        };
    };
    let date = at.format("%-d %b").to_string();
    StartCell {
        time: at.format("%H:%M").to_string(),
        date: Some(match row.start_source {
            StartSource::FirstCall => first_call(&date),
            _ => date,
        }),
    }
}

fn first_call(date: &str) -> String {
    format!("First call {date}")
}

/// The longest lines a start's date can take, one a month, which the column
/// of the starts makes room for.
pub fn widest_starts() -> impl Iterator<Item = String> {
    (1..=12)
        .filter_map(|month| chrono::NaiveDate::from_ymd_opt(2026, month, 28))
        .map(|date| first_call(&date.format("%-d %b").to_string()))
}

/// The detail's heading over the start, with the zone's name.
pub fn start_heading(row: &Execution, zone_name: &str) -> String {
    match row.start_source {
        StartSource::FirstCall => format!("First call \u{b7} {zone_name}"),
        _ => format!("Started \u{b7} {zone_name}"),
    }
}

fn moment(ms: Option<i64>, zone: Zone) -> String {
    ms.and_then(|ms| zone.at(ms)).map_or_else(
        || DASH.into(),
        |at| at.format("%-d %b, %H:%M:%S").to_string(),
    )
}

/// The detail's start, to the second.
pub fn start_value(row: &Execution, zone: Zone) -> String {
    moment(row.started_at_ms, zone)
}

/// When a run that continues past the dates finished: "Running" while it
/// runs, else the time, or a dash when not recorded.
pub fn finished_value(row: &Execution, zone: Zone) -> String {
    match (row.status, row.ended_at_ms) {
        (Status::Running, _) => "Running".into(),
        (_, ended) => moment(ended, zone),
    }
}

/// How long the execution ran, such as "4 min 36 s". A running one counts
/// to `now_ms`, the model's clock. A missing start, a missing end on one
/// that isn't running, and an end before the start read "—".
pub fn duration(row: &Execution, now_ms: i64) -> String {
    let Some(start) = row.started_at_ms else {
        return DASH.into();
    };
    let end = match (row.ended_at_ms, row.status) {
        (Some(end), _) => end,
        (None, Status::Running) => now_ms,
        (None, _) => return DASH.into(),
    };
    // The formatter rounds to the second by adding half of one, which the
    // largest spans can't take.
    match end
        .checked_sub(start)
        .filter(|ms| *ms >= 0 && ms.checked_add(500).is_some())
    {
        Some(ms) => crate::times::duration(ms),
        None => DASH.into(),
    }
}

/// The share of the prompt read from cache: cache reads over input, cache
/// reads and cache writes together. Unknown unless all three were counted
/// and the prompt isn't empty. Cache writes are counted once, whatever
/// their lifetimes.
pub fn cache_share(tokens: &Tokens) -> Option<f64> {
    let (read, prompt) = prompt(tokens)?;
    Some(read as f64 / prompt as f64)
}

/// The cache reads and the whole prompt, when all three parts were counted
/// and the prompt isn't empty.
fn prompt(tokens: &Tokens) -> Option<(u64, u64)> {
    let (input, read, write) = (tokens.input?, tokens.cache_read?, tokens.cache_write?);
    let prompt = input.checked_add(read)?.checked_add(write)?;
    (prompt > 0).then_some((read, prompt))
}

/// The cache cell: the share as a percentage, or a dash when unknown.
pub fn cache(tokens: &Tokens) -> String {
    cache_share(tokens).map_or_else(|| DASH.into(), percent)
}

/// The detail's line of cache reads: "88,000 of 100,000 prompt tokens".
pub fn cache_read(tokens: &Tokens) -> String {
    prompt(tokens).map_or_else(
        || DASH.into(),
        |(read, prompt)| {
            format!(
                "{} of {} prompt tokens",
                number(read as f64),
                number(prompt as f64)
            )
        },
    )
}

/// The detail's output line, which already counts reasoning: the service
/// leaves output out where only reasoning was counted.
pub fn output(tokens: &Tokens) -> String {
    tokens
        .output
        .map_or_else(|| DASH.into(), |n| format!("{} tokens", number(n as f64)))
}

/// "1 call", "2,071 calls".
pub fn calls(n: u64) -> String {
    format!(
        "{} {}",
        number(n as f64),
        if n == 1 { "call" } else { "calls" }
    )
}

/// The heading of calls in the range that belong to no run.
pub const EARLIER: &str = "Earlier calls without run data";

/// The heading of calls no runner held, by the program that made them.
pub const UNMANAGED: &str = "Unmanaged usage";

/// The line of plan fees no call carried.
pub const UNALLOCATED: &str = "Unallocated plan fees";

/// Why earlier calls have no run, as their line says it.
pub fn earlier_reason(reason: EarlierReason) -> &'static str {
    match reason {
        EarlierReason::NotARun => "Calls outside a run",
        EarlierReason::RecordedBeforeRunData => "Calls recorded before run tracking",
        EarlierReason::Other => "Other earlier calls",
    }
}

/// The program that made unmanaged calls, by its name.
pub fn program(harness: Option<&str>) -> String {
    match harness.filter(|harness| !harness.is_empty()) {
        Some(harness) => harness_name(harness),
        None => "Other program".into(),
    }
}
