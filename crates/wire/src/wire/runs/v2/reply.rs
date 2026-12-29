//! The replies of the Runs reads, typed. See the module above for what a
//! reply that can be partly read keeps.

use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Map, Value};

use super::request::ScopedCursor;
use super::{
    DetailCursor, ExecutionKey, Failure, ListCursor, Query, Range, RunnerKind, ScopedDetailRequest,
    ScopedFailure, ScopedListRequest,
};
use crate::wire::analytics::computers::{Computers, Coverage, CoverageError, scoped_result};
use crate::wire::analytics::report::{Deduced, ListValue, Tokens};
use crate::wire::runs::Item;
use crate::wire::runs::references::{self, Reference, StoredChat};

/// An amount of one currency in signed integer nanos, as recorded.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Money {
    pub currency: String,
    pub nanos: i64,
}

/// An execution's figures over the list's range, or over all its time.
/// Every member is the service's; none is a sum the app made.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Figures {
    pub calls: u64,
    /// Paid plan extras before adjustments, already counted. Older reports omit them.
    #[serde(default, deserialize_with = "crate::wire::paid_extras::subset")]
    pub paid_extras: Option<crate::wire::paid_extras::PaidExtras>,
    /// A role with no exact whole-token count is absent, not zero.
    pub tokens: Tokens,
    /// Recorded charges by currency, in the service's order. Empty means no
    /// charge was recorded, which is not a cost of zero.
    pub cost: Vec<Money>,
    /// Published API value; never a price.
    pub list_value: ListValue,
    /// Recorded spend plus this execution's share of plan fees, or `None`
    /// when the service has none to give.
    pub deduced: Option<Deduced>,
    /// The execution's share of plan fees. `None` is no evidence that a call
    /// was paid for or covered.
    pub fee_share: Option<Money>,
    pub covered_by_plan_calls: u64,
}

/// One provider and model's part of an execution.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ModelFigures {
    pub provider: Option<String>,
    pub model: Option<String>,
    /// Absent from a detail read without a range.
    pub range: Option<Figures>,
    pub whole: Figures,
}

/// The six names the publisher recorded for an execution. A missing one
/// means none was resolved, not that it had none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Attribution {
    pub alfonso: Option<String>,
    pub parent_alfonso: Option<String>,
    pub task: Option<String>,
    pub workload: Option<String>,
    pub project_id: Option<String>,
    /// A workspace id.
    pub workspace: Option<String>,
}

/// An execution's state as the service names it. A word this app doesn't
/// know, or none at all, reads as `Unknown`, never as running or completed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Running,
    #[default]
    Unknown,
    Succeeded,
    Failed,
    Stopped,
    /// Ended, without saying how.
    CompletedUnclassified,
}

impl<'de> Deserialize<'de> for Status {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "running" => Status::Running,
            "succeeded" => Status::Succeeded,
            "failed" => Status::Failed,
            "stopped" => Status::Stopped,
            "completed_unclassified" => Status::CompletedUnclassified,
            _ => Status::Unknown,
        })
    }
}

/// What the start time rests on. A word this app doesn't know, or none at
/// all, reads as `Unknown`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StartSource {
    /// The job's own start.
    Job,
    /// The runner's start of the run.
    Runner,
    /// The first call: the run's real start isn't known.
    FirstCall,
    #[default]
    Unknown,
}

impl<'de> Deserialize<'de> for StartSource {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "job" => StartSource::Job,
            "runner" => StartSource::Runner,
            "first_call" => StartSource::FirstCall,
            _ => StartSource::Unknown,
        })
    }
}

/// One runner the execution used, in the service's order.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Runner {
    /// `None` when the service names a runner this app doesn't know.
    #[serde(default, deserialize_with = "known")]
    pub runner: Option<RunnerKind>,
    /// The program that hosted it, when given.
    pub harness: Option<String>,
}

/// Where an execution's conversation can be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transcript {
    /// One place per run, in the service's order: a standalone run has one,
    /// a job one for each of its runs, and possibly none.
    Runs(Vec<Locator>),
    /// The job has made no runs yet.
    NoRuns,
    /// Another reason the service gives. The code is kept for the log only.
    Unavailable(String),
}

impl<'de> Deserialize<'de> for Transcript {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Runs { runs: Vec<Locator> },
            Unavailable { unavailable: String },
            One(Locator),
        }
        let transcript = match Wire::deserialize(d)? {
            Wire::Runs { runs } => Transcript::Runs(runs),
            Wire::Unavailable { unavailable } if unavailable == "no_runs" => Transcript::NoRuns,
            Wire::Unavailable { unavailable } => Transcript::Unavailable(unavailable),
            Wire::One(locator) => Transcript::Runs(vec![locator]),
        };
        // A failed Thalamus turn can have its own stored chat without a
        // billed run. A billing session reference alone is not a chat.
        if let Transcript::Runs(runs) = &transcript
            && runs.iter().any(|run| {
                run.run_id.is_none()
                    && !(run.runner == Some(RunnerKind::Thalamus)
                        && matches!(run.chat, Reference::Given(_)))
            })
        {
            return Err(serde::de::Error::custom("no run id or stored turn"));
        }
        Ok(transcript)
    }
}

/// One run's place in its runner's own session. Model Runner's is its
/// session; Thalamus's is the hosting program and that program's session.
/// A Thalamus turn can end before any billed call, leaving a chat and
/// opening message but no run id. The execution's turn id is not a run id.
///
/// Newer replies also name the chat the run's messages are stored in and
/// the run's opening entry and first reply there. Older ones leave them
/// out; each is read on its own ([`Reference`]).
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Locator {
    /// `None` when the service names a runner this app doesn't know.
    #[serde(default, deserialize_with = "known")]
    pub runner: Option<RunnerKind>,
    #[serde(default, deserialize_with = "present_run_id")]
    pub run_id: Option<String>,
    /// Model Runner's session.
    pub session: Option<String>,
    /// Thalamus's hosting program, which older replies leave out.
    pub host_harness: Option<String>,
    /// The hosting program's own session.
    pub host_session: Option<String>,
    /// The chat the run's messages are stored in.
    #[serde(default, deserialize_with = "references::chat")]
    pub chat: Reference<StoredChat>,
    /// The entry the run opened with in that chat, which can be the prompt
    /// rather than a reply.
    #[serde(default, deserialize_with = "references::start_mid")]
    pub start_mid: Reference<String>,
    /// The first reply the run's model wrote in that chat.
    #[serde(default, deserialize_with = "references::first_reply_mid")]
    pub first_reply_mid: Reference<String>,
}

fn present_run_id<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let id = String::deserialize(d)?;
    if id.trim().is_empty() {
        return Err(serde::de::Error::custom("empty run id"));
    }
    Ok(Some(id))
}

/// One execution: a row of the list, or the subject of a detail.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Execution {
    pub key: ExecutionKey,
    /// Keys this execution took over, which leave the list. One this app
    /// can't read is left out: it can't be one the app holds.
    #[serde(default, deserialize_with = "usable_keys")]
    pub replaces: Vec<ExecutionKey>,
    /// The time the service sorts by, fixed when it first saw the
    /// execution, so a corrected start doesn't move the row.
    pub sort_start_ms: i64,
    pub started_at_ms: Option<i64>,
    pub ended_at_ms: Option<i64>,
    #[serde(default)]
    pub start_source: StartSource,
    #[serde(default)]
    pub status: Status,
    /// How the execution ended, as further detail; the status above is
    /// what it is shown as.
    pub terminal: Option<String>,
    pub title: Option<String>,
    #[serde(flatten)]
    pub attribution: Attribution,
    /// True when the execution has made no calls at all, which is not a
    /// recorded cost of zero.
    #[serde(default)]
    pub no_calls: bool,
    pub runners: Vec<Runner>,
    /// `None` when the service gives no place, or one this app can't read.
    #[serde(default, deserialize_with = "known")]
    pub transcript: Option<Transcript>,
    pub models: Vec<ModelFigures>,
    /// The calls inside the requested range. `None` when the read asked for
    /// no range, or the service gave none.
    pub range: Option<Figures>,
    /// Every call of the execution.
    pub whole: Figures,
}

/// A key that left the list because another execution took it over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Retirement {
    pub key: ExecutionKey,
    /// `None` when the replacement's key is one this app can't read, so it
    /// can never be asked for; the retirement still stands.
    pub replaced_by: Option<ExecutionKey>,
}

/// Figures of calls that belong to no execution.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GroupFigures {
    pub calls: u64,
    /// Paid plan extras before adjustments, already counted. Older reports omit them.
    #[serde(default, deserialize_with = "crate::wire::paid_extras::subset")]
    pub paid_extras: Option<crate::wire::paid_extras::PaidExtras>,
    pub tokens: Tokens,
    pub cost: Vec<Money>,
    pub list_value: ListValue,
    pub deduced: Option<Deduced>,
}

/// Why calls were made outside any execution the service knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarlierReason {
    /// Calls that were not part of a run.
    NotARun,
    /// Calls from before run tracking was recorded.
    RecordedBeforeRunData,
    /// A reason this app doesn't know.
    Other,
}

impl<'de> Deserialize<'de> for EarlierReason {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "not_a_run" => EarlierReason::NotARun,
            "recorded_before_run_data" => EarlierReason::RecordedBeforeRunData,
            _ => EarlierReason::Other,
        })
    }
}

/// Calls in the range with no run data, for one reason.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct EarlierCalls {
    pub reason: EarlierReason,
    #[serde(flatten)]
    pub figures: GroupFigures,
}

/// Calls no runner held, made by one program.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct UnmanagedCalls {
    /// The program, such as `codex`; `None` when not given.
    pub harness: Option<String>,
    #[serde(flatten)]
    pub figures: GroupFigures,
}

/// How many calls have a complete list-price valuation. This is not a
/// count of the charges included in the USD-only deduced amount.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct DeducedCoverage {
    pub calls: u64,
    pub valued_calls: u64,
}

/// The whole query's figures, the same on every page: the service's own,
/// never a sum of pages or rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Totals {
    pub executions: u64,
    /// A subset of the recorded charges, not another charge to add to them.
    pub paid_extras: Option<crate::wire::paid_extras::PaidExtras>,
    pub running: u64,
    /// Executions whose status is unknown.
    pub unknown: u64,
    pub pending_measurements: u64,
    pub unpriced_measurements: u64,
    pub covered_by_plan_calls: u64,
    pub cost: Vec<Money>,
    pub deduced: Option<Deduced>,
    /// `None` when missing or unreadable, which never counts as complete.
    pub deduced_coverage: Option<DeducedCoverage>,
    /// `None` when the service gave no such group, which is not an empty
    /// one.
    pub earlier_calls: Option<Vec<EarlierCalls>>,
    /// Only given when unmanaged usage was asked for.
    pub unmanaged: Option<Vec<UnmanagedCalls>>,
    /// Plan fees spread over no call. Missing and null are both `None`.
    pub unspread_fees: Option<Money>,
    /// Group entries left out because this app can't read them: the groups
    /// are incomplete when it isn't zero.
    pub skipped: usize,
}

/// One page of the list, in the service's order.
#[derive(Clone, Debug, PartialEq)]
pub struct ListPage {
    pub revision: u64,
    pub rows: Vec<Execution>,
    pub retired: Vec<Retirement>,
    /// The next page, for the same query; `None` on the last page.
    pub next: Option<ListCursor>,
    pub totals: Totals,
    /// Rows and retirements left out because this app can't read them: the
    /// page is incomplete when it isn't zero.
    pub skipped: usize,
}

/// A checked list page in the requested computer scope, in the service's order.
/// Its cursor stays inside the listing so it cannot be used with another scope.
#[derive(Clone, Debug, PartialEq)]
pub struct ScopedListPage {
    pub(super) revision: u64,
    pub(super) rows: Vec<Execution>,
    pub(super) retired: Vec<Retirement>,
    pub(super) next: Option<ScopedCursor<ListCursor>>,
    pub(super) totals: Totals,
    pub(super) skipped: usize,
    pub(super) computers: Computers,
    pub(super) coverage: Option<Coverage<()>>,
}

/// The current state of the keys a rows read named.
#[derive(Clone, Debug, PartialEq)]
pub struct RowsReply {
    pub revision: u64,
    pub rows: Vec<Execution>,
    pub retired: Vec<Retirement>,
    /// Keys that no longer match the query, or that the service doesn't
    /// know.
    pub left: Vec<ExecutionKey>,
    pub totals: Totals,
    /// Rows, retirements and departures left out because this app can't
    /// read them: the reply is incomplete when it isn't zero.
    pub skipped: usize,
}

/// One execution in full, with a page of its items, oldest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub row: Execution,
    /// The items keep the shape of the first Runs reads.
    pub items: Vec<Item>,
    /// The next page of items, for the same key and range.
    pub next: Option<DetailCursor>,
    /// Items left out because this app can't read them.
    pub skipped: usize,
    /// There was another page, but a refresh or a repeated cursor ended
    /// this walk early. Keeping its items does not complete the walk.
    pub(super) cursor_discarded: bool,
}

/// A checked detail page whose continuation keeps the requested computer scope.
#[derive(Clone, Debug, PartialEq)]
pub struct ScopedDetail {
    pub(super) detail: Detail,
    pub(super) request: ScopedDetailRequest,
    pub(super) coverage: Option<Coverage<()>>,
}

/* ---------------------------------------------------------------- decode */

/// Reads a member that may be missing, null, or a value this app can't
/// read: each of those is `None`, and none of them makes its row
/// unreadable.
fn known<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Option<T>, D::Error> {
    let value = Option::<Value>::deserialize(d)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

fn usable_keys<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<ExecutionKey>, D::Error> {
    let values = Vec::<Value>::deserialize(d)?;
    Ok(values
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect())
}

/// Reads each entry on its own; one it can't read is counted, not kept.
fn each<T: DeserializeOwned>(values: Vec<Value>, skipped: &mut usize) -> Vec<T> {
    values
        .into_iter()
        .filter_map(|value| match serde_json::from_value(value) {
            Ok(entry) => Some(entry),
            Err(_) => {
                *skipped += 1;
                None
            }
        })
        .collect()
}

/// The reply inside the success body, which must say `v: 2`: a reply
/// without it is the older read's, and its rows mean something else.
fn reply(body: &[u8], what: &str) -> Result<Map<String, Value>, Failure> {
    let reply: Map<String, Value> = crate::wire::decode(body)
        .map_err(|_| Failure::Unreadable(format!("{what} this app can't read")))?;
    version_two(reply, what)
}

/// A duplicate computer or inclusion flag could make an incomplete report
/// look complete. Check the original bytes before consuming the result map.
fn scoped_reply(body: &[u8], what: &str) -> Result<Map<String, Value>, Failure> {
    let Ok(Value::Object(reply)) = scoped_result(body) else {
        return Err(Failure::Unreadable(format!("{what} this app can't read")));
    };
    version_two(reply, what)
}

fn version_two(reply: Map<String, Value>, what: &str) -> Result<Map<String, Value>, Failure> {
    if reply.get("v").and_then(Value::as_u64) != Some(2) {
        return Err(Failure::Unreadable(format!("{what} that isn't version 2")));
    }
    Ok(reply)
}

/// A member every reply of this read has. Messages name the member, never
/// its contents.
fn member<T: DeserializeOwned>(
    reply: &mut Map<String, Value>,
    name: &str,
    what: &str,
) -> Result<T, Failure> {
    let value = reply.remove(name).unwrap_or(Value::Null);
    serde_json::from_value(value)
        .map_err(|_| Failure::Unreadable(format!("{what} whose {name} this app can't read")))
}

/// A page cursor: absent on the last page. An empty one can't be sent back,
/// so the reply can't be paged and is not read.
fn cursor(reply: &mut Map<String, Value>, what: &str) -> Result<Option<String>, Failure> {
    match member::<Option<String>>(reply, "next", what)? {
        Some(token) if token.is_empty() => Err(Failure::Unreadable(format!(
            "{what} with an empty page cursor"
        ))),
        token => Ok(token),
    }
}

fn retirements(values: Vec<Value>, skipped: &mut usize) -> Vec<Retirement> {
    #[derive(Deserialize)]
    struct Wire {
        key: ExecutionKey,
        replaced_by: Value,
    }
    each::<Wire>(values, skipped)
        .into_iter()
        .map(|wire| Retirement {
            key: wire.key,
            replaced_by: serde_json::from_value(wire.replaced_by)
                .map_err(|_| *skipped += 1)
                .ok(),
        })
        .collect()
}

fn totals(value: Value, what: &str) -> Result<Totals, Failure> {
    #[derive(Deserialize)]
    struct Wire {
        executions: u64,
        // Absent on older services and on totals without paid extras.
        #[serde(default, deserialize_with = "crate::wire::paid_extras::subset")]
        paid_extras: Option<crate::wire::paid_extras::PaidExtras>,
        running: u64,
        unknown: u64,
        pending_measurements: u64,
        unpriced_measurements: u64,
        covered_by_plan_calls: u64,
        cost: Vec<Money>,
        deduced: Option<Deduced>,
        #[serde(default, deserialize_with = "known")]
        deduced_coverage: Option<DeducedCoverage>,
        earlier_calls: Option<Vec<Value>>,
        unmanaged: Option<Vec<Value>>,
        unspread_fees: Option<Money>,
    }
    let wire: Wire = serde_json::from_value(value)
        .map_err(|_| Failure::Unreadable(format!("{what} whose totals this app can't read")))?;
    let mut skipped = 0;
    Ok(Totals {
        executions: wire.executions,
        paid_extras: wire.paid_extras,
        running: wire.running,
        unknown: wire.unknown,
        pending_measurements: wire.pending_measurements,
        unpriced_measurements: wire.unpriced_measurements,
        covered_by_plan_calls: wire.covered_by_plan_calls,
        cost: wire.cost,
        deduced: wire.deduced,
        // More valued calls than calls is not a coverage this app can show.
        deduced_coverage: wire
            .deduced_coverage
            .filter(|coverage| coverage.valued_calls <= coverage.calls),
        earlier_calls: wire.earlier_calls.map(|values| each(values, &mut skipped)),
        unmanaged: wire.unmanaged.map(|values| each(values, &mut skipped)),
        unspread_fees: wire.unspread_fees,
        skipped,
    })
}

impl ListPage {
    /// Reads a `usage.runs.list` success for `query`, the query it was
    /// asked with, which its next-page cursor keeps.
    pub fn decode(body: &[u8], query: &Query) -> Result<Self, Failure> {
        Self::from_reply(reply(body, LIST)?, query)
    }

    fn from_reply(mut reply: Map<String, Value>, query: &Query) -> Result<Self, Failure> {
        const WHAT: &str = LIST;
        let revision = member(&mut reply, "revision", WHAT)?;
        let rows: Vec<Value> = member(&mut reply, "rows", WHAT)?;
        let retired: Vec<Value> = member(&mut reply, "retired", WHAT)?;
        let next = cursor(&mut reply, WHAT)?;
        let totals = totals(member(&mut reply, "totals", WHAT)?, WHAT)?;
        let mut skipped = 0;
        Ok(ListPage {
            revision,
            rows: each(rows, &mut skipped),
            retired: retirements(retired, &mut skipped),
            next: next.map(|token| ListCursor {
                token,
                query: query.clone(),
            }),
            totals,
            skipped,
        })
    }
}

const LIST: &str = "a runs list";

fn unreadable_coverage(what: &str) -> Failure {
    Failure::Unreadable(format!(
        "{what} whose computer coverage this app can't read"
    ))
}

fn require_included(
    coverage: &Coverage<()>,
    key: &ExecutionKey,
    what: &str,
) -> Result<(), Failure> {
    if coverage.includes(&key.computer) {
        Ok(())
    } else {
        Err(Failure::Unreadable(format!(
            "{what} naming a computer outside its coverage"
        )))
    }
}

impl ScopedListPage {
    /// Reads a list success without allowing the service to substitute a local
    /// reply for a fleet reply, or the reverse.
    pub fn decode(body: &[u8], request: &ScopedListRequest) -> Result<Self, ScopedFailure> {
        let mut reply = scoped_reply(body, LIST)?;
        let computers = request.computers;
        let mut coverage = Coverage::decode_runs_list(computers, reply.remove("computers"))
            .map_err(|error| match error {
                CoverageError::OutOfOrder if request.after.is_some() => ScopedFailure::Inconsistent,
                _ => ScopedFailure::Failure(unreadable_coverage(LIST)),
            })?;
        if let Some(coverage) = &mut coverage {
            coverage
                .read_credits(reply.remove("credit_warnings"))
                .map_err(|reason| Failure::Unreadable(reason.into()))?;
        }
        let ListPage {
            revision,
            rows,
            retired,
            next,
            totals,
            skipped,
        } = ListPage::from_reply(reply, &request.query)?;
        if let Some(coverage) = &coverage {
            for row in &rows {
                require_included(coverage, &row.key, LIST)?;
                for key in &row.replaces {
                    require_included(coverage, key, LIST)?;
                }
            }
            for retirement in &retired {
                require_included(coverage, &retirement.key, LIST)?;
                if let Some(key) = &retirement.replaced_by {
                    require_included(coverage, key, LIST)?;
                }
            }
        }
        Ok(Self {
            revision,
            rows,
            retired,
            next: next.map(|cursor| ScopedCursor { cursor, computers }),
            totals,
            skipped,
            computers,
            coverage,
        })
    }

    pub fn computers(&self) -> Computers {
        self.computers
    }

    pub fn coverage(&self) -> Option<&Coverage<()>> {
        self.coverage.as_ref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn rows(&self) -> &[Execution] {
        &self.rows
    }

    pub fn retirements(&self) -> &[Retirement] {
        &self.retired
    }

    pub fn totals(&self) -> &Totals {
        &self.totals
    }

    pub fn skipped(&self) -> usize {
        self.skipped
    }

    pub fn has_next(&self) -> bool {
        self.next.is_some()
    }
}

impl RowsReply {
    /// Reads a `usage.runs.rows` success.
    pub fn decode(body: &[u8]) -> Result<Self, Failure> {
        const WHAT: &str = "a runs refresh";
        let mut reply = reply(body, WHAT)?;
        let revision = member(&mut reply, "revision", WHAT)?;
        let rows: Vec<Value> = member(&mut reply, "rows", WHAT)?;
        let retired: Vec<Value> = member(&mut reply, "retired", WHAT)?;
        let left: Vec<Value> = member(&mut reply, "left", WHAT)?;
        let totals = totals(member(&mut reply, "totals", WHAT)?, WHAT)?;
        let mut skipped = 0;
        Ok(RowsReply {
            revision,
            rows: each(rows, &mut skipped),
            retired: retirements(retired, &mut skipped),
            left: each(left, &mut skipped),
            totals,
            skipped,
        })
    }
}

impl Detail {
    /// Spending Tracker counts one item per call in the whole execution.
    /// A final page alone isn't enough if those items didn't all arrive.
    pub fn all_items_read(&self) -> bool {
        !self.cursor_discarded
            && self.next.is_none()
            && self.skipped == 0
            && self.items.len() as u64 == self.row.whole.calls
    }

    /// Reads a `usage.runs.detail` success for the key and range it was
    /// asked with, which its next-page cursor keeps.
    pub fn decode(body: &[u8], key: &ExecutionKey, range: Option<Range>) -> Result<Self, Failure> {
        Self::from_reply(reply(body, DETAIL)?, key, range)
    }

    fn from_reply(
        mut reply: Map<String, Value>,
        key: &ExecutionKey,
        range: Option<Range>,
    ) -> Result<Self, Failure> {
        const WHAT: &str = DETAIL;
        let row: Execution = member(&mut reply, "row", WHAT)?;
        // A retired key returns not_found. Only the list and rows reads can
        // name a replacement; never bind another execution's cursor to ours.
        if row.key != *key {
            return Err(Failure::Unreadable(format!("{WHAT} for another execution")));
        }
        let items: Vec<Value> = member(&mut reply, "items", WHAT)?;
        let next = cursor(&mut reply, WHAT)?;
        let mut skipped = 0;
        Ok(Detail {
            row,
            items: each(items, &mut skipped),
            next: next.map(|token| DetailCursor {
                token,
                key: key.clone(),
                range,
            }),
            skipped,
            cursor_discarded: false,
        })
    }
}

const DETAIL: &str = "a run's detail";

impl ScopedDetail {
    /// Reads a detail success for exactly the requested key and computer scope.
    pub fn decode(body: &[u8], request: &ScopedDetailRequest) -> Result<Self, Failure> {
        let mut reply = scoped_reply(body, DETAIL)?;
        let computers = request.computers;
        let coverage = Coverage::decode_runs_detail(computers, reply.remove("computers"))
            .map_err(|_| unreadable_coverage(DETAIL))?;
        if let Some(coverage) = &coverage {
            require_included(coverage, &request.key, DETAIL)?;
        }
        let detail = Detail::from_reply(reply, &request.key, request.range)?;
        Ok(Self {
            detail,
            request: request.clone(),
            coverage,
        })
    }

    pub fn row(&self) -> &Execution {
        &self.detail.row
    }

    pub fn items(&self) -> &[Item] {
        &self.detail.items
    }

    pub fn skipped(&self) -> usize {
        self.detail.skipped
    }

    pub fn all_items_read(&self) -> bool {
        self.detail.all_items_read()
    }

    pub fn coverage(&self) -> Option<&Coverage<()>> {
        self.coverage.as_ref()
    }

    pub fn next_request(&self, limit: u32) -> Option<ScopedDetailRequest> {
        let cursor = self.detail.next.as_ref()?;
        Some(ScopedDetailRequest {
            key: cursor.key.clone(),
            range: cursor.range,
            limit,
            computers: self.request.computers,
            after: Some(ScopedCursor {
                cursor: cursor.clone(),
                computers: self.request.computers,
            }),
        })
    }
}

/// A change on the v2 watch. Its cursor and revision can repeat after the
/// service restarts, so neither tells whether anything changed: every
/// notice does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notice {
    pub revision: u64,
}

/// Reads one notice of the v2 watch, which comes bare, not inside a
/// `result`. A notice with only a cursor is the older watch's and is not
/// read.
pub fn notice(body: &[u8]) -> Result<Notice, String> {
    #[derive(Deserialize)]
    struct Wire {
        #[serde(rename = "cursor")]
        _cursor: String,
        revision: u64,
    }
    serde_json::from_slice::<Wire>(body)
        .map(|wire| Notice {
            revision: wire.revision,
        })
        .map_err(|_| "a runs notice without a cursor and a revision".into())
}
