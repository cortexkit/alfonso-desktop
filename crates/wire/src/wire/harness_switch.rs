//! Moving an Alfonso to another harness, the program its chat runs in
//! (OpenCode, Claude Code, Antigravity, Pi or Model Runner). Prefrontal runs
//! the whole move, and says before it starts how the chat's history goes
//! along ([`History`]): copied whole into the new chat, or only the messages
//! in use, with the older ones left where they were written.
//! The app starts it (`agent.switch_harness`), may stop it before its memory
//! moves (`agent.switch_harness_cancel`), and follows its steps
//! (`agent.switch_status` once, `agent.switch_status_watch` while the
//! Alfonso's details or chat are in sight), and reads where a move may go
//! (`agent.switch_targets`, once as the details open). Prefrontal's fleet row
//! carries a short summary of an open move ([`FleetSwitch`]), which is all
//! the rail reads.
//!
//! Unary replies come wrapped in `{"result": …}`, as Prefrontal's other
//! replies do; the watch's notices come bare, as its other watch notices do.
//! Prefrontal's lists of move states, step names, step states and stop codes
//! may gain words: a word this app doesn't know is kept as it came, and never
//! costs the rest of the record.

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer, SubscribeOptions};

use super::agent_details::{Failure, Request, reply};
use super::conn::{Conn, Watch};
use super::{Op, call_options, call_routing, out_of_reach};

/// Prefrontal's names for the harnesses a move goes between.
pub const OPENCODE: &str = "opencode2";
pub const CLAUDE_CODE: &str = "claude-code";
pub const MODEL_RUNNER: &str = "broca";
pub const ANTIGRAVITY: &str = "antigravity";
pub const PI: &str = "pi";

/// The runner routing lists a harness's models under: Thalamus's runner hosts
/// OpenCode and Claude Code, and Model Runner is a runner of its own. None
/// for a harness a move can't reach.
pub fn choices_runner(harness: &str) -> Option<&'static str> {
    match harness {
        OPENCODE | CLAUDE_CODE => Some("thalamus-harness"),
        MODEL_RUNNER => Some("broca"),
        _ => None,
    }
}

/// The `route.head_choices` request that lists the models routing serves on
/// `harness`. It always names the harness: a runner-wide list would offer
/// models the destination can't run, which Prefrontal would then refuse.
pub fn choices_params(harness: &str) -> Option<Value> {
    Some(choices_params_under(choices_runner(harness)?, harness))
}

/// The same request with the runner named by the caller, as Prefrontal's
/// list of move targets names it for each harness.
pub fn choices_params_under(runner: &str, harness: &str) -> Value {
    json!({"runner_module": runner, "harness": harness})
}

/// Reads what routing serves on `harness` through a supplied sender.
pub async fn read_choices_using<F, Fut>(
    harness: &str,
    call: F,
) -> Result<super::head_model::Choices, String>
where
    F: FnOnce(Value) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
{
    let Some(params) = choices_params(harness) else {
        return Err(format!("no runner lists models for {harness}"));
    };
    choices_reply(call(params).await)
}

/// Routing's list, or its reason in words for the person.
pub fn choices_reply(
    result: Result<Vec<u8>, CallError>,
) -> Result<super::head_model::Choices, String> {
    match result {
        Ok(bytes) => super::head_model::choices(&bytes),
        Err(CallError::Module(refusal)) => Err(refusal.message),
        Err(error) => Err(out_of_reach("Routing", &error)),
    }
}

pub async fn read_choices(
    consumer: &SubcConsumer,
    harness: &str,
) -> Result<super::head_model::Choices, String> {
    read_choices_using(harness, |params| async move {
        call_routing(consumer, Op::RoutingHeadChoices, &params, call_options()).await
    })
    .await
}

/// A model as Prefrontal names it in a move.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct ModelRef {
    pub provider: String,
    pub model: String,
}

/// The start of a move to `harness` with `model`, which one press authorises.
/// `notice_shown` says that the target's [`Target::notice`] stood on the page
/// that was pressed; Prefrontal refuses such a move without it.
pub fn start(agent: &str, harness: &str, model: &ModelRef, notice_shown: bool) -> Request {
    let mut params = json!({
        "agentId": agent,
        "harness": harness,
        "model": {"provider": model.provider, "model": model.model},
    });
    if notice_shown {
        params["noticeShown"] = json!(true);
    }
    Request::new(Op::CoreAgentSwitchHarness, agent, params)
}

/// Stopping the move `switch_id` of `agent`, which one press authorises.
pub fn cancel(agent: &str, switch_id: &str) -> Request {
    Request::new(
        Op::CoreAgentSwitchHarnessCancel,
        agent,
        json!({"switchId": switch_id}),
    )
}

/// One read of `agent`'s move.
pub fn status(agent: &str) -> Request {
    Request::new(Op::CoreAgentSwitchStatus, agent, json!({"agentId": agent}))
}

pub fn watch_params(agent: &str) -> Value {
    json!({"agentId": agent})
}

/// One read of where `agent` may move: every harness Prefrontal's move
/// knows, each with whether a move there would start now.
pub fn targets(agent: &str) -> Request {
    Request::new(Op::CoreAgentSwitchTargets, agent, json!({"agentId": agent}))
}

/// How a chat's history goes along with a move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum History {
    /// The whole chat is copied into the new one.
    Copy,
    /// The older messages stay where they were written, and only the
    /// messages in use move.
    Sealed,
    /// A way this app doesn't know, and so can't explain before the person
    /// starts it.
    Other(String),
}

impl History {
    fn read(kind: String) -> Self {
        match kind.as_str() {
            "copy" => Self::Copy,
            "sealed" => Self::Sealed,
            _ => Self::Other(kind),
        }
    }
}

/// One harness Prefrontal's move knows, as `agent.switch_targets` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// Prefrontal's id for the harness, which may be one this app doesn't
    /// know.
    pub harness: String,
    /// The runner routing lists the harness's models under.
    pub runner_module: String,
    /// The harness's name as Prefrontal gives it, which the app shows.
    pub title: String,
    /// Whether a move there would start now.
    pub offered: bool,
    /// For one that isn't offered, the code `agent.switch_harness` would
    /// refuse a move there with, kept as it came.
    pub reason: Option<String>,
    /// For `move_unavailable`, the ids of the modules a move there still
    /// needs, once per missing operation, as the refusal's detail lists
    /// them. Empty when the entry carries no readable list.
    pub missing: Vec<String>,
    /// How the history would go along; none when Prefrontal doesn't say,
    /// as one older than the choice between the two doesn't.
    pub history: Option<History>,
    /// What the person reads before the first move that leaves this chat's
    /// older messages in place, in Prefrontal's words.
    pub notice: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTarget {
    harness: String,
    runner_module: String,
    title: String,
    offered: bool,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    detail: Option<Value>,
    /// Only an offered entry of a Prefrontal that knows both ways has it.
    #[serde(default)]
    history: Option<String>,
    /// Only a chat's first move of that kind has one.
    #[serde(default)]
    notice: Option<String>,
}

impl From<RawTarget> for Target {
    fn from(raw: RawTarget) -> Self {
        let missing = raw
            .reason
            .as_deref()
            .and_then(|code| move_unavailable(code, raw.detail.as_ref()))
            .map(|detail| {
                detail
                    .missing
                    .into_iter()
                    .map(|entry| entry.module)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            harness: raw.harness,
            runner_module: raw.runner_module,
            title: raw.title,
            offered: raw.offered,
            reason: raw.reason,
            missing,
            history: raw.history.map(History::read),
            notice: raw.notice.filter(|notice| !notice.trim().is_empty()),
        }
    }
}

/// Why the list of targets wasn't read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetsFailure {
    /// Prefrontal doesn't give the list at all: it is older than the list,
    /// so the app falls back to its own fixed rule of where a move goes.
    NotOffered,
    /// Any other refusal, no answer, or a reply this app can't read. A
    /// later read may work.
    Failed,
}

/// `agent.switch_targets`'s answer, in Prefrontal's order. An entry this
/// app can't read is logged and left out, and the rest still show.
pub fn targets_reply(result: Result<Vec<u8>, CallError>) -> Result<Vec<Target>, TargetsFailure> {
    #[derive(Deserialize)]
    struct Raw {
        targets: Vec<Value>,
    }
    // A paired computer whose Prefrontal is older doesn't share the read
    // over the pairing at all, which says the same as a refusal of it.
    let older = match &result {
        Err(CallError::Module(refusal)) => super::not_offered(&refusal.code),
        Err(error) => super::conn::ReadNotShared::from_call(error).is_some(),
        Ok(_) => false,
    };
    match reply::<Raw>(Op::CoreAgentSwitchTargets, result) {
        Ok(raw) => Ok(raw
            .targets
            .into_iter()
            .filter_map(|entry| match RawTarget::deserialize(&entry) {
                Ok(raw) => Some(raw.into()),
                Err(error) => {
                    log_line!("harness move: skipped a move target: {error}");
                    None
                }
            })
            .collect()),
        Err(_) if older => Err(TargetsFailure::NotOffered),
        Err(_) => Err(TargetsFailure::Failed),
    }
}

/// Prefrontal's answer to an accepted start.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Started {
    #[serde(rename = "switchId")]
    pub switch_id: String,
}

/// Why a move couldn't start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartFailure {
    /// The Fonso is frozen for a move between computers, not between harnesses.
    FonsoMoving,
    /// Modules the move needs aren't ready (`move_unavailable` with a
    /// readable list): their ids as Prefrontal lists them, once per missing
    /// operation, and whether trying again soon may work.
    MoveUnavailable {
        modules: Vec<String>,
        retryable: bool,
    },
    /// Any other refusal, or no answer.
    Other(Failure),
}

impl StartFailure {
    /// [`Failure::after`], for a start.
    pub fn after(self, uncertain: bool) -> Self {
        match self {
            Self::Other(failure) => Self::Other(failure.after(uncertain)),
            missing => missing,
        }
    }
}

#[derive(Deserialize)]
struct MoveUnavailable {
    missing: Vec<MoveRequirement>,
    retryable: bool,
}

#[derive(Deserialize)]
struct MoveRequirement {
    module: String,
    operation: String,
}

fn move_unavailable(code: &str, detail: Option<&Value>) -> Option<MoveUnavailable> {
    if code != "move_unavailable" {
        return None;
    }
    MoveUnavailable::deserialize(detail?).ok()
}

/// An accepted start, or why it couldn't start. The dialog needs the missing
/// modules; the service's own message and individual operations stay in the log.
pub fn start_reply(result: Result<Vec<u8>, CallError>) -> Result<Started, StartFailure> {
    if result
        .as_ref()
        .err()
        .and_then(super::change_move::Refusal::from_error)
        == Some(super::change_move::Refusal::Moving)
    {
        return Err(StartFailure::FonsoMoving);
    }
    let unavailable = if let Err(CallError::Module(refusal)) = &result
        && let Some(detail) = move_unavailable(&refusal.code, refusal.detail.as_ref())
    {
        let missing: Vec<_> = detail
            .missing
            .iter()
            .map(|entry| format!("{}:{}", entry.module, entry.operation))
            .collect();
        log_line!(
            "{}: missing requirements: {} (retryable: {})",
            Op::CoreAgentSwitchHarness.name(),
            missing.join(", "),
            detail.retryable
        );
        Some(StartFailure::MoveUnavailable {
            modules: detail
                .missing
                .into_iter()
                .map(|entry| entry.module)
                .collect(),
            retryable: detail.retryable,
        })
    } else {
        None
    };
    reply(Op::CoreAgentSwitchHarness, result)
        .map_err(|failure| unavailable.unwrap_or(StartFailure::Other(failure)))
}

/// The move a stop left behind, or a refusal such as
/// `switch_not_cancellable` once the move is past the point where a stop
/// takes effect.
pub fn cancel_reply(result: Result<Vec<u8>, CallError>) -> Result<Option<Switch>, Failure> {
    let held: Holder = reply(Op::CoreAgentSwitchHarnessCancel, result)?;
    Ok(held.switch)
}

/// `agent.switch_status`'s answer: the Alfonso's move, or none open.
pub fn status_reply(result: Result<Vec<u8>, CallError>) -> Result<Option<Switch>, Failure> {
    let held: Holder = reply(Op::CoreAgentSwitchStatus, result)?;
    Ok(held.switch)
}

/// A reply or notice that carries one move, or `null` for none open.
#[derive(Deserialize)]
struct Holder {
    #[serde(deserialize_with = "readable_record")]
    switch: Option<Switch>,
}

fn readable_record<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Switch>, D::Error> {
    let value = Value::deserialize(d)?;
    read_record(value).map_err(serde::de::Error::custom)
}

fn read_record(value: Value) -> Result<Option<Switch>, String> {
    if value.is_null() {
        return Ok(None);
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(|error| format!("a move this app cannot read: {error}"))
}

/// How a move stands.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum State {
    Running,
    Done,
    /// Stopped before its memory moved: the Alfonso carries on as before.
    Aborted,
    /// Past the point of no return, a step kept failing: the Alfonso stays
    /// paused until the move finishes.
    Stuck,
    Other(String),
}

impl State {
    /// Whether the move is still open: only `done` and `aborted` close it,
    /// so a word this app doesn't know reads as open, as Prefrontal's fleet
    /// row lists a move until it closes.
    pub fn open(&self) -> bool {
        !matches!(self, Self::Done | Self::Aborted)
    }
}

impl<'de> Deserialize<'de> for State {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "running" => Self::Running,
            "done" => Self::Done,
            "aborted" => Self::Aborted,
            "stuck" => Self::Stuck,
            other => Self::Other(other.into()),
        })
    }
}

/// One step of a move, by Prefrontal's name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum StepName {
    /// The older messages are prepared to stay where they are, while the
    /// Alfonso keeps working. Only a move that leaves them has it.
    Seal,
    Hold,
    WrapUp,
    Translate,
    /// The messages in use are collected, in a move that leaves the older
    /// ones in place.
    Export,
    /// A move onto Model Runner has it, and any move that leaves the older
    /// messages in place.
    Import,
    Check,
    MoveMemory,
    /// AFT copies the old chat's undo history and checkpoints to the new one.
    CodeHistory,
    FirstView,
    Start,
    /// The old session is closed once the new chat runs.
    Leave,
    Other(String),
}

impl StepName {
    fn read(name: &str) -> Self {
        match name {
            "seal" => Self::Seal,
            "hold" => Self::Hold,
            "wrap_up" => Self::WrapUp,
            "translate" => Self::Translate,
            "export" => Self::Export,
            "import" => Self::Import,
            "check" => Self::Check,
            "move_memory" => Self::MoveMemory,
            "code_history" => Self::CodeHistory,
            "first_view" => Self::FirstView,
            "start" => Self::Start,
            "leave" => Self::Leave,
            other => Self::Other(other.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum StepState {
    Pending,
    Running,
    /// Waiting on an account, on capacity, or for the Alfonso's turn to end.
    Waiting,
    Done,
    Failed,
    Other(String),
}

impl<'de> Deserialize<'de> for StepState {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "pending" => Self::Pending,
            "running" => Self::Running,
            "waiting" => Self::Waiting,
            "done" => Self::Done,
            "failed" => Self::Failed,
            other => Self::Other(other.into()),
        })
    }
}

/// How far a step has come: `done` of `total` messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Figures {
    pub done: u64,
    pub total: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "RawStep")]
pub struct Step {
    pub name: StepName,
    pub state: StepState,
    /// When a waiting step goes on, when it knows.
    pub until_ms: Option<i64>,
    /// How far it has come: the wrap-up, from the summarizer read Prefrontal
    /// passes on, and preparing the older messages, from Prefrontal's count.
    pub figures: Option<Figures>,
    /// Why the wrap-up waits, in the service's sentence for the person: often
    /// they can end the wait by a setting.
    pub why: Option<String>,
    /// Only the reason code is used for display. A wait with no reported
    /// reason can be a queue draining rather than a turn in progress.
    pub blocker: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawStep {
    name: String,
    state: StepState,
    /// Only a waiting step that knows when it goes on says until when.
    #[serde(default)]
    until_ms: Option<i64>,
    /// The wrap-up step carries Magic Context's summarizer read, and
    /// preparing the older messages a count of them.
    #[serde(default)]
    progress: Option<Value>,
    /// A step can be waiting before the runner supplies a reason.
    #[serde(default)]
    blocker: Option<Value>,
}

impl TryFrom<RawStep> for Step {
    type Error = String;

    fn try_from(raw: RawStep) -> Result<Self, String> {
        let progress = raw.progress.as_ref();
        let count = |part: Option<&Value>, key: &str| part?.get(key)?.as_u64();
        let wrap_up = progress.and_then(|progress| progress.get("wrapup"));
        let figures = count(wrap_up, "done_messages")
            .zip(count(wrap_up, "total_messages"))
            .or_else(|| count(progress, "done").zip(count(progress, "total")))
            .map(|(done, total)| Figures { done, total });
        Ok(Self {
            name: StepName::read(&raw.name),
            state: raw.state,
            until_ms: raw.until_ms,
            figures,
            why: progress.and_then(super::summarizer::why).map(str::to_owned),
            blocker: raw.blocker.as_ref().and_then(|b| {
                b.get("text")?.as_str()?;
                Some(b.get("code")?.as_str()?.to_owned())
            }),
        })
    }
}

/// Why a move ended without arriving. The app words `code` itself, except
/// where a part of CortexKit is the reason ([`Stopped::told`]).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Stopped {
    pub code: String,
    /// Prefrontal pairs every code with a sentence. The app needs it for few of
    /// them, so a stop without one still reads.
    #[serde(default)]
    pub message: Option<String>,
    /// What more Prefrontal knows of the stop. Most stops carry none.
    #[serde(default)]
    pub detail: Option<StopDetail>,
}

/// What more a stop says of itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct StopDetail {
    /// Why the step stopped, in Prefrontal's own word. A detail with other
    /// members and no reason still reads.
    #[serde(default)]
    pub reason: Option<String>,
    /// The part of CortexKit that refused the step or didn't answer; only a
    /// stop that is about one names it.
    #[serde(default)]
    pub module: Option<String>,
    /// That part's own words, and the code beside them: often technical, so
    /// they are only logged. Not every such stop has them.
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub code: Option<String>,
}

impl Stopped {
    /// A named module or a spending limit can explain why the move stopped.
    /// The failed step alone cannot say what needs to change before a retry.
    pub fn told(&self) -> Option<&str> {
        let detail = self.detail.as_ref()?;
        let limit =
            self.code == "wrap_up_failed" && detail.reason.as_deref() == Some("spend_limit");
        if detail.module.is_none() && !limit {
            return None;
        }
        self.message.as_deref().filter(|told| !told.is_empty())
    }

    /// Whether Prefrontal gave the step up because it made no progress for
    /// an hour, which is how long it waits before it stops a move.
    pub fn stalled(&self) -> bool {
        self.detail
            .as_ref()
            .and_then(|detail| detail.reason.as_deref())
            == Some("no_progress")
    }
}

/// Where a move goes from or to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct End {
    pub harness: String,
    /// The fleet row's summary names only the harness.
    #[serde(default)]
    pub model: Option<ModelRef>,
}

/// One move, as `agent.switch_status` and its watch give it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Switch {
    pub switch_id: String,
    pub agent_id: String,
    /// Where the move started. The app reads it only to name what the
    /// Alfonso carries on with after a stop, so a record without it shows.
    #[serde(default)]
    pub from: Option<End>,
    pub to: End,
    pub state: State,
    /// The step under way. A record without it is shown from its steps.
    #[serde(default)]
    pub step: Option<String>,
    /// One step this app can't read is left out, not the whole record.
    #[serde(default, deserialize_with = "readable_steps")]
    pub steps: Vec<Step>,
    /// Stop shows only while Prefrontal says a stop still takes effect, so
    /// a record that doesn't say offers none.
    #[serde(default)]
    pub cancellable: bool,
    /// Present only once the move stopped or is stuck.
    #[serde(default)]
    pub stopped: Option<Stopped>,
    /// When it ended. One that ended without a time counts as an old one.
    #[serde(default)]
    pub ended_at_ms: Option<i64>,
}

/// How long a move that stopped still shows to somebody who wasn't there when
/// it did: long enough for the next morning.
const STOPPED_STAYS_MS: i64 = 24 * 60 * 60 * 1000;

impl Switch {
    /// The step under way: the one Prefrontal names, else the first that
    /// hasn't finished.
    pub fn current(&self) -> Option<&Step> {
        let named = self.step.as_deref().map(StepName::read);
        named
            .and_then(|name| self.steps.iter().find(|step| step.name == name))
            .or_else(|| self.steps.iter().find(|step| step.state != StepState::Done))
    }

    /// Whether it stopped, and not longer ago than [`STOPPED_STAYS_MS`].
    fn stopped_lately(&self, at_ms: i64) -> bool {
        self.state == State::Aborted
            && self
                .ended_at_ms
                .is_some_and(|ended| at_ms.saturating_sub(ended) < STOPPED_STAYS_MS)
    }

    /// The step that failed, when one did.
    pub fn failed(&self) -> Option<&Step> {
        self.steps
            .iter()
            .find(|step| step.state == StepState::Failed)
    }
}

fn readable_steps<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Step>, D::Error> {
    let steps: Option<Vec<Value>> = Option::deserialize(d)?;
    Ok(steps
        .unwrap_or_default()
        .into_iter()
        .filter_map(|step| match serde_json::from_value(step) {
            Ok(step) => Some(step),
            Err(error) => {
                log_line!("harness move: skipped a step: {error}");
                None
            }
        })
        .collect())
}

/// The summary of an open move on Prefrontal's fleet row. Prefrontal leaves
/// the member out once the move has closed, and a patch sets it to `null`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FleetSwitch {
    pub switch_id: String,
    pub state: State,
    pub to: End,
}

impl FleetSwitch {
    /// Whether the row says a move is open, stuck included.
    pub fn open(&self) -> bool {
        self.state.open()
    }
}

/// A fleet row's move summary, or none when this app can't read it, which
/// is logged: the summary only adds a line to the rail, so it must never
/// cost the row it rides on.
pub(crate) fn readable_fleet_switch<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<FleetSwitch>, D::Error> {
    let value: Option<Value> = Option::deserialize(d)?;
    Ok(value.and_then(|value| match serde_json::from_value(value) {
        Ok(summary) => Some(summary),
        Err(error) => {
            log_line!("fleet: skipped a harness move summary: {error}");
            None
        }
    }))
}

/// One notice of `agent.switch_status_watch`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The move as it stands when the watch opens, or none open.
    Resync(Option<Switch>),
    /// The move after a change, or none open.
    Changes(Option<Switch>),
    /// A kind this app doesn't know, which it passes over.
    Other(String),
}

/// A watch notice, which Prefrontal sends bare.
pub fn notice(bytes: &[u8]) -> Result<Notice, String> {
    #[derive(Deserialize)]
    struct Raw {
        kind: String,
        /// Every notice of Prefrontal's carries the member; `null` is no
        /// open move. A kind this app doesn't know may leave it out.
        #[serde(default)]
        switch: Value,
    }
    let raw: Raw = serde_json::from_slice(bytes)
        .map_err(|error| format!("a move notice this app cannot read: {error}"))?;
    Ok(match raw.kind.as_str() {
        "resync" => Notice::Resync(read_record(raw.switch)?),
        "changes" => Notice::Changes(read_record(raw.switch)?),
        _ => Notice::Other(raw.kind),
    })
}

/// A followed move status watch.
pub struct StatusWatch(Watch);

impl StatusWatch {
    /// The next notice, `None` once the stream ended cleanly, or how it
    /// failed. A notice this app can't read is logged and passed over.
    pub async fn next(&mut self) -> Result<Option<Notice>, CallError> {
        loop {
            match self.0.next().await {
                Some(bytes) => match notice(&bytes) {
                    Ok(notice) => return Ok(Some(notice)),
                    Err(error) => log_line!("harness move: {error}"),
                },
                None => return self.0.ended().await.map(|()| None),
            }
        }
    }
}

pub async fn watch(conn: &Conn, agent: &str) -> Result<StatusWatch, CallError> {
    conn.watch(
        Op::CoreAgentSwitchStatusWatch,
        &watch_params(agent),
        SubscribeOptions::default(),
    )
    .await
    .map(StatusWatch)
}

/// What the app holds of one Alfonso's move while it follows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Followed {
    /// Whether the watch has answered: until it has, the app can't tell an
    /// open move from none.
    pub read: bool,
    /// An open move, or one that ended while the app followed it.
    pub record: Option<Switch>,
    /// The move a press here started, which may end before the watch has
    /// shown it open.
    pub started: Option<String>,
}

impl Followed {
    /// Takes a move as Prefrontal now gives it, at `at_ms`. A move that ended
    /// is kept when it was seen open. One that arrived before the app followed
    /// it is no news: the Fonso runs where it was sent. One that stopped is
    /// news for a day, because nothing else tells the person that the Fonso
    /// stayed where it was. A `null` after an ending keeps the ending, which
    /// shows until the app stops following.
    pub fn apply(&mut self, now: Option<Switch>, at_ms: i64) -> bool {
        let held = self.record.as_ref();
        let next = match now {
            Some(record) if record.state.open() => Some(record),
            Some(record)
                if held.is_some_and(|held| held.switch_id == record.switch_id)
                    || self.started.as_ref() == Some(&record.switch_id)
                    || record.stopped_lately(at_ms) =>
            {
                Some(record)
            }
            Some(_) => None,
            None => held.filter(|held| !held.state.open()).cloned(),
        };
        if let Some(record) = &next
            && let Some(stopped) = &record.stopped
            && held.and_then(|held| held.stopped.as_ref()) != Some(stopped)
        {
            let detail = stopped.detail.as_ref();
            let own = |member: fn(&StopDetail) -> &Option<String>| {
                detail.and_then(|detail| member(detail).as_deref())
            };
            log_line!(
                "harness move {} {:?}: {}: {} [{} {}: {}]",
                record.switch_id,
                record.state,
                stopped.code,
                stopped.message.as_deref().unwrap_or(""),
                own(|detail| &detail.module).unwrap_or("-"),
                own(|detail| &detail.code).unwrap_or("-"),
                own(|detail| &detail.message).unwrap_or("-"),
            );
        }
        let changed = !self.read || next != self.record;
        self.read = true;
        self.record = next;
        changed
    }

    /// The move held, when it is still open.
    pub fn open(&self) -> Option<&Switch> {
        self.record.as_ref().filter(|record| record.state.open())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod targets_tests;
