//! Spending Tracker's Runs reads, version 2 (the `astrocyte` module's
//! `usage.runs.*` operations): one row per execution, which is a job with
//! its member runs or one standalone run, over at most 31 days. Each row
//! carries the six names the publisher recorded for it, its runners, where
//! its transcript can be read, and its figures over the range and over all
//! its time, with money as signed integer nanos per currency.
//!
//! Every request here says `v: 2`; nothing falls back to the first Runs
//! reads, and a success that doesn't say `v: 2` is not read. A request is
//! checked before it goes: one the service would refuse is not sent, and
//! the caller gets a [`RequestError`] in a [`Failure::NotSent`] instead.
//! A refusal keeps the service's code.
//!
//! A reply is read part by part. A row, retirement, departure, group entry
//! or item this app can't read is left out and counted in its reply's
//! `skipped`, so the rest stays usable and the reply is known to be
//! incomplete. That includes a row whose key names a job kind or runner
//! this app doesn't know: its key couldn't be sent back. A descriptive word
//! this app doesn't know, such as a new status or start source, reads as
//! unknown and never costs a row its key. Missing and empty stay apart: a
//! group the service didn't give is `None`, never an empty one.
//!
//! The contract is pinned by Spending Tracker's `usage-runs-v2` vectors in
//! `fixtures/usage-runs-v2`.
//!
//! [`Listing`] keeps one window's list for one visit and says which page or
//! refresh to read next; [`DetailPages`] does the same for an open detail
//! and its calls. Neither talks to the daemon: the caller sends each read
//! with the functions below and hands the answer back.

mod items;
mod key;
mod listing;
mod reply;
mod request;

pub use items::{DetailPages, DetailTicket};
pub use key::{ExecutionId, ExecutionKey, JobKind, RunHandle};
pub use listing::{Applied, Listing, Read, Scope, ScopedRead, Subject, Ticket};
pub use reply::{
    Attribution, DeducedCoverage, Detail, EarlierCalls, EarlierReason, Execution, Figures,
    GroupFigures, ListPage, Locator, ModelFigures, Money, Notice, Retirement, RowsReply, Runner,
    ScopedDetail, ScopedListPage, StartSource, Status, Totals, Transcript, UnmanagedCalls, notice,
};
pub use request::{
    DetailCursor, DetailRequest, Filter, ListCursor, ListRequest, MAX_BATCH, MAX_SPAN_MS, PAGE,
    Query, Range, RequestError, RowsRequest, RunnerChoice, RunnerKind, ScopedDetailRequest,
    ScopedListRequest, Work, subscribe_params,
};

use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use crate::wire::{Op, call, call_options};

/// The service's refusal codes for these reads. A code this app doesn't
/// know is kept as it came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Malformed,
    InvalidRange,
    RangeTooLarge,
    /// A bad limit, version, status, key or key count, or a cursor used
    /// with another query: the contract gives a stale cursor no code of
    /// its own.
    InvalidRequest,
    NotPermitted,
    /// A detail read for a key no record has.
    NotFound,
    Other(String),
}

impl Refusal {
    fn of(code: &str) -> Self {
        match code {
            "malformed" => Refusal::Malformed,
            "invalid_range" => Refusal::InvalidRange,
            "range_too_large" => Refusal::RangeTooLarge,
            "invalid_request" => Refusal::InvalidRequest,
            "not_permitted" => Refusal::NotPermitted,
            "not_found" => Refusal::NotFound,
            other => Refusal::Other(other.into()),
        }
    }
}

/// Why a read has no answer to use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Damaged(crate::wire::DamagedRead),
    /// The request would have been refused, so it was not sent.
    NotSent(RequestError),
    /// Spending Tracker refused it. The message is for people and is not a
    /// stable interface.
    Refused {
        code: Refusal,
        message: String,
    },
    /// A success this app can't read, or one that isn't version 2. The words
    /// name the part, never the reply's contents.
    Unreadable(String),
    /// No answer came: the daemon, the route or the module failed.
    Transport(String),
}

impl Failure {
    fn of_call(error: &CallError) -> Self {
        if let Some(damage) = crate::wire::DamagedRead::from_call("astrocyte", error) {
            return Self::Damaged(damage);
        }
        match error {
            CallError::Module(refusal) => Failure::Refused {
                code: Refusal::of(&refusal.code),
                message: refusal.message.clone(),
            },
            other => Failure::Transport(other.to_string()),
        }
    }
}

/// A checked list read can fail, or a fleet continuation can contradict its walk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScopedFailure {
    Failure(Failure),
    Inconsistent,
}

impl From<Failure> for ScopedFailure {
    fn from(failure: Failure) -> Self {
        Self::Failure(failure)
    }
}

/// A failure for the log: the code, or the part that couldn't be read,
/// never a reply's contents or the service's message.
fn reason(failure: &Failure) -> String {
    match failure {
        Failure::Damaged(_) => "refused: store damaged".into(),
        Failure::NotSent(error) => format!("not sent: {error:?}"),
        Failure::Refused { code, .. } => format!("refused: {code:?}"),
        Failure::Unreadable(part) => part.clone(),
        Failure::Transport(why) => format!("no answer: {why}"),
    }
}

/// Sends one checked read to this computer's Spending Tracker. A fleet read
/// still goes there: Spending Tracker, not the app, combines the answers.
async fn send(consumer: &SubcConsumer, op: Op, params: &Value) -> Result<Vec<u8>, Failure> {
    let (target, identity, body) = crate::wire::request(op, params);
    call(consumer, target, identity, body, call_options())
        .await
        .map_err(|error| Failure::of_call(&error))
}

/// Reads one page of the list.
pub async fn read_list(consumer: &SubcConsumer, list: &ListRequest) -> Result<ListPage, Failure> {
    let params = list.params().map_err(Failure::NotSent)?;
    let body = send(consumer, Op::UsageRunsList, &params).await?;
    ListPage::decode(&body, &list.query)
}

/// Reads the current state of executions already held.
pub async fn read_rows(consumer: &SubcConsumer, rows: &RowsRequest) -> Result<RowsReply, Failure> {
    let params = rows.params().map_err(Failure::NotSent)?;
    let body = send(consumer, Op::UsageRunsRows, &params).await?;
    RowsReply::decode(&body)
}

/// Reads one execution in full, with a page of its items.
pub async fn read_detail(
    consumer: &SubcConsumer,
    detail: &DetailRequest,
) -> Result<Detail, Failure> {
    let params = detail.params().map_err(Failure::NotSent)?;
    let body = send(consumer, Op::UsageRunsDetail, &params).await?;
    Detail::decode(&body, &detail.key, detail.range)
}

pub(crate) fn prepare_list_scoped(list: &ScopedListRequest) -> Result<(Op, Value), RequestError> {
    Ok((Op::UsageRunsList, list.params()?))
}

pub(crate) fn prepare_detail_scoped(
    detail: &ScopedDetailRequest,
) -> Result<(Op, Value), RequestError> {
    Ok((Op::UsageRunsDetail, detail.params()?))
}

/// Reads one list page in the requested computer scope.
pub async fn read_list_scoped(
    consumer: &SubcConsumer,
    list: &ScopedListRequest,
) -> Result<ScopedListPage, ScopedFailure> {
    let (op, params) = prepare_list_scoped(list).map_err(Failure::NotSent)?;
    let body = send(consumer, op, &params).await?;
    ScopedListPage::decode(&body, list)
}

/// Reads one execution's detail in the requested computer scope.
pub async fn read_detail_scoped(
    consumer: &SubcConsumer,
    detail: &ScopedDetailRequest,
) -> Result<ScopedDetail, Failure> {
    let (op, params) = prepare_detail_scoped(detail).map_err(Failure::NotSent)?;
    let body = send(consumer, op, &params).await?;
    ScopedDetail::decode(&body, detail)
}

#[cfg(test)]
mod tests;
