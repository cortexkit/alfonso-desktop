//! What Prefrontal says about one Alfonso besides its board: the work it
//! delegated and its timeline, from `agent.details`.

use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{CallError, CallOptions};

use super::agent_details::Persona;
use super::conn::Conn;
use super::released::{self, ReleasedHere};
use super::reporting::ReportingLinks;
use super::residence::Workspace;
use super::transcript::Key;
use super::{Op, describe_core, retry_wait};
use crate::model::{ClosedAsk, Event, Execution, Paused, Work, WorkParent};

/// One Alfonso's delegated work and timeline, as last read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub status: Option<super::start_status::StartStatus>,
    /// Absent for workspace agents or before Prefrontal knows their project.
    pub project: Option<crate::references::Project>,
    /// The chat's stored starting folder, absent when Prefrontal records none.
    pub working_root: Option<String>,
    /// Absent when Prefrontal has no recorded local release or the app can't read it.
    pub released_here: Option<ReleasedHere>,
    /// The rows Prefrontal lists as executing now, then its page of the rest,
    /// each in Prefrontal's order, which its contract gives as newest first.
    pub work: Vec<Work>,
    /// State words by work ID, including launches whose history row is on an older page.
    pub model_waits: HashMap<String, String>,
    /// In Prefrontal's order, which its contract gives as newest first.
    pub timeline: Vec<Event>,
    /// The runner that hosts the Alfonso, and the model, effort and tier it
    /// uses there ([`super::head_model::current`]); none for an Alfonso no
    /// runner hosts.
    pub head: Option<(String, super::head_model::Selection)>,
    /// The model the runner last accepted, which can differ from `head`
    /// while a change waits. None when the reply names none, or names one
    /// this build can't read.
    pub applied_head_model: Option<super::head_model::Selection>,
    /// Older replies omit the count, which does not mean zero pending changes.
    pub pending_plan_changes: Option<u64>,
    /// When changes started waiting, absent when there is no recorded time.
    pub pending_plan_changes_since: Option<i64>,
    /// The harness hosting the head on its runner, when Prefrontal reports it.
    /// Older replies omit it, so their picker still asks for runner-wide choices.
    pub runner_harness: Option<String>,
    /// Older Prefrontal releases and delegated workers don't report a persona.
    pub persona: Option<Persona>,
    /// What was chosen but has not taken effect. The same package can be
    /// waiting for another version. Earlier replies do not distinguish it.
    pub persona_pending: Option<Persona>,
    /// The version of the shared base that is waiting to take effect.
    pub persona_base_pending: Option<Persona>,
    /// Where Prefrontal's next page of older work starts, from the reply's
    /// `workCursor`; none when no older work is left.
    pub more: Option<String>,
    /// The Alfonso's asks that no longer wait on the person, newest closed
    /// first, as Prefrontal's first page holds them.
    pub closed_asks: Vec<ClosedAsk>,
    /// Where Prefrontal's next page of closed asks starts, from `asksCursor`;
    /// none when no older closed ask is left.
    pub asks_more: Option<String>,
    /// What it is in charge of, in the person's or its head's words. Absent
    /// when it has none, and from a Prefrontal older than hiring.
    pub purpose: Option<String>,
    /// The Alfonso it reports to, when it was hired into a project under
    /// one. Absent for any other Alfonso, and from a Prefrontal older than
    /// hiring.
    pub supervisor: Option<String>,
    pub reporting: ReportingLinks,
    /// Its workspace seat, absent when Prefrontal reports none. An unknown
    /// seat is kept as sent.
    pub seat: Option<String>,
    /// The workspace for its seat, absent when Prefrontal does not report one
    /// or the app cannot read it.
    pub workspace: Option<Workspace>,
}

/// An `agent.details` success body, with a line for each work row or event
/// this app could not read. Rows are read one at a time, so one bad row
/// hides only itself; kinds and changes the app does not know are skipped,
/// as the reply's contract asks.
pub fn details(body: &[u8]) -> Result<(Details, Vec<String>), String> {
    let reply: Value =
        super::decode(body).map_err(|error| format!("details this app cannot read: {error}"))?;
    // A project only adds links, so one this app can't read is left out
    // rather than costing the work and timeline beside it.
    let project = reply
        .get("project")
        .filter(|project| !project.is_null())
        .cloned()
        .and_then(|project| super::residence::read_project(project, "details"));
    let released_here = reply
        .get("releasedHere")
        .and_then(|release| released::read(release, "details"));
    let rows = |key: &str| {
        reply
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut unreadable = Vec::new();
    let status = reply.get("status").and_then(|value| {
        super::start_status::read(value).unwrap_or_else(|error| {
            unreadable.push(format!("chat start status: {error}"));
            None
        })
    });
    let mut read_persona = |field: &str| {
        reply
            .get(field)
            .filter(|row| !row.is_null())
            .and_then(|row| match serde_json::from_value(row.clone()) {
                Ok(persona) => Some(persona),
                Err(error) => {
                    unreadable.push(format!("{field}: {error}"));
                    None
                }
            })
    };
    let persona = read_persona("persona");
    let persona_pending = read_persona("persona_pending");
    let persona_base_pending = read_persona("persona_base_pending");
    let mut work = Vec::new();
    // Prefrontal's work page holds the newest rows, finished or not, so a
    // burst of short finished work can push older work that still runs off it.
    // Prefrontal lists what runs separately, and that list goes first, then
    // what its owner holds paused, which Prefrontal lists apart from
    // what runs.
    let running = rows("running");
    let paused = rows("paused");
    let listed_ids: Vec<&str> = running
        .iter()
        .chain(&paused)
        .filter_map(|row| row.get("id")?.as_str())
        .collect();
    for (row, runs) in running
        .iter()
        .map(|row| (row, true))
        .chain(paused.iter().map(|row| (row, false)))
    {
        match work_row(row, runs) {
            Ok(item) => work.push(item),
            Err(line) => unreadable.push(line),
        }
    }
    for row in rows("work") {
        if row
            .get("id")
            .and_then(Value::as_str)
            .is_some_and(|id| listed_ids.contains(&id))
        {
            continue;
        }
        match work_row(&row, false) {
            Ok(item) => work.push(item),
            Err(line) => unreadable.push(line),
        }
    }
    // A row's parent can sort onto a later page; Prefrontal then sends the
    // parent's full row beside the page, once, so the row can sit under it.
    for row in rows("parents") {
        match work_row(&row, false) {
            Ok(item) => {
                if !work.iter().any(|w| w.id == item.id && w.kind == item.kind) {
                    work.push(item);
                }
            }
            Err(line) => unreadable.push(line),
        }
    }
    // The work page has the row; only the separate waiting list has its cause.
    let model_waits: HashMap<_, _> = rows("waiting")
        .iter()
        .filter_map(|row| Some((row.get("id")?.as_str()?.to_owned(), model_wait(row)?)))
        .collect();
    for row in &mut work {
        row.model_wait = model_waits.get(&row.id).cloned();
    }
    let events = reply
        .pointer("/timeline/events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut timeline = Vec::new();
    for row in &events {
        match event(row) {
            Ok(Some(event)) => timeline.push(event),
            Ok(None) => {}
            Err(line) => unreadable.push(line),
        }
    }
    let mut closed_asks = Vec::new();
    for row in rows("closedAsks") {
        match closed_ask(&row) {
            Ok(ask) => closed_asks.push(ask),
            Err(line) => unreadable.push(line),
        }
    }
    let head = super::head_model::current(&reply);
    Ok((
        Details {
            status,
            project,
            working_root: reply
                .pointer("/project/working_root")
                .and_then(Value::as_str)
                .map(str::to_owned),
            released_here,
            work,
            model_waits,
            timeline,
            head,
            applied_head_model: reply
                .get("appliedRunnerHeadModel")
                .and_then(|model| super::head_model::Selection::deserialize(model).ok()),
            pending_plan_changes: reply.get("pendingPlanChanges").and_then(Value::as_u64),
            pending_plan_changes_since: reply
                .get("pendingPlanChangesSince")
                .and_then(Value::as_i64),
            persona,
            persona_pending,
            persona_base_pending,
            runner_harness: reply
                .get("runnerHarness")
                .and_then(Value::as_str)
                .map(str::to_string),
            more: reply
                .get("workCursor")
                .and_then(Value::as_str)
                .map(str::to_string),
            closed_asks,
            asks_more: reply
                .get("asksCursor")
                .and_then(Value::as_str)
                .map(str::to_string),
            purpose: reply
                .get("purpose")
                .and_then(Value::as_str)
                .map(str::to_string),
            supervisor: reply
                .get("supervisorAgentId")
                .and_then(Value::as_str)
                .map(str::to_string),
            reporting: ReportingLinks::deserialize(&reply).unwrap_or_default(),
            seat: reply
                .get("seat")
                .and_then(Value::as_str)
                .map(str::to_string),
            workspace: reply
                .get("workspace")
                .and_then(|workspace| serde_json::from_value(workspace.clone()).ok()),
        },
        unreadable,
    ))
}

/// One of Prefrontal's closed asks, `{askId, question, outcome, answer?,
/// closedAtMs}`, or a line saying why this app can't read it.
fn closed_ask(row: &Value) -> Result<ClosedAsk, String> {
    let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_string);
    let (Some(id), Some(question), Some(outcome), Some(closed_at)) = (
        text("askId"),
        text("question"),
        text("outcome"),
        row.get("closedAtMs").and_then(Value::as_i64),
    ) else {
        return Err(format!("a closed ask this app cannot read: {row}"));
    };
    Ok(ClosedAsk {
        id,
        question,
        outcome,
        answer: text("answer"),
        closed_at,
        revision: row
            .get("revision")
            .and_then(Value::as_u64)
            .filter(|n| *n > 0),
        reopenable: row.get("reopenable").and_then(Value::as_bool),
        reopen_blocked: text("reopen_blocked"),
    })
}

/// One work entry. The running list identifies live work; run evidence can
/// distinguish a waiting worker from one with a model run in flight.
pub fn work_row(row: &Value, running: bool) -> Result<Work, String> {
    use crate::work_phase::Phase;
    let text = |key: &str| row.get(key).and_then(Value::as_str);
    let id = text("id").ok_or("a work row without an id")?;
    let field = |key: &str| text(key).ok_or_else(|| format!("work {id} has no {key}"));
    let kind = field("kind")?;
    // A parent this app can't read leaves the row where it would be with
    // none, at the top of the list.
    let parent = row.get("parent").and_then(|parent| {
        let text = |key: &str| parent.get(key).and_then(Value::as_str);
        Some(WorkParent {
            id: text("id")?.to_string(),
            kind: kind_word(text("kind")?).to_string(),
            title: text("title")?.to_string(),
        })
    });
    Ok(Work {
        id: id.to_string(),
        kind: kind_word(kind).to_string(),
        title: field("title")?.to_string(),
        state: if running {
            // Some running rows have no status or say "dispatch", the campaign stage.
            // A recognized lifecycle state is more specific than the list it arrived in.
            text("status")
                .filter(|status| {
                    let phase = Phase::of(status);
                    phase.over() || phase.session_open() || phase == Phase::Waiting
                })
                .unwrap_or("running")
                .to_owned()
        } else {
            field("status")?.to_string()
        },
        // When it ended, else when it started; neither is known for some
        // older campaigns.
        at: row
            .get("endedAtMs")
            .or_else(|| row.get("startedAtMs"))
            .and_then(Value::as_i64),
        model: text("model").map(str::to_string),
        failure: text("failure")
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned),
        note: row
            .get("score")
            .and_then(Value::as_f64)
            .map(|score| format!("score {score}")),
        run: matches!(kind_word(kind), "Athena" | "Spec").then(|| id.to_string()),
        session: row
            .get("session")
            .and_then(super::context::SessionRef::registered),
        // Absent when Prefrontal has no session for the work. An entry without
        // its session can match no run and can't be opened, so it is left out.
        executions: row
            .get("executions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| {
                Some(Execution {
                    session: entry.get("session")?.as_str()?.to_string(),
                    execution_id: entry
                        .get("executionId")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    raw_session: entry
                        .get("rawSession")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    run_ids: entry
                        .get("runIds")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(|id| id.as_str().map(str::to_string))
                        .collect(),
                    harness: entry
                        .get("harness")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    runner: entry
                        .get("runner")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    label: entry
                        .get("label")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    task: entry.get("task").and_then(Value::as_u64),
                    released: entry
                        .get("released")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                })
            })
            .collect(),
        parent,
        // Prefrontal names when an owner paused it on a row whose status reads
        // `paused`, and its reason only when it gave one.
        paused: row
            .get("pausedAtMs")
            .and_then(Value::as_i64)
            .map(|at| Paused {
                at,
                reason: text("pausedReason")
                    .filter(|reason| !reason.trim().is_empty())
                    .map(str::to_string),
            }),
        run_state: row
            .get("runState")
            .map(|state| serde_json::from_value(state.clone()))
            .transpose()
            .map_err(|error| format!("work {id} has an unreadable run state: {error}"))?,
        model_wait: model_wait(row),
        spend_limit: row
            .get("spendLimit")
            .map(|limit| serde_json::from_value(limit.clone()))
            .transpose()
            .map_err(|error| format!("work {id} has an unreadable spending limit: {error}"))?,
        variant: text("variant").map(str::to_owned),
        paused_total_ms: row.get("pausedTotalMs").and_then(Value::as_i64),
        started_at: row.get("startedAtMs").and_then(Value::as_i64),
        ended_at: row.get("endedAtMs").and_then(Value::as_i64),
    })
}

fn model_wait(row: &Value) -> Option<String> {
    let wait = row
        .pointer("/wait/causes")?
        .as_array()?
        .iter()
        .find(|cause| cause["code"] == "task_waits_for_model")?;
    // The cause-word reader requires `reason`, but the displayed state
    // depends only on `waits_for`. Don't retain the producer's diagnostic.
    let mut cause = serde_json::json!({
        "code": "task_waits_for_model", "group": "wait", "values": {"reason": "unknown"}
    });
    if let Some(awaited) = wait.pointer("/values/waits_for").and_then(Value::as_str) {
        cause["values"]["waits_for"] = awaited.into();
    }
    let cause = serde_json::from_value(cause).ok()?;
    let asked = cause_words::Asked {
        module: "prefrontal",
        changes: false,
        same_again: false,
        on: cause_words::Where::Here,
    };
    let reader = cause_words::Reader {
        language: sentences::Language::English,
        names: &(),
    };
    cause_words::tell(&[cause], &asked, &reader)
        .into_iter()
        .find(|words| words.is_known)
        .map(|words| sentences::text(&words.says))
}

/// A work kind as the app names it; a kind it doesn't know keeps
/// Prefrontal's word.
fn kind_word(kind: &str) -> &str {
    match kind {
        "mason" => "Mason",
        "sidekick" => "Sidekick",
        "consult" => "Athena",
        "spec_campaign" => "Spec",
        other => other,
    }
}

/// One timeline entry in words, or `None` for a kind or change this app does
/// not know.
fn event(row: &Value) -> Result<Option<Event>, String> {
    let text = |key: &str| row.get(key).and_then(Value::as_str);
    let at = row
        .get("atMs")
        .and_then(Value::as_i64)
        .ok_or("a timeline entry without a time")?;
    let named =
        |key: &str| text(key).ok_or_else(|| format!("a timeline entry at {at} has no {key}"));
    let (kind, words) = match (text("kind"), text("change")) {
        (Some("status"), _) => ("status", named("text")?.to_string()),
        (Some("lane"), Some("added")) => ("board", format!("Lane opened: {}", named("laneTitle")?)),
        (Some("lane"), Some("retired")) => {
            ("board", format!("Lane retired: {}", named("laneTitle")?))
        }
        (Some("item"), Some(change @ ("added" | "removed" | "state"))) => {
            let item = named("itemText")?;
            let words = match (change, text("from"), text("to")) {
                ("added", ..) => format!("Added: {item}"),
                ("removed", ..) => format!("Removed: {item}"),
                (_, _, Some("done")) => format!("Done: {item}"),
                (_, Some("done"), _) => format!("Reopened: {item}"),
                (_, _, Some("blocked")) => match row.pointer("/wait/on").and_then(Value::as_str) {
                    // In the board's words: a wait on the user is a wait on
                    // the person reading.
                    Some("user") => format!("Waiting on you: {item}"),
                    Some("ci") => format!("Waiting on CI: {item}"),
                    Some("external") => format!("Waiting on something outside: {item}"),
                    Some(on) => format!("Waiting on {on}: {item}"),
                    None => format!("Blocked: {item}"),
                },
                (_, _, Some("active")) => format!("Started: {item}"),
                (_, _, Some("pending")) => format!("Back to pending: {item}"),
                _ => format!("Changed: {item}"),
            };
            ("board", words)
        }
        _ => return Ok(None),
    };
    Ok(Some(Event {
        at,
        kind: kind.to_string(),
        text: words,
    }))
}

/// The details read so far, by Alfonso.
#[derive(Default)]
pub struct AgentDetails {
    pub by_agent: HashMap<String, Details>,
    /// Why an Alfonso's details could not be read.
    pub failed: HashMap<String, String>,
    /// The change of Prefrontal's fleet row each Alfonso's details were last
    /// asked for at, so they are read again only after it changed.
    asked: HashMap<String, (i64, ReadId)>,
    /// When each Alfonso's details were last read, and at which state of its
    /// board and work ([`Self::may_read`]).
    paced: HashMap<String, (i64, Instant)>,
    next_read: u64,
    /// How many reads of each Alfonso's details failed in a row.
    failures: HashMap<String, u32>,
    /// How many reads of each Fonso's details named no model
    /// ([`Self::model_due`]).
    without_model: HashMap<String, u32>,
    moved: HashMap<String, MovedModel>,
    /// Work older than each Alfonso's first page, read as the person scrolls,
    /// by Alfonso and kind filter ([`Older`]).
    older: HashMap<(String, Option<String>), Older>,
    /// Closed asks older than each Alfonso's first page, read as the person
    /// scrolls.
    older_asks: HashMap<String, OlderAsks>,
    /// The workers' chats that rows let go since named
    /// ([`Self::let_go_older`]), by Alfonso. What was read of such a chat is
    /// still held as that Alfonso's, and is forgotten when it moves.
    workers_let_go: HashMap<String, HashSet<Key>>,
}

struct MovedModel {
    from: Key,
    previous: [Option<super::head_model::Selection>; 2],
    entry_confirmed: bool,
    disagreement: Option<(String, String)>,
}

/// One of an Alfonso's two lists that are read further back as the person
/// scrolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum List {
    /// Its delegated work, under every kind filter.
    Work,
    ClosedAsks,
}

/// How many closed asks a page asks for, as the phone reads them.
pub const ASKS_PAGE: u32 = 20;

/// Closed asks older than an Alfonso's first page, read a page at a time
/// from the first page's `asksCursor`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OlderAsks {
    /// In Prefrontal's order, newest closed first.
    pub rows: Vec<ClosedAsk>,
    next: Next,
    pub reading: bool,
    /// Why the last page couldn't be read, until it is read again.
    pub failed: Option<String>,
    failures: u32,
}

/// How many rows a page of older work asks for: Prefrontal's most.
pub const MORE_PAGE: u32 = 50;

/// Work older than an Alfonso's first page, read a page at a time, for one
/// kind filter. Prefrontal binds a page's cursor to the kinds it was read
/// with, so each filter reads its own pages: every kind goes on from the first
/// page's cursor, and one kind reads that kind's pages from its newest. A
/// filtered list then fills with its own kind instead of paging through
/// every other.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Older {
    /// In Prefrontal's order, newest first, each listed once with the
    /// first page.
    pub rows: Vec<Work>,
    next: Next,
    pub reading: bool,
    /// Why the last page couldn't be read, until it is read again.
    pub failed: Option<String>,
    failures: u32,
}

impl Older {
    /// An empty first page still answers a filter. A later page being read
    /// does not make the filter's first answer unknown again.
    pub fn first_page_answered(&self) -> bool {
        self.next != Next::Start
    }
}

/// Where an Alfonso's next page of older work starts.
#[derive(Clone, Debug, Default, PartialEq)]
enum Next {
    /// No page of this filter read yet: every kind goes on from the first
    /// page's cursor, one kind starts at its newest.
    #[default]
    Start,
    From(String),
    /// Nothing older is left.
    End,
}

/// How often a Fonso's details are read while they name no model: over the four
/// minutes in which its program surely has one, or nobody runs it.
const MODEL_READS: u32 = 9;

/// What tells one piece of work from another: Prefrontal names work by kind
/// and id.
fn name(work: &Work) -> (&str, &str) {
    (&work.kind, &work.id)
}

/// What tells one closed ask from another, in the form [`name`] gives.
fn ask_name(ask: &ClosedAsk) -> (&str, &str) {
    ("", &ask.id)
}

/// Those of `rows` for which `name` gives a name that neither `held` has nor
/// an earlier one of them had.
fn new_rows<T>(rows: Vec<T>, held: &[&[T]], name: fn(&T) -> (&str, &str)) -> Vec<T> {
    let new: Vec<bool> = {
        let mut names: HashSet<_> = held.iter().copied().flatten().map(name).collect();
        rows.iter().map(|row| names.insert(name(row))).collect()
    };
    let (mut rows, mut new) = (rows, new.into_iter());
    rows.retain(|_| new.next().unwrap_or(false));
    rows
}

/// How long after a read of an Alfonso's details new activity alone has them
/// read again.
pub const ACTIVITY_EVERY: Duration = Duration::from_secs(15);

/// A fleet change number can repeat after a move, so it cannot identify
/// the reply (or the delayed retry) that still belongs to this chat.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ReadId(u64);

impl AgentDetails {
    /// Whether `agent`'s details, whose row in Prefrontal's fleet view is at
    /// `change`, have not been asked for at that change yet.
    pub fn wants(&self, agent: &str, change: i64) -> bool {
        self.asked
            .get(agent)
            .is_none_or(|(last, _)| *last != change)
    }

    /// The params of a read of `agent`'s details, whose row in Prefrontal's
    /// fleet view is at `change`, or `None` when they were already asked for
    /// at that change. Records the ask, so each change is read once.
    pub fn ask(&mut self, agent: &str, change: i64) -> Option<(ReadId, Value)> {
        if !self.wants(agent, change) {
            return None;
        }
        self.next_read += 1;
        let id = ReadId(self.next_read);
        self.asked.insert(agent.to_string(), (change, id));
        Some((id, serde_json::json!({ "agentId": agent })))
    }

    /// Whether `agent`'s details may be read at `now`, with its board and work
    /// at `work`. New activity alone waits [`ACTIVITY_EVERY`] after the last
    /// read: a working Alfonso has some with every step.
    pub fn may_read(&self, agent: &str, work: i64, now: Instant) -> bool {
        self.paced
            .get(agent)
            .is_none_or(|(last, at)| *last != work || now >= *at + ACTIVITY_EVERY)
    }

    /// Records a read of `agent`'s details for [`Self::may_read`].
    pub fn read_at(&mut self, agent: &str, work: i64, now: Instant) {
        self.paced.insert(agent.to_string(), (work, now));
    }

    pub fn current_read(&self, agent: &str, id: ReadId) -> bool {
        self.asked.get(agent).is_some_and(|(_, last)| *last == id)
    }

    /// Model choices and unapplied changes belong to the old chat. Work,
    /// timeline and closed asks belong to the Fonso and stay on screen.
    pub fn leave_chat(
        &mut self,
        agent: &str,
        from: &Key,
        running: Option<super::head_model::Selection>,
    ) -> bool {
        let new_move = self
            .moved
            .get(agent)
            .is_none_or(|move_| move_.from != *from);
        if new_move {
            let previous = self.by_agent.get(agent).and_then(|row| row.head.as_ref());
            self.moved.insert(
                agent.to_owned(),
                MovedModel {
                    from: from.clone(),
                    previous: [previous.map(|(_, selection)| selection.clone()), running],
                    entry_confirmed: false,
                    disagreement: None,
                },
            );
        }
        self.clear_chat_details(agent) || new_move
    }

    /// The context reader and the home watch can report the same move. Only
    /// a new redirect needs another read before the home watch catches up.
    pub fn redirect_chat(
        &mut self,
        agent: &str,
        from: &Key,
        running: Option<super::head_model::Selection>,
    ) -> bool {
        self.moved
            .get(agent)
            .is_none_or(|move_| move_.from != *from)
            && self.leave_chat(agent, from, running)
    }

    pub fn arrive_chat(&mut self, agent: &str, chat: &Key) -> bool {
        let Some(moved) = self.moved.get(agent) else {
            return false;
        };
        if moved.from == *chat {
            // The same home came back. A temporarily missing row does not
            // make its chat a copy imported into another program.
            self.moved.remove(agent);
            self.clear_chat_details(agent);
            return true;
        }
        self.clear_chat_details(agent)
    }

    pub fn moved_from(&self, agent: &str) -> Option<&Key> {
        Some(&self.moved.get(agent)?.from)
    }

    pub fn previous_models(
        &self,
        agent: &str,
    ) -> impl Iterator<Item = &super::head_model::Selection> {
        self.moved
            .get(agent)
            .into_iter()
            .flat_map(|moved| moved.previous.iter().flatten())
    }

    pub fn entry_confirmed(&self, agent: &str) -> bool {
        self.moved
            .get(agent)
            .is_some_and(|moved| moved.entry_confirmed)
    }

    pub fn confirm_entry(&mut self, agent: &str) -> bool {
        self.moved
            .get_mut(agent)
            .is_some_and(|moved| !std::mem::replace(&mut moved.entry_confirmed, true))
    }

    pub fn note_model_disagreement(&mut self, agent: &str, saved: String, entry: String) -> bool {
        let Some(moved) = self.moved.get_mut(agent) else {
            return false;
        };
        let pair = (saved, entry);
        if moved.disagreement.as_ref() == Some(&pair) {
            return false;
        }
        moved.disagreement = Some(pair);
        true
    }

    fn clear_chat_details(&mut self, agent: &str) -> bool {
        self.forget(agent);
        self.without_model.remove(agent);
        let Some(row) = self.by_agent.get_mut(agent) else {
            return false;
        };
        let old = (
            row.head.take(),
            row.runner_harness.take(),
            row.applied_head_model.take(),
            row.pending_plan_changes.take(),
            row.pending_plan_changes_since.take(),
            row.persona_pending.take(),
            row.persona_base_pending.take(),
        );
        old != (None, None, None, None, None, None, None)
    }

    /// How long to wait before the details are read again for `agent`'s model,
    /// which a read just named or didn't.
    ///
    /// A new Fonso is in the list before its program has a model, and nothing
    /// in its row changes when it gets one. One that no program of ours runs
    /// never has any, so after [`MODEL_READS`] nothing is asked for this.
    fn model_due(&mut self, agent: &str, named: bool) -> Option<Duration> {
        if named {
            self.without_model.remove(agent);
            return None;
        }
        let reads = self.without_model.entry(agent.to_owned()).or_insert(0);
        *reads = reads.saturating_add(1);
        let doublings = (*reads - 1).min(5);
        (*reads < MODEL_READS).then(|| Duration::from_secs((2 << doublings).min(60)))
    }

    /// Applies a read of `agent`'s details. After a failure it returns how
    /// long to wait before letting them be asked for again ([`Self::forget`]),
    /// or `None` when Prefrontal may still be running the read, which waits for
    /// the Alfonso's next change instead. What was read before stays. A read
    /// that names no model is asked for again as well ([`Self::model_due`]).
    pub fn apply(
        &mut self,
        agent: String,
        result: Result<Read, (String, bool)>,
    ) -> Option<Duration> {
        match result {
            Ok((read, unreadable)) => {
                for line in unreadable {
                    crate::log_line!("details: skipped {line}");
                }
                // Rows the new first page no longer holds sorted past it, so
                // they stay listed, ahead of the older pages already read.
                // One shown as running is left out: Prefrontal listed it as
                // running apart from its page, and what it is now isn't known.
                if let (Some(before), Some(older)) = (
                    self.by_agent.get(&agent),
                    self.older.get_mut(&(agent.clone(), None)),
                ) {
                    use crate::work_phase::Phase;
                    let settled = before
                        .work
                        .iter()
                        .filter(|w| Phase::of(&w.state) != Phase::Running);
                    let dropped =
                        new_rows(settled.cloned().collect(), &[&read.work, &older.rows], name);
                    older.rows.splice(0..0, dropped);
                }
                // The same for closed asks: those newer closings pushed off
                // the first page sit before the older pages already read,
                // which start after where the first page used to end.
                if let (Some(before), Some(older)) =
                    (self.by_agent.get(&agent), self.older_asks.get_mut(&agent))
                {
                    let dropped = new_rows(
                        before.closed_asks.clone(),
                        &[&read.closed_asks, &older.rows],
                        ask_name,
                    );
                    older.rows.splice(0..0, dropped);
                }
                self.failed.remove(&agent);
                self.failures.remove(&agent);
                let again = self.model_due(&agent, read.head.is_some());
                self.by_agent.insert(agent, read);
                again
            }
            Err((reason, running)) => {
                crate::log_line!("details: {agent}: {reason}");
                let failures = self.failures.entry(agent.clone()).or_insert(0);
                *failures += 1;
                self.failed.insert(agent, reason);
                again_after(*failures, running)
            }
        }
    }

    /// Lets `agent`'s details be asked for again at the change they were last
    /// asked for at.
    pub fn forget(&mut self, agent: &str) {
        self.asked.remove(agent);
        self.paced.remove(agent);
    }

    pub fn asked_agents(&self) -> impl Iterator<Item = &String> {
        self.asked.keys()
    }

    /// Lets `agent`'s details be asked for again over another link to the
    /// same computer, keeping what was read. What was on its way went with
    /// the old link. Returns whether an older page was, since a list says
    /// while it reads one.
    pub fn read_over(&mut self, agent: &str) -> bool {
        self.asked.remove(agent);
        self.paced.remove(agent);
        let work = self.older.iter_mut();
        let work = work.filter(|((owner, _), _)| owner == agent);
        let mut reading = false;
        for (_, older) in work {
            reading |= std::mem::take(&mut older.reading);
        }
        if let Some(asks) = self.older_asks.get_mut(agent) {
            reading |= std::mem::take(&mut asks.reading);
        }
        reading
    }

    /// Drops the details, all older pages and their read and retry state
    /// for an agent that will now be read from another computer.
    pub fn forget_agent(&mut self, agent: &str) {
        self.moved.remove(agent);
        self.by_agent.remove(agent);
        self.failed.remove(agent);
        self.asked.remove(agent);
        self.paced.remove(agent);
        self.failures.remove(agent);
        self.without_model.remove(agent);
        self.older.retain(|(owner, _), _| owner != agent);
        self.older_asks.remove(agent);
        self.workers_let_go.remove(agent);
    }

    /// Each list that holds pages older than its first.
    pub fn older_lists(&self) -> impl Iterator<Item = (&str, List)> {
        let work: HashSet<&str> = self.older.keys().map(|(agent, _)| agent.as_str()).collect();
        let asks = self.older_asks.keys();
        work.into_iter()
            .map(|agent| (agent, List::Work))
            .chain(asks.map(|agent| (agent.as_str(), List::ClosedAsks)))
    }

    /// Lets go of every page of `agent`'s list but the first, which new rows
    /// would otherwise push on to those pages for as long as the app runs. A
    /// person who comes back scrolls them in again. Returns whether it did:
    /// while a page is on its way the list stays, since that page would come
    /// to stand right after the first one.
    pub fn let_go_older(&mut self, agent: &str, list: List) -> bool {
        match list {
            List::Work => {
                let mut pages = self.older.iter().filter(|((owner, _), _)| owner == agent);
                if pages.any(|(_, older)| older.reading) {
                    return false;
                }
                let before = self.older.len();
                let workers = self.workers_let_go.entry(agent.to_owned()).or_default();
                self.older.retain(|(owner, _), older| {
                    if owner == agent {
                        let tasks = older.rows.iter().flat_map(Work::tasks);
                        workers.extend(tasks.map(|task| task.key));
                    }
                    owner != agent
                });
                self.older.len() != before
            }
            List::ClosedAsks => {
                let reading = |older: &OlderAsks| older.reading;
                if self.older_asks.get(agent).is_none_or(reading) {
                    return false;
                }
                self.older_asks.remove(agent).is_some()
            }
        }
    }

    /// The chats of `agent`'s workers whose rows were let go.
    pub fn workers_let_go(&self, agent: &str) -> impl Iterator<Item = &Key> {
        self.workers_let_go.get(agent).into_iter().flatten()
    }

    /// Every work row held for this agent, including different pages' copies
    /// of the same work, which can name different sessions.
    pub fn work_rows<'a>(&'a self, agent: &'a str) -> impl Iterator<Item = &'a Work> {
        self.by_agent
            .get(agent)
            .into_iter()
            .flat_map(|details| &details.work)
            .chain(
                self.older
                    .iter()
                    .filter(move |((owner, _), _)| owner == agent)
                    .flat_map(|(_, older)| &older.rows),
            )
    }

    /// Every piece of `agent`'s work held, each once: the first page, then
    /// the older pages of every kind read so far, then those of one kind
    /// beyond them, which are older still.
    pub fn listed(&self, agent: &str) -> Vec<Work> {
        let mut all: Vec<Work> = self
            .by_agent
            .get(agent)
            .map(|details| details.work.clone())
            .unwrap_or_default();
        let every = self.older.get(&(agent.to_string(), None));
        let kinds = self
            .older
            .iter()
            .filter(|((a, kind), _)| a == agent && kind.is_some())
            .map(|(_, older)| older);
        let first = self.by_agent.get(agent);
        let first = first.iter().flat_map(|details| &details.work);
        let mut names: HashSet<_> = first.map(name).collect();
        for older in every.into_iter().chain(kinds) {
            let new = older.rows.iter().filter(|row| names.insert(name(row)));
            all.extend(new.cloned());
        }
        // Only the latest first page can say what a launch still waits for.
        let waits = self.by_agent.get(agent).map(|details| &details.model_waits);
        for row in &mut all {
            row.model_wait = waits.and_then(|waits| waits.get(&row.id)).cloned();
        }
        all
    }

    /// The older pages of `agent`'s work of `kind` (Prefrontal's word, as
    /// `mason`; none for every kind), as read so far.
    pub fn older(&self, agent: &str, kind: Option<&str>) -> Option<&Older> {
        self.older
            .get(&(agent.to_string(), kind.map(str::to_string)))
    }

    /// The params of the next page of `agent`'s older work of `kind`, or
    /// `None` while one is read, after one failed, before the first page
    /// was read, and when nothing older is left. Changes nothing, so a view
    /// can ask on every draw.
    pub fn more_request(&self, agent: &str, kind: Option<&str>) -> Option<Value> {
        let first = self.by_agent.get(agent)?;
        let older = self.older(agent, kind);
        if older.is_some_and(|older| older.reading || older.failed.is_some()) {
            return None;
        }
        let cursor = match older.map_or(&Next::Start, |older| &older.next) {
            Next::End => return None,
            Next::From(cursor) => Some(cursor.clone()),
            Next::Start if kind.is_none() => Some(first.more.clone()?),
            Next::Start => None,
        };
        let mut params = serde_json::json!({ "agentId": agent, "limit": MORE_PAGE });
        if let Some(kind) = kind {
            params["kinds"] = serde_json::json!([kind]);
        }
        if let Some(cursor) = cursor {
            params["workCursor"] = Value::String(cursor);
        }
        Some(params)
    }

    /// Records that the page [`Self::more_request`] gave is being read.
    pub fn begin_more(&mut self, agent: &str, kind: Option<&str>) {
        self.older
            .entry((agent.to_string(), kind.map(str::to_string)))
            .or_default()
            .reading = true;
    }

    /// Applies a page of `agent`'s older work of `kind`: rows not already
    /// held go after the others. After a failure it returns how long to wait
    /// before letting the page be asked for again ([`Self::retry_more`]).
    pub fn apply_more(
        &mut self,
        agent: &str,
        kind: Option<&str>,
        result: Result<Read, (String, bool)>,
    ) -> Option<Duration> {
        let first = self
            .by_agent
            .get(agent)
            .map_or(&[][..], |details| details.work.as_slice());
        let older = self
            .older
            .entry((agent.to_string(), kind.map(str::to_string)))
            .or_default();
        older.reading = false;
        match result {
            Ok((page, unreadable)) => {
                for line in unreadable {
                    crate::log_line!("details: skipped {line}");
                }
                let new = new_rows(page.work, &[first, &older.rows], name);
                older.rows.extend(new);
                older.next = page.more.map_or(Next::End, Next::From);
                older.failed = None;
                older.failures = 0;
                None
            }
            Err((reason, _)) => {
                crate::log_line!("details: {agent}: older work: {reason}");
                older.failures += 1;
                older.failed = Some(reason);
                Some(retry_wait(older.failures))
            }
        }
    }

    /// Every closed ask of `agent`'s held, each once, newest closed first:
    /// the first page, then the older pages read so far.
    pub fn closed_asks(&self, agent: &str) -> Vec<ClosedAsk> {
        let mut all: Vec<ClosedAsk> = self
            .by_agent
            .get(agent)
            .map(|details| details.closed_asks.clone())
            .unwrap_or_default();
        if let Some(older) = self.older_asks.get(agent) {
            let new = new_rows(older.rows.clone(), &[&all], ask_name);
            all.extend(new);
        }
        // Prefrontal sends each page newest first; rows kept from an earlier
        // first page can sit out of that order beside a newer one.
        all.sort_by_key(|a| std::cmp::Reverse(a.closed_at));
        all
    }

    /// The older pages of `agent`'s closed asks, as read so far.
    pub fn older_asks(&self, agent: &str) -> Option<&OlderAsks> {
        self.older_asks.get(agent)
    }

    /// The params of the next page of `agent`'s closed asks, or `None`
    /// while one is read, after one failed, before the first page was read,
    /// and when no older closed ask is left. Changes nothing, so a view can
    /// ask on every draw.
    pub fn asks_more_request(&self, agent: &str) -> Option<Value> {
        let first = self.by_agent.get(agent)?;
        let older = self.older_asks.get(agent);
        if older.is_some_and(|older| older.reading || older.failed.is_some()) {
            return None;
        }
        let cursor = match older.map_or(&Next::Start, |older| &older.next) {
            Next::End => return None,
            Next::From(cursor) => cursor.clone(),
            Next::Start => first.asks_more.clone()?,
        };
        Some(serde_json::json!({ "agentId": agent, "asksCursor": cursor, "limit": ASKS_PAGE }))
    }

    /// Records that the page [`Self::asks_more_request`] gave is being read.
    pub fn begin_asks_more(&mut self, agent: &str) {
        self.older_asks
            .entry(agent.to_string())
            .or_default()
            .reading = true;
    }

    /// Applies a page of `agent`'s closed asks: rows not already held go
    /// after the others. The page's work and timeline are left alone, since
    /// the first page's own read keeps those. After a failure it returns how
    /// long to wait before the page may be asked for again
    /// ([`Self::retry_asks_more`]).
    pub fn apply_asks_more(
        &mut self,
        agent: &str,
        result: Result<Read, (String, bool)>,
    ) -> Option<Duration> {
        let first = self
            .by_agent
            .get(agent)
            .map_or(&[][..], |details| details.closed_asks.as_slice());
        let older = self.older_asks.entry(agent.to_string()).or_default();
        older.reading = false;
        match result {
            Ok((page, unreadable)) => {
                for line in unreadable {
                    crate::log_line!("details: skipped {line}");
                }
                let new = new_rows(page.closed_asks, &[first, &older.rows], ask_name);
                older.rows.extend(new);
                older.next = page.asks_more.map_or(Next::End, Next::From);
                older.failed = None;
                older.failures = 0;
                None
            }
            Err((reason, _)) => {
                crate::log_line!("details: {agent}: closed asks: {reason}");
                older.failures += 1;
                older.failed = Some(reason);
                Some(retry_wait(older.failures))
            }
        }
    }

    /// Lets the page of `agent`'s closed asks that failed be asked for again.
    pub fn retry_asks_more(&mut self, agent: &str) {
        if let Some(older) = self.older_asks.get_mut(agent) {
            older.failed = None;
        }
    }

    /// Lets the page of `agent`'s older work of `kind` that failed be asked
    /// for again.
    pub fn retry_more(&mut self, agent: &str, kind: Option<&str>) {
        if let Some(older) = self
            .older
            .get_mut(&(agent.to_string(), kind.map(str::to_string)))
        {
            older.failed = None;
        }
    }
}

/// An Alfonso's details, with a line for each row this app could not read.
pub type Read = (Details, Vec<String>);

/// How many details reads may wait on Prefrontal at once: one. Until
/// Prefrontal stores who owns each task, its work list for an Alfonso walks
/// that Alfonso's whole history and can take Prefrontal over a minute. Reads
/// sent together held every reader Prefrontal's store keeps, which all of
/// Prefrontal's callers share, and drove Prefrontal's CPU past two cores.
const IN_FLIGHT: usize = 1;

/// How long a details read waits for Prefrontal: long enough for Prefrontal's
/// slowest work list, so the permit stays taken while Prefrontal may still be
/// answering. A shorter deadline freed the permit while Prefrontal kept
/// working, and the next read piled onto that work.
const DEADLINE: Duration = Duration::from_secs(300);

/// The permits for [`IN_FLIGHT`] reads, taken before a read is sent, so a
/// read waiting for one is not timed out by its own deadline.
fn permits() -> &'static tokio::sync::Semaphore {
    static PERMITS: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    PERMITS.get_or_init(|| tokio::sync::Semaphore::new(IN_FLIGHT))
}

/// Whether Prefrontal may still be running a read that failed with `error`: one
/// whose outcome is unknown, such as one that reached its deadline.
fn may_be_running(error: &CallError) -> bool {
    matches!(error, CallError::OutcomeUnknown(_))
}

/// When a failed read of an Alfonso's details may be asked for again at the
/// same change, after `failures` failed in a row: after [`retry_wait`] when
/// Prefrontal refused it or never got it, never when Prefrontal may still be
/// running it, which waits for the Alfonso's next change instead.
fn again_after(failures: u32, running: bool) -> Option<Duration> {
    (!running).then(|| retry_wait(failures))
}

/// Reads an Alfonso's details from Prefrontal, with `params` from
/// [`AgentDetails::ask`], once a permit is free ([`IN_FLIGHT`]). A failure
/// says whether Prefrontal may still be running the read.
pub async fn read(conn: &Conn, params: Value) -> Result<Read, (String, bool)> {
    read_with(conn, params, false).await
}

/// Reads a page requested by Delegated work, with params from [`AgentDetails::more_request`].
pub async fn read_work_page(conn: &Conn, params: Value) -> Result<Read, (String, bool)> {
    read_with(conn, params, true).await
}

async fn read_with(conn: &Conn, params: Value, work_page: bool) -> Result<Read, (String, bool)> {
    let asked = tokio::time::Instant::now();
    let _permit = permits()
        .acquire()
        .await
        .expect("the permits are never closed");
    let options = CallOptions {
        timeout: DEADLINE,
        ..Default::default()
    };
    let op = Op::CoreAgentDetails;
    let sent = tokio::time::Instant::now();
    let result = conn.call(op, &params, options).await;
    let ms = sent.elapsed().as_millis();
    let agent = params["agentId"].as_str().unwrap_or("?");
    let (result, outcome) = match result {
        Ok(bytes) => match details(&bytes) {
            Ok(read) => (Ok(read), "decoded reply"),
            Err(reason) => (Err((reason, false)), "unreadable reply"),
        },
        Err(error) => {
            let outcome = if matches!(error, CallError::Module(_)) {
                "refused"
            } else {
                "call failed"
            };
            (
                Err((
                    describe_core(&error, "this Fonso’s details", true),
                    may_be_running(&error),
                )),
                outcome,
            )
        }
    };
    if work_page {
        if ms >= 300 {
            let (action, time) = if result.is_ok() {
                ("answered", "in")
            } else {
                ("failed", "after")
            };
            crate::log_line!(
                "work: {agent}: prefrontal {action} {} {time} {ms} ms",
                op.name()
            );
        }
    } else {
        // The first reply feeds both Timeline and Delegated work. Keep its
        // queue wait separate from the time Prefrontal took to answer.
        crate::log_line!(
            "details: {agent}: waited {} ms for its turn, {outcome} in {ms} ms",
            sent.duration_since(asked).as_millis(),
        );
    }
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn worker_row_reads_a_failure_only_from_the_optional_text() {
        use super::work_row;
        use crate::work_phase::Phase;
        let mut row = serde_json::json!({
            "id": "wi_check", "kind": "mason", "title": "Check", "status": "error",
            "error": {"message": "not the work reason"},
            "runState": {"state": "running", "sinceMs": 5}
        });
        let work = work_row(&row, false).unwrap();
        assert_eq!(Phase::of(work.shown_state()), Phase::Failed);
        assert_eq!(work.failure, None);
        row["failure"] = serde_json::json!("The model refused.\nThe full text stays available.");
        let work = work_row(&row, false).unwrap();
        assert_eq!(
            work.failure.as_deref(),
            Some("The model refused.\nThe full text stays available.")
        );
    }

    use super::*;
    use crate::log::capture;
    use crate::wire::conn::{PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream};
    use std::sync::Arc;

    struct DelayedDetails {
        ms: u64,
        answered: bool,
    }

    impl PairedLink for DelayedDetails {
        fn call(
            &self,
            module: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
            assert_eq!(module, "prefrontal");
            Box::pin(async move {
                tokio::time::advance(Duration::from_millis(self.ms)).await;
                if self.answered {
                    Ok(br#"{"result":{"work":[],"timeline":{"events":[]}}}"#.to_vec())
                } else {
                    Err(PairedError::Failed(PairedFailure::TimedOut))
                }
            })
        }

        fn watch(
            &self,
            _: &'static str,
            _: &'static str,
            _: Vec<u8>,
            _: Duration,
        ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
            panic!("a details read must not open a watch")
        }
    }

    #[test]
    fn slow_pane_read_work_page_logs_once_and_quick_is_quiet() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .start_paused(true)
            .build()
            .unwrap();
        let conn = |ms, answered| Conn::Paired {
            fingerprint: "paired-a".into(),
            name: None,
            link: Arc::new(DelayedDetails { ms, answered }),
        };
        let logs = capture(|| {
            runtime.block_on(async {
                for (ms, answered) in [(299, true), (299, false), (300, true), (420, false)] {
                    let params = serde_json::json!({"agentId": "agent-a", "workCursor": "older"});
                    let reply = read_work_page(&conn(ms, answered), params).await;
                    assert_eq!(reply.is_ok(), answered);
                }
                let params = serde_json::json!({"agentId": "agent-a"});
                read(&conn(450, true), params).await.unwrap();
            });
        });
        // A timeout also has a transport diagnostic, independent of timing.
        let timings: Vec<_> = logs
            .iter()
            .filter(|line| line.contains(" work: ") || line.contains(" details: "))
            .collect();
        assert_eq!(
            timings.len(),
            3,
            "only slow pages and shared details should log timings: {logs:?}"
        );
        assert!(
            timings[0].ends_with("work: agent-a: prefrontal answered agent.details in 300 ms\n")
        );
        assert!(
            timings[1].ends_with("work: agent-a: prefrontal failed agent.details after 420 ms\n")
        );
        assert!(
            timings[2]
                .ends_with("details: agent-a: waited 0 ms for its turn, decoded reply in 450 ms\n")
        );
    }

    #[test]
    fn a_read_core_may_still_be_running_waits_for_the_next_change() {
        let timed_out =
            CallError::OutcomeUnknown("request on channel 2 timed out at its deadline".into());
        assert!(may_be_running(&timed_out));
        assert_eq!(again_after(3, true), None);
        // A read Prefrontal refused cost it nothing, so it may be asked
        // for again.
        let refused = CallError::Module(
            serde_json::from_slice(fixture_bytes!("quota-wire-v2/error-forbidden.json")).unwrap(),
        );
        assert!(!may_be_running(&refused));
        assert_eq!(again_after(1, false), Some(Duration::from_secs(30)));
    }

    /// A vector's reply, as Prefrontal sends it.
    fn reply(vector: &str) -> Vec<u8> {
        let value: Value = serde_json::from_str(vector).unwrap();
        serde_json::to_vec(&value["reply"]).unwrap()
    }

    const RELEASED_DETAILS: &str = fixture!("session-ended-v1/agent-details-held-elsewhere.json");

    #[test]
    fn pending_persona_is_distinct_from_the_revision_in_use() {
        for (record, current, pending) in [
            (
                fixture!("agent-persona-v1-0.1.1/details-pending-catalog.json"),
                "SWE head",
                Some("Notes"),
            ),
            (
                fixture!("agent-persona-v1-0.1.1/details-pending-private.json"),
                "SWE head",
                Some("Local Notes"),
            ),
            (
                fixture!("agent-persona-v1-0.1.1/details-pending-version.json"),
                "Notes",
                Some("Notes"),
            ),
            (
                fixture!("agent-persona-v1-0.1.1/details-persona-applied.json"),
                "Notes",
                None,
            ),
        ] {
            let (read, skipped) = details(&reply(record)).unwrap();
            assert!(skipped.is_empty(), "{skipped:?}");
            assert_eq!(read.persona.as_ref().unwrap().title, current);
            assert_eq!(
                read.persona_pending.as_ref().map(|p| p.title.as_str()),
                pending
            );
            assert_ne!(read.persona_pending, read.persona);
            assert!(read.persona_base_pending.is_none());
        }
    }

    #[test]
    fn pending_persona_base_is_read_separately_and_malformed_base_is_skipped() {
        let record = reply(fixture!("agent-persona-v1.5/details-pending-base.json"));
        let mut body: Value = serde_json::from_slice(&record).unwrap();
        let mut without = body.clone();
        let result = without["result"].as_object_mut().unwrap();
        result.remove("persona_base_pending").unwrap();
        let (legacy, _) = details(without.to_string().as_bytes()).unwrap();
        let (mut current, skipped) = details(body.to_string().as_bytes()).unwrap();
        assert!(skipped.is_empty());
        let base = current.persona_base_pending.take().unwrap();
        assert_eq!(
            (base.id.as_str(), base.title.as_str()),
            ("@cortexkit/persona-base", "Fonso base")
        );
        assert!(
            matches!(base.source, super::super::agent_details::PersonaSource::Catalog { version, .. } if version == "1.1.0")
        );
        assert_eq!(current, legacy);

        body["result"]["persona_base_pending"]["source"]["version"] = serde_json::json!(42);
        let (current, skipped) = details(body.to_string().as_bytes()).unwrap();
        assert_eq!(current, legacy);
        assert_eq!(skipped.len(), 1);
        assert!(skipped[0].starts_with("persona_base_pending:"));
    }

    #[test]
    fn details_reads_the_working_root_only_when_reported() {
        let reported = fixture!("agent-details-v1/project-report.json");
        let (read, _) = details(&reply(reported)).unwrap();
        assert_eq!(read.working_root.as_deref(), Some("/work/hire-app/project"));

        let (read, _) = details(&reply(RELEASED_DETAILS)).unwrap();
        assert_eq!(read.working_root, None);
    }

    #[test]
    fn released_here_details_sample_keeps_the_release() {
        let (read, unreadable) = details(&reply(RELEASED_DETAILS)).unwrap();
        assert!(unreadable.is_empty());
        assert_eq!(
            read.released_here,
            Some(ReleasedHere {
                at_ms: 1_700_000_000_100,
                end_confirmed: false,
                reason: released::ReleaseReason::HeldElsewhere,
                holder_box: Some("22222222222222222222222222222222".into()),
            })
        );
    }

    #[test]
    fn released_here_details_still_read_if_the_release_is_unreadable() {
        let mut reply: Value = serde_json::from_slice(&reply(RELEASED_DETAILS)).unwrap();
        reply["result"]["releasedHere"]["atMs"] = serde_json::json!("1700000000100");
        let (read, _) = details(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(read.project.unwrap().id, "project-team");
        assert_eq!(read.released_here, None);
    }

    /// A project only adds links, so one this app can't read leaves the
    /// work and timeline beside it readable.
    #[test]
    fn an_unreadable_project_leaves_the_details_readable() {
        let mut reply: Value =
            serde_json::from_slice(&reply(fixture!("agent-details-v1/run-state-running.json")))
                .unwrap();
        reply["result"]["project"] = serde_json::json!({"name": "no id"});
        let (read, _) = details(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert_eq!(read.project, None);
        assert!(!read.work.is_empty());
    }

    #[test]
    fn all_agent_details_vectors_decode() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/agent-details-v1");
        let names: Vec<_> = fixture!("agent-details-v1/SHA256SUMS")
            .lines()
            .map(|line| line.split_whitespace().nth(1).unwrap())
            .collect();
        assert_eq!(names.len(), 28);
        for name in names {
            let sample = std::fs::read_to_string(folder.join(name)).unwrap();
            let body = reply(&sample);
            if name.starts_with("refused-") {
                let refusal: Value = serde_json::from_slice(&body).unwrap();
                assert!(refusal["code"].is_string(), "{name}");
                continue;
            }
            let (_, unreadable) = details(&body).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(unreadable.is_empty(), "{name}: {unreadable:?}");
        }
    }

    #[test]
    fn a_spending_limit_pause_keeps_the_worker_open_and_preserves_the_limit() {
        for (sample, card) in [
            (
                fixture!("agent-details-v1/spend-limit-with-card.json"),
                Some("example-card"),
            ),
            (fixture!("agent-details-v1/spend-limit-no-card.json"), None),
        ] {
            let (read, unreadable) = details(&reply(sample)).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            let worker = read
                .work
                .iter()
                .find(|row| row.id == "wi_bg_broca")
                .unwrap();
            assert_eq!(worker.state, "running");
            assert_eq!(worker.paused, None);
            assert_eq!(worker.variant.as_deref(), Some("high"));
            let run = worker.run_state.as_ref().unwrap();
            assert_eq!(run.state, "paused");
            assert_eq!(run.waiting_on.as_deref(), Some("spend_limit"));
            let pause = worker
                .spend_limit
                .as_ref()
                .expect("the spending limit in agent.details");
            assert_eq!(pause.card_id.as_deref(), card);
            assert_eq!(
                pause.limit,
                crate::model::SpendLimit {
                    scope: "project".into(),
                    id: Some("example-project".into()),
                    period: "day".into(),
                    limit_nanos: 200_000_000,
                    spent_nanos: 199_000_000,
                    held_nanos: None,
                    resets_at_ms: 1_900_000_300_000,
                    reason: None,
                }
            );
        }
    }

    #[test]
    fn workspace_head_details_keep_the_seat_and_named_workspace() {
        let body = reply(fixture!("agent-details-v1/workspace-head.json"));
        let (read, unreadable) = details(&body).unwrap();
        assert!(unreadable.is_empty());
        assert_eq!(read.seat.as_deref(), Some("workspace_head"));
        assert_eq!(
            read.workspace,
            Some(Workspace {
                id: "workspace-ocean".into(),
                name: Some("Ocean Lab".into()),
            })
        );
        assert_eq!((read.project, read.supervisor), (None, None));
    }

    #[test]
    fn details_keep_workspace_reporting_links_in_order_and_distinguish_an_empty_list() {
        use crate::wire::reporting::ReportLink;

        let read = |sample| details(&reply(sample)).unwrap().0.reporting;
        let parent = read(fixture!("agent-details-v1/reporting-tree.json"));
        assert_eq!(parent.reports_to, None);
        assert_eq!(
            parent.reports,
            Some(vec![
                ReportLink {
                    agent_id: "agent_00000004".into(),
                    name: "alpha".into()
                },
                ReportLink {
                    agent_id: "agent_00000005".into(),
                    name: "project".into()
                },
                ReportLink {
                    agent_id: "agent_00000003".into(),
                    name: "zulu".into()
                },
            ])
        );

        for sample in [
            fixture!("agent-details-v1/workspace-report.json"),
            fixture!("agent-details-v1/project-report.json"),
        ] {
            let child = read(sample);
            assert_eq!(
                child.reports_to,
                Some(ReportLink {
                    agent_id: "agent_00000002".into(),
                    name: "parent".into()
                })
            );
            assert_eq!(child.reports, Some(Vec::new()));
        }
        assert_eq!(
            read(fixture!("agent-details-v1/workspace-head.json")),
            ReportingLinks::default()
        );
    }

    /// Prefrontal added `executionId` to each execution without changing the
    /// rest of the row, apart from sidekick labels, which it now cuts at 300
    /// characters instead of 80. Old replies still read with no execution id.
    #[test]
    fn listed_work_preserves_execution_ids_without_changing_the_rest_of_the_row() {
        let (old, _) = details(&reply(fixture!("agent-details-v1/broca-work.json"))).unwrap();
        let (mut new, unreadable) =
            details(&reply(fixture!("agent-details-v2/broca-work.json"))).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let worker = new.work.iter().find(|row| row.id == "wi_bg_broca").unwrap();
        let tasks: Vec<_> = worker
            .executions
            .iter()
            .map(|entry| entry.execution_id.as_deref())
            .collect();
        assert_eq!(tasks, [Some("bg_broca_first"), Some("bg_broca")]);
        let old_labels: Vec<Option<String>> = old
            .work
            .iter()
            .flat_map(|row| &row.executions)
            .map(|execution| execution.label.clone())
            .collect();
        let executions = new.work.iter_mut().flat_map(|row| &mut row.executions);
        for (execution, old_label) in executions.zip(old_labels) {
            execution.execution_id = None;
            // A label cut at 80 characters ends in "…"; the longer cut must
            // start with the same words.
            if let (Some(longer), Some(shorter)) = (&execution.label, &old_label) {
                let kept = shorter.trim_end_matches('…');
                assert!(
                    longer.starts_with(kept),
                    "{longer:?} doesn't start {kept:?}"
                );
                execution.label = old_label;
            }
        }
        assert_eq!(new.work, old.work);
    }

    /// `work.row` answers with one row in the list's own shape, so the list's
    /// reader takes it.
    #[test]
    fn a_work_row_reply_reads_as_a_listed_row() {
        let row = |sample: &str| {
            let value: Value = serde_json::from_str(sample).unwrap();
            work_row(&value["reply"]["result"], false).unwrap()
        };
        let by_item = row(fixture!("work-row-v1/worker-by-item.json"));
        let by_execution = row(fixture!("work-row-v1/worker-by-execution.json"));
        assert_eq!(by_item, by_execution);
        assert_eq!(
            (
                by_item.id.as_str(),
                by_item.kind.as_str(),
                by_item.state.as_str()
            ),
            ("wi_bg_native", "Mason", "done")
        );
        assert_eq!(by_item.executions.len(), 1);
        assert_eq!(by_item.executions[0].session, "session-bg_native");
        assert_eq!(by_item.executions[0].runner.as_deref(), Some("opencode"));

        let sidekick = row(fixture!("work-row-v1/sidekick-by-request.json"));
        assert_eq!(
            (
                sidekick.id.as_str(),
                sidekick.kind.as_str(),
                sidekick.state.as_str()
            ),
            ("sk_research", "Sidekick", "answered")
        );
        assert_eq!(
            sidekick.session.map(|s| (s.runner, s.harness, s.session)),
            Some((
                "broca".to_string(),
                "broca".to_string(),
                "alfonso:sidekick-lead".to_string()
            ))
        );

        let consult = row(fixture!("work-row-v1/athena-consult.json"));
        assert_eq!(consult.kind, "Athena");
        assert_eq!(consult.run.as_deref(), Some("ct_athena"));
        assert_eq!(consult.executions.len(), 3);
        // Two of its three attempts have run; the third has no run yet.
        let ran = consult.executions.iter().filter(|e| !e.run_ids.is_empty());
        assert_eq!(ran.count(), 2);

        for refusal in [
            (fixture!("work-row-v1/not-found.json"), "not_found"),
            (
                fixture!("work-row-v1/refused-non-operator.json"),
                "operator_carrier_required",
            ),
        ] {
            let value: Value = serde_json::from_str(refusal.0).unwrap();
            assert_eq!(value["reply"]["code"], refusal.1);
        }
    }

    #[test]
    fn worker_run_evidence_keeps_required_members_and_legacy_absence() {
        for (sample, state, reason) in [
            (
                fixture!("agent-details-v1/run-state-running.json"),
                "running",
                None,
            ),
            (
                fixture!("agent-details-v1/run-state-research.json"),
                "waiting",
                Some("research"),
            ),
            (
                fixture!("agent-details-v1/run-state-answer.json"),
                "waiting",
                Some("answer"),
            ),
            (
                fixture!("agent-details-v1/paused-work.json"),
                "paused",
                None,
            ),
        ] {
            let (read, unreadable) = details(&reply(sample)).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            let row = read
                .work
                .iter()
                .find(|row| row.id == "wi_bg_broca")
                .unwrap();
            let run = row.run_state.as_ref().unwrap();
            assert_eq!(run.state, state);
            assert_eq!(run.since_ms, if state == "paused" { 700 } else { 600 });
            assert_eq!(run.waiting_on.as_deref(), reason);
            assert_eq!(
                row.paused_total_ms,
                Some(if state == "paused" {
                    1_700_000_099_325
                } else {
                    0
                })
            );
            let native = read
                .work
                .iter()
                .find(|row| row.id == "wi_bg_native")
                .unwrap();
            assert!(native.run_state.is_none());
            assert_eq!(native.shown_state(), "running");
        }
        let mut row =
            serde_json::json!({"id":"worker", "kind":"mason", "title":"Work", "status":"running"});
        assert!(work_row(&row, true).unwrap().run_state.is_none());
        for malformed in [
            serde_json::json!({"state":"waiting"}),
            serde_json::json!({"sinceMs":600}),
        ] {
            row["runState"] = malformed;
            assert!(work_row(&row, true).is_err());
        }
        row.as_object_mut().unwrap().remove("runState");
        row.as_object_mut().unwrap().remove("title");
        assert!(
            work_row(&row, true).is_err(),
            "required old fields remain required"
        );
    }

    #[test]
    fn a_sidekick_that_ran_several_tasks_offers_each_by_its_label() {
        let (details, unreadable) = details(&reply(fixture!(
            "agent-details-v1/sidekick-lane-executions.json"
        )))
        .unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let tasks = |id: &str| -> Vec<(String, String)> {
            let work = details
                .work
                .iter()
                .find(|w| w.title.contains(id))
                .unwrap_or_else(|| panic!("no work like {id}"));
            work.tasks()
                .into_iter()
                .map(|task| (task.label, task.key.1))
                .collect()
        };
        // One task: the row names its session, and that is all it offers,
        // under the row's title, which Prefrontal words from the task.
        assert_eq!(
            tasks("review"),
            [(
                "Comment review: staged changes".to_string(),
                "alfonso:sidekick-review-single".to_string()
            )]
        );
        // Several: each task's session by its label, a rerun numbered, and a
        // task whose session can't be opened left out.
        let several = details
            .work
            .iter()
            .find(|w| w.session.is_none())
            .expect("the row that ran several tasks");
        let offered: Vec<(String, String)> = several
            .tasks()
            .into_iter()
            .map(|task| (task.label, task.key.1))
            .collect();
        assert_eq!(
            offered,
            [
                (
                    "Map the reader.".to_string(),
                    "alfonso:sidekick-map-z-first".to_string()
                ),
                (
                    "Map the reader. \u{b7} attempt 2".to_string(),
                    "alfonso:sidekick-map-a-retry".to_string()
                ),
            ]
        );
        assert!(several.tasks().iter().all(|task| task.key.0 == "broca"));
    }

    /// Each row names the work that launched it: a campaign's slices name
    /// the campaign, a mason's sidekicks the mason, in the app's words for
    /// kinds. Work the Alfonso launched itself names none.
    #[test]
    fn work_names_the_work_that_launched_it() {
        let (details, unreadable) =
            details(&reply(fixture!("agent-details-v1/delegation-tree.json"))).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let parent = |id: &str| {
            let work = details.work.iter().find(|w| w.id == id).unwrap();
            work.parent
                .as_ref()
                .map(|p| (p.kind.as_str(), p.id.as_str(), p.title.as_str()))
        };
        assert_eq!(
            parent("tree-slice-a"),
            Some(("Spec", "ct_tree", "Delegation tree"))
        );
        assert_eq!(
            parent("tree-ledger"),
            Some(("Mason", "tree-mason", "Research the tree UI"))
        );
        assert_eq!(parent("tree-mason"), None);
        assert_eq!(parent("ct_tree"), None);
        assert_eq!(details.work.len(), 6, "a running row is listed once");
    }

    /// A parent on a later page arrives beside the page and is listed once,
    /// so the row it launched can sit under it.
    #[test]
    fn a_parent_off_the_page_is_listed_from_beside_it() {
        let (details, unreadable) = details(&reply(fixture!(
            "agent-details-v1/slice-with-parent-off-page.json"
        )))
        .unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let listed: Vec<(&str, &str)> = details
            .work
            .iter()
            .map(|w| (w.kind.as_str(), w.id.as_str()))
            .collect();
        assert_eq!(listed, [("Mason", "tree-slice-a"), ("Spec", "ct_tree")]);
    }

    #[test]
    fn forgetting_an_agent_drops_details_and_every_older_page() {
        let page = |sample| details(&reply(sample)).map_err(|reason| (reason, false));
        let mut all = AgentDetails::default();
        for agent in ["a", "b"] {
            assert!(all.ask(agent, 5).is_some());
            all.apply(
                agent.into(),
                page(fixture!("agent-details-v1/closed-asks-first.json")),
            );
            all.apply(agent.into(), Err(("refused".into(), false)));
            for kind in [None, Some("mason")] {
                all.begin_more(agent, kind);
                all.apply_more(
                    agent,
                    kind,
                    page(fixture!("agent-details-v1/slice-with-parent-off-page.json")),
                );
            }
            all.apply_more(agent, Some("mason"), Err(("work refused".into(), false)));
            all.begin_asks_more(agent);
            all.apply_asks_more(
                agent,
                page(fixture!("agent-details-v1/closed-asks-next.json")),
            );
            all.apply_asks_more(agent, Err(("asks refused".into(), false)));
        }
        let other_details = all.by_agent["b"].clone();
        let other_pages = [None, Some("mason")].map(|kind| all.older("b", kind).unwrap().clone());
        let other_asks = all.older_asks("b").unwrap().clone();
        assert!(other_pages.iter().all(|page| !page.rows.is_empty()));
        assert!(!other_asks.rows.is_empty());
        all.forget_agent("a");

        assert!(!all.by_agent.contains_key("a"));
        assert!(!all.failed.contains_key("a"));
        assert!(all.wants("a", 5));
        assert!(all.listed("a").is_empty());
        assert!(all.closed_asks("a").is_empty());
        for kind in [None, Some("mason")] {
            assert!(all.older("a", kind).is_none());
            assert!(all.more_request("a", kind).is_none());
        }
        assert!(all.older_asks("a").is_none());
        assert!(all.asks_more_request("a").is_none());
        assert_eq!(
            all.apply("a".into(), Err(("refused".into(), false))),
            Some(Duration::from_secs(30))
        );

        assert_eq!(all.by_agent["b"], other_details);
        assert_eq!(all.failed["b"], "refused");
        assert_eq!(all.failures["b"], 1);
        assert!(!all.wants("b", 5));
        for (kind, page) in [None, Some("mason")].into_iter().zip(&other_pages) {
            assert_eq!(all.older("b", kind), Some(page));
        }
        assert_eq!(all.older_asks("b"), Some(&other_asks));
    }

    /// A Fonso is listed before its program has a model, and its row in the
    /// fleet stays as it is when it gets one.
    #[test]
    fn a_new_fonsos_details_are_read_again_until_they_name_its_model() {
        let page = |model: bool| {
            let mut reply = serde_json::json!({ "work": [], "statusHistory": [] });
            if model {
                reply["runnerModule"] = "example-runner".into();
                reply["runnerHeadModel"] = serde_json::json!({
                    "provider": "example", "model": "example-model"
                });
            }
            let body = serde_json::json!({ "result": reply });
            details(&serde_json::to_vec(&body).unwrap()).map_err(|reason| (reason, false))
        };
        let mut all = AgentDetails::default();
        let mut read = |model: bool| {
            let (id, _) = all.ask("a", 5).expect("asked for again at the same change");
            assert!(all.current_read("a", id));
            let again = all.apply("a".into(), page(model));
            assert!(!all.wants("a", 5), "not before the pause");
            if again.is_some() {
                all.forget("a");
            }
            (
                again.map(|pause| pause.as_secs()),
                all.by_agent["a"].head.is_some(),
            )
        };
        assert_eq!(read(false), (Some(2), false));
        assert_eq!(read(false), (Some(4), false));
        assert_eq!(read(true), (None, true));

        // Nobody runs this one, so its details never name a model.
        let mut pauses = Vec::new();
        for _ in 0..MODEL_READS {
            all.ask("b", 5).expect("asked for again at the same change");
            let Some(pause) = all.apply("b".into(), page(false)) else {
                break;
            };
            pauses.push(pause.as_secs());
            all.forget("b");
        }
        assert_eq!(pauses, [2, 4, 8, 16, 32, 60, 60, 60]);
        assert!(!all.wants("b", 5));
        // Its next change reads it once, as before.
        all.ask("b", 6).unwrap();
        assert_eq!(all.apply("b".into(), page(false)), None);
        // Another chat may well have one.
        all.leave_chat("b", &("broca".into(), "old".into()), None);
        all.ask("b", 6).unwrap();
        assert_eq!(
            all.apply("b".into(), page(false)),
            Some(Duration::from_secs(2))
        );
    }

    /// Letting go of a list's older pages leaves its first page and reads on
    /// from there, keeps whose chats the workers in the rows were, and never
    /// happens while a page is on its way: that page would land right after
    /// the first one, with the rows between missing.
    #[test]
    fn activity_alone_reads_a_working_alfonso_again_only_after_a_pause() {
        let now = Instant::now();
        let at = |seconds| now + Duration::from_secs(seconds);
        let mut all = AgentDetails::default();
        assert!(all.may_read("a", 1, now), "the first read never waits");
        all.ask("a", 5).unwrap();
        all.read_at("a", 1, now);
        assert!(!all.may_read("a", 1, at(14)));
        assert!(all.may_read("a", 1, at(15)));
        // Its board or work changed: at once.
        assert!(all.may_read("a", 2, at(1)));
        // Another Alfonso has a pause of its own, and a read that may be
        // asked for again starts without one.
        assert!(all.may_read("b", 1, at(1)));
        all.forget("a");
        assert!(all.may_read("a", 1, at(1)));
    }

    #[test]
    fn a_model_wait_follows_the_latest_read_even_when_the_work_row_is_on_an_older_page() {
        const ID: &str = "wi_bg_c_queued";
        let decode = |raw: &str| {
            let sample: Value = serde_json::from_str(raw).unwrap();
            details(sample["reply"].to_string().as_bytes()).unwrap()
        };
        let mut first = decode(fixture!(
            "agent-details-waits-0115-pretag/waiting-launch.json"
        ));
        let at = first.0.work.iter().position(|row| row.id == ID).unwrap();
        let work = first.0.work.remove(at);
        let mut read = AgentDetails::default();
        read.apply("sample".into(), Ok(first));
        read.apply_more(
            "sample",
            None,
            Ok((
                Details {
                    work: vec![work],
                    ..Details::default()
                },
                Vec::new(),
            )),
        );
        let waiting = |read: &AgentDetails| {
            read.listed("sample")
                .into_iter()
                .find(|row| row.id == ID)
                .unwrap()
        };
        assert_eq!(
            waiting(&read).model_wait.as_deref(),
            Some("Waits for your decision about a pay-per-use key.")
        );

        let started = decode(fixture!(
            "agent-details-waits-0115-pretag/waiting-launch-started.json"
        ));
        read.apply("sample".into(), Ok(started));
        assert_eq!(waiting(&read).model_wait, None);
    }

    #[test]
    fn older_pages_let_go_leave_the_first_page_and_whose_chats_they_named() {
        let page = |ids: std::ops::Range<usize>, more: &str| {
            let work: Vec<_> = ids
                .clone()
                .map(|n| {
                    serde_json::json!({
                        "kind": "mason", "id": format!("m{n}"), "title": "A task",
                        "status": "settled",
                        "session": {
                            "runner": "broca", "harness": "broca",
                            "session": format!("ses_{n}")
                        }
                    })
                })
                .collect();
            let asks: Vec<_> = ids
                .map(|n| {
                    serde_json::json!({
                        "askId": format!("a{n}"), "question": "Which one?",
                        "outcome": "answered", "answer": "This one", "closedAtMs": 1000 - n
                    })
                })
                .collect();
            let body = serde_json::json!({"result": {
                "work": work, "closedAsks": asks, "statusHistory": [],
                "workCursor": more, "asksCursor": more,
            }});
            details(body.to_string().as_bytes()).map_err(|reason| (reason, false))
        };
        let mut all = AgentDetails::default();
        all.apply("a".into(), page(0..3, "first"));
        assert_eq!(all.older_lists().count(), 0);
        all.begin_more("a", None);
        all.begin_asks_more("a");
        for list in [List::Work, List::ClosedAsks] {
            assert!(!all.let_go_older("a", list), "a page is on its way");
        }
        // One row both pages hold is listed once.
        all.apply_more("a", None, page(2..6, "second"));
        all.apply_asks_more("a", page(2..6, "second"));
        assert_eq!((all.listed("a").len(), all.closed_asks("a").len()), (6, 6));
        let lists: HashSet<_> = all.older_lists().collect();
        assert_eq!(lists, [("a", List::Work), ("a", List::ClosedAsks)].into());

        assert!(all.let_go_older("a", List::Work));
        assert_eq!((all.listed("a").len(), all.closed_asks("a").len()), (3, 6));
        assert!(all.let_go_older("a", List::ClosedAsks));
        assert_eq!(all.closed_asks("a").len(), 3);
        assert!(!all.let_go_older("a", List::ClosedAsks), "nothing is left");
        assert_eq!(all.more_request("a", None).unwrap()["workCursor"], "first");
        assert_eq!(all.asks_more_request("a").unwrap()["asksCursor"], "first");
        let mut chats: Vec<_> = all.workers_let_go("a").map(|key| key.1.as_str()).collect();
        chats.sort_unstable();
        assert_eq!(chats, ["ses_3", "ses_4", "ses_5"]);

        // Rows a newer first page pushes off are gone with the rest.
        all.apply("a".into(), page(7..9, "newer"));
        assert_eq!(all.listed("a").len(), 2);
        all.forget_agent("a");
        assert_eq!(all.workers_let_go("a").count(), 0);
    }

    /// A page of older work goes on from the first page's cursor, adds only
    /// rows not already held, and the next page goes on from its own cursor.
    /// One kind reads its own pages from its newest, since Prefrontal binds a
    /// cursor to its filter. A failed page isn't asked for again until it is
    /// let go, and rows that sort past a new first page stay listed.
    #[test]
    fn older_work_reads_a_page_at_a_time_from_each_filters_own_cursor() {
        let first = |rows: serde_json::Value| -> Result<Read, (String, bool)> {
            // As Prefrontal sends it, inside its success body.
            let body = serde_json::to_vec(&serde_json::json!({ "result": {
                "work": rows, "closedAsks": [], "statusHistory": [],
                "workCursor": "after-first",
            }}))
            .unwrap();
            details(&body).map_err(|reason| (reason, false))
        };
        let row = |id: &str| serde_json::json!({ "kind": "mason", "id": id, "title": id, "status": "settled" });
        let mut all = AgentDetails::default();
        assert_eq!(
            all.more_request("a", None),
            None,
            "nothing before the first page"
        );
        all.apply("a".into(), first(serde_json::json!([row("m3"), row("m2")])));

        let asked = all.more_request("a", None).expect("a page after the first");
        assert_eq!(
            asked,
            serde_json::json!({ "agentId": "a", "limit": MORE_PAGE, "workCursor": "after-first" })
        );
        all.begin_more("a", None);
        assert_eq!(all.more_request("a", None), None, "one page at a time");
        // Prefrontal's own later page: its slice and, beside it, its campaign.
        let page = details(&reply(fixture!(
            "agent-details-v1/slice-with-parent-off-page.json"
        )))
        .map_err(|reason| (reason, false));
        let next = page.as_ref().unwrap().0.more.clone().expect("a cursor on");
        assert_eq!(all.apply_more("a", None, page), None);
        let ids: Vec<String> = all.listed("a").into_iter().map(|w| w.id).collect();
        assert_eq!(ids, ["m3", "m2", "tree-slice-a", "ct_tree"]);
        assert_eq!(
            all.more_request("a", None).unwrap()["workCursor"],
            serde_json::json!(next)
        );

        // One kind starts at its newest, with its own filter.
        assert_eq!(
            all.more_request("a", Some("sidekick")),
            Some(serde_json::json!({ "agentId": "a", "limit": MORE_PAGE, "kinds": ["sidekick"] }))
        );
        all.begin_more("a", Some("sidekick"));
        assert!(
            !all.older("a", Some("sidekick"))
                .unwrap()
                .first_page_answered()
        );
        let wait = all.apply_more(
            "a",
            Some("sidekick"),
            Err(("Agent Coordination didn't answer in time.".into(), true)),
        );
        assert!(wait.is_some());
        assert!(
            !all.older("a", Some("sidekick"))
                .unwrap()
                .first_page_answered()
        );
        assert_eq!(
            all.more_request("a", Some("sidekick")),
            None,
            "a failed page waits"
        );
        all.retry_more("a", Some("sidekick"));
        assert!(all.more_request("a", Some("sidekick")).is_some());
        all.begin_more("a", Some("sidekick"));
        assert_eq!(
            all.apply_more("a", Some("sidekick"), first(serde_json::json!([]))),
            None
        );
        assert!(
            all.older("a", Some("sidekick"))
                .unwrap()
                .first_page_answered()
        );
        all.begin_more("a", Some("sidekick"));
        assert!(
            all.older("a", Some("sidekick"))
                .unwrap()
                .first_page_answered()
        );

        // A newer first page pushes m2 past it: it stays, ahead of the
        // older page already read.
        all.apply("a".into(), first(serde_json::json!([row("m4"), row("m3")])));
        let ids: Vec<String> = all.listed("a").into_iter().map(|w| w.id).collect();
        assert_eq!(ids, ["m4", "m3", "m2", "tree-slice-a", "ct_tree"]);
    }

    /// Closed asks come from Prefrontal's own two pages: the first page's, then
    /// the next from its `asksCursor`, each read once, newest closed first.
    #[test]
    fn closed_asks_read_a_page_at_a_time_from_the_asks_cursor() {
        let page = |name: &str| details(&reply(name)).map_err(|reason| (reason, false));
        let mut all = AgentDetails::default();
        assert_eq!(
            all.asks_more_request("a"),
            None,
            "nothing before the first page"
        );
        let first = page(fixture!("agent-details-v1/closed-asks-first.json"));
        let cursor = first
            .as_ref()
            .unwrap()
            .0
            .asks_more
            .clone()
            .expect("a cursor");
        all.apply("a".into(), first);
        let held = all.closed_asks("a");
        assert_eq!(
            held[0],
            ClosedAsk {
                id: "ask_text".into(),
                question: "Which design?".into(),
                outcome: "answered".into(),
                answer: Some("Use the smaller design".into()),
                closed_at: 600,
                ..ClosedAsk::default()
            }
        );
        // Prefrontal's own request for the next page, as its sample sends it.
        let sample: Value =
            serde_json::from_str(fixture!("agent-details-v1/closed-asks-next.json")).unwrap();
        let mut asked = sample["request"]["params"].clone();
        asked["agentId"] = serde_json::json!("a");
        asked["limit"] = serde_json::json!(ASKS_PAGE);
        assert_eq!(asked["asksCursor"], serde_json::json!(cursor));
        assert_eq!(all.asks_more_request("a"), Some(asked));
        all.begin_asks_more("a");
        assert_eq!(all.asks_more_request("a"), None, "one page at a time");
        let next = page(fixture!("agent-details-v1/closed-asks-next.json"));
        assert_eq!(all.apply_asks_more("a", next), None);
        let ids: Vec<String> = all.closed_asks("a").into_iter().map(|a| a.id).collect();
        assert_eq!(
            ids,
            ["ask_text", "ask_answered", "ask_dismissed", "ask_expired"]
        );
        let expired = all.closed_asks("a").pop().unwrap();
        assert_eq!(
            (expired.outcome.as_str(), expired.answer),
            ("expired", None)
        );
        assert_eq!(
            all.asks_more_request("a"),
            None,
            "Prefrontal sent no cursor on"
        );

        // A failed page waits, then may be asked for again.
        let mut failing = AgentDetails::default();
        failing.apply(
            "a".into(),
            page(fixture!("agent-details-v1/closed-asks-first.json")),
        );
        failing.begin_asks_more("a");
        let wait = failing.apply_asks_more(
            "a",
            Err(("Agent Coordination isn’t running.".into(), false)),
        );
        assert!(wait.is_some());
        assert_eq!(failing.asks_more_request("a"), None, "a failed page waits");
        failing.retry_asks_more("a");
        assert!(failing.asks_more_request("a").is_some());
    }

    /// An ask closing pushes the oldest of the first page past it; it stays
    /// listed in its place, ahead of the older page already read.
    #[test]
    fn a_closed_ask_pushed_off_the_first_page_stays_listed() {
        let first = |rows: Value| -> Result<Read, (String, bool)> {
            let body = serde_json::to_vec(&serde_json::json!({ "result": {
                "work": [], "closedAsks": rows, "statusHistory": [],
                "asksCursor": "after-first",
            }}))
            .unwrap();
            details(&body).map_err(|reason| (reason, false))
        };
        let row = |id: &str, at: i64| serde_json::json!({ "askId": id, "question": id, "outcome": "dismissed", "closedAtMs": at });
        let mut all = AgentDetails::default();
        all.apply(
            "a".into(),
            first(serde_json::json!([row("q3", 30), row("q2", 20)])),
        );
        all.begin_asks_more("a");
        let older = first(serde_json::json!([row("q1", 10)])).map(|(mut page, lines)| {
            page.asks_more = None;
            (page, lines)
        });
        all.apply_asks_more("a", older);
        all.apply(
            "a".into(),
            first(serde_json::json!([row("q4", 40), row("q3", 30)])),
        );
        let ids: Vec<String> = all.closed_asks("a").into_iter().map(|a| a.id).collect();
        assert_eq!(ids, ["q4", "q3", "q2", "q1"]);
    }

    /// A closed ask missing what every row has is left out and logged; the
    /// rest show.
    #[test]
    fn an_unreadable_closed_ask_hides_only_itself() {
        let body = serde_json::to_vec(&serde_json::json!({ "result": {
            "work": [], "statusHistory": [],
            "closedAsks": [
                { "askId": "q1", "outcome": "answered", "closedAtMs": 1 },
                { "askId": "q2", "question": "Ship it?", "outcome": "answered", "closedAtMs": 2 },
            ],
        }}))
        .unwrap();
        let (read, unreadable) = details(&body).unwrap();
        assert_eq!(read.closed_asks.len(), 1);
        assert_eq!(read.closed_asks[0].id, "q2");
        assert_eq!(unreadable.len(), 1);
    }

    #[test]
    fn work_lists_every_session_it_ran_in_with_its_broca_runs() {
        let (details, unreadable) =
            details(&reply(fixture!("agent-details-v1/broca-work.json"))).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let work = |title: &str| details.work.iter().find(|w| w.title == title).unwrap();
        // A retried mason ran in two sessions, each with its own runs.
        let mason = work("Fix retry handling");
        let sessions: Vec<&str> = mason
            .executions
            .iter()
            .map(|e| e.session.as_str())
            .collect();
        assert_eq!(
            sessions,
            ["alfonso:bg_broca_first", "alfonso:session-bg_broca"]
        );
        assert_eq!(
            mason.executions[1].run_ids,
            [
                "run-sid-current-1",
                "run-sid-current-2",
                "run-sid-current-3"
            ]
        );
        // A sidekick's session has no run ids; it is found by its session.
        let sidekick = work("Find the design constraints for the agent page.");
        assert_eq!(sidekick.executions[0].session, "alfonso:sidekick-lead");
        assert!(sidekick.executions[0].run_ids.is_empty());
    }

    /// Work its owner paused comes after what runs and before the page, once
    /// though Prefrontal also has it on the page, reads as paused with when and
    /// why, and keeps its session, so its transcript still opens.
    #[test]
    fn paused_work_comes_after_what_runs_and_says_when_and_why() {
        let (details, unreadable) =
            details(&reply(fixture!("agent-details-v1/paused-work.json"))).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let states: Vec<&str> = details.work.iter().map(|w| w.state.as_str()).collect();
        let first_paused = states.iter().position(|s| *s == "paused").unwrap();
        assert!(
            states[..first_paused].iter().all(|s| *s == "running")
                && states[first_paused + 1..].iter().all(|s| *s != "running"),
            "{states:?}"
        );
        assert_eq!(states.iter().filter(|s| **s == "paused").count(), 1);
        let paused = &details.work[first_paused];
        assert_eq!(paused.id, "wi_bg_broca");
        assert_eq!(
            paused.paused,
            Some(Paused {
                at: 700,
                reason: Some("Review the routing switch before continuing".into()),
            })
        );
        assert!(paused.session.is_some());
        assert!(
            details
                .work
                .iter()
                .all(|w| (w.state == "paused") == w.paused.is_some()),
            "only paused work names a pause"
        );
    }

    #[test]
    fn paused_fonso_object_does_not_hide_agent_details() {
        let body = reply(fixture!("agent-details-v1/paused-work.json"));
        let mut reply: Value = crate::wire::decode(&body).unwrap();
        reply.as_object_mut().unwrap().remove("paused");
        let mut wrapped = serde_json::json!({"result": reply});
        let (expected, _) = details(&serde_json::to_vec(&wrapped).unwrap()).unwrap();
        assert!(!expected.work.is_empty());

        wrapped["result"]["paused"] =
            serde_json::json!({"reason": "account_limit", "since_ms": 700});
        let (actual, unreadable) = details(&serde_json::to_vec(&wrapped).unwrap()).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(actual, expected);
    }

    #[test]
    fn executing_work_comes_first_and_shows_as_running() {
        let (details, unreadable) =
            details(&reply(fixture!("agent-details-v1/running-work.json"))).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let running: Vec<&str> = details
            .work
            .iter()
            .take_while(|w| w.state == "running")
            .map(|w| w.title.as_str())
            .collect();
        // The four rows Prefrontal lists as running, including a spec campaign
        // whose own status is "dispatch".
        assert_eq!(
            running,
            [
                "Find every caller of the store module.",
                "Rename the retry helper",
                "Port the cursor tests",
                "Split the store into smaller modules.",
            ]
        );
        // Each row once, though running rows are also on the work page.
        let mut titles: Vec<&str> = details.work.iter().map(|w| w.title.as_str()).collect();
        let all = titles.len();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), all);
        // A queued launch is not running and has no time yet.
        let queued = details
            .work
            .iter()
            .find(|w| w.title == "Split the store module")
            .unwrap();
        assert_eq!((queued.state.as_str(), queued.at), ("pending", None));
    }

    #[test]
    fn consults_and_campaigns_carry_the_id_their_run_is_charted_by() {
        let (details, _) = details(&reply(fixture!("agent-details-v1/running-work.json"))).unwrap();
        let runs: Vec<(&str, Option<&str>)> = details
            .work
            .iter()
            .map(|w| (w.kind.as_str(), w.run.as_deref()))
            .collect();
        assert!(runs.contains(&("Spec", Some("ct_c_spec"))), "{runs:?}");
        assert!(
            runs.iter()
                .filter(|(kind, _)| *kind == "Mason" || *kind == "Sidekick")
                .all(|(_, run)| run.is_none())
        );
    }

    #[test]
    fn masons_and_sidekicks_carry_the_session_they_ran_in() {
        let (details, _) =
            details(&reply(fixture!("agent-details-v1/timeline-first.json"))).unwrap();
        let sessions: Vec<(&str, Option<(&str, &str)>)> = details
            .work
            .iter()
            .map(|w| {
                (
                    w.kind.as_str(),
                    w.session
                        .as_ref()
                        .map(|s| (s.runner.as_str(), s.session.as_str())),
                )
            })
            .collect();
        assert!(
            sessions.contains(&("Mason", Some(("broca", "alfonso:session-bg_broca")))),
            "{sessions:?}"
        );
        assert!(
            sessions.contains(&("Sidekick", Some(("broca", "alfonso:sidekick-lead")))),
            "{sessions:?}"
        );
    }

    #[test]
    fn the_timeline_says_each_board_change_in_words() {
        let (details, unreadable) =
            details(&reply(fixture!("agent-details-v1/timeline-first.json"))).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let words: Vec<&str> = details.timeline.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(
            words,
            [
                "Starting the next release",
                "Lane opened: Next release",
                "Lane retired: App delivery",
                "Reopened: Ship the app",
                "Removed: Review the app",
                "Waiting on something outside: Review the app",
                "Waiting on something outside: Review the app",
                "Done: Ship the app",
                "Added: Review the app",
                "Lane opened: App delivery",
            ]
        );
        assert_eq!(details.timeline[0].kind, "status");
    }

    #[test]
    fn unknown_kinds_are_skipped_and_a_bad_row_hides_only_itself() {
        let body = serde_json::to_vec(&serde_json::json!({ "result": {
            "running": [],
            "work": [
                { "id": "a", "kind": "mason", "title": "Kept", "status": "done", "endedAtMs": 5 },
                { "id": "b", "kind": "mason", "status": "done" },
                { "id": "c", "kind": "survey", "title": "A new kind", "status": "running" },
            ],
            "timeline": { "events": [
                { "id": "1", "kind": "status", "atMs": 3, "text": "Kept" },
                { "id": "2", "kind": "vote", "atMs": 2 },
                { "id": "3", "kind": "item", "change": "renamed", "atMs": 1, "itemText": "x" },
                { "id": "4", "kind": "status", "text": "No time" },
            ]},
        }}))
        .unwrap();
        let (details, unreadable) = details(&body).unwrap();
        let work: Vec<(&str, &str)> = details
            .work
            .iter()
            .map(|w| (w.kind.as_str(), w.title.as_str()))
            .collect();
        // A kind the app does not name keeps Prefrontal's word for it.
        assert_eq!(work, [("Mason", "Kept"), ("survey", "A new kind")]);
        assert_eq!(
            details
                .timeline
                .iter()
                .map(|e| e.text.as_str())
                .collect::<Vec<_>>(),
            ["Kept"]
        );
        assert_eq!(unreadable.len(), 2, "{unreadable:?}");
    }

    #[test]
    fn a_wait_reads_in_the_boards_words() {
        let blocked = |at: i64, on: &str| {
            serde_json::json!({ "id": at.to_string(), "kind": "item", "change": "state",
                "atMs": at, "itemText": "Ship it", "from": "active", "to": "blocked",
                "wait": { "on": on } })
        };
        let body = serde_json::to_vec(&serde_json::json!({ "result": {
            "running": [],
            "work": [],
            "timeline": { "events": [
                blocked(4, "user"), blocked(3, "Alma"), blocked(2, "ci"), blocked(1, "external"),
            ]},
        }}))
        .unwrap();
        let (details, _) = details(&body).unwrap();
        let words: Vec<&str> = details.timeline.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(
            words,
            [
                "Waiting on you: Ship it",
                "Waiting on Alma: Ship it",
                "Waiting on CI: Ship it",
                "Waiting on something outside: Ship it",
            ]
        );
    }
}
