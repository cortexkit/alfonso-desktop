//! Reading `worker.control_state` and `worker.control` replies of Prefrontal
//! (Agent Coordination) on its worker-control surface, and building their
//! typed request parameters.
//!
//! This module is pure: it never opens a connection, sends a call, or retries
//! anything, and it declares no `Op`. Its caller routes and sends
//! [`ControlStateParams`] or [`ControlParams`] (named by [`CONTROL_STATE_METHOD`]
//! or [`CONTROL_METHOD`]) and hands the answer to the matching reader.
//!
//! Prefrontal gives each piece of delegated work a work item id (`wi_…`) and
//! each run of a worker an execution id (`bg_…`). One work item can have more
//! than one execution over time, so control always names and checks the exact
//! `bg_` execution id the caller meant: a reply about another execution (a
//! stale answer) or about a `wi_` work item is refused, never acted on.

use std::fmt;

use serde::de::{Error as _, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

/// Wire method name of the worker state and available-actions read. The caller
/// sends it; this module only names it and reads its replies.
pub const CONTROL_STATE_METHOD: &str = "worker.control_state";

/// Wire method name of the worker state change (pause, resume or cancel). The
/// caller sends it; this module never sends it or asks to send it again.
pub const CONTROL_METHOD: &str = "worker.control";

/// One state-changing action the person can ask of one worker execution.
/// Serialized as the exact wire word `worker.control` takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Pause,
    Resume,
    Cancel,
}

impl Action {
    /// The wire word for this action (`pause`, `resume` or `cancel`).
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Cancel => "cancel",
        }
    }
}

/// A worker execution's state as Prefrontal names it. There is deliberately no
/// `Unknown` variant: an unrecognized state word fails decoding instead of
/// leaving buttons offered for a state this build doesn't understand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Running,
    Paused,
    /// The continuation was stored, but the runner hosting the worker has not
    /// confirmed admitting it yet. Resuming is a real state of its own, not a
    /// kind of running: work is not admitted just because a resume was accepted.
    Resuming,
    Finished,
    Cancelled,
}

impl State {
    /// The wire word for this state.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Resuming => "resuming",
            Self::Finished => "finished",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Why a worker is paused, independently of whether Alfonso can resume it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PausedBy {
    Person,
    Fonso,
    Account,
}

/// A state read can succeed while the service declines every control.
/// The application chooses its own words from the code.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Unavailable {
    pub code: String,
    message: String,
}

/// Work unique to the worker before cancellation: commits on the
/// worker's branch that exist nowhere else, and whether uncommitted or
/// untracked changes are present.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CancelLoses {
    pub commits: u64,
    pub uncommitted: bool,
}

/// What `worker.control_state` says about one worker execution.
///
/// Controls to offer come from [`Status::permits`], never from `state` alone:
/// Prefrontal lists no actions on a campaign slice even while its state is
/// `running`, and can list no pause for a worker kind that cannot pause.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Status {
    /// The `bg_` execution id this answer is for: the work row's
    /// `executions[].executionId`, never its `wi_` work item id.
    pub worker: String,
    pub state: State,
    /// Actions Prefrontal listed and this reader checked against `state`.
    pub actions: Vec<Action>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused_by: Option<PausedBy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refusal: Option<Unavailable>,
    /// `Some` only when Prefrontal supplied both `commits` and `uncommitted`.
    ///
    /// When `cancel` is in `actions` and `cancel_loses` is omitted, `None` means
    /// Git could not determine what cancelling would lose: loss is possible,
    /// never zero. Only `Some` with `commits: 0, uncommitted: false` says the
    /// checkout is known clean. When `cancel` is not in `actions`, cancelling
    /// is unavailable regardless (see [`Status::cancel_loss_unknown`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancel_loses: Option<CancelLoses>,
}

impl Status {
    /// Whether `action` may be offered now: Prefrontal listed it in `actions`
    /// and `state` allows it. Checking `state` as well keeps even a hand-built
    /// `Status` from permitting a control its state contradicts.
    pub fn permits(&self, action: Action) -> bool {
        self.refusal.is_none() && state_allows(self.state, action) && self.actions.contains(&action)
    }

    /// Whether cancelling is offered while the loss it would cause is unknown
    /// (`cancel` in `actions` with no `cancel_loses`): Git could not tell what
    /// cancelling would lose, so possible loss is unknown and must never be
    /// treated or described as zero loss.
    pub fn cancel_loss_unknown(&self) -> bool {
        self.permits(Action::Cancel) && self.cancel_loses.is_none()
    }
}

/// What `worker.control` answers after asking for one action: the execution it
/// acted on and its state afterwards.
///
/// Deliberately a different type from [`Status`]: `worker.control` replies do
/// not carry `actions` or `cancel_loses`, so this reader never reports them and
/// refuses a `worker.control_state` body (and vice versa). A fresh set of
/// available actions must come from a new `worker.control_state` read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ControlOutcome {
    pub worker: String,
    pub state: State,
}

/// Typed parameters of `worker.control_state`. Serializes to exactly
/// `{"worker": "<bg_ id>"}`, with no extra members (`worker.control_state` and
/// `worker.control` refuse unknown request members as `invalid_params`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ControlStateParams<'a> {
    /// Must come from the work row's `executions[].executionId` (`bg_…`), never
    /// the work item's `wi_…` id.
    pub worker: &'a str,
}

impl<'a> ControlStateParams<'a> {
    /// Builds read params for one `bg_` execution id (`executions[].executionId`).
    /// Refuses a `wi_` work item id or any id without a non-empty execution slug.
    pub fn new(worker: &'a str) -> Result<Self, ReadError> {
        if !is_execution_id(worker) {
            return Err(ReadError::WrongExecution);
        }
        Ok(Self { worker })
    }

    /// Builds read params from a work row's optional `executions[].executionId`
    /// (`None` when that field is absent or `null` in JSON).
    ///
    /// An absent or `null` execution id returns `Ok(None)`: there is nothing to
    /// control, so the caller makes no control attempt at all. A present but
    /// invalid id (such as a `wi_` work item id) returns `Err` — also no params.
    pub fn for_execution(execution_id: Option<&'a str>) -> Result<Option<Self>, ReadError> {
        execution_id.map(Self::new).transpose()
    }

    /// The wire method these params belong to (`worker.control_state`).
    pub fn method(&self) -> &'static str {
        CONTROL_STATE_METHOD
    }
}

/// Typed parameters of `worker.control`. Serializes to exactly
/// `{"worker": "<bg_ id>", "action": "<pause|resume|cancel>"}`, with no extra
/// members.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct ControlParams<'a> {
    /// Must come from the work row's `executions[].executionId` (`bg_…`), never
    /// the work item's `wi_…` id.
    pub worker: &'a str,
    pub action: Action,
}

impl<'a> ControlParams<'a> {
    /// Builds write params for one `bg_` execution id (`executions[].executionId`)
    /// and one action. Refuses a `wi_` work item id or any malformed execution id.
    /// Building params never sends them.
    pub fn new(worker: &'a str, action: Action) -> Result<Self, ReadError> {
        if !is_execution_id(worker) {
            return Err(ReadError::WrongExecution);
        }
        Ok(Self { worker, action })
    }

    /// Builds write params from a work row's optional `executions[].executionId`
    /// (`None` when that field is absent or `null` in JSON).
    ///
    /// An absent or `null` execution id returns `Ok(None)` so the caller makes
    /// no control attempt: no params exist to send. A present `wi_` or otherwise
    /// invalid id returns `Err`, likewise yielding no params to send.
    pub fn for_execution(
        execution_id: Option<&'a str>,
        action: Action,
    ) -> Result<Option<Self>, ReadError> {
        execution_id.map(|id| Self::new(id, action)).transpose()
    }

    /// The wire method these params belong to (`worker.control`).
    pub fn method(&self) -> &'static str {
        CONTROL_METHOD
    }
}

/// Why a worker control read or write was refused. Every variant is an `Err`
/// reason, never permission to act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `worker_busy`: another change is under way on this worker.
    ///
    /// `retry_after_ms` is `Some` only when the refusal's `detail` gave a
    /// `retry_after_ms` whole number of milliseconds (zero included). It is
    /// `None` when `detail` or `retry_after_ms` was left out or `null`: a
    /// `worker_busy` without a delay means Prefrontal parked the worker and
    /// only the agent that owns it can start it again, so trying again doesn't
    /// help. Nothing here retries on its own for either value.
    WorkerBusy { retry_after_ms: Option<u64> },
    /// `worker_finished`: this execution has already ended.
    WorkerFinished,
    /// `worker_not_found`: this execution isn't on this computer.
    WorkerNotFound,
    /// `pause_unsupported`: this kind of worker cannot be paused.
    PauseUnsupported,
    /// `campaign_worker`: the execution is one step of a larger plan. It can't
    /// be paused, resumed or cancelled on its own; the agent that runs the
    /// plan controls the plan as a whole.
    CampaignWorker,
    /// `operator_carrier_required`: worker control is served only to Alfonso
    /// on this computer or on a paired device (an attested operator route), not
    /// to a plain caller.
    OperatorCarrierRequired,
    /// `invalid_params`: request members other than `worker` (and `action` for
    /// `worker.control`), or a missing member.
    InvalidParams,
    /// Any other refusal code, kept with its sentence for the log. Never
    /// permits an action.
    Other { code: String, message: String },
}

impl Refusal {
    /// The wire `code` of this refusal.
    pub fn code(&self) -> &str {
        match self {
            Self::WorkerBusy { .. } => "worker_busy",
            Self::WorkerFinished => "worker_finished",
            Self::WorkerNotFound => "worker_not_found",
            Self::PauseUnsupported => "pause_unsupported",
            Self::CampaignWorker => "campaign_worker",
            Self::OperatorCarrierRequired => "operator_carrier_required",
            Self::InvalidParams => "invalid_params",
            Self::Other { code, .. } => code.as_str(),
        }
    }

    /// Whether this is a `worker_busy` without a delay, which left the worker
    /// parked: retrying doesn't help and only the agent that owns it can start
    /// it again.
    pub fn is_parked(&self) -> bool {
        matches!(
            self,
            Self::WorkerBusy {
                retry_after_ms: None
            }
        )
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for Refusal {}

/// Why a worker control reply could not be turned into a result. Every variant
/// is an `Err`, so a caller that only acts on `Ok` never acts on a failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// Prefrontal (or its management route) refused the call, with the decoded
    /// reason.
    Refused(Refusal),
    /// The reply body cannot be read as a valid answer for this call: invalid
    /// JSON, duplicate keys, wrong types, missing mandatory fields, an unknown
    /// state or action, duplicate or state-conflicting actions, an unexpected
    /// field, or a `worker.control` result state that contradicts the action
    /// that was sent.
    Malformed,
    /// The caller's expected id isn't a `bg_` execution id (for example a `wi_`
    /// work item id), or the body's `worker` isn't a `bg_` execution id or
    /// differs from `expected_worker` (a stale execution or a different worker).
    WrongExecution,
    /// A call failed with a transport error rather than a module refusal (no
    /// link, timeout, or unknown outcome). Nothing is known about the worker
    /// and this module never retries.
    Unanswered,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused(refusal) => write!(f, "refused: {refusal}"),
            Self::Malformed => f.write_str("malformed worker control reply"),
            Self::WrongExecution => f.write_str("reply not for the expected bg_ execution"),
            Self::Unanswered => f.write_str("no module answer for worker control call"),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Refused(refusal) => Some(refusal),
            _ => None,
        }
    }
}

/// Whether `id` is a `bg_` worker execution id (never a `wi_` work item id, an
/// empty `bg_` prefix, or a string with whitespace or punctuation in its slug).
pub fn is_execution_id(id: &str) -> bool {
    id.strip_prefix("bg_").is_some_and(|slug| {
        !slug.is_empty()
            && slug
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

/// Which actions a state can ever allow, before the reply's own `actions` list
/// narrows them further.
fn state_allows(state: State, action: Action) -> bool {
    match state {
        State::Running => matches!(action, Action::Pause | Action::Cancel),
        State::Paused => matches!(action, Action::Resume | Action::Cancel),
        State::Resuming => matches!(action, Action::Cancel),
        State::Finished | State::Cancelled => false,
    }
}

/// Every listed action must be allowed in `state`, and listed at most once:
/// repeating an action or mixing contradictory ones is not acted on.
fn actions_fit_state(state: State, actions: &[Action]) -> bool {
    for (index, &action) in actions.iter().enumerate() {
        if !state_allows(state, action) || actions[..index].contains(&action) {
            return false;
        }
    }
    true
}

/// Which resulting states honestly report that `action` took effect. In
/// particular `resume` answered `resuming` stays `resuming` (not admitted yet),
/// and `resume` answered `paused` is a conflict, not a successful resume.
fn result_matches_action(action: Action, state: State) -> bool {
    match action {
        Action::Pause => state == State::Paused,
        Action::Resume => matches!(state, State::Running | State::Resuming),
        Action::Cancel => state == State::Cancelled,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStatus {
    worker: String,
    state: State,
    actions: Vec<Action>,
    paused_by: Option<PausedBy>,
    refusal: Option<Unavailable>,
    cancel_loses: Option<CancelLoses>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawControlOutcome {
    worker: String,
    state: State,
}

/// Reads a `worker.control_state` reply body (`body`) for the execution
/// `expected_worker` (the `bg_` `executions[].executionId` that was asked for).
/// An absent or `null` `executions[].executionId` means no control attempt was
/// made, so there is no reply to read. Accepts the body wrapped in
/// `{"result": …}` (as recorded) or bare (as a live reply body may arrive), or
/// a management route error body (`{"code": …, "message": …}` or `{"error": {…}}`).
pub fn read_control_state(expected_worker: &str, body: &[u8]) -> Result<Status, ReadError> {
    if !is_execution_id(expected_worker) {
        return Err(ReadError::WrongExecution);
    }
    let fields = reply_object(body)?;
    if let Some(refusal) = refusal_in_object(&fields)? {
        return Err(ReadError::Refused(refusal));
    }
    let raw: RawStatus =
        serde_json::from_value(Value::Object(fields)).map_err(|_| ReadError::Malformed)?;
    if !is_execution_id(&raw.worker) {
        return Err(ReadError::WrongExecution);
    }
    if !actions_fit_state(raw.state, &raw.actions)
        || (raw.paused_by.is_some() && raw.state != State::Paused)
        || raw
            .refusal
            .as_ref()
            .is_some_and(|why| !raw.actions.is_empty() || why.code.trim().is_empty())
    {
        return Err(ReadError::Malformed);
    }
    if raw.worker != expected_worker {
        return Err(ReadError::WrongExecution);
    }
    Ok(Status {
        worker: raw.worker,
        state: raw.state,
        actions: raw.actions,
        paused_by: raw.paused_by,
        refusal: raw.refusal,
        cancel_loses: raw.cancel_loses,
    })
}

/// Reads a `worker.control` reply body for `expected_worker` (`bg_` id) after
/// sending `action`. Like [`read_control_state`], accepts a wrapped or bare
/// success body and returns typed refusals for error bodies.
pub fn read_control(
    expected_worker: &str,
    action: Action,
    body: &[u8],
) -> Result<ControlOutcome, ReadError> {
    if !is_execution_id(expected_worker) {
        return Err(ReadError::WrongExecution);
    }
    let fields = reply_object(body)?;
    if let Some(refusal) = refusal_in_object(&fields)? {
        return Err(ReadError::Refused(refusal));
    }
    let raw: RawControlOutcome =
        serde_json::from_value(Value::Object(fields)).map_err(|_| ReadError::Malformed)?;
    if !is_execution_id(&raw.worker) {
        return Err(ReadError::WrongExecution);
    }
    if raw.worker != expected_worker {
        return Err(ReadError::WrongExecution);
    }
    if !result_matches_action(action, raw.state) {
        return Err(ReadError::Malformed);
    }
    Ok(ControlOutcome {
        worker: raw.worker,
        state: raw.state,
    })
}

/// [`read_control_state`] for a completed call result, so a caller can pass a
/// transport `Result<Vec<u8>, CallError>` straight in. Non-module failures
/// become [`ReadError::Unanswered`] and are never retried here.
pub fn read_control_state_reply(
    expected_worker: &str,
    reply: Result<Vec<u8>, CallError>,
) -> Result<Status, ReadError> {
    if !is_execution_id(expected_worker) {
        return Err(ReadError::WrongExecution);
    }
    match reply {
        Ok(body) => read_control_state(expected_worker, &body),
        Err(error) => Err(call_failure(&error)),
    }
}

/// [`read_control`] for a completed call result. Never retries the write.
pub fn read_control_reply(
    expected_worker: &str,
    action: Action,
    reply: Result<Vec<u8>, CallError>,
) -> Result<ControlOutcome, ReadError> {
    if !is_execution_id(expected_worker) {
        return Err(ReadError::WrongExecution);
    }
    match reply {
        Ok(body) => read_control(expected_worker, action, &body),
        Err(error) => Err(call_failure(&error)),
    }
}

fn call_failure(error: &CallError) -> ReadError {
    match error {
        CallError::Module(body) => match module_refusal(body) {
            Ok(refusal) => ReadError::Refused(refusal),
            Err(read_error) => read_error,
        },
        _ => ReadError::Unanswered,
    }
}

fn module_refusal(body: &ErrorBody) -> Result<Refusal, ReadError> {
    refusal_for(&body.code, &body.message, body.detail.as_ref())
}

/// Unwraps a bare object or a single `{"result": <object>}` wrapper. Refuses a
/// non-object body, a wrapper with sibling keys (which could smuggle a second
/// answer beside `result`), a non-object `result`, or a nested `result` key.
fn reply_object(body: &[u8]) -> Result<Map<String, Value>, ReadError> {
    let UniqueJson(value) =
        serde_json::from_slice::<UniqueJson>(body).map_err(|_| ReadError::Malformed)?;
    let Value::Object(mut outer) = value else {
        return Err(ReadError::Malformed);
    };
    let inner = match outer.remove("result") {
        Some(result) => {
            if !outer.is_empty() {
                return Err(ReadError::Malformed);
            }
            result
        }
        None => Value::Object(outer),
    };
    let Value::Object(fields) = inner else {
        return Err(ReadError::Malformed);
    };
    if fields.contains_key("result") {
        return Err(ReadError::Malformed);
    }
    Ok(fields)
}

/// A refusal carried inside a body: either `{"error": {…}}` alone or a flat
/// `{"code": …, "message": …}` object with no worker or state fields.
fn refusal_in_object(fields: &Map<String, Value>) -> Result<Option<Refusal>, ReadError> {
    if let Some(error) = fields.get("error") {
        if fields.len() != 1 {
            return Err(ReadError::Malformed);
        }
        let Value::Object(error) = error else {
            return Err(ReadError::Malformed);
        };
        return refusal_fields(error).map(Some);
    }
    if fields.contains_key("code") {
        if fields.contains_key("state") || fields.contains_key("worker") {
            return Err(ReadError::Malformed);
        }
        return refusal_fields(fields).map(Some);
    }
    Ok(None)
}

fn refusal_fields(map: &Map<String, Value>) -> Result<Refusal, ReadError> {
    if map
        .keys()
        .any(|key| !matches!(key.as_str(), "code" | "message" | "detail"))
    {
        return Err(ReadError::Malformed);
    }
    let Some(code) = map
        .get("code")
        .and_then(Value::as_str)
        .filter(|code| !code.trim().is_empty())
    else {
        return Err(ReadError::Malformed);
    };
    if map
        .get("message")
        .is_some_and(|message| !message.is_string())
    {
        return Err(ReadError::Malformed);
    }
    refusal_for(
        code,
        map.get("message").and_then(Value::as_str).unwrap_or(""),
        map.get("detail"),
    )
}

fn refusal_for(code: &str, message: &str, detail: Option<&Value>) -> Result<Refusal, ReadError> {
    if code.trim().is_empty() {
        return Err(ReadError::Malformed);
    }
    Ok(match code {
        "worker_busy" => Refusal::WorkerBusy {
            retry_after_ms: busy_delay(detail)?,
        },
        "worker_finished" => Refusal::WorkerFinished,
        "worker_not_found" => Refusal::WorkerNotFound,
        "pause_unsupported" => Refusal::PauseUnsupported,
        "campaign_worker" => Refusal::CampaignWorker,
        "operator_carrier_required" => Refusal::OperatorCarrierRequired,
        "invalid_params" => Refusal::InvalidParams,
        _ => Refusal::Other {
            code: code.to_owned(),
            message: message.to_owned(),
        },
    })
}

/// `detail.retry_after_ms` as whole milliseconds. Missing `detail`, `null`
/// `detail` or a missing/`null` `retry_after_ms` gives `None` (no known delay —
/// a parked worker is never assigned a zero wait). A present value of any other
/// JSON type (string, negative, fraction, boolean, array or object) fails as a
/// bad type rather than being guessed into a delay or into a parked worker.
fn busy_delay(detail: Option<&Value>) -> Result<Option<u64>, ReadError> {
    let Some(detail) = detail else {
        return Ok(None);
    };
    let Value::Object(fields) = detail else {
        return if detail.is_null() {
            Ok(None)
        } else {
            Err(ReadError::Malformed)
        };
    };
    match fields.get("retry_after_ms") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let ms = value.as_u64().ok_or(ReadError::Malformed)?;
            Ok(Some(ms))
        }
    }
}

/// JSON value whose objects refuse duplicate keys at every nesting depth, so a
/// second `actions` or `state` key cannot overwrite an earlier one before the
/// typed checks run.
struct UniqueJson(Value);

impl<'de> Deserialize<'de> for UniqueJson {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(JsonVisitor).map(Self)
    }
}

struct JsonVisitor;

impl<'de> Visitor<'de> for JsonVisitor {
    type Value = Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("JSON without duplicate object keys")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut source: M) -> Result<Value, M::Error> {
        let mut fields = Map::new();
        while let Some((key, UniqueJson(value))) = source.next_entry::<String, UniqueJson>()? {
            if fields.insert(key, value).is_some() {
                return Err(M::Error::custom("duplicate key in worker control reply"));
            }
        }
        Ok(Value::Object(fields))
    }

    fn visit_seq<S: SeqAccess<'de>>(self, mut source: S) -> Result<Value, S::Error> {
        let mut items = Vec::new();
        while let Some(UniqueJson(value)) = source.next_element()? {
            items.push(value);
        }
        Ok(Value::Array(items))
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;

    use serde_json::json;
    use sha2::{Digest, Sha256};

    use super::*;

    const RECORDINGS: &[(&str, &str)] = &[
        (
            "campaign-slice.json",
            fixture!("worker-control-v1/campaign-slice.json"),
        ),
        (
            "campaign-worker.json",
            fixture!("worker-control-v1/campaign-worker.json"),
        ),
        ("cancel.json", fixture!("worker-control-v1/cancel.json")),
        ("finished.json", fixture!("worker-control-v1/finished.json")),
        (
            "invalid-params.json",
            fixture!("worker-control-v1/invalid-params.json"),
        ),
        (
            "operator-required.json",
            fixture!("worker-control-v1/operator-required.json"),
        ),
        (
            "pause-unsupported.json",
            fixture!("worker-control-v1/pause-unsupported.json"),
        ),
        ("pause.json", fixture!("worker-control-v1/pause.json")),
        ("paused.json", fixture!("worker-control-v1/paused.json")),
        (
            "resume-pending.json",
            fixture!("worker-control-v1/resume-pending.json"),
        ),
        ("resume.json", fixture!("worker-control-v1/resume.json")),
        ("resuming.json", fixture!("worker-control-v1/resuming.json")),
        (
            "running-clean.json",
            fixture!("worker-control-v1/running-clean.json"),
        ),
        (
            "running-with-loss.json",
            fixture!("worker-control-v1/running-with-loss.json"),
        ),
        (
            "worker-busy.json",
            fixture!("worker-control-v1/worker-busy.json"),
        ),
        (
            "worker-finished.json",
            fixture!("worker-control-v1/worker-finished.json"),
        ),
        (
            "worker-not-found.json",
            fixture!("worker-control-v1/worker-not-found.json"),
        ),
    ];

    const ALL_ACTIONS: [Action; 3] = [Action::Pause, Action::Resume, Action::Cancel];

    fn folder() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/worker-control-v1")
    }

    fn record(name: &str) -> Value {
        let Some((_, text)) = RECORDINGS.iter().find(|(file, _)| *file == name) else {
            panic!("{name} is not a worker-control recording");
        };
        serde_json::from_str(text).unwrap()
    }

    fn worker_of(rec: &Value) -> &str {
        rec["request"]["params"]["worker"].as_str().unwrap()
    }

    fn action_of(rec: &Value) -> Action {
        serde_json::from_value(rec["request"]["params"]["action"].clone()).unwrap()
    }

    fn body_of(rec: &Value) -> Vec<u8> {
        serde_json::to_vec(&rec["reply"]).unwrap()
    }

    fn bare_result_of(rec: &Value) -> Vec<u8> {
        serde_json::to_vec(&rec["reply"]["result"]).unwrap()
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        hex::encode(Sha256::digest(bytes))
    }

    #[test]
    fn pinned_recordings_match_producer_checksums_and_all_seventeen_are_tested() {
        let sums_bytes = fs::read(folder().join("SHA256SUMS")).unwrap();
        assert_eq!(
            sha256_hex(&sums_bytes),
            "0038894dff237485022a86878eeb82f22ca5a529b886c204beed3606b512e0af"
        );
        let sums = String::from_utf8(sums_bytes).unwrap();
        let mut listed = BTreeMap::new();
        for line in sums.lines() {
            let (sum, name) = line.split_once("  ").unwrap();
            assert!(listed.insert(name.to_owned(), sum.to_owned()).is_none());
        }
        assert_eq!(listed.len(), 17);

        // Every file in the folder is accounted for: the manifest's 17 JSON
        // recordings plus SHA256SUMS, README.md and PROVENANCE.md.
        let mut held_json = BTreeSet::new();
        let mut others = BTreeSet::new();
        for entry in fs::read_dir(folder()).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if name.ends_with(".json") {
                held_json.insert(name);
            } else {
                others.insert(name);
            }
        }
        let manifest_names: BTreeSet<String> = listed.keys().cloned().collect();
        assert_eq!(held_json, manifest_names);
        assert_eq!(
            others,
            ["PROVENANCE.md", "README.md", "SHA256SUMS"]
                .into_iter()
                .map(str::to_owned)
                .collect::<BTreeSet<_>>()
        );

        for (name, sum) in &listed {
            let bytes = fs::read(folder().join(name)).unwrap();
            assert_eq!(&sha256_hex(&bytes), sum, "{name}");
        }
        let readme = fs::read(folder().join("README.md")).unwrap();
        assert_eq!(
            sha256_hex(&readme),
            "9967afd3d516e0d51157211218f9fc51994603161b414a1fabea2b93e9f6c625"
        );

        // Our test table names exactly the manifest's files and holds the
        // same bytes, so no supplied recording is skipped by the replay tests.
        let table_names: BTreeSet<String> = RECORDINGS
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .collect();
        assert_eq!(table_names, manifest_names);
        assert_eq!(table_names.len(), 17);
        for (name, text) in RECORDINGS {
            assert_eq!(
                text.as_bytes(),
                fs::read(folder().join(name)).unwrap(),
                "{name}"
            );
        }

        // Partition all 17 recordings by method and frame so each belongs to
        // exactly one replay test below.
        let mut state_reads = BTreeSet::new();
        let mut control_ok = BTreeSet::new();
        let mut control_err = BTreeSet::new();
        for (name, _) in RECORDINGS {
            let rec = record(name);
            match (
                rec["request"]["method"].as_str().unwrap(),
                rec["frame"].as_str().unwrap(),
            ) {
                (CONTROL_STATE_METHOD, "response") => {
                    state_reads.insert(*name);
                }
                (CONTROL_METHOD, "response") => {
                    control_ok.insert(*name);
                }
                (CONTROL_METHOD, "error") => {
                    control_err.insert(*name);
                }
                other => panic!("unexpected method/frame for {name}: {other:?}"),
            }
        }
        assert_eq!(state_reads.len(), 6);
        assert_eq!(control_ok.len(), 4);
        assert_eq!(control_err.len(), 7);
    }

    #[test]
    fn a_refusal_cannot_accompany_an_action_or_an_active_worker_have_a_pause_owner() {
        for field in ["refusal", "paused_by"] {
            let mut row = record("running-clean.json");
            let source = if field == "refusal" {
                "campaign-slice.json"
            } else {
                "paused.json"
            };
            row["reply"]["result"][field] = record(source)["reply"]["result"][field].clone();
            assert!(matches!(
                read_control_state(worker_of(&row), &body_of(&row)),
                Err(ReadError::Malformed)
            ));
        }
    }

    #[test]
    fn every_control_state_recording_reads_with_typed_params_and_expected_status() {
        let expected = [
            (
                "campaign-slice.json",
                "bg_campaign_slice",
                State::Running,
                vec![],
                None,
            ),
            (
                "finished.json",
                "bg_finished",
                State::Finished,
                vec![],
                None,
            ),
            (
                "paused.json",
                "bg_worker_control",
                State::Paused,
                vec![Action::Resume, Action::Cancel],
                None,
            ),
            (
                "resuming.json",
                "bg_resuming",
                State::Resuming,
                vec![Action::Cancel],
                None,
            ),
            (
                "running-clean.json",
                "bg_checkout",
                State::Running,
                vec![Action::Pause, Action::Cancel],
                Some(CancelLoses {
                    commits: 0,
                    uncommitted: false,
                }),
            ),
            (
                "running-with-loss.json",
                "bg_checkout",
                State::Running,
                vec![Action::Pause, Action::Cancel],
                Some(CancelLoses {
                    commits: 1,
                    uncommitted: true,
                }),
            ),
        ];
        assert_eq!(expected.len(), 6);

        for (name, worker, state, actions, cancel_loses) in expected {
            let rec = record(name);
            assert_eq!(rec["request"]["method"], CONTROL_STATE_METHOD, "{name}");
            assert_eq!(rec["frame"], "response", "{name}");
            assert_eq!(rec["route"], "local_desktop", "{name}");

            let params = ControlStateParams::new(worker).unwrap();
            assert_eq!(params.method(), CONTROL_STATE_METHOD, "{name}");
            assert_eq!(
                serde_json::to_value(params).unwrap(),
                rec["request"]["params"],
                "{name}"
            );
            assert_eq!(worker_of(&rec), worker, "{name}");

            let want = Status {
                worker: worker.to_owned(),
                state,
                actions: actions.clone(),
                paused_by: (name == "paused.json").then_some(PausedBy::Person),
                refusal: (name == "campaign-slice.json").then(|| Unavailable {
                    code: "campaign_worker".into(),
                    message: rec["reply"]["result"]["refusal"]["message"]
                        .as_str()
                        .unwrap()
                        .into(),
                }),
                cancel_loses,
            };
            let wrapped = body_of(&rec);
            let bare = bare_result_of(&rec);

            for got in [
                read_control_state(worker, &wrapped),
                read_control_state(worker, &bare),
                read_control_state_reply(worker, Ok(wrapped.clone())),
            ] {
                let status = got.unwrap_or_else(|err| panic!("{name} failed to read: {err}"));
                assert_eq!(status, want, "{name}");
                assert_eq!(
                    serde_json::to_value(&status).unwrap(),
                    rec["reply"]["result"],
                    "{name} round-trips to the producer body"
                );
                for action in ALL_ACTIONS {
                    assert_eq!(
                        status.permits(action),
                        actions.contains(&action),
                        "{name} permit {action:?}"
                    );
                }
            }

            // Explicit permissions per recorded state: actions are never
            // synthesized from `state`.
            match name {
                "campaign-slice.json" => {
                    // A campaign slice is `running` but offers no worker action.
                    let status = read_control_state(worker, &bare).unwrap();
                    assert_eq!(status.state, State::Running);
                    assert!(status.actions.is_empty());
                    assert!(ALL_ACTIONS.iter().all(|&a| !status.permits(a)));
                    assert!(!status.cancel_loss_unknown());
                }
                "finished.json" => {
                    let status = read_control_state(worker, &bare).unwrap();
                    assert!(ALL_ACTIONS.iter().all(|&a| !status.permits(a)));
                    assert!(!status.cancel_loss_unknown());
                }
                "paused.json" => {
                    // `cancel` is offered and `cancel_loses` is omitted: Git
                    // could not tell what cancelling loses, not zero loss.
                    let status = read_control_state(worker, &bare).unwrap();
                    assert!(status.permits(Action::Resume));
                    assert!(status.permits(Action::Cancel));
                    assert!(!status.permits(Action::Pause));
                    assert_eq!(status.cancel_loses, None);
                    assert!(status.cancel_loss_unknown());
                }
                "resuming.json" => {
                    // Continuation stored, runner admission not confirmed yet.
                    // `cancel` is offered with unknown (not zero) loss.
                    let status = read_control_state(worker, &bare).unwrap();
                    assert_eq!(status.state, State::Resuming);
                    assert!(status.permits(Action::Cancel));
                    assert!(!status.permits(Action::Pause));
                    assert!(!status.permits(Action::Resume));
                    assert_eq!(status.cancel_loses, None);
                    assert!(status.cancel_loss_unknown());
                }
                "running-clean.json" => {
                    let status = read_control_state(worker, &bare).unwrap();
                    assert!(status.permits(Action::Pause));
                    assert!(status.permits(Action::Cancel));
                    assert!(!status.permits(Action::Resume));
                    // Known clean checkout from explicit facts, not from None.
                    assert_eq!(
                        status.cancel_loses,
                        Some(CancelLoses {
                            commits: 0,
                            uncommitted: false,
                        })
                    );
                    assert!(!status.cancel_loss_unknown());
                }
                "running-with-loss.json" => {
                    let status = read_control_state(worker, &bare).unwrap();
                    assert!(status.permits(Action::Pause));
                    assert!(status.permits(Action::Cancel));
                    assert!(!status.permits(Action::Resume));
                    assert_eq!(
                        status.cancel_loses,
                        Some(CancelLoses {
                            commits: 1,
                            uncommitted: true,
                        })
                    );
                    assert!(!status.cancel_loss_unknown());
                }
                other => panic!("unhandled control_state sample {other}"),
            }
        }
    }

    #[test]
    fn every_control_success_recording_reads_as_its_own_type_with_typed_params() {
        let expected = [
            (
                "pause.json",
                "bg_worker_control",
                Action::Pause,
                State::Paused,
            ),
            (
                "resume.json",
                "bg_worker_control",
                Action::Resume,
                State::Running,
            ),
            (
                "resume-pending.json",
                "bg_resuming",
                Action::Resume,
                State::Resuming,
            ),
            (
                "cancel.json",
                "bg_worker_control",
                Action::Cancel,
                State::Cancelled,
            ),
        ];
        assert_eq!(expected.len(), 4);

        for (name, worker, action, state) in expected {
            let rec = record(name);
            assert_eq!(rec["request"]["method"], CONTROL_METHOD, "{name}");
            assert_eq!(rec["frame"], "response", "{name}");
            assert_eq!(rec["route"], "local_desktop", "{name}");
            assert_eq!(worker_of(&rec), worker);
            assert_eq!(action_of(&rec), action);

            let params = ControlParams::new(worker, action).unwrap();
            assert_eq!(params.method(), CONTROL_METHOD);
            assert_eq!(
                serde_json::to_value(params).unwrap(),
                rec["request"]["params"],
                "{name}"
            );
            assert_eq!(
                serde_json::to_value(params).unwrap(),
                json!({"worker": worker, "action": action.as_str()}),
                "{name}: only worker and action are sent"
            );

            let want = ControlOutcome {
                worker: worker.to_owned(),
                state,
            };
            let wrapped = body_of(&rec);
            let bare = bare_result_of(&rec);
            for got in [
                read_control(worker, action, &wrapped),
                read_control(worker, action, &bare),
                read_control_reply(worker, action, Ok(wrapped.clone())),
            ] {
                let outcome = got.unwrap_or_else(|err| panic!("{name} failed to read: {err}"));
                assert_eq!(outcome, want, "{name}");
                assert_eq!(
                    serde_json::to_value(&outcome).unwrap(),
                    rec["reply"]["result"],
                    "{name}"
                );
            }

            // worker.control replies carry no actions or cancel_loses, so the
            // control_state reader refuses them; and every control_state body
            // carries actions/cancel_loses, which the control reader refuses.
            assert_eq!(
                read_control_state(worker, &wrapped),
                Err(ReadError::Malformed),
                "{name}: a worker.control body is not a worker.control_state Status"
            );
            assert_eq!(
                read_control_state(worker, &bare),
                Err(ReadError::Malformed),
                "{name}: bare worker.control body is not a Status"
            );
            for state_name in [
                "campaign-slice.json",
                "finished.json",
                "paused.json",
                "resuming.json",
                "running-clean.json",
                "running-with-loss.json",
            ] {
                let state_rec = record(state_name);
                assert_eq!(
                    read_control(worker, action, &body_of(&state_rec)),
                    Err(ReadError::Malformed),
                    "{name} vs {state_name}: Status body does not decode as ControlOutcome"
                );
                assert_eq!(
                    read_control(worker, action, &bare_result_of(&state_rec)),
                    Err(ReadError::Malformed),
                    "{name} vs bare {state_name}: Status body does not decode as ControlOutcome"
                );
            }

            if name == "resume-pending.json" {
                let outcome = read_control(worker, action, &bare).unwrap();
                assert_eq!(outcome.state, State::Resuming);
                assert_ne!(
                    outcome.state,
                    State::Running,
                    "resuming means the continuation is stored, not yet admitted by the runner"
                );
            }
        }
    }

    #[test]
    fn every_error_recording_decodes_to_typed_refusals_and_never_allows_an_action() {
        let expected = [
            (
                "campaign-worker.json",
                "local_desktop",
                Refusal::CampaignWorker,
            ),
            (
                "invalid-params.json",
                "local_desktop",
                Refusal::InvalidParams,
            ),
            (
                "operator-required.json",
                "plain",
                Refusal::OperatorCarrierRequired,
            ),
            (
                "pause-unsupported.json",
                "local_desktop",
                Refusal::PauseUnsupported,
            ),
            (
                "worker-busy.json",
                "local_desktop",
                Refusal::WorkerBusy {
                    retry_after_ms: Some(1000),
                },
            ),
            (
                "worker-finished.json",
                "local_desktop",
                Refusal::WorkerFinished,
            ),
            (
                "worker-not-found.json",
                "local_desktop",
                Refusal::WorkerNotFound,
            ),
        ];
        assert_eq!(expected.len(), 7);

        for (name, route, refusal) in expected {
            let rec = record(name);
            assert_eq!(rec["request"]["method"], CONTROL_METHOD, "{name}");
            assert_eq!(rec["frame"], "error", "{name}");
            assert_eq!(rec["route"], route, "{name}");
            assert_eq!(
                rec["reply"]["code"].as_str().unwrap(),
                refusal.code(),
                "{name}"
            );
            assert!(rec["reply"]["message"].is_string(), "{name}");

            let worker = worker_of(&rec);
            let action = action_of(&rec);

            // Typed params either match the valid sample params exactly or, for
            // the deliberately invalid sample, omit its rejected `extra` key.
            let params = ControlParams::new(worker, action).unwrap();
            let params_value = serde_json::to_value(params).unwrap();
            assert!(params_value.get("extra").is_none(), "{name}");
            assert_eq!(params_value["worker"], json!(worker), "{name}");
            assert_eq!(params_value["action"], json!(action.as_str()), "{name}");
            if name == "invalid-params.json" {
                assert_eq!(rec["request"]["params"]["extra"], json!(true));
                assert_ne!(params_value, rec["request"]["params"]);
                assert_eq!(
                    params_value,
                    json!({"worker": worker, "action": action.as_str()})
                );
            } else {
                assert_eq!(params_value, rec["request"]["params"], "{name}");
            }

            let want_refusal = ReadError::Refused(refusal.clone());
            let flat = body_of(&rec);
            let wrapped_in_result = serde_json::to_vec(&json!({"result": rec["reply"]})).unwrap();

            assert_eq!(
                read_control(worker, action, &flat),
                Err(want_refusal.clone()),
                "{name} control flat"
            );
            assert_eq!(
                read_control(worker, action, &wrapped_in_result),
                Err(want_refusal.clone()),
                "{name} control wrapped"
            );
            assert_eq!(
                read_control_state(worker, &flat),
                Err(want_refusal.clone()),
                "{name} control_state flat"
            );
            assert_eq!(
                read_control_state(worker, &wrapped_in_result),
                Err(want_refusal.clone()),
                "{name} control_state wrapped"
            );

            // The same management error frame delivered by the transport as a
            // module CallError decodes identically on both result readers.
            let error_body: ErrorBody = serde_json::from_value(rec["reply"].clone()).unwrap();
            assert_eq!(
                read_control_reply(worker, action, Err(CallError::Module(error_body.clone()))),
                Err(want_refusal.clone()),
                "{name} CallError::Module control"
            );
            assert_eq!(
                read_control_state_reply(worker, Err(CallError::Module(error_body))),
                Err(want_refusal),
                "{name} CallError::Module control_state"
            );

            if let Refusal::WorkerBusy { retry_after_ms } = refusal {
                assert_eq!(retry_after_ms, Some(1000));
                assert!(
                    !refusal.is_parked(),
                    "with retry_after_ms this is not parked"
                );
            }
        }
    }

    fn state_result(worker: &str, state: &str, actions: Value) -> Value {
        json!({"worker": worker, "state": state, "actions": actions})
    }

    /// Both wire shapes of a success body: wrapped in `{"result": …}` as the
    /// management recordings show, and bare as a live reply body may arrive.
    fn both_shapes(result: &Value) -> [Vec<u8>; 2] {
        [
            serde_json::to_vec(&json!({ "result": result })).unwrap(),
            serde_json::to_vec(result).unwrap(),
        ]
    }

    fn assert_refused<T: std::fmt::Debug>(got: Result<T, ReadError>, want: Refusal) {
        match got {
            Err(ReadError::Refused(refusal)) => assert_eq!(refusal, want),
            other => panic!("expected refusal {want}, got {other:?}"),
        }
    }

    #[test]
    fn worker_busy_decodes_delay_or_parked_and_bad_delay_types_never_permit_retry() {
        let base = json!({"code": "worker_busy", "message": "Another change is in progress."});

        let parked = Refusal::WorkerBusy {
            retry_after_ms: None,
        };
        assert!(parked.is_parked());
        assert_eq!(parked.code(), "worker_busy");
        let delayed = Refusal::WorkerBusy {
            retry_after_ms: Some(0),
        };
        assert!(!delayed.is_parked());

        // No detail / null detail / no retry_after_ms: parked, only the agent
        // that owns the worker can start it again, never a zero delay.
        let no_delay_details = [
            None,
            Some(json!(null)),
            Some(json!({})),
            Some(json!({"retry_after_ms": null})),
            // camelCase retryAfterMs is another module's convention, not this
            // route's: it is not read as a retry delay here.
            Some(json!({"retryAfterMs": 1000})),
        ];
        for detail in no_delay_details {
            let mut body = base.clone();
            if let Some(detail) = detail {
                body["detail"] = detail;
            }
            let bytes = serde_json::to_vec(&body).unwrap();
            let want = Refusal::WorkerBusy {
                retry_after_ms: None,
            };
            assert_refused(read_control("bg_a", Action::Pause, &bytes), want.clone());
            assert_refused(read_control_state("bg_a", &bytes), want.clone());
            assert_refused(read_control_reply("bg_a", Action::Pause, Ok(bytes)), want);
        }

        // Present, whole non-negative millisecond counts are reported as-is,
        // still as refusals (never acted on and never automatically retried).
        for expected_ms in [0_u64, 1, 1000, 60_000] {
            let body = json!({
                "code": "worker_busy",
                "message": "Busy",
                "detail": {"retry_after_ms": expected_ms},
            });
            let bytes = serde_json::to_vec(&body).unwrap();
            let want = Refusal::WorkerBusy {
                retry_after_ms: Some(expected_ms),
            };
            assert_refused(read_control("bg_a", Action::Resume, &bytes), want.clone());
            assert_refused(read_control_state("bg_a", &bytes), want.clone());
            let error = ErrorBody::new("worker_busy", "Busy")
                .with_detail(json!({"retry_after_ms": expected_ms}));
            assert_refused(
                read_control_reply("bg_a", Action::Resume, Err(CallError::Module(error))),
                want,
            );
        }

        // Bad types in detail or retry_after_ms fail closed (Err, never Ok and
        // never a fabricated delay) on bodies and on CallError::Module alike.
        let bad_details = [
            json!("soon"),
            json!(1000),
            json!(true),
            json!([]),
            json!({"retry_after_ms": "1000"}),
            json!({"retry_after_ms": -1}),
            json!({"retry_after_ms": 10.5}),
            json!({"retry_after_ms": true}),
            json!({"retry_after_ms": []}),
            json!({"retry_after_ms": {}}),
        ];
        for detail in bad_details {
            let body = json!({
                "code": "worker_busy",
                "message": "Busy",
                "detail": detail,
            });
            let bytes = serde_json::to_vec(&body).unwrap();
            assert_eq!(
                read_control("bg_a", Action::Pause, &bytes),
                Err(ReadError::Malformed),
                "bad detail {detail}"
            );
            assert_eq!(
                read_control_state("bg_a", &bytes),
                Err(ReadError::Malformed),
                "bad detail {detail}"
            );
            let error = ErrorBody::new("worker_busy", "Busy").with_detail(detail);
            assert_eq!(
                read_control_reply("bg_a", Action::Pause, Err(CallError::Module(error.clone()))),
                Err(ReadError::Malformed)
            );
            assert_eq!(
                read_control_state_reply("bg_a", Err(CallError::Module(error))),
                Err(ReadError::Malformed)
            );
        }

        // Reading a refusal is pure and deterministic: reading it repeatedly
        // neither consumes it nor produces a retry or new params.
        let busy_sample = record("worker-busy.json");
        let bytes = body_of(&busy_sample);
        let first = read_control("bg_no_run", Action::Pause, &bytes);
        for _ in 0..3 {
            assert_eq!(read_control("bg_no_run", Action::Pause, &bytes), first);
        }
        assert!(matches!(
            first,
            Err(ReadError::Refused(Refusal::WorkerBusy {
                retry_after_ms: Some(1000)
            }))
        ));
    }

    #[test]
    fn requires_exact_expected_bg_execution_id_and_rejects_work_ids_and_stale_execution() {
        let body = both_shapes(&state_result("bg_exec_1", "running", json!(["pause"])));
        for bytes in &body {
            assert!(read_control_state("bg_exec_1", bytes).is_ok());

            // Another execution (stale or future run of the same work item).
            assert_eq!(
                read_control_state("bg_exec_2", bytes),
                Err(ReadError::WrongExecution)
            );
            // Prefixes are not exact ids, in either direction or case.
            assert_eq!(
                read_control_state("bg_exec", bytes),
                Err(ReadError::WrongExecution)
            );
            assert_eq!(
                read_control_state("bg_EXEC_1", bytes),
                Err(ReadError::WrongExecution)
            );
        }

        // Expected worker not a bg_ execution id is refused even before reading.
        let bad_expected = [
            "",
            " ",
            "bg_",
            "worker_control",
            "wi_1",
            "wi_bg_exec_1",
            "BG_exec_1",
            " bg_exec_1",
            "bg_exec_1 ",
            "bg_exec_1\n",
            "bg_exec/1",
            "bg_exec.1",
            "bg_é",
        ];
        for id in bad_expected {
            assert!(
                !is_execution_id(id),
                "{id:?} must not be a bg_ execution id"
            );
            assert_eq!(
                read_control_state(id, &body[0]),
                Err(ReadError::WrongExecution),
                "{id:?}"
            );
            let control_bytes = serde_json::to_vec(&json!({
                "result": {"worker": id, "state": "paused"}
            }))
            .unwrap();
            assert_eq!(
                read_control(id, Action::Pause, &control_bytes),
                Err(ReadError::WrongExecution),
                "read_control {id:?}"
            );
            assert_eq!(
                ControlStateParams::new(id),
                Err(ReadError::WrongExecution),
                "ControlStateParams {id:?}"
            );
            for action in ALL_ACTIONS {
                assert_eq!(
                    ControlParams::new(id, action),
                    Err(ReadError::WrongExecution),
                    "ControlParams {id:?} {action:?}"
                );
            }
        }

        // A body naming a wi_ work item or malformed id is refused even when
        // the caller passed that very same string as expected_worker.
        for bad_worker in [
            "wi_bg_exec_1",
            "wi_0123456789abcdef",
            "bg_",
            "not_bg",
            "bg_has space",
        ] {
            let status_body = state_result(bad_worker, "running", json!(["pause"]));
            for bytes in both_shapes(&status_body) {
                assert_eq!(
                    read_control_state(bad_worker, &bytes),
                    Err(ReadError::WrongExecution),
                    "status body worker {bad_worker:?}"
                );
                assert_eq!(
                    read_control_state("bg_exec_1", &bytes),
                    Err(ReadError::WrongExecution),
                    "status body worker {bad_worker:?} vs expected bg_exec_1"
                );
            }
            let control_body = json!({"worker": bad_worker, "state": "paused"});
            for bytes in both_shapes(&control_body) {
                assert_eq!(
                    read_control(bad_worker, Action::Pause, &bytes),
                    Err(ReadError::WrongExecution),
                    "control body worker {bad_worker:?}"
                );
            }
        }

        // Stale worker.control outcome: reply names an older/newer execution.
        let control_body = json!({"worker": "bg_exec_new", "state": "paused"});
        for bytes in both_shapes(&control_body) {
            assert!(read_control("bg_exec_new", Action::Pause, &bytes).is_ok());
            assert_eq!(
                read_control("bg_exec_old", Action::Pause, &bytes),
                Err(ReadError::WrongExecution)
            );
            assert_eq!(
                read_control("bg_exec", Action::Pause, &bytes),
                Err(ReadError::WrongExecution)
            );
        }

        // Typed params for a valid bg_ id have exactly the expected members.
        assert_eq!(
            serde_json::to_value(ControlStateParams::new("bg_exec_1").unwrap()).unwrap(),
            json!({"worker": "bg_exec_1"})
        );
        for action in ALL_ACTIONS {
            let params = ControlParams::new("bg_exec_1", action).unwrap();
            assert_eq!(
                serde_json::to_value(params).unwrap(),
                json!({"worker": "bg_exec_1", "action": action.as_str()})
            );
        }
    }

    #[test]
    fn worker_control_result_state_must_agree_with_the_action_asked() {
        let cases = [
            (
                Action::Pause,
                &["paused"][..],
                &["running", "resuming", "cancelled", "finished"][..],
            ),
            (
                Action::Resume,
                &["running", "resuming"][..],
                &["paused", "cancelled", "finished"][..],
            ),
            (
                Action::Cancel,
                &["cancelled"][..],
                &["running", "paused", "resuming", "finished"][..],
            ),
        ];
        for (action, good_states, bad_states) in cases {
            for &state_word in good_states {
                let body = json!({"worker": "bg_a", "state": state_word});
                for bytes in both_shapes(&body) {
                    let outcome = read_control("bg_a", action, &bytes).unwrap();
                    assert_eq!(outcome.worker, "bg_a");
                    assert_eq!(outcome.state.as_str(), state_word);
                }
            }
            for &state_word in bad_states {
                let body = json!({"worker": "bg_a", "state": state_word});
                for bytes in both_shapes(&body) {
                    assert_eq!(
                        read_control("bg_a", action, &bytes),
                        Err(ReadError::Malformed),
                        "{action:?} answered {state_word} must not count as success"
                    );
                }
            }
        }
    }

    #[test]
    fn unknown_states_actions_conflicts_and_bad_or_missing_facts_fail_closed() {
        // Unknown or badly typed state words never decode to Status or ControlOutcome.
        let bad_states = [
            json!("starting"),
            json!("queued"),
            json!("sleeping"),
            json!("stopping"),
            json!("paused "),
            json!("Running"),
            json!("RESUMING"),
            json!(""),
            json!(null),
            json!(1),
            json!(true),
            json!(["running"]),
            json!({}),
        ];
        for state in bad_states {
            let mut result = state_result("bg_a", "running", json!(["pause"]));
            result["state"] = state;
            for bytes in both_shapes(&result) {
                assert_eq!(
                    read_control_state("bg_a", &bytes),
                    Err(ReadError::Malformed)
                );
            }
            let control_result = json!({"worker": "bg_a", "state": result["state"]});
            for bytes in both_shapes(&control_result) {
                assert_eq!(
                    read_control("bg_a", Action::Pause, &bytes),
                    Err(ReadError::Malformed)
                );
            }
        }

        // Missing mandatory facts in control_state: actions, state or worker.
        for missing in ["actions", "state", "worker"] {
            let mut result = state_result("bg_a", "running", json!(["pause"]));
            result.as_object_mut().unwrap().remove(missing);
            for bytes in both_shapes(&result) {
                assert_eq!(
                    read_control_state("bg_a", &bytes),
                    Err(ReadError::Malformed),
                    "missing {missing} must not permit an action"
                );
            }
        }

        // Missing mandatory facts in worker.control: worker or state.
        for missing in ["worker", "state"] {
            let mut result = json!({"worker": "bg_a", "state": "paused"});
            result.as_object_mut().unwrap().remove(missing);
            for bytes in both_shapes(&result) {
                assert_eq!(
                    read_control("bg_a", Action::Pause, &bytes),
                    Err(ReadError::Malformed),
                    "control missing {missing} must fail"
                );
            }
        }

        // Bad types for actions or worker.
        for bad_actions in [
            json!(null),
            json!("pause"),
            json!({}),
            json!(true),
            json!(1),
            json!([1]),
            json!([null]),
            json!([true]),
            json!([{}]),
            json!([["pause"]]),
        ] {
            let result = state_result("bg_a", "running", bad_actions);
            for bytes in both_shapes(&result) {
                assert_eq!(
                    read_control_state("bg_a", &bytes),
                    Err(ReadError::Malformed)
                );
            }
        }
        for bad_worker_type in [
            json!(1),
            json!(null),
            json!(true),
            json!(["bg_a"]),
            json!({}),
        ] {
            let mut result = state_result("bg_a", "running", json!(["pause"]));
            result["worker"] = bad_worker_type.clone();
            for bytes in both_shapes(&result) {
                assert_eq!(
                    read_control_state("bg_a", &bytes),
                    Err(ReadError::Malformed)
                );
            }
            let control_result = json!({"worker": bad_worker_type, "state": "paused"});
            for bytes in both_shapes(&control_result) {
                assert_eq!(
                    read_control("bg_a", Action::Pause, &bytes),
                    Err(ReadError::Malformed)
                );
            }
        }

        // Actions that conflict with state, repeat, or mix pause with resume.
        let conflicting: [(State, Value); 17] = [
            (State::Running, json!(["resume"])),
            (State::Running, json!(["pause", "resume"])),
            (State::Running, json!(["resume", "cancel"])),
            (State::Paused, json!(["pause"])),
            (State::Paused, json!(["pause", "resume"])),
            (State::Paused, json!(["pause", "cancel"])),
            (State::Resuming, json!(["pause"])),
            (State::Resuming, json!(["resume"])),
            (State::Resuming, json!(["pause", "cancel"])),
            (State::Resuming, json!(["resume", "cancel"])),
            (State::Finished, json!(["pause"])),
            (State::Finished, json!(["cancel"])),
            (State::Finished, json!(["resume"])),
            (State::Cancelled, json!(["cancel"])),
            (State::Running, json!(["pause", "pause"])),
            (State::Paused, json!(["cancel", "cancel"])),
            (State::Running, json!(["pause", "cancel", "pause"])),
        ];
        for (state, actions) in conflicting {
            let state_word = state.as_str();
            let result = state_result("bg_a", state_word, actions);
            for bytes in both_shapes(&result) {
                assert_eq!(
                    read_control_state("bg_a", &bytes),
                    Err(ReadError::Malformed),
                    "conflicting actions {result} must fail closed"
                );
            }
        }

        // Unsupported or campaign actions as strings in actions or action param.
        let bad_action_words = [
            "stop",
            "kill",
            "abort",
            "restart",
            "pause_now",
            "cancel_now",
            "campaign_pause",
            "pause_campaign",
            "campaign",
            "Pause",
            "CANCEL",
            "pause ",
            "",
        ];
        for word in bad_action_words {
            let result = state_result("bg_a", "running", json!([word]));
            for bytes in both_shapes(&result) {
                assert_eq!(
                    read_control_state("bg_a", &bytes),
                    Err(ReadError::Malformed)
                );
            }
            assert!(
                serde_json::from_value::<Action>(json!(word)).is_err(),
                "{word}"
            );
        }
        assert_eq!(
            serde_json::from_value::<Action>(json!("pause")).unwrap(),
            Action::Pause
        );
        assert_eq!(
            serde_json::from_value::<Action>(json!("resume")).unwrap(),
            Action::Resume
        );
        assert_eq!(
            serde_json::from_value::<Action>(json!("cancel")).unwrap(),
            Action::Cancel
        );

        // Only listed actions are permitted, narrowed further by state; state
        // never widens the list and worker names are never special-cased.
        let pause_only = read_control_state(
            "bg_worker_control",
            &serde_json::to_vec(&state_result(
                "bg_worker_control",
                "running",
                json!(["pause"]),
            ))
            .unwrap(),
        )
        .unwrap();
        assert!(pause_only.permits(Action::Pause));
        assert!(!pause_only.permits(Action::Cancel));
        assert!(!pause_only.permits(Action::Resume));

        let cancel_only = read_control_state(
            "bg_unsupported_kind",
            &serde_json::to_vec(&state_result(
                "bg_unsupported_kind",
                "running",
                json!(["cancel"]),
            ))
            .unwrap(),
        )
        .unwrap();
        assert!(cancel_only.permits(Action::Cancel));
        assert!(!cancel_only.permits(Action::Pause));

        let cancelled_empty = read_control_state(
            "bg_a",
            &serde_json::to_vec(&state_result("bg_a", "cancelled", json!([]))).unwrap(),
        )
        .unwrap();
        assert_eq!(cancelled_empty.state, State::Cancelled);
        assert!(ALL_ACTIONS.iter().all(|&a| !cancelled_empty.permits(a)));

        // Unknown or cross-operation fields on the body are refused.
        for extra_key in ["campaign", "work", "route", "action", "extra"] {
            let mut result = state_result("bg_a", "running", json!(["pause"]));
            result[extra_key] = json!("unexpected");
            for bytes in both_shapes(&result) {
                assert_eq!(
                    read_control_state("bg_a", &bytes),
                    Err(ReadError::Malformed)
                );
            }
        }
        let control_with_actions =
            json!({"worker": "bg_a", "state": "paused", "actions": ["resume"]});
        for bytes in both_shapes(&control_with_actions) {
            assert_eq!(
                read_control("bg_a", Action::Pause, &bytes),
                Err(ReadError::Malformed)
            );
        }

        // Even a hand-built Status never permits a control its state forbids.
        let forged = Status {
            worker: "bg_a".to_owned(),
            paused_by: None,
            refusal: None,
            state: State::Finished,
            actions: vec![Action::Pause, Action::Resume, Action::Cancel],
            cancel_loses: None,
        };
        assert!(ALL_ACTIONS.iter().all(|&a| !forged.permits(a)));
        let forged_resuming = Status {
            worker: "bg_a".to_owned(),
            paused_by: None,
            refusal: None,
            state: State::Resuming,
            actions: vec![Action::Pause, Action::Resume, Action::Cancel],
            cancel_loses: None,
        };
        assert!(!forged_resuming.permits(Action::Pause));
        assert!(!forged_resuming.permits(Action::Resume));
        assert!(forged_resuming.permits(Action::Cancel));
    }

    #[test]
    fn cancel_loses_unknown_is_never_zero_and_bad_shapes_fail_closed() {
        let base = state_result("bg_checkout", "running", json!(["pause", "cancel"]));

        // Omitted and explicit null both mean Git could not tell (when `cancel`
        // is offered): possible loss, never a clean checkout or zero loss.
        for body_value in [
            base.clone(),
            json!({"worker": "bg_checkout", "state": "running", "actions": ["pause", "cancel"], "cancel_loses": null}),
        ] {
            for bytes in both_shapes(&body_value) {
                let status = read_control_state("bg_checkout", &bytes).unwrap();
                assert!(status.permits(Action::Cancel));
                assert_eq!(status.cancel_loses, None, "unknown loss must be None");
                assert!(status.cancel_loss_unknown());
                assert_ne!(
                    status.cancel_loses,
                    Some(CancelLoses {
                        commits: 0,
                        uncommitted: false,
                    }),
                    "unknown loss is not zero"
                );
            }
        }

        // When `cancel` is not offered, cancel is not permitted and loss is not
        // reported as an unknown-loss warning for an offered cancel either.
        let no_cancel = read_control_state(
            "bg_checkout",
            &serde_json::to_vec(&state_result("bg_checkout", "running", json!(["pause"]))).unwrap(),
        )
        .unwrap();
        assert!(!no_cancel.permits(Action::Cancel));
        assert_eq!(no_cancel.cancel_loses, None);
        assert!(!no_cancel.cancel_loss_unknown());

        // Explicit facts keep their exact numbers and booleans. Explicit zeros
        // are the only clean checkout and are distinct from unknown loss.
        for (commits, uncommitted) in [(0_u64, false), (0, true), (2, false), (7, true)] {
            let body_value = json!({
                "worker": "bg_checkout",
                "state": "running",
                "actions": ["pause", "cancel"],
                "cancel_loses": {"commits": commits, "uncommitted": uncommitted},
            });
            for bytes in both_shapes(&body_value) {
                let status = read_control_state("bg_checkout", &bytes).unwrap();
                assert_eq!(
                    status.cancel_loses,
                    Some(CancelLoses {
                        commits,
                        uncommitted,
                    })
                );
                assert!(!status.cancel_loss_unknown());
            }
        }

        // Partial, wrongly typed, or non-object cancel_loses fail closed: never
        // defaulted to 0/false, and never turned into None either.
        let bad_losses = [
            json!({}),
            json!({"commits": 0}),
            json!({"uncommitted": false}),
            json!({"commits": null, "uncommitted": false}),
            json!({"commits": 0, "uncommitted": null}),
            json!({"commits": "0", "uncommitted": false}),
            json!({"commits": -1, "uncommitted": false}),
            json!({"commits": 0.5, "uncommitted": false}),
            json!({"commits": 1.0, "uncommitted": false}),
            json!({"commits": true, "uncommitted": true}),
            json!({"commits": 1, "uncommitted": "true"}),
            json!({"commits": 1, "uncommitted": 1}),
            json!({"commits": 1, "uncommitted": 0}),
            json!(false),
            json!(true),
            json!(0),
            json!("none"),
            json!([]),
        ];
        for loss in bad_losses {
            let mut body_value = base.clone();
            body_value["cancel_loses"] = loss;
            for bytes in both_shapes(&body_value) {
                assert_eq!(
                    read_control_state("bg_checkout", &bytes),
                    Err(ReadError::Malformed),
                    "bad cancel_loses {body_value} must fail closed"
                );
            }
        }
    }

    #[test]
    fn envelopes_duplicate_keys_and_malformed_errors_fail_closed() {
        let valid = state_result("bg_a", "running", json!(["pause"]));
        for bytes in both_shapes(&valid) {
            assert!(read_control_state("bg_a", &bytes).is_ok());
        }

        let bad_envelopes = [
            json!({"result": {"result": valid}}),
            json!({"result": valid, "worker": "bg_a", "state": "running", "actions": ["pause"]}),
            json!({"result": valid, "code": "worker_finished", "message": "ended"}),
            json!({"result": valid, "extra": 1}),
            json!({"result": null}),
            json!({"result": []}),
            json!({"result": "running"}),
            json!(null),
            json!([]),
            json!(123),
            json!("paused"),
            json!(true),
        ];
        for body in bad_envelopes {
            let bytes = serde_json::to_vec(&body).unwrap();
            assert_eq!(
                read_control_state("bg_a", &bytes),
                Err(ReadError::Malformed),
                "bad envelope {body}"
            );
        }

        let bad_raw: &[&[u8]] = &[
            b"",
            br#"not json"#,
            br#"{"result":"#,
            br#"{"worker":"bg_a","worker":"bg_b","state":"running","actions":[]}"#,
            br#"{"worker":"bg_a","state":"finished","state":"running","actions":["pause"]}"#,
            br#"{"worker":"bg_a","state":"running","actions":[],"actions":["pause"]}"#,
            br#"{"worker":"bg_a","state":"running","actions":["cancel"],"cancel_loses":{"commits":9,"commits":0,"uncommitted":false}}"#,
            br#"{"result":{"worker":"bg_a","state":"running","actions":[]},"result":{"worker":"bg_a","state":"running","actions":["pause"]}}"#,
            br#"{"worker":"bg_a","state":"running","actions":[1e999]}"#,
        ];
        for &raw in bad_raw {
            assert_eq!(
                read_control_state("bg_a", raw),
                Err(ReadError::Malformed),
                "raw body must fail: {}",
                String::from_utf8_lossy(raw)
            );
        }

        // Error frames inside bodies: flat and nested, typed codes and unknown codes.
        let nested_busy = json!({"error": {"code": "pause_unsupported", "message": "no pause"}});
        assert_eq!(
            read_control(
                "bg_a",
                Action::Pause,
                &serde_json::to_vec(&nested_busy).unwrap()
            ),
            Err(ReadError::Refused(Refusal::PauseUnsupported))
        );
        let unknown_code = json!({"code": "some_future_refusal", "message": "Later."});
        for bytes in both_shapes(&unknown_code) {
            // Error bodies inside result wrappers also decode as refusals, never as Status.
            let got = read_control_state("bg_a", &bytes);
            assert!(matches!(
                got,
                Err(ReadError::Refused(Refusal::Other { ref code, .. })) if code == "some_future_refusal"
            ));
        }

        let malformed_errors = [
            json!({"error": {"code": "worker_finished"}, "extra": 1}),
            json!({"error": "worker_finished"}),
            json!({"error": []}),
            json!({"code": 123, "message": "bad code type"}),
            json!({"code": "", "message": "empty code"}),
            json!({"code": "   ", "message": "blank code"}),
            json!({"code": "worker_finished", "message": 42}),
            json!({"code": "worker_finished", "message": "gone", "extra": 1}),
            json!({"code": "worker_finished", "message": "gone", "state": "paused", "actions": ["resume"]}),
            json!({"code": "worker_finished", "worker": "bg_a"}),
        ];
        for body in malformed_errors {
            let bytes = serde_json::to_vec(&body).unwrap();
            assert_eq!(
                read_control("bg_a", Action::Pause, &bytes),
                Err(ReadError::Malformed)
            );
            assert_eq!(
                read_control_state("bg_a", &bytes),
                Err(ReadError::Malformed)
            );
        }

        // Transport-level failures without a module refusal give Unanswered and
        // never retry or produce a worker fact.
        for error in [
            CallError::OutcomeUnknown(Box::new(std::io::Error::other("timed out"))),
            CallError::RouteDead(Box::new(ErrorBody::new("route_closed", "route closed"))),
            crate::wire::no_link(),
        ] {
            assert_eq!(
                read_control_reply("bg_a", Action::Pause, Err(error)),
                Err(ReadError::Unanswered)
            );
        }
        assert_eq!(
            read_control_state_reply(
                "bg_a",
                Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
                    "timed out"
                )))),
            ),
            Err(ReadError::Unanswered)
        );
        // A non-module error repeated never turns into an answer or retry.
        for _ in 0..2 {
            assert_eq!(
                read_control_reply(
                    "bg_a",
                    Action::Pause,
                    Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
                        "again"
                    )))),
                ),
                Err(ReadError::Unanswered)
            );
        }

        // Stale or non-bg_ expected id also applies to the _reply entry points.
        let other_exec = state_result("bg_other", "running", json!(["pause"]));
        assert_eq!(
            read_control_state_reply("bg_a", Ok(serde_json::to_vec(&other_exec).unwrap())),
            Err(ReadError::WrongExecution)
        );
        assert_eq!(
            read_control_reply("wi_a", Action::Pause, Ok(body_of(&record("pause.json")))),
            Err(ReadError::WrongExecution)
        );

        // Display and Error::source support ordinary error propagation.
        let err = ReadError::Refused(Refusal::CampaignWorker);
        assert!(std::error::Error::source(&err).is_some());
        assert_eq!(err.to_string(), "refused: campaign_worker");
        assert_eq!(
            ReadError::Malformed.to_string(),
            "malformed worker control reply"
        );
    }

    #[test]
    fn absent_or_null_execution_id_means_no_control_attempt_and_never_wi() {
        // Models `executions[i].executionId` of a work row: an optional string
        // that is absent or JSON null when this item has no execution.
        #[derive(serde::Deserialize)]
        struct ExecutionEntry {
            #[serde(rename = "executionId")]
            execution_id: Option<String>,
        }

        let present: ExecutionEntry =
            serde_json::from_value(json!({"executionId": "bg_exec_42"})).unwrap();
        assert_eq!(present.execution_id.as_deref(), Some("bg_exec_42"));

        let params = ControlStateParams::for_execution(present.execution_id.as_deref())
            .unwrap()
            .expect("a present bg_ execution id builds read params");
        assert_eq!(params.worker, "bg_exec_42");
        assert_eq!(
            serde_json::to_value(params).unwrap(),
            json!({"worker": "bg_exec_42"})
        );
        for action in ALL_ACTIONS {
            let params = ControlParams::for_execution(present.execution_id.as_deref(), action)
                .unwrap()
                .expect("a present bg_ execution id builds write params");
            assert_eq!(params.worker, "bg_exec_42");
            assert_eq!(params.action, action);
        }

        // Both an absent `executionId` key and an explicit JSON null deserialize
        // to None and yield Ok(None): no params, so no control attempt at all.
        for entry_value in [json!({}), json!({"executionId": null})] {
            let entry: ExecutionEntry = serde_json::from_value(entry_value).unwrap();
            assert_eq!(entry.execution_id, None);
            assert_eq!(ControlStateParams::for_execution(None), Ok(None));
            for action in ALL_ACTIONS {
                assert_eq!(ControlParams::for_execution(None, action), Ok(None));
            }
            assert_eq!(
                ControlStateParams::for_execution(entry.execution_id.as_deref()),
                Ok(None)
            );
        }

        // A work item id (`wi_…`) in that slot is never accepted as an execution
        // id: Err, never params that could be sent to control by work id.
        for work_id in [
            "wi_exec_42",
            "wi_0123456789abcdef",
            "wi_bg_exec_42",
            "bg_",
            "",
        ] {
            assert_eq!(
                ControlStateParams::for_execution(Some(work_id)),
                Err(ReadError::WrongExecution),
                "{work_id} must not build state params"
            );
            for action in ALL_ACTIONS {
                assert_eq!(
                    ControlParams::for_execution(Some(work_id), action),
                    Err(ReadError::WrongExecution),
                    "{work_id} must not build control params for {action:?}"
                );
            }
        }
    }
}
