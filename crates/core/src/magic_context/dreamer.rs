//! Presentation of project tasks and runs, independent of the window.

use std::cmp::Reverse;

use super::{
    dispatch::{Control, Dispatch, MountedRead, Target},
    place::Destination,
};
use crate::{
    model,
    wire::{
        commands::{AppPreviewRequest, Commands},
        memories::{
            self, ChangeAction, ChangedMemory, Changes, Day, DreamerStatus, Dropped, Paging, Read,
            Run, RunDetail, RunGet, RunPage, Schedule, ScheduleForm, Task, Tokens,
        },
    },
};

pub const TASKS: &str = "Tasks";
pub const RUNS: &str = "Runs";
pub const SETTINGS_NOTE: &str = "Schedules and switching a task off are in Settings.";
pub const IDLE_TITLE: &str = "No dreamer tasks run for this project.";
pub const IDLE_NOTE: &str = "Background maintenance runs only for the projects listed in Settings → Magic Context → Maintenance projects.";
/// What a project with no tasks says when it is on the maintenance list:
/// Magic Context hasn't scheduled its tasks yet, so the list isn't the cause.
pub const UNSCHEDULED_TITLE: &str = "No dreamer task is scheduled for this project yet.";
pub const UNSCHEDULED_NOTE: &str = "This project is in Maintenance projects. Its tasks show here once Magic Context schedules them.";
pub const OPEN_SETTINGS: &str = "Open Settings";
pub const TASK_COLUMNS: [&str; 5] = ["Task", "When", "Next", "Last run", ""];
pub const RUN_COLUMNS: [&str; 8] = [
    "Started",
    "Task",
    "Outcome",
    "Took",
    "Tokens",
    "Applied",
    "Written · merged · archived",
    "",
];
pub const CHANGED: &str = "Changed";
pub const NOT_APPLIED: &str = "Not applied";
pub const RUN_NOW: &str = "Run now";
pub const UNDO_RUN: &str = "Undo run";
/// The link over a project's tasks to Magic Context's settings, where
/// their schedules are kept and a task is switched off.
pub const SETTINGS: &str = "Settings";
/// The words at the end of a task's runs while an older page is read.
pub const READING_MORE_RUNS: &str = "Reading more runs…";
/// The control at the end of a task's runs that reads one older page, for
/// when the pages read so far stopped bringing more of its runs.
pub const SHOW_OLDER_RUNS: &str = "Show older runs";

pub fn idle(status: Option<&DreamerStatus>, runs: Option<&RunPage>) -> bool {
    status.is_some_and(|status| status.tasks.is_empty())
        && runs.is_some_and(|page| page.runs.is_empty() && page.next.is_none())
}

/// The title and note of the idle view. Only a project Magic Context says
/// is on the maintenance list gets the not-yet-scheduled words; a project
/// off the list, or a reply that doesn't say, points at the list.
pub fn idle_words(status: Option<&DreamerStatus>) -> (&'static str, &'static str) {
    if status.and_then(|status| status.included) == Some(true) {
        (UNSCHEDULED_TITLE, UNSCHEDULED_NOTE)
    } else {
        (IDLE_TITLE, IDLE_NOTE)
    }
}

/// What a Dreamer pane says for a project Magic Context answered
/// `project_unknown` for: it has no chat there, so it keeps no dreamer for
/// it and no status will come. `project` is the project as the person
/// knows it.
pub fn unknown_project_words(project: &str) -> String {
    format!("Magic Context has no chat in {project} yet, so there’s no upkeep to show.")
}

pub fn change(detail: &RunDetail, id: u64) -> ChangedMemory {
    detail
        .changed_memories
        .iter()
        .find(|row| row.id == id)
        .copied()
        .unwrap_or(ChangedMemory {
            id,
            action: None,
            into: None,
        })
}

pub fn merge_target(change: ChangedMemory) -> Option<u64> {
    (change.action == Some(ChangeAction::Merged))
        .then_some(change.into)
        .flatten()
        .filter(|id| *id != 0)
}

pub fn changed_words(change: ChangedMemory, memory: &str, target: Option<&str>) -> String {
    let words = format!("“{memory}”");
    match (change.action, target) {
        (Some(ChangeAction::Merged), Some(target)) => format!("Merged into: {words} → “{target}”"),
        (Some(ChangeAction::Merged), None) => format!("Merged {words}"),
        (Some(ChangeAction::Rewritten), _) => format!("Rewritten {words}"),
        (Some(ChangeAction::Archived), _) => format!("Archived {words}"),
        (Some(ChangeAction::Added), _) => format!("Added {words}"),
        (None, _) => memory.to_owned(),
    }
}

pub fn not_applied_words(dropped: &Dropped, memory: Option<&str>) -> String {
    let summary = dropped.summary.as_deref().unwrap_or(NOT_APPLIED);
    match memory {
        Some(words) => format!("{summary} · “{words}”"),
        None => summary.to_owned(),
    }
}

pub fn task_words(id: &str) -> String {
    let name = id.split_once(':').map_or(id, |(_, name)| name);
    let name = name.replace(['-', '_'], " ");
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => name,
    }
}

pub fn schedule_words(schedule: &Schedule, local_zone: &str) -> String {
    use Day::*;
    const WEEK: [Day; 7] = [Mon, Tue, Wed, Thu, Fri, Sat, Sun];
    let words = match &schedule.form {
        ScheduleForm::Hourly { minute } => format!("Every hour at :{minute:02}"),
        ScheduleForm::Daily { at } => format!("Every day at {at}"),
        ScheduleForm::Weekly { days, at } if WEEK.iter().all(|day| days.contains(day)) => {
            format!("Every day at {at}")
        }
        ScheduleForm::Weekly { days, at } => match days.as_slice() {
            [] => return "Custom schedule".into(),
            [day] => {
                let name = match day {
                    Mon => "Mondays",
                    Tue => "Tuesdays",
                    Wed => "Wednesdays",
                    Thu => "Thursdays",
                    Fri => "Fridays",
                    Sat => "Saturdays",
                    Sun => "Sundays",
                };
                format!("{name} at {at}")
            }
            _ => {
                let short = |day: &Day| match day {
                    Mon => "Mon",
                    Tue => "Tue",
                    Wed => "Wed",
                    Thu => "Thu",
                    Fri => "Fri",
                    Sat => "Sat",
                    Sun => "Sun",
                };
                let (last, first) = days.split_last().expect("there are at least two days");
                let first = first.iter().map(short).collect::<Vec<_>>().join(", ");
                format!("{first} and {} at {at}", short(last))
            }
        },
        ScheduleForm::Cron(_) => return "Custom schedule".into(),
    };
    if schedule.time_zone == local_zone || schedule.time_zone.is_empty() {
        words
    } else {
        let city = schedule
            .time_zone
            .rsplit('/')
            .next()
            .unwrap_or(&schedule.time_zone);
        format!("{words} · {} time", city.replace('_', " "))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attention<'a> {
    Failed(&'a str),
    Waiting(&'a str),
    Locked(&'a str),
}

impl Attention<'_> {
    pub fn words(self) -> String {
        self.named_words(None)
    }

    fn named_words(self, status: Option<&DreamerStatus>) -> String {
        let name = |id: &str| {
            status
                .and_then(|status| status.tasks.iter().find(|task| task.task == id))
                .map_or_else(|| task_words(id), task_name)
        };
        match self {
            Self::Failed(id) => format!(
                "{} failed on its last run. It tries again at its next scheduled time.",
                name(id)
            ),
            Self::Waiting(id) => format!(
                "{} is waiting for its model account to be available.",
                name(id)
            ),
            Self::Locked(id) => format!("{} is already running.", name(id)),
        }
    }
}

pub fn notice_title(status: &DreamerStatus) -> Option<String> {
    let failed = status.tasks.iter().filter(|task| failed(task)).count();
    match failed {
        0 => attention(status).next().map(|attention| match attention {
            Attention::Waiting(_) => "Waiting for an account".into(),
            Attention::Locked(_) => "A task is running".into(),
            Attention::Failed(_) => unreachable!("failed tasks counted above"),
        }),
        1 => Some("One task is failing".into()),
        n => Some(format!("{n} tasks are failing")),
    }
}

pub fn notices(status: &DreamerStatus) -> impl Iterator<Item = String> + '_ {
    attention(status).map(|attention| attention.named_words(Some(status)))
}

fn failed(task: &Task) -> bool {
    task.failures_in_a_row > 0
        || task
            .last
            .as_ref()
            .is_some_and(|last| last.status == "failed")
}

pub fn attention(status: &DreamerStatus) -> impl Iterator<Item = Attention<'_>> {
    status
        .tasks
        .iter()
        .filter(|task| failed(task))
        .map(|task| Attention::Failed(&task.task))
        .chain(
            status
                .tasks
                .iter()
                .filter(|task| task.waiting_until.is_some())
                .map(|task| Attention::Waiting(&task.task)),
        )
        .chain(status.lock.iter().map(|lock| Attention::Locked(&lock.task)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Off,
    Running { since_ms: i64 },
    Waiting { until_ms: i64 },
    Failed { in_a_row: u64 },
    Scheduled { due_at_ms: Option<i64> },
}

impl TaskState {
    pub fn words(self) -> Option<&'static str> {
        match self {
            Self::Off => Some("Off"),
            Self::Running { .. } => Some("Running"),
            Self::Waiting { .. } => Some("Waiting for an account"),
            Self::Failed { .. } => Some("Failed"),
            Self::Scheduled { .. } => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactTask<'a> {
    pub id: &'a str,
    pub name: String,
    pub state: TaskState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TaskRow<'a> {
    pub task: CompactTask<'a>,
    pub description: Option<&'a str>,
    pub schedule: Option<&'a Schedule>,
    pub next_due_at_ms: Option<i64>,
    pub last: Option<(Outcome, Option<i64>)>,
    pub failure_words: Option<String>,
}

pub fn compact_tasks(status: &DreamerStatus) -> impl Iterator<Item = CompactTask<'_>> {
    status.tasks.iter().map(|task| compact_task(status, task))
}

pub fn task_rows(status: &DreamerStatus) -> impl Iterator<Item = TaskRow<'_>> {
    status.tasks.iter().map(|task| TaskRow {
        task: compact_task(status, task),
        description: task
            .description
            .as_deref()
            .filter(|text| !text.trim().is_empty()),
        schedule: task.schedule.as_ref().filter(|_| task.enabled),
        next_due_at_ms: task.next_due_at.filter(|_| task.enabled),
        last: task
            .last
            .as_ref()
            .map(|last| (Outcome::from_status(&last.status), last.at)),
        failure_words: failed(task).then(|| Attention::Failed(&task.task).words()),
    })
}

fn compact_task<'a>(status: &DreamerStatus, task: &'a Task) -> CompactTask<'a> {
    let state = if !task.enabled {
        TaskState::Off
    } else if let Some(lock) = status.lock.as_ref().filter(|lock| lock.task == task.task) {
        TaskState::Running {
            since_ms: lock.since,
        }
    } else if let Some(until_ms) = task.waiting_until {
        TaskState::Waiting { until_ms }
    } else if failed(task) {
        TaskState::Failed {
            in_a_row: task.failures_in_a_row,
        }
    } else {
        TaskState::Scheduled {
            due_at_ms: task.next_due_at,
        }
    };
    CompactTask {
        id: &task.task,
        name: task_name(task),
        state,
    }
}

fn task_name(task: &Task) -> String {
    task.title
        .as_ref()
        .filter(|text| !text.trim().is_empty())
        .or_else(|| {
            task.description
                .as_ref()
                .filter(|text| !text.trim().is_empty())
        })
        .cloned()
        .unwrap_or_else(|| task_words(&task.task))
}

pub fn run_now(project: &str, task: &str) -> (Target, AppPreviewRequest) {
    (
        Target::Task {
            project: project.into(),
            task: task.into(),
        },
        Commands::dreamer_run_now(project, task),
    )
}

pub fn run_now_control(dispatch: &Dispatch, project: &str, task: &str) -> Option<Control> {
    dispatch.control(&Commands::dreamer_run_now(project, task))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Running,
    Done,
    Failed,
    /// It didn't run, which can be normal: another computer may do the work.
    Skipped,
    Other,
}

impl Outcome {
    fn from_status(status: &str) -> Self {
        match status {
            "running" => Self::Running,
            "applied" => Self::Done,
            "failed" => Self::Failed,
            "skipped" => Self::Skipped,
            _ => Self::Other,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Done => "Done",
            Self::Failed => "Failed",
            Self::Skipped => "Skipped",
            Self::Other => "—",
        }
    }
}

pub fn newest_first(runs: &mut [Run]) {
    runs.sort_by_key(|run| Reverse((run.started_at, run.id)));
}

#[derive(Clone, Debug, PartialEq)]
pub struct RunRow<'a> {
    pub id: u64,
    pub started_at_ms: i64,
    pub task: String,
    pub outcome: Outcome,
    pub duration_ms: Option<u64>,
    pub tokens: Option<&'a Tokens>,
    pub applied: Option<(u64, u64)>,
    pub changes: Option<&'a Changes>,
}

impl<'a> From<&'a Run> for RunRow<'a> {
    fn from(run: &'a Run) -> Self {
        let outcome = Outcome::from_status(&run.outcome);
        let ended = outcome != Outcome::Running;
        Self {
            id: run.id,
            started_at_ms: run.started_at,
            task: task_words(&run.task),
            outcome,
            duration_ms: run.duration_ms,
            tokens: ended.then_some(&run.tokens),
            applied: ended.then_some((run.applied, run.proposed)),
            changes: ended.then_some(&run.changes),
        }
    }
}

impl RunRow<'_> {
    pub fn applied_words(&self) -> Option<String> {
        self.applied
            .map(|(applied, proposed)| format!("{applied} of {proposed}"))
    }

    pub fn token_words(&self) -> Option<String> {
        self.tokens
            .map(|tokens| model::tokens(tokens.input as f64 + tokens.output as f64))
    }

    pub fn change_words(&self) -> Option<String> {
        self.changes.map(|changes| {
            format!(
                "{} · {} · {}",
                changes.written, changes.merged, changes.archived
            )
        })
    }

    pub fn undo(&self, project: &str) -> Option<(Target, AppPreviewRequest)> {
        // Applying a cue can change what Dreamer lists without writing an
        // undo record. Only the journal counts tell us to offer a preview.
        let changes = self.changes?;
        if self.outcome != Outcome::Done
            || (changes.written == 0 && changes.merged == 0 && changes.archived == 0)
        {
            return None;
        }
        Some((
            Target::Run {
                project: project.into(),
                id: self.id,
            },
            Commands::dreamer_undo_run(project, self.id).ok()?,
        ))
    }
}

pub fn runs_read(project: &str, paging: Paging) -> Read<RunPage> {
    memories::dreamer_runs(project, None, paging)
}

pub fn opened_run(project: &str, id: u64) -> (Read<RunGet>, MountedRead) {
    let read = memories::dreamer_run(id);
    let mounted = MountedRead::from_read(&read, Destination::Project(project.into()).owner(), None);
    (read, mounted)
}

/// The tasks a project's runs name that its status no longer lists, in
/// the order of their newest run, so a removed task's history stays
/// reachable. None until the status is read: before then every task would
/// look removed.
pub fn past_tasks<'a>(
    status: Option<&'a DreamerStatus>,
    runs: Option<&'a RunPage>,
) -> Vec<&'a str> {
    let Some(status) = status else {
        return Vec::new();
    };
    let mut past = Vec::new();
    for run in runs.into_iter().flat_map(|page| &page.runs) {
        let id = run.task.as_str();
        if !status.tasks.iter().any(|task| task.task == id) && !past.contains(&id) {
            past.push(id);
        }
    }
    past
}

/// The task whose runs a window's Dreamer tab shows, by its id: the one
/// picked there while the status lists it or a run names it, else the task
/// of the run opened there, else the first task the status lists, else the
/// first removed task the runs name.
pub fn picked_task<'a>(
    picked: Option<&'a str>,
    opened: Option<u64>,
    status: Option<&'a DreamerStatus>,
    runs: Option<&'a RunPage>,
) -> Option<&'a str> {
    let listed = |id: &str| {
        status.is_some_and(|status| status.tasks.iter().any(|task| task.task == id))
            || runs.is_some_and(|page| page.runs.iter().any(|run| run.task == id))
    };
    picked
        .filter(|id| listed(id))
        .or_else(|| {
            let opened = opened?;
            let run = runs?.runs.iter().find(|run| run.id == opened)?;
            Some(run.task.as_str())
        })
        .or_else(|| status?.tasks.first().map(|task| task.task.as_str()))
        .or_else(|| past_tasks(status, runs).first().copied())
}

/// Where the runs of the task `task` stand among a project's runs.
pub fn task_runs<'a>(page: &'a RunPage, task: &'a str) -> impl Iterator<Item = usize> + 'a {
    page.runs
        .iter()
        .enumerate()
        .filter(move |(_, run)| run.task == task)
        .map(|(at, _)| at)
}

/// The heading over a task's runs, or over runs before the task is known.
pub fn runs_heading(task: Option<&str>) -> String {
    task.map_or_else(|| RUNS.into(), |name| format!("{name} · {RUNS}"))
}

/// When a task runs next, as its card says after its schedule. A time
/// already past says the run is overdue.
pub fn next_run_words(at: i64, now: i64) -> String {
    if at <= now {
        return "Next run overdue".into();
    }
    match model::ago(at, now).as_str() {
        "now" => "Next run in under 1m".into(),
        short => format!("Next run in {short}"),
    }
}

/// The line under a task's description: its schedule, then when it runs
/// next, each only when Magic Context gives it. A running or switched off
/// task has no next time to show; a waiting one runs next when its wait
/// ends.
pub fn when_words(row: &TaskRow, now: i64) -> Option<String> {
    let next = match row.task.state {
        TaskState::Failed { .. } => row.next_due_at_ms,
        TaskState::Scheduled { due_at_ms } => due_at_ms,
        TaskState::Waiting { until_ms } => Some(until_ms),
        TaskState::Running { .. } | TaskState::Off => None,
    };
    let words: Vec<String> = row
        .schedule
        .map(|schedule| schedule_words(schedule, ""))
        .into_iter()
        .chain(next.map(|at| next_run_words(at, now)))
        .collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

/// The tone of a task's or a run's status mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Running,
    Done,
    Failed,
    Quiet,
}

impl From<Outcome> for Mark {
    fn from(outcome: Outcome) -> Self {
        match outcome {
            Outcome::Running => Self::Running,
            Outcome::Done => Self::Done,
            Outcome::Failed => Self::Failed,
            Outcome::Skipped | Outcome::Other => Self::Quiet,
        }
    }
}

/// A task's status mark: running since when, switched off, or how its last
/// run ended and when. None for a task that has not run.
pub fn last_words(row: &TaskRow, now: i64) -> Option<(Mark, String)> {
    match row.task.state {
        TaskState::Running { since_ms } => Some((
            Mark::Running,
            format!("Running · {}", model::ago_phrase(now, since_ms)),
        )),
        TaskState::Off => Some((Mark::Quiet, "Off".into())),
        _ => row.last.map(|(outcome, at)| {
            let word = outcome.words();
            let words = at.map_or_else(
                || word.into(),
                |at| format!("{word} · {}", model::ago_phrase(now, at)),
            );
            (outcome.into(), words)
        }),
    }
}

/// One reason a task's card gives for its state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    /// Whether it says the task failed, which is drawn as a failure.
    pub failure: bool,
    pub words: String,
}

/// What the task at `at` in `status` says of its trouble: the error its
/// last run gave, or why it was skipped, which is no failure; then each of
/// its failing, waiting and running states, in the words [`notices`] gives
/// them.
pub fn troubles(status: &DreamerStatus, at: usize) -> Vec<Trouble> {
    let Some(task) = status.tasks.get(at) else {
        return Vec::new();
    };
    let error = task.last.as_ref().and_then(|last| {
        let skipped = Outcome::from_status(&last.status) == Outcome::Skipped;
        let said = |text: &Option<String>| text.clone().filter(|text| !text.trim().is_empty());
        let reason = said(&last.reason).filter(|_| skipped);
        Some(Trouble {
            failure: !skipped,
            words: reason.or_else(|| said(&last.error))?,
        })
    });
    let states = attention(status)
        .filter(|attention| {
            let (Attention::Failed(id) | Attention::Waiting(id) | Attention::Locked(id)) =
                *attention;
            id == task.task
        })
        .map(|attention| Trouble {
            failure: matches!(attention, Attention::Failed(_)),
            words: attention.named_words(Some(status)),
        });
    error.into_iter().chain(states).collect()
}

/// The spoken label of a project's list of tasks: its title, then how many
/// of them need the person's attention when any do.
pub fn tasks_title(status: &DreamerStatus) -> String {
    notice_title(status).map_or_else(|| TASKS.into(), |title| format!("{TASKS}. {title}"))
}

/// What an ended run took and did, as its row says under its start:
/// "1 min · 6k tokens · 1 of 3 applied". A part Magic Context doesn't give
/// is left out, and a zero it gives is shown. None for a run still going.
pub fn run_facts(run: &RunRow) -> Option<String> {
    let took = run.duration_ms.map(|ms| {
        if ms < 60_000 {
            format!("{} s", ms / 1_000)
        } else {
            format!("{} min", ms / 60_000)
        }
    });
    let words: Vec<String> = took
        .into_iter()
        .chain(run.token_words().map(|tokens| format!("{tokens} tokens")))
        .chain(
            run.applied_words()
                .map(|applied| format!("{applied} applied")),
        )
        .collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

/// What an opened run wrote, merged and archived: "1 written · 0 merged ·
/// 0 archived". None for a run still going.
pub fn change_counts(run: &RunRow) -> Option<String> {
    run.changes.map(|changes| {
        format!(
            "{} written · {} merged · {} archived",
            changes.written, changes.merged, changes.archived
        )
    })
}

/// How a window's list of a task's runs has read past the pages it holds.
/// Runs are read for the whole project and filtered by task, so a page can
/// bring none of the task's runs; reading on by itself then would read
/// every page there is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum OlderRuns {
    /// Nothing yet: the next page is read once the end of the list is in
    /// sight.
    #[default]
    Unread,
    /// The person asked for the next page.
    Pressed,
    /// The page after `cursor` was asked for while `matches` of the task's
    /// runs were held. `pending` until its answer arrives.
    Asked {
        cursor: String,
        matches: usize,
        pending: bool,
    },
}

/// What the end of a task's list of runs does about the next page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoreRuns {
    /// Read it now, if the end of the list is in sight.
    Read,
    /// It is on its way.
    Reading,
    /// Reading on waits for the person to press.
    Offer,
}

/// Whether the next page after `next` is read by itself. The first time the
/// end of the list is in sight it is, and again only while the last page
/// read brought another of the task's runs (`matches` counts them now). A
/// page that brought none, one that failed or never moved the cursor, and
/// any page while Magic Context's reads are failing (`failed`) leave the
/// next one to a press, which reads one page.
pub fn more_runs(older: &OlderRuns, next: &str, matches: usize, failed: bool) -> MoreRuns {
    match older {
        OlderRuns::Pressed => MoreRuns::Read,
        OlderRuns::Asked { pending: true, .. } => MoreRuns::Reading,
        OlderRuns::Unread if !failed => MoreRuns::Read,
        OlderRuns::Asked {
            cursor,
            matches: before,
            ..
        } if cursor != next && matches > *before && !failed => MoreRuns::Read,
        _ => MoreRuns::Offer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        magic_context::{
            dispatch::{CommandRead, Step},
            place::{LeftList, LeftRow, Sight},
            test_support::{listed, only, response},
        },
        wire::{commands::Preview, projects::Listing},
    };
    use serde_json::json;
    use std::{collections::BTreeMap, time::Instant};

    fn status() -> DreamerStatus {
        memories::dreamer_status("pj-sample")
            .decode(&response(fixture!(
                "mc-app-read-samples-v26/dreamer-status.json"
            )))
            .unwrap()
            .data
    }

    #[test]
    fn a_skipped_task_says_why_without_reading_as_a_failure() {
        let mut status = status();
        let last = |reason: Option<&str>| {
            serde_json::from_value(serde_json::json!({
                "status": "skipped",
                "error": "this project has 2 approved folders",
                "reason": reason,
            }))
            .unwrap()
        };
        status.lock = None;
        status.tasks.truncate(1);
        let task = &mut status.tasks[0];
        (task.enabled, task.failures_in_a_row, task.waiting_until) = (true, 0, None);
        for (reason, words) in [
            (None, "this project has 2 approved folders"),
            (Some(" "), "this project has 2 approved folders"),
            (Some("It has two folders."), "It has two folders."),
        ] {
            status.tasks[0].last = Some(last(reason));
            assert_eq!(
                troubles(&status, 0),
                [Trouble {
                    failure: false,
                    words: words.into()
                }]
            );
            let row = task_rows(&status).next().unwrap();
            assert_eq!(last_words(&row, 0), Some((Mark::Quiet, "Skipped".into())));
            assert!(matches!(row.task.state, TaskState::Scheduled { .. }));
            assert_eq!(attention(&status).count(), 0);
        }
    }

    /// As Magic Context answers since it gives a reason, and for a task that
    /// was last skipped before that.
    #[test]
    fn recorded_skipped_tasks_say_why_and_ask_for_nothing() {
        let status = memories::dreamer_status("pj-empty")
            .decode(&response(fixture!(
                "mc-app-read-samples-v41/dreamer-status-skipped.json"
            )))
            .unwrap()
            .data;
        let said: Vec<_> = (0..status.tasks.len())
            .flat_map(|at| troubles(&status, at))
            .map(|trouble| (trouble.failure, trouble.words))
            .collect();
        assert_eq!(
            said,
            [
                "Skipped because this project has two folders. Memory keeper works only for projects with one.",
                "no code-reading tools: no module provides tool-provider/v1",
            ]
            .map(|words| (false, words.to_owned()))
        );
        assert_eq!(attention(&status).count(), 0);
    }

    #[test]
    fn magic_context_dreamer_idle_requires_empty_tasks_and_a_complete_empty_run_page() {
        let mut status = status();
        let mut runs = RunPage {
            project: status.project.clone(),
            runs: Vec::new(),
            next: None,
        };
        assert!(
            !idle(Some(&status), Some(&runs)),
            "tasks still have a table"
        );
        status.tasks.clear();
        assert!(
            !idle(Some(&status), None),
            "unread runs are not an empty run list"
        );
        assert!(
            !idle(None, Some(&runs)),
            "unread tasks are not an empty task list"
        );
        assert!(idle(Some(&status), Some(&runs)));
        runs.next = Some("more".into());
        assert!(
            !idle(Some(&status), Some(&runs)),
            "the first page does not rule out more runs"
        );
        let history = runs_read("pj-sample", Paging::default())
            .decode(&response(fixture!(
                "mc-app-read-samples-v27/dreamer-runs.json"
            )))
            .unwrap()
            .data;
        assert!(
            !idle(Some(&status), Some(&history)),
            "past runs still have a table"
        );
    }

    #[test]
    fn magic_context_change_lines_use_the_memory_words_and_the_recorded_action() {
        let detail = memories::dreamer_run(5)
            .decode(&response(fixture!(
                "mc-app-read-samples-v28/dreamer-run-actions.json"
            )))
            .unwrap()
            .data
            .run;
        let words = ["Old words", "New words", "No longer true", "A new memory"];
        let lines: Vec<_> = detail
            .changed_memory_ids
            .iter()
            .copied()
            .zip(words)
            .map(|(id, words)| {
                let change = change(&detail, id);
                let into = (merge_target(change) == Some(6)).then_some("New words");
                changed_words(change, words, into)
            })
            .collect();
        assert_eq!(
            lines,
            [
                "Merged into: “Old words” → “New words”",
                "Rewritten “New words”",
                "Archived “No longer true”",
                "Added “A new memory”"
            ]
        );
        assert_eq!(
            changed_words(change(&detail, 15), "Unclassified memory", None),
            "Unclassified memory"
        );
    }

    #[test]
    fn magic_context_dreamer_idle_words_follow_whether_the_project_is_listed() {
        let read = |name: &str| {
            memories::dreamer_status("pj-empty")
                .decode(&response(name))
                .unwrap()
                .data
        };
        let excluded = read(fixture!(
            "mc-app-read-samples-v30/dreamer-status-excluded.json"
        ));
        let unscheduled = read(fixture!(
            "mc-app-read-samples-v30/dreamer-status-included-unscheduled.json"
        ));
        assert_eq!(excluded.included, Some(false));
        assert_eq!(unscheduled.included, Some(true));
        assert!(excluded.tasks.is_empty() && unscheduled.tasks.is_empty());
        assert_eq!(idle_words(Some(&excluded)), (IDLE_TITLE, IDLE_NOTE));
        assert_eq!(
            idle_words(Some(&unscheduled)),
            (UNSCHEDULED_TITLE, UNSCHEDULED_NOTE)
        );
        // An older module, which doesn't say, keeps pointing at the list.
        assert_eq!(status().included, None);
        assert_eq!(idle_words(Some(&status())), (IDLE_TITLE, IDLE_NOTE));
    }

    #[test]
    fn magic_context_dropped_fields_are_read_independently() {
        let body = response(fixture!("mc-app-read-samples-v29/dreamer-run.json"));
        let read = memories::dreamer_run(2);
        let detail = read.decode(&body).unwrap().data.run;
        let mut reply: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let rows = reply["result"]["run"]["dropped"].as_array_mut().unwrap();
        assert_eq!(detail.dropped.len(), 13);
        for (row, sample) in detail.dropped.iter().zip(rows.iter()) {
            assert_eq!(row.kind.as_deref(), sample["kind"].as_str());
            assert_eq!(row.summary.as_deref(), sample["summary"].as_str());
            assert_eq!(Some(row.reason.as_str()), sample["reason"].as_str());
        }

        rows[0]["kind"] = json!("future_kind");
        rows[1].as_object_mut().unwrap().remove("summary");
        rows[2].as_object_mut().unwrap().remove("kind");
        let detail = read
            .decode(&serde_json::to_vec(&reply).unwrap())
            .unwrap()
            .data
            .run;
        let rows = &detail.dropped;
        assert_eq!(rows[0].kind.as_deref(), Some("future_kind"));
        assert_eq!(
            not_applied_words(&rows[0], Some("Remembered words")),
            "It changed after the dreamer read it. · “Remembered words”"
        );
        assert_eq!(rows[1].kind.as_deref(), Some("gone"));
        assert_eq!(rows[1].summary, None);
        assert_eq!(
            not_applied_words(&rows[1], Some("Remembered words")),
            "Not applied · “Remembered words”"
        );
        assert_eq!(rows[2].kind, None);
        assert_eq!(
            not_applied_words(&rows[2], None),
            "It is protected, so the dreamer never changes it."
        );
    }

    #[test]
    fn task_names_use_the_wire_id_but_do_not_show_its_prefix() {
        assert_eq!(task_words(&status().tasks[0].task), "Classify memories");
        assert_eq!(task_words("new_task-kind"), "New task kind");
        assert_eq!(task_words("test:écrire_ici"), "Écrire ici");
        assert_eq!(task_words(""), "");
        let (target, params) = run_now("pj-sample", &status().tasks[0].task);
        assert_eq!(
            target,
            Target::Task {
                project: "pj-sample".into(),
                task: "swe:classify-memories".into()
            }
        );
        assert_eq!(params.args["task"], "swe:classify-memories");
    }

    #[test]
    fn schedules_use_the_tasks_time_zone_and_do_not_show_cron() {
        let at = "04:30".to_owned();
        let words = |form| {
            schedule_words(
                &Schedule {
                    time_zone: "Europe/Madrid".into(),
                    form,
                },
                "Europe/Madrid",
            )
        };
        assert_eq!(
            words(ScheduleForm::Hourly { minute: 15 }),
            "Every hour at :15"
        );
        assert_eq!(
            words(ScheduleForm::Daily { at: "03:00".into() }),
            "Every day at 03:00"
        );
        assert_eq!(
            words(ScheduleForm::Weekly {
                days: vec![Day::Sun],
                at: "04:00".into()
            }),
            "Sundays at 04:00"
        );
        assert_eq!(
            words(ScheduleForm::Weekly {
                days: vec![Day::Mon, Day::Wed, Day::Fri],
                at: at.clone()
            }),
            "Mon, Wed and Fri at 04:30"
        );
        assert_eq!(
            words(ScheduleForm::Weekly {
                days: vec![
                    Day::Mon,
                    Day::Tue,
                    Day::Wed,
                    Day::Thu,
                    Day::Fri,
                    Day::Sat,
                    Day::Sun
                ],
                at
            }),
            "Every day at 04:30"
        );
        let pinned = status();
        assert_eq!(
            schedule_words(pinned.tasks[0].schedule.as_ref().unwrap(), "Europe/Madrid"),
            "Every day at 06:00 · Istanbul time"
        );
        assert_eq!(
            schedule_words(pinned.tasks[1].schedule.as_ref().unwrap(), "Europe/Madrid"),
            "Custom schedule"
        );
    }

    #[test]
    fn failures_and_account_waits_mark_project_rows_but_locks_do_not() {
        let pinned = status();
        let mut failing = pinned.clone();
        failing.project = "fail".into();
        failing.lock = None;
        failing.tasks[1].failures_in_a_row = 0;
        let mut locked = pinned;
        locked.project = "lock".into();
        locked.tasks[1].last = None;
        locked.tasks[1].failures_in_a_row = 0;
        let mut waiting = locked.clone();
        waiting.project = "wait".into();
        waiting.lock = None;
        waiting.tasks[0].waiting_until = Some(1700007400000);
        let mut repeated = locked.clone();
        repeated.project = "repeat".into();
        repeated.lock = None;
        repeated.tasks[1].failures_in_a_row = 2;
        assert_eq!(
            attention(&locked).map(Attention::words).collect::<Vec<_>>(),
            ["Classify memories is already running."]
        );
        let status = BTreeMap::from([
            ("fail".into(), failing),
            ("lock".into(), locked),
            ("repeat".into(), repeated),
            ("wait".into(), waiting),
        ]);
        let listing: Listing = serde_json::from_value(json!({"projects": [
            {"projectId":"fail","name":"Failing"},
            {"projectId":"lock","name":"Locked"},
            {"projectId":"repeat","name":"Repeated"},
            {"projectId":"wait","name":"Waiting"}
        ]}))
        .unwrap();
        let list = LeftList::new(&listing, "", &BTreeMap::new(), &BTreeMap::new(), false);
        let sight = Sight {
            visible: 0..list.row_count(),
            padding: 0,
        };
        let rows: Vec<_> = list
            .rows(&sight, None, &BTreeMap::new(), &BTreeMap::new(), &status)
            .filter_map(|(_, row)| match row {
                LeftRow::Project { id, attention, .. } => Some((id, attention)),
                _ => None,
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("fail", true),
                ("lock", false),
                ("repeat", true),
                ("wait", true)
            ]
        );
    }

    #[test]
    fn warning_lines_put_failure_before_wait_and_lock() {
        let mut status = status();
        status.tasks[0].waiting_until = Some(1700007400000);
        assert_eq!(
            attention(&status).map(Attention::words).collect::<Vec<_>>(),
            [
                "Compress cues failed on its last run. It tries again at its next scheduled time.",
                "Classify memories is waiting for its model account to be available.",
                "Classify memories is already running.",
            ]
        );
    }

    #[test]
    fn off_task_only_offers_run_now_after_a_listed_runnable_preview() {
        let mut status = status();
        status.tasks[0].enabled = false;
        status.tasks[0].task = "classify-memories".into();
        let row = task_rows(&status).next().unwrap();
        assert_eq!(row.task.state.words(), Some("Off"));
        assert_eq!(row.schedule, None);
        assert_eq!(row.next_due_at_ms, None);
        let project = &status.project;
        let task = row.task.id;
        let now = Instant::now();
        let mut dispatch = Dispatch::default();
        let (target, params) = run_now(project, task);
        let CommandRead::List(list) =
            only(dispatch.show(Some(target.clone()), [params.clone()], now))
        else {
            panic!("expected a subject list")
        };
        assert!(dispatch.apply_list(list, Ok(listed(&[])), now).is_empty());
        assert!(run_now_control(&dispatch, project, task).is_none());
        for (sample, available) in [
            (
                fixture!("mc-user-commands-samples-v4/dreamer-run-now-preview-locked.json"),
                false,
            ),
            (
                fixture!("mc-user-commands-samples-v4/dreamer-run-now-preview.json"),
                true,
            ),
        ] {
            dispatch.show(None, [], now);
            let CommandRead::List(list) =
                only(dispatch.show(Some(target.clone()), [params.clone()], now))
            else {
                panic!("expected a subject list")
            };
            let CommandRead::Preview(asked) =
                only(dispatch.apply_list(list, Ok(listed(&["dreamer_run_now"])), now))
            else {
                panic!("expected a command preview")
            };
            assert!(run_now_control(&dispatch, project, task).is_none());
            let preview: Preview = serde_json::from_str(sample).unwrap();
            dispatch.apply_preview(&asked, Ok(preview));
            assert_eq!(
                run_now_control(&dispatch, project, task).map(|control| control.step),
                available.then_some(Step::Press)
            );
        }
    }

    #[test]
    fn runs_are_newest_first_and_columns_have_their_titles() {
        let mut runs = runs_read(
            "pj-sample",
            Paging {
                limit: Some(2),
                cursor: None,
            },
        )
        .decode(&response(fixture!(
            "mc-app-read-samples-v26/dreamer-runs.json"
        )))
        .unwrap()
        .data
        .runs;
        runs.reverse();
        newest_first(&mut runs);
        assert_eq!(runs.iter().map(|run| run.id).collect::<Vec<_>>(), [3, 2]);
        assert_eq!(TASK_COLUMNS, ["Task", "When", "Next", "Last run", ""]);
        assert_eq!(
            RUN_COLUMNS,
            [
                "Started",
                "Task",
                "Outcome",
                "Took",
                "Tokens",
                "Applied",
                "Written · merged · archived",
                ""
            ]
        );
        let row = RunRow::from(&runs[0]);
        assert_eq!(row.outcome.words(), "Running");
        assert_eq!(
            (row.duration_ms, row.tokens, row.applied, row.changes),
            (None, None, None, None)
        );
        assert!(row.undo("pj-sample").is_none());
        let row = RunRow::from(&runs[1]);
        assert_eq!(row.outcome.words(), "Done");
        assert_eq!(row.task, "Classify memories");
        assert_eq!(row.started_at_ms, 1700003600000);
        assert_eq!(row.duration_ms, Some(90000));
        assert_eq!(row.token_words().as_deref(), Some("6k"));
        assert_eq!(row.applied_words().as_deref(), Some("1 of 3"));
        assert_eq!(row.change_words().as_deref(), Some("1 · 0 · 0"));
        assert_eq!(row.undo("pj-sample").unwrap().1.args["run_id"], 2);
        let (read, mounted) = opened_run("pj-sample", row.id);
        assert_eq!(mounted.params, json!({"id":2}));
        let detail = read
            .decode(&response(fixture!(
                "mc-app-read-samples-v26/dreamer-run.json"
            )))
            .unwrap()
            .data
            .run;
        assert_eq!((CHANGED, NOT_APPLIED), ("Changed", "Not applied"));
        assert_eq!(detail.changed_memory_ids, [3]);
        assert_eq!(detail.dropped[0].memory_id, Some(4));
        assert_eq!(detail.run.models.len(), 2);
    }

    fn runs() -> RunPage {
        runs_read("pj-sample", Paging::default())
            .decode(&response(fixture!(
                "mc-app-read-samples-v26/dreamer-runs.json"
            )))
            .unwrap()
            .data
    }

    /// A run of `task` named `id`, ended and applied, otherwise as the
    /// sample's finished run.
    fn run_of(runs: &RunPage, id: u64, task: &str) -> Run {
        let mut run = runs.runs.iter().find(|run| run.id == 2).unwrap().clone();
        run.id = id;
        run.task = task.into();
        run
    }

    #[test]
    fn only_a_finished_run_with_a_journal_change_offers_undo() {
        let mut run = run_of(&runs(), 42, "swe:compress-cues");
        run.applied = 17;
        run.proposed = 23;
        for (written, merged, archived, offered) in [
            (0, 0, 0, false),
            (1, 0, 0, true),
            (0, 1, 0, true),
            (0, 0, 1, true),
            (u64::MAX, 1, 0, true),
        ] {
            run.changes = Changes {
                written,
                merged,
                archived,
            };
            let undo = RunRow::from(&run).undo("pj-sample");
            assert_eq!(undo.is_some(), offered, "{:?}", run.changes);
            if let Some((_, request)) = undo {
                assert_eq!(request.args["run_id"], 42);
            }
        }
        run.outcome = "running".into();
        assert!(RunRow::from(&run).undo("pj-sample").is_none());
    }

    #[test]
    fn a_removed_tasks_runs_stay_reachable_by_its_id_after_the_listed_tasks() {
        let status = status();
        let mut runs = runs();
        runs.runs.push(run_of(&runs, 7, "swe:retired-task"));
        runs.runs.push(run_of(&runs, 8, "swe:retired-task"));
        runs.runs.push(run_of(&runs, 9, "swe:older-task"));
        assert_eq!(
            past_tasks(Some(&status), Some(&runs)),
            ["swe:retired-task", "swe:older-task"]
        );
        assert!(
            past_tasks(None, Some(&runs)).is_empty(),
            "before the status is read no task is known to be removed"
        );
        assert_eq!(
            task_runs(&runs, "swe:retired-task").collect::<Vec<_>>(),
            [2, 3]
        );

        let picked = |picked, opened| picked_task(picked, opened, Some(&status), Some(&runs));
        assert_eq!(picked(None, None), Some("swe:classify-memories"));
        assert_eq!(
            picked(None, Some(9)),
            Some("swe:older-task"),
            "an opened run shows its own task"
        );
        assert_eq!(
            picked(Some("swe:compress-cues"), Some(9)),
            Some("swe:compress-cues"),
            "a picked task wins over the opened run's"
        );
        assert_eq!(
            picked(Some("swe:retired-task"), None),
            Some("swe:retired-task")
        );
        assert_eq!(
            picked(Some("swe:gone"), None),
            Some("swe:classify-memories"),
            "a task neither listed nor named by a run falls back to the first"
        );
        let mut empty = status.clone();
        empty.tasks.clear();
        assert_eq!(
            picked_task(None, None, Some(&empty), Some(&runs)),
            Some("swe:classify-memories"),
            "with no task listed, the runs' tasks are all there is"
        );
        assert_eq!(picked_task(None, None, None, None), None);
        assert_eq!(
            runs_heading(Some("Classify memories")),
            "Classify memories · Runs"
        );
        assert_eq!(runs_heading(None), "Runs");
    }

    #[test]
    fn a_task_card_says_its_schedule_next_run_state_and_every_reason() {
        let status = status();
        let rows: Vec<_> = task_rows(&status).collect();
        let now = 1700007200000 + 3_600_000;
        assert_eq!(
            when_words(&rows[0], now).as_deref(),
            Some("Every day at 06:00 · Istanbul time"),
            "a running task has no next time to show"
        );
        assert_eq!(
            last_words(&rows[0], now),
            Some((Mark::Running, "Running · 1h ago".into()))
        );
        assert_eq!(
            troubles(&status, 0),
            [Trouble {
                failure: false,
                words: "Classify memories is already running.".into()
            }]
        );
        let due = status.tasks[1].next_due_at.unwrap();
        assert_eq!(
            when_words(&rows[1], due - 2 * 3_600_000).as_deref(),
            Some("Custom schedule · Next run in 2h")
        );
        assert_eq!(
            when_words(&rows[1], due + 1).as_deref(),
            Some("Custom schedule · Next run overdue")
        );
        assert_eq!(
            last_words(&rows[1], now).map(|(mark, _)| mark),
            Some(Mark::Failed)
        );
        let failed = troubles(&status, 1);
        assert_eq!(failed.len(), 2, "{failed:?}");
        assert!(failed.iter().all(|trouble| trouble.failure));
        assert_eq!(
            failed[0].words,
            status.tasks[1]
                .last
                .as_ref()
                .unwrap()
                .error
                .clone()
                .unwrap()
        );
        assert_eq!(
            failed[1].words,
            "Compress cues failed on its last run. It tries again at its next scheduled time."
        );

        let mut waiting = status.clone();
        waiting.lock = None;
        waiting.tasks[0].waiting_until = Some(now + 60_000 * 5);
        let row = task_rows(&waiting).next().unwrap();
        assert_eq!(
            when_words(&row, now).as_deref(),
            Some("Every day at 06:00 · Istanbul time · Next run in 5m")
        );
        assert_eq!(
            troubles(&waiting, 0)[0].words,
            "Classify memories is waiting for its model account to be available."
        );
        let mut off = status;
        off.tasks[0].enabled = false;
        let row = task_rows(&off).next().unwrap();
        assert_eq!(when_words(&row, now), None);
        assert_eq!(last_words(&row, now), Some((Mark::Quiet, "Off".into())));
        off.tasks[0].last = None;
        off.tasks[0].enabled = true;
        off.lock = None;
        let row = task_rows(&off).next().unwrap();
        assert_eq!(
            last_words(&row, now),
            None,
            "a task that never ran has no mark"
        );
    }

    #[test]
    fn a_run_says_what_it_took_and_keeps_a_given_zero() {
        let runs = runs();
        let running = RunRow::from(&runs.runs[0]);
        assert_eq!((run_facts(&running), change_counts(&running)), (None, None));
        let done = RunRow::from(&runs.runs[1]);
        assert_eq!(
            run_facts(&done).as_deref(),
            Some("1 min · 6k tokens · 1 of 3 applied")
        );
        assert_eq!(
            change_counts(&done).as_deref(),
            Some("1 written · 0 merged · 0 archived")
        );
        let mut quick = runs.runs[1].clone();
        quick.duration_ms = None;
        quick.tokens = Tokens {
            input: 0,
            output: 0,
        };
        quick.applied = 0;
        quick.proposed = 0;
        assert_eq!(
            run_facts(&RunRow::from(&quick)).as_deref(),
            Some("0 tokens · 0 of 0 applied"),
            "a time not given is left out, a zero given is shown"
        );
        quick.duration_ms = Some(9_000);
        assert_eq!(
            run_facts(&RunRow::from(&quick)).as_deref(),
            Some("9 s · 0 tokens · 0 of 0 applied")
        );
    }

    #[test]
    fn older_runs_read_by_themselves_only_while_pages_bring_the_tasks_runs() {
        let asked = |cursor: &str, matches, pending| OlderRuns::Asked {
            cursor: cursor.into(),
            matches,
            pending,
        };
        // The first sight of the end of the list reads on.
        assert_eq!(
            more_runs(&OlderRuns::Unread, "p2", 0, false),
            MoreRuns::Read
        );
        assert_eq!(
            more_runs(&asked("p2", 0, true), "p2", 0, false),
            MoreRuns::Reading
        );
        // Two pages in a row with none of the task's runs: after the first,
        // reading on waits for a press, and the press reads one page.
        assert_eq!(
            more_runs(&asked("p2", 0, false), "p3", 0, false),
            MoreRuns::Offer
        );
        assert_eq!(
            more_runs(&OlderRuns::Pressed, "p3", 0, false),
            MoreRuns::Read
        );
        assert_eq!(
            more_runs(&asked("p3", 0, false), "p4", 0, false),
            MoreRuns::Offer
        );
        // A page that brought one reads on by itself.
        assert_eq!(
            more_runs(&asked("p4", 0, false), "p5", 1, false),
            MoreRuns::Read
        );
        // A page that failed, or that came back with the same cursor, waits.
        assert_eq!(
            more_runs(&asked("p5", 1, false), "p5", 1, false),
            MoreRuns::Offer
        );
        // Nothing reads by itself while reads are failing, but a press does.
        assert_eq!(
            more_runs(&OlderRuns::Unread, "p2", 0, true),
            MoreRuns::Offer
        );
        assert_eq!(
            more_runs(&asked("p4", 0, false), "p5", 1, true),
            MoreRuns::Offer
        );
        assert_eq!(
            more_runs(&OlderRuns::Pressed, "p2", 0, true),
            MoreRuns::Read
        );
    }
}
