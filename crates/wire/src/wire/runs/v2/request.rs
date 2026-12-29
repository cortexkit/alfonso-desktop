//! What the app asks Spending Tracker's Runs reads, checked before it is
//! sent. Each check stands for a refusal the contract names, so a request
//! that would fail one is never sent: the caller gets a [`RequestError`]
//! instead and nothing reaches the daemon.

use serde::Serialize;
use serde_json::{Value, json};

use super::{ExecutionKey, Status};
use crate::wire::analytics::computers::{Computers, valid_computer_id};

/// The longest range the list and rows reads take: 31 days of 24 hours, in
/// milliseconds. A local month that crosses a clock change can be longer.
pub const MAX_SPAN_MS: i64 = 31 * 24 * 60 * 60 * 1000;

/// Rows of a list page, or items of a detail page, asked for at once: the
/// contract's own default.
pub const PAGE: u32 = 50;

/// The most a list or detail page may hold, and the most keys one rows
/// read may name.
pub const MAX_BATCH: usize = 200;

/// A half-open span of Unix milliseconds, `[from_ms, to_ms)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Range {
    pub from_ms: i64,
    pub to_ms: i64,
}

/// What a list or rows read covers. A page cursor belongs to the query it
/// came from: the range, the filter and whether unmanaged usage is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub range: Range,
    pub filter: Filter,
    /// Whether calls no runner holds are listed by app in the totals.
    pub include_unmanaged: bool,
}

/// The six filter groups. Groups narrow one another, and the choices within
/// a group are alternatives. A group with no choices doesn't narrow the
/// read and is left out of the request. `None` among the names asks for
/// executions with no Alfonso, project or workspace recorded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Filter {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alfonso: Vec<Option<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub project_id: Vec<Option<String>>,
    /// Workspace ids, not their names.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workspace: Vec<Option<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub work: Vec<Work>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub runner: Vec<RunnerChoice>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub status: Vec<Status>,
}

impl Filter {
    pub fn is_empty(&self) -> bool {
        self.alfonso.is_empty()
            && self.project_id.is_empty()
            && self.workspace.is_empty()
            && self.work.is_empty()
            && self.runner.is_empty()
            && self.status.is_empty()
    }
}

/// A kind of work, optionally narrowed to one of its tasks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Work {
    pub workload: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
}

/// What ran an execution, optionally narrowed to the program that hosted it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RunnerChoice {
    pub runner: RunnerKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harness: Option<String>,
}

/// The runners the Runs reads can filter by and that a key can name:
/// Model Runner (`broca`) and Thalamus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunnerKind {
    Broca,
    Thalamus,
}

/// Where the next list page starts. It is only good for the query it was
/// read with, which it keeps, so it can't continue a different range,
/// filter or unmanaged choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListCursor {
    pub(super) token: String,
    pub(super) query: Query,
}

/// Where the next page of a detail's items starts. It is only good for the
/// key and range it was read with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailCursor {
    pub(super) token: String,
    pub(super) key: ExecutionKey,
    pub(super) range: Option<Range>,
}

/// One page of the list: the first when `after` is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRequest {
    pub query: Query,
    /// 1 to [`MAX_BATCH`]; [`PAGE`] unless there is a reason to ask for
    /// another size.
    pub limit: u32,
    pub after: Option<ListCursor>,
}

/// The current state of executions already held, over their list's query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowsRequest {
    pub query: Query,
    /// 1 to [`MAX_BATCH`] keys.
    pub keys: Vec<ExecutionKey>,
}

/// One execution in full, with a page of its items. With a range, the
/// execution's figures for that range come too; the items are never
/// narrowed by it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetailRequest {
    pub key: ExecutionKey,
    pub range: Option<Range>,
    /// 1 to [`MAX_BATCH`]; [`PAGE`] unless there is a reason to ask for
    /// another size.
    pub limit: u32,
    pub after: Option<DetailCursor>,
}

/// A continuation keeps the computer scope as well as the original read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ScopedCursor<C> {
    pub(super) cursor: C,
    pub(super) computers: Computers,
}

/// A list page in an explicit computer scope. Only the listing continues it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedListRequest {
    pub(super) query: Query,
    pub(super) limit: u32,
    pub(super) computers: Computers,
    pub(super) shared_credit_history: bool,
    pub(super) after: Option<ScopedCursor<ListCursor>>,
}

/// A detail page in an explicit computer scope. Its reply can continue it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedDetailRequest {
    pub(super) key: ExecutionKey,
    pub(super) range: Option<Range>,
    pub(super) limit: u32,
    pub(super) computers: Computers,
    pub(super) after: Option<ScopedCursor<DetailCursor>>,
}

/// Why a request was not sent: each is a request Spending Tracker would
/// refuse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestError {
    /// A key with an empty computer or handle.
    EmptyKeyMember,
    /// An All detail key whose computer is not a valid computer ID.
    InvalidComputer,
    /// A rows read with no keys.
    NoKeys,
    /// A rows read with more keys than [`MAX_BATCH`].
    TooManyKeys(usize),
    /// A page size outside 1 to [`MAX_BATCH`].
    Limit(u32),
    /// A range that ends at or before its start.
    EmptyRange,
    /// A range longer than [`MAX_SPAN_MS`].
    RangeTooLong,
    /// A cursor read for another query, key, range or computer scope.
    CursorMismatch,
}

fn check_range(range: Range) -> Result<(), RequestError> {
    if range.to_ms <= range.from_ms {
        return Err(RequestError::EmptyRange);
    }
    // The difference of two far-apart times can overflow; such a span is
    // too long either way.
    match range.to_ms.checked_sub(range.from_ms) {
        Some(span) if span <= MAX_SPAN_MS => Ok(()),
        _ => Err(RequestError::RangeTooLong),
    }
}

fn check_limit(limit: u32) -> Result<(), RequestError> {
    if (1..=MAX_BATCH as u32).contains(&limit) {
        Ok(())
    } else {
        Err(RequestError::Limit(limit))
    }
}

fn check_key(key: &ExecutionKey) -> Result<(), RequestError> {
    if key.has_empty_member() {
        Err(RequestError::EmptyKeyMember)
    } else {
        Ok(())
    }
}

/// The members list and rows share: the version, the range, the filter
/// when it narrows anything, and the unmanaged choice, always stated.
fn query_params(query: &Query) -> Result<Value, RequestError> {
    check_range(query.range)?;
    let mut params = json!({
        "v": 2,
        "from_ms": query.range.from_ms,
        "to_ms": query.range.to_ms,
        "include_unmanaged": query.include_unmanaged,
    });
    if !query.filter.is_empty() {
        params["where"] = json!(query.filter);
    }
    Ok(params)
}

impl ListRequest {
    /// The params of `usage.runs.list`, or why they would be refused.
    pub fn params(&self) -> Result<Value, RequestError> {
        list_params(&self.query, self.limit, self.after.as_ref())
    }
}

fn list_params(
    query: &Query,
    limit: u32,
    after: Option<&ListCursor>,
) -> Result<Value, RequestError> {
    check_limit(limit)?;
    let mut params = query_params(query)?;
    params["limit"] = limit.into();
    if let Some(cursor) = after {
        if cursor.query != *query {
            return Err(RequestError::CursorMismatch);
        }
        params["after"] = cursor.token.clone().into();
    }
    Ok(params)
}

impl RowsRequest {
    /// The params of `usage.runs.rows`, or why they would be refused.
    pub fn params(&self) -> Result<Value, RequestError> {
        match self.keys.len() {
            0 => return Err(RequestError::NoKeys),
            count if count > MAX_BATCH => return Err(RequestError::TooManyKeys(count)),
            _ => {}
        }
        self.keys.iter().try_for_each(check_key)?;
        let mut params = query_params(&self.query)?;
        params["keys"] = json!(self.keys);
        Ok(params)
    }
}

impl DetailRequest {
    /// The params of `usage.runs.detail`, or why they would be refused.
    pub fn params(&self) -> Result<Value, RequestError> {
        detail_params(&self.key, self.range, self.limit, self.after.as_ref())
    }
}

fn detail_params(
    key: &ExecutionKey,
    range: Option<Range>,
    limit: u32,
    after: Option<&DetailCursor>,
) -> Result<Value, RequestError> {
    check_key(key)?;
    check_limit(limit)?;
    let mut params = json!({ "v": 2, "key": key, "limit": limit });
    if let Some(range) = range {
        check_range(range)?;
        params["from_ms"] = range.from_ms.into();
        params["to_ms"] = range.to_ms.into();
    }
    if let Some(cursor) = after {
        if cursor.key != *key || cursor.range != range {
            return Err(RequestError::CursorMismatch);
        }
        params["after"] = cursor.token.clone().into();
    }
    Ok(params)
}

fn scoped_params(mut params: Value, computers: Computers) -> Value {
    if computers == Computers::All {
        params["computers"] = "fleet".into();
    }
    params
}

impl ScopedListRequest {
    /// Builds the first page of a list.
    pub fn new(query: Query, limit: u32, computers: Computers) -> Self {
        Self {
            query,
            limit,
            computers,
            shared_credit_history: false,
            after: None,
        }
    }

    /// The params of `usage.runs.list`, or why they would be refused.
    pub fn params(&self) -> Result<Value, RequestError> {
        let after = self.after.as_ref();
        if after.is_some_and(|after| {
            after.computers != self.computers || after.cursor.query != self.query
        }) {
            return Err(RequestError::CursorMismatch);
        }
        let params = list_params(&self.query, self.limit, after.map(|after| &after.cursor))?;
        let mut params = scoped_params(params, self.computers);
        crate::wire::analytics::credit_history::request(
            self.computers,
            self.shared_credit_history,
            &mut params,
        );
        Ok(params)
    }
}

impl ScopedDetailRequest {
    /// Builds the first page of a detail.
    pub fn new(key: ExecutionKey, range: Option<Range>, limit: u32, computers: Computers) -> Self {
        Self {
            key,
            range,
            limit,
            computers,
            after: None,
        }
    }

    /// The params of `usage.runs.detail`, or why they would be refused.
    pub fn params(&self) -> Result<Value, RequestError> {
        let after = self.after.as_ref();
        if after.is_some_and(|after| {
            after.computers != self.computers
                || after.cursor.key != self.key
                || after.cursor.range != self.range
        }) {
            return Err(RequestError::CursorMismatch);
        }
        if self.computers == Computers::All && !valid_computer_id(&self.key.computer) {
            return Err(RequestError::InvalidComputer);
        }
        let params = detail_params(
            &self.key,
            self.range,
            self.limit,
            after.map(|after| &after.cursor),
        )?;
        Ok(scoped_params(params, self.computers))
    }
}

/// The params of `usage.runs.subscribe`: the v2 watch, whose notices carry
/// a revision beside the cursor.
pub fn subscribe_params() -> Value {
    json!({ "v": 2 })
}
