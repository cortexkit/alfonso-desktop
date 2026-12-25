//! The Runs tab's six filter groups and the choices each offers.
//!
//! The applied filter is the read's own [`Filter`]: Spending Tracker's
//! `where`, with the groups narrowing one another and the choices within a
//! group as alternatives. Each choice filters by the service's key, never
//! by its name. A child is always held under its own parent: a task under
//! its kind of work, a program under its runner.
//!
//! The choices come from what is known now (the fleet's and the registry's
//! names, the declared kinds of work, both runners), from the rows loaded
//! for this range under any filter ([`Seen`]), and from what is already
//! applied, so a choice stays offered while another filter hides its rows.
//! They don't claim to list every key the history holds, and nothing is
//! read to fill them.

use std::collections::{BTreeSet, HashMap};

use super::words::{self, CHILD_SEPARATOR, Labels, runner_name};
use crate::model::harness_name;
use crate::wire::runs::v2::{Execution, Filter, RunnerChoice, RunnerKind, Status, Work};

/// The six groups, in the order the filter bar shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Workspace,
    Project,
    Alfonso,
    Work,
    Runner,
    Status,
}

pub const GROUPS: [Group; 6] = [
    Group::Workspace,
    Group::Project,
    Group::Alfonso,
    Group::Work,
    Group::Runner,
    Group::Status,
];

impl Group {
    pub fn label(self) -> &'static str {
        match self {
            Group::Workspace => "Workspace",
            Group::Project => "Project",
            Group::Alfonso => "Fonso",
            Group::Work => "Work type",
            Group::Runner => "Runner",
            Group::Status => "Status",
        }
    }

    /// The title over the group's picker.
    pub fn title(self) -> &'static str {
        match self {
            Group::Runner => "Runner and harness",
            other => other.label(),
        }
    }

    /// The search field's words, for the groups whose choices are names
    /// that can run long; the others have a short fixed set.
    pub fn find(self) -> Option<&'static str> {
        match self {
            Group::Workspace => Some("Find a workspace"),
            Group::Project => Some("Find a project"),
            Group::Alfonso => Some("Find a Fonso"),
            Group::Work | Group::Runner | Group::Status => None,
        }
    }
}

/// Said in a picker when the typed words match no choice.
pub const NO_MATCH: &str = "No match";

/// Ends the picker's changes: applies them, or leaves the filters as they
/// were.
pub const APPLY: &str = "Apply";
pub const CANCEL: &str = "Cancel";

/// Drops every filter, beside the filter buttons.
pub const CLEAR_ALL: &str = "Clear all";

/// Drops every filter, where the filters show no runs or can't be read.
pub const CLEAR_FILTERS: &str = "Clear filters";

/// The choice for executions that name no Alfonso, project or workspace.
pub const UNASSIGNED: &str = "Unassigned";

/// The statuses Completed stands for, in the order they are offered.
pub const COMPLETED: [Status; 4] = [
    Status::Succeeded,
    Status::Failed,
    Status::Stopped,
    Status::CompletedUnclassified,
];

/// One choice of a group, as the read's key. `None` is Unassigned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Workspace(Option<String>),
    Project(Option<String>),
    Alfonso(Option<String>),
    Work(Work),
    Runner(RunnerChoice),
    Status(Status),
    /// Every ended status: each of [`COMPLETED`].
    Completed,
}

/// A choice in a picker, with the choices under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub pick: Pick,
    pub label: String,
    pub children: Vec<Choice>,
}

impl Choice {
    fn leaf(pick: Pick, label: impl Into<String>) -> Self {
        Choice {
            pick,
            label: label.into(),
            children: Vec::new(),
        }
    }
}

/// A status as its choice names it.
fn status_label(status: Status) -> &'static str {
    match status {
        Status::CompletedUnclassified => "Other completed runs",
        other => words::status(other).0,
    }
}

/// The Status choices: Running, Completed with its four kinds, and Status
/// unknown on its own.
pub fn status_choices() -> Vec<Choice> {
    vec![
        Choice::leaf(Pick::Status(Status::Running), status_label(Status::Running)),
        Choice {
            pick: Pick::Completed,
            label: "Completed".into(),
            children: COMPLETED
                .iter()
                .map(|status| Choice::leaf(Pick::Status(*status), status_label(*status)))
                .collect(),
        },
        Choice::leaf(Pick::Status(Status::Unknown), status_label(Status::Unknown)),
    ]
}

/// The kinds of work this app knows by name, and the one task it names:
/// Chat, Mason and Sidekick, with Gather under Sidekick.
pub fn declared() -> Vec<Work> {
    let work = |workload: &str, task: Option<&str>| Work {
        workload: workload.into(),
        task: task.map(Into::into),
    };
    vec![
        work("interactive", None),
        work("mason", None),
        work("sidekick", None),
        work("sidekick", Some("prefrontal.sidekick.gather")),
    ]
}

/// What the rows loaded over one range named, whatever filter they were
/// read under: kept while the filters change, so a value stays offered
/// after another filter hides its rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    #[cfg(test)]
    pub(crate) inspected: usize,
    workspaces: BTreeSet<String>,
    projects: BTreeSet<String>,
    alfonsos: BTreeSet<String>,
    /// Kinds of work with their tasks, in the order first seen.
    work: Vec<Work>,
    /// Runners with the programs that hosted them, in the order first seen.
    runners: Vec<(RunnerKind, String)>,
}

impl Seen {
    pub fn of<'a>(rows: impl IntoIterator<Item = &'a Execution>) -> Self {
        let mut seen = Seen::default();
        seen.add(rows);
        seen
    }

    /// Takes in what `rows` name. Returns whether anything was new.
    pub fn add<'a>(&mut self, rows: impl IntoIterator<Item = &'a Execution>) -> bool {
        let mut added = false;
        for row in rows {
            #[cfg(test)]
            {
                self.inspected += 1;
            }
            let attribution = &row.attribution;
            for (held, value) in [
                (&mut self.workspaces, &attribution.workspace),
                (&mut self.projects, &attribution.project_id),
                (&mut self.alfonsos, &attribution.alfonso),
            ] {
                if let Some(value) = value.as_ref().filter(|value| !held.contains(*value)) {
                    held.insert(value.clone());
                    added = true;
                }
            }
            if let Some(workload) = attribution.workload.clone() {
                let work = Work {
                    workload,
                    task: attribution.task.clone(),
                };
                if !self.work.contains(&work) {
                    self.work.push(work);
                    added = true;
                }
            }
            for runner in &row.runners {
                let (Some(kind), Some(harness)) = (runner.runner, runner.harness.as_ref()) else {
                    continue;
                };
                let pair = (kind, harness.clone());
                if !self.runners.contains(&pair) {
                    self.runners.push(pair);
                    added = true;
                }
            }
        }
        added
    }
}

/// What the choices are drawn from.
#[derive(Clone, Copy)]
pub struct Sources<'a> {
    pub labels: Labels<'a>,
    /// The kinds of work and tasks declared today.
    pub declared: &'a [Work],
    /// What the rows loaded for this range named.
    pub observed: &'a Seen,
    pub applied: &'a Filter,
}

/// The choices one group offers, in their order.
pub fn choices(group: Group, sources: &Sources) -> Vec<Choice> {
    match group {
        Group::Workspace => named(
            sources
                .labels
                .names
                .workspaces
                .keys()
                .chain(sources.labels.registry.workspaces.keys())
                .chain(&sources.observed.workspaces),
            &sources.applied.workspace,
            |id| sources.labels.workspace(id),
            Pick::Workspace,
        ),
        Group::Project => named(
            sources
                .labels
                .names
                .projects
                .keys()
                .chain(sources.labels.registry.projects.keys())
                .chain(&sources.observed.projects),
            &sources.applied.project_id,
            |id| sources.labels.project(id),
            Pick::Project,
        ),
        Group::Alfonso => named(
            sources
                .labels
                .names
                .alfonsos
                .keys()
                .chain(&sources.observed.alfonsos),
            &sources.applied.alfonso,
            |id| sources.labels.alfonso(id),
            Pick::Alfonso,
        ),
        Group::Work => work_choices(sources),
        Group::Runner => runner_choices(sources),
        Group::Status => status_choices(),
    }
}

/// Ids from every source, by name, with Unassigned last. Two ids with the
/// same name each say their id.
fn named<'a>(
    known: impl Iterator<Item = &'a String>,
    applied: &'a [Option<String>],
    label: impl Fn(&str) -> String,
    pick: fn(Option<String>) -> Pick,
) -> Vec<Choice> {
    let ids: BTreeSet<&str> = known
        .chain(applied.iter().flatten())
        .map(String::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    let mut choices: Vec<Choice> = ids
        .into_iter()
        .map(|id| Choice::leaf(pick(Some(id.into())), label(id)))
        .collect();
    // An id named Unassigned must not pass for the choice of none.
    disambiguate(&mut choices, &[UNASSIGNED]);
    choices.push(Choice::leaf(pick(None), UNASSIGNED));
    choices
}

/// The id a choice filters by, to tell choices with the same name apart.
fn id(pick: &Pick) -> Option<&str> {
    match pick {
        Pick::Workspace(id) | Pick::Project(id) | Pick::Alfonso(id) => id.as_deref(),
        Pick::Work(work) => Some(work.task.as_deref().unwrap_or(&work.workload)),
        Pick::Runner(choice) => choice.harness.as_deref(),
        Pick::Status(_) | Pick::Completed => None,
    }
}

/// Sorts choices by name and adds the id to every name another choice
/// shares, counting the names in `taken` too: names shown beside these
/// choices, such as Unassigned or the parent's.
fn disambiguate(choices: &mut [Choice], taken: &[&str]) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for label in choices
        .iter()
        .map(|choice| choice.label.as_str())
        .chain(taken.iter().copied())
    {
        *counts.entry(label.to_owned()).or_default() += 1;
    }
    for choice in choices.iter_mut() {
        let shared = counts.get(&choice.label).is_some_and(|count| *count > 1);
        if let (true, Some(id)) = (shared, id(&choice.pick)) {
            choice.label = format!("{} ({id})", choice.label);
        }
    }
    choices.sort_by(|a, b| {
        a.label
            .to_lowercase()
            .cmp(&b.label.to_lowercase())
            .then_with(|| a.label.cmp(&b.label))
    });
}

/// Kinds of work, each with its tasks under it.
fn work_choices(sources: &Sources) -> Vec<Choice> {
    let mut tuples: Vec<Work> = Vec::new();
    for work in sources
        .declared
        .iter()
        .chain(&sources.observed.work)
        .chain(&sources.applied.work)
        .cloned()
    {
        if work.workload.is_empty() || work.task.as_deref() == Some("") {
            continue;
        }
        let parent = Work {
            workload: work.workload.clone(),
            task: None,
        };
        for each in [parent, work] {
            if !tuples.contains(&each) {
                tuples.push(each);
            }
        }
    }
    let mut parents: Vec<Choice> = tuples
        .iter()
        .filter(|work| work.task.is_none())
        .map(|parent| {
            let label = words::workload_name(&parent.workload);
            let mut children: Vec<Choice> = tuples
                .iter()
                .filter_map(|work| {
                    let task = work
                        .task
                        .as_deref()
                        .filter(|_| work.workload == parent.workload)?;
                    Some(Choice::leaf(
                        Pick::Work(work.clone()),
                        words::task_name(&work.workload, task),
                    ))
                })
                .collect();
            disambiguate(&mut children, &[&label]);
            Choice {
                pick: Pick::Work(parent.clone()),
                label,
                children,
            }
        })
        .collect();
    disambiguate(&mut parents, &[]);
    parents
}

/// Both runners, each with the programs seen hosting it under it, and any
/// program already chosen under it. A row whose program is its runner
/// itself adds no narrower choice, but such a choice made elsewhere, as
/// from Explore, stays offered. Unknown runner is not offered: the service
/// can't filter by it.
fn runner_choices(sources: &Sources) -> Vec<Choice> {
    let observed = sources
        .observed
        .runners
        .iter()
        .filter_map(|(kind, harness)| {
            words::hosting_program(Some(*kind), Some(harness))?;
            Some((*kind, harness.as_str()))
        });
    let applied = sources
        .applied
        .runner
        .iter()
        .filter_map(|choice| Some((choice.runner, choice.harness.as_deref()?)));
    let held: Vec<(RunnerKind, &str)> = observed
        .chain(applied)
        .filter(|(_, harness)| !harness.is_empty())
        .collect();
    [RunnerKind::Broca, RunnerKind::Thalamus]
        .into_iter()
        .map(|runner| {
            let mut programs: Vec<&str> = Vec::new();
            for (_, harness) in held.iter().filter(|(kind, _)| *kind == runner) {
                if !programs.contains(harness) {
                    programs.push(harness);
                }
            }
            let mut children: Vec<Choice> = programs
                .into_iter()
                .map(|harness| {
                    Choice::leaf(
                        Pick::Runner(RunnerChoice {
                            runner,
                            harness: Some(harness.into()),
                        }),
                        harness_name(harness),
                    )
                })
                .collect();
            disambiguate(&mut children, &[runner_name(runner)]);
            Choice {
                pick: Pick::Runner(RunnerChoice {
                    runner,
                    harness: None,
                }),
                label: runner_name(runner).into(),
                children,
            }
        })
        .collect()
}

/// A choice's name where it is shown away from the picker, such as on the
/// chip of an applied filter: a child says its parent too.
pub fn pick_label(pick: &Pick, labels: Labels) -> String {
    let unassigned = |id: &Option<String>, name: &dyn Fn(&str) -> String| {
        id.as_deref().map_or_else(|| UNASSIGNED.into(), name)
    };
    match pick {
        Pick::Workspace(id) => unassigned(id, &|id| labels.workspace(id)),
        Pick::Project(id) => unassigned(id, &|id| labels.project(id)),
        Pick::Alfonso(id) => unassigned(id, &|id| labels.alfonso(id)),
        Pick::Work(Work { workload, task }) => match task {
            None => words::workload_name(workload),
            Some(task) => format!(
                "{}{CHILD_SEPARATOR}{}",
                words::workload_name(workload),
                words::task_name(workload, task)
            ),
        },
        Pick::Runner(RunnerChoice { runner, harness }) => match harness {
            None => runner_name(*runner).into(),
            Some(harness) => format!(
                "{}{CHILD_SEPARATOR}{}",
                runner_name(*runner),
                harness_name(harness)
            ),
        },
        Pick::Status(status) => status_label(*status).into(),
        Pick::Completed => "Completed".into(),
    }
}

/// The choices `filter` holds, group by group in the bar's order, as
/// chips show them: the four ended statuses together as Completed.
pub fn applied(filter: &Filter) -> Vec<Pick> {
    let mut picks: Vec<Pick> = Vec::new();
    picks.extend(filter.workspace.iter().cloned().map(Pick::Workspace));
    picks.extend(filter.project_id.iter().cloned().map(Pick::Project));
    picks.extend(filter.alfonso.iter().cloned().map(Pick::Alfonso));
    picks.extend(filter.work.iter().cloned().map(Pick::Work));
    picks.extend(filter.runner.iter().cloned().map(Pick::Runner));
    let completed = check(filter, &Pick::Completed) == Check::On;
    let mut said_completed = false;
    for status in &filter.status {
        if completed && COMPLETED.contains(status) {
            if !said_completed {
                picks.push(Pick::Completed);
                said_completed = true;
            }
        } else {
            picks.push(Pick::Status(*status));
        }
    }
    picks
}

/// The group a choice belongs to.
pub fn group_of(pick: &Pick) -> Group {
    match pick {
        Pick::Workspace(_) => Group::Workspace,
        Pick::Project(_) => Group::Project,
        Pick::Alfonso(_) => Group::Alfonso,
        Pick::Work(_) => Group::Work,
        Pick::Runner(_) => Group::Runner,
        Pick::Status(_) | Pick::Completed => Group::Status,
    }
}

/// How many of `filter`'s choices belong to `group`, as its button counts
/// them.
pub fn count(filter: &Filter, group: Group) -> usize {
    applied(filter)
        .iter()
        .filter(|pick| group_of(pick) == group)
        .count()
}

/// How a choice stands in a filter. A parent is partly chosen when some of
/// its children are and it isn't; choosing the parent itself takes in
/// every child, listed or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    On,
    Partial,
    Off,
}

fn check_of(on: bool, partial: bool) -> Check {
    match (on, partial) {
        (true, _) => Check::On,
        (false, true) => Check::Partial,
        (false, false) => Check::Off,
    }
}

/// How `pick` stands in `filter`.
pub fn check(filter: &Filter, pick: &Pick) -> Check {
    match pick {
        Pick::Workspace(id) => check_of(filter.workspace.contains(id), false),
        Pick::Project(id) => check_of(filter.project_id.contains(id), false),
        Pick::Alfonso(id) => check_of(filter.alfonso.contains(id), false),
        Pick::Work(work) => check_of(
            filter.work.contains(work),
            work.task.is_none()
                && filter
                    .work
                    .iter()
                    .any(|held| held.workload == work.workload && held.task.is_some()),
        ),
        Pick::Runner(choice) => check_of(
            filter.runner.contains(choice),
            choice.harness.is_none()
                && filter
                    .runner
                    .iter()
                    .any(|held| held.runner == choice.runner && held.harness.is_some()),
        ),
        Pick::Status(status) => check_of(filter.status.contains(status), false),
        Pick::Completed => {
            let held = COMPLETED
                .iter()
                .filter(|status| filter.status.contains(status))
                .count();
            check_of(held == COMPLETED.len(), held > 0)
        }
    }
}

fn flip<T: PartialEq>(held: &mut Vec<T>, value: T) {
    match held.iter().position(|item| *item == value) {
        Some(at) => {
            held.remove(at);
        }
        None => held.push(value),
    }
}

/// Drops `pick` from `filter` as its chip's remove button does: only a
/// choice the chips show now is dropped, and one no longer applied is
/// never chosen again. Returns whether it was applied.
pub fn remove(filter: &mut Filter, pick: &Pick) -> bool {
    let shown = applied(filter).contains(pick);
    if shown {
        toggle(filter, pick);
    }
    shown
}

/// Chooses `pick`, or unchooses it when chosen. Completed chooses its four
/// statuses together, in their order, or drops them all once all four are
/// chosen.
pub fn toggle(filter: &mut Filter, pick: &Pick) {
    match pick.clone() {
        Pick::Workspace(id) => flip(&mut filter.workspace, id),
        Pick::Project(id) => flip(&mut filter.project_id, id),
        Pick::Alfonso(id) => flip(&mut filter.alfonso, id),
        Pick::Work(work) => flip(&mut filter.work, work),
        Pick::Runner(choice) => flip(&mut filter.runner, choice),
        Pick::Status(status) => flip(&mut filter.status, status),
        Pick::Completed => {
            let all = check(filter, &Pick::Completed) == Check::On;
            filter.status.retain(|status| !COMPLETED.contains(status));
            if !all {
                filter.status.extend(COMPLETED);
            }
        }
    }
}
