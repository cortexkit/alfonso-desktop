//! A newer plan waiting for an Alfonso a runner hosts, what changed in it,
//! and applying it at once (Prefrontal's plan-change view).
//!
//! An Alfonso's plan is what its model is given before the conversation: the
//! system text each module writes, its persona, its tools and its model. A
//! changed plan can wait until the runner next rebuilds its prompt cache.
//! The fleet row says that one waits (`plan`, patched like every other field
//! and absent while none waits); `runner_head.pending_changes` says what changed; and
//! `runner_head.flush` asks the runner to use it on the next run, or, with
//! `when: "next_view"`, at its next context reduction. Acceptance
//! is not application: even an idle runner still has its previous plan until
//! that run starts.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::agent_details::Request;
use super::head_model::Selection;
use super::{Op, decode, describe_core, maybe_sent, out_of_reach};
use crate::gate::Operation;

/// When a waiting plan applies by itself, in Prefrontal's word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Applies {
    /// At the runner's next prompt-cache rebuild.
    Rebuild,
    /// From the Alfonso's next run.
    NextRun,
}

fn readable_applies<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Applies>, D::Error> {
    Ok(match Option::<String>::deserialize(d)?.as_deref() {
        Some("rebuild") => Some(Applies::Rebuild),
        Some("next_run") => Some(Applies::NextRun),
        Some(other) => {
            // Fleet watches can repeat the same value; log each unknown word once.
            static LOGGED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
            if LOGGED.lock().unwrap().insert(other.to_owned()) {
                log_line!("plan change: unknown applies value {other:?}");
            }
            None
        }
        None => None,
    })
}

/// A runner can report `rebuild` even after it has scheduled the change
/// for the next run. When present, the more specific mode takes precedence.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApplyMode {
    FreePoints,
    NextView,
    NextRun,
    Now,
    #[serde(other)]
    Unknown,
}

fn scheduled(mode: Option<ApplyMode>, applies: Option<&Applies>) -> bool {
    match mode {
        Some(ApplyMode::Now | ApplyMode::NextRun) => true,
        Some(ApplyMode::FreePoints | ApplyMode::NextView) => false,
        Some(ApplyMode::Unknown) | None => applies == Some(&Applies::NextRun),
    }
}

/// That a newer plan waits, as the fleet row's `plan` says.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Waiting {
    /// Distance between generations, not the number of differences.
    pub pending: u64,
    /// Older fleet rows report only the distance between generations.
    #[serde(default)]
    pub pending_generation: Option<u64>,
    /// Older rows report only `applies`.
    #[serde(default)]
    pub apply_mode: Option<ApplyMode>,
    /// When the oldest of them was accepted, in epoch milliseconds. A row
    /// that leaves it out names no time, and none is guessed.
    #[serde(default)]
    pub since_ms: Option<i64>,
    /// When it applies by itself, if the row gives a word this app knows.
    #[serde(default, deserialize_with = "readable_applies")]
    pub applies: Option<Applies>,
    /// Whether the model changes too. A row that leaves it out doesn't say.
    #[serde(default)]
    pub model_change: Option<bool>,
    /// Whether everything waiting is an internal detail the model never
    /// sees. Older Prefrontal builds leave it out, which doesn't say either
    /// way, so the buttons name only the waiting plan.
    #[serde(default)]
    pub internal_only: Option<bool>,
}

impl Waiting {
    pub fn scheduled(&self) -> bool {
        scheduled(self.apply_mode, self.applies.as_ref())
    }
}

/// The fleet row's `plan`, or none when this app cannot read it, which is
/// logged, so the rest of the row still reads.
pub(crate) fn readable_waiting<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Waiting>, D::Error> {
    let plan: Option<Value> = Option::deserialize(d)?;
    Ok(plan.and_then(|plan| match serde_json::from_value(plan) {
        Ok(plan) => Some(plan),
        Err(error) => {
            log_line!("fleet: skipped a waiting plan: {error}");
            None
        }
    }))
}

/// One module's system text that changed.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct TextChange {
    /// `changed`, or Prefrontal's word for an item that came or went; open,
    /// so a new word reaches the app as it is.
    pub change: String,
    /// The module that wrote the item. A Prefrontal older than the
    /// plan-change view doesn't name it.
    #[serde(default)]
    pub module: Option<String>,
    /// The text before and after, as a unified line diff. Absent when the
    /// item was larger than Prefrontal keeps (64 KiB): only that it changed
    /// is known then.
    #[serde(default)]
    pub diff: Option<String>,
    /// The diff was cut at 16 KiB. Prefrontal sends it only when it was.
    #[serde(default)]
    pub truncated: bool,
}

/// A tool whose definition changed under the same name.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ToolChange {
    pub name: String,
    /// The module that offers the tool, when Prefrontal names it.
    #[serde(default)]
    pub module: Option<String>,
    /// Its input schema before and after. Either may be absent when
    /// Prefrontal doesn't hold it; the app then says nothing of the input.
    #[serde(default)]
    pub before_schema: Option<Value>,
    #[serde(default)]
    pub after_schema: Option<Value>,
}

/// What waits: Prefrontal's `runner_head.pending_changes` reply.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Pending {
    /// Whether a newer plan waits at all.
    pub pending: bool,
    /// A read with nothing pending can omit the generation.
    #[serde(default)]
    pub pending_generation: Option<u64>,
    /// A reply from before the mode was added has only `applies`.
    #[serde(default)]
    pub apply_mode: Option<ApplyMode>,
    /// When the oldest change was accepted, in epoch milliseconds. Sent only
    /// while a plan waits.
    #[serde(default)]
    pub since_ms: Option<i64>,
    /// When it applies by itself, if the reply gives a word this app knows.
    #[serde(default, deserialize_with = "readable_applies")]
    pub applies: Option<Applies>,
    /// The model the runner uses now and the one the waiting plan names.
    /// Sent only while a plan waits.
    #[serde(default)]
    pub model_before: Option<Selection>,
    #[serde(default)]
    pub model_after: Option<Selection>,
    /// `unavailable` when Prefrontal couldn't compare the tools' schemas, so
    /// tools changed under the same name can't be listed. Absent when it
    /// could.
    #[serde(default)]
    pub schemas: Option<String>,
    pub tools_added: Vec<String>,
    pub tools_removed: Vec<String>,
    /// A Prefrontal older than the plan-change view names only the tools
    /// added and removed. One entry this app can't read is left out.
    #[serde(default, deserialize_with = "readable_tools")]
    pub tools_changed: Vec<ToolChange>,
    /// The module that offers each tool in `tools_added` and
    /// `tools_removed`. A Prefrontal older than the view sends none.
    #[serde(default)]
    pub tool_modules: BTreeMap<String, String>,
    /// One entry this app can't read is left out, not the whole reply.
    #[serde(deserialize_with = "readable_texts")]
    pub system_text: Vec<TextChange>,
    /// Older replies don't report notice template changes, so an absent
    /// flag doesn't establish that they changed.
    #[serde(default)]
    pub notice_templates_changed: bool,
    /// Older replies don't report changes to other plan details, so an
    /// absent flag doesn't establish that they changed.
    #[serde(default)]
    pub other_plan_details_changed: bool,
    /// Whether the runner can apply this plan at its next context reduction
    /// (`when: "next_view"`). A Prefrontal from before that choice leaves it
    /// out; absent reads as no, so only Apply now is offered.
    #[serde(default)]
    pub next_view_supported: bool,
    /// When a plan set to wait for the next context reduction applies by
    /// itself if none has come, in epoch milliseconds. Absent when
    /// Prefrontal sets no such deadline, or predates it; no time is guessed.
    #[serde(default)]
    pub next_view_at_ms: Option<i64>,
}

impl Pending {
    pub fn scheduled(&self) -> bool {
        self.pending && scheduled(self.apply_mode, self.applies.as_ref())
    }

    /// Whether the plan already waits for the runner's next context
    /// reduction, as Prefrontal's mode says.
    pub fn waits_for_next_view(&self) -> bool {
        self.pending && self.apply_mode == Some(ApplyMode::NextView)
    }

    /// The module offering the added or removed tool `name`, when said.
    pub fn module_of(&self, name: &str) -> Option<&str> {
        self.tool_modules.get(name).map(String::as_str)
    }

    /// Whether the model changes, as the two selections say.
    pub fn model_changes(&self) -> bool {
        match (&self.model_before, &self.model_after) {
            (Some(before), Some(after)) => {
                (&before.provider, &before.model) != (&after.provider, &after.model)
            }
            _ => false,
        }
    }

    /// Whether any tool is added, removed or changed.
    pub fn tools_change(&self) -> bool {
        !(self.tools_added.is_empty()
            && self.tools_removed.is_empty()
            && self.tools_changed.is_empty())
    }
}

fn readable_list<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(
    d: D,
    what: &str,
) -> Result<Vec<T>, D::Error> {
    let entries: Vec<Value> = Vec::deserialize(d)?;
    Ok(entries
        .into_iter()
        .filter_map(|entry| match serde_json::from_value(entry) {
            Ok(entry) => Some(entry),
            Err(error) => {
                log_line!("plan change: skipped {what}: {error}");
                None
            }
        })
        .collect())
}

fn readable_tools<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<ToolChange>, D::Error> {
    readable_list(d, "a changed tool")
}

fn readable_texts<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<TextChange>, D::Error> {
    readable_list(d, "a changed text")
}

/// A `runner_head.pending_changes` success body, wrapped in `{"result": …}`
/// as Prefrontal's route sends it.
pub fn pending(body: &[u8]) -> Result<Pending, String> {
    decode(body).map_err(|error| {
        log_line!("plan change: an answer this app cannot read: {error}");
        "The answer about what changed couldn’t be read.".to_owned()
    })
}

/// The read of what waits for `agent`. Asking changes nothing, so a window
/// that only looks may read it too.
pub fn pending_request(agent: &str) -> Request {
    Request::new(
        Op::CoreRunnerHeadPendingChanges,
        agent,
        json!({ "agent_id": agent }),
    )
}

/// What the read of what waits came to, or why there is nothing to show.
pub fn pending_reply(reply: Result<Vec<u8>, CallError>) -> Result<Pending, String> {
    match reply {
        Ok(bytes) => pending(&bytes),
        Err(error) => Err(describe_core(&error, "what changed", false)),
    }
}

/// When a press asks the waiting plan to apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Apply now: the flush names no `when`, as before the choice existed.
    Now,
    /// At the runner's next context reduction (`when: "next_view"`).
    NextView,
}

/// What Prefrontal did with Apply now, or with the next-view request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It took the waiting plan for the next run.
    Accepted,
    /// That same plan was already scheduled. No new generation was sent.
    AlreadyPending,
    /// Nothing waited, so nothing was sent to the runner.
    Unchanged,
    /// A word this app doesn't know, kept as it came.
    Other(String),
}

impl<'de> Deserialize<'de> for Outcome {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "accepted" => Self::Accepted,
            "already_pending" => Self::AlreadyPending,
            "unchanged" => Self::Unchanged,
            other => Self::Other(other.to_owned()),
        })
    }
}

/// A `runner_head.flush` answer.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Flushed {
    pub outcome: Outcome,
    /// The plan Prefrontal took to apply, counted from 1 for this Alfonso;
    /// 0 when nothing waited. Earlier replies can omit it.
    #[serde(default)]
    pub generation: Option<u64>,
    /// Whether a turn ran when the runner took it, so it applies after that
    /// turn. A reply that leaves it out doesn't say; the app then names no
    /// turn.
    #[serde(default)]
    pub run_in_progress: Option<bool>,
    /// Whether it applies from the next run. A reply that leaves it out
    /// doesn't say.
    #[serde(default)]
    pub applies_from_next_run: Option<bool>,
}

/// Why Apply now didn't apply the plan, or may not have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotApplied {
    /// A newer plan replaced the one the person reviewed.
    Changed,
    /// The Alfonso doesn't run on a runner, so it has no plan to apply.
    NotOnRunner,
    /// The runner can't apply the plan at its next context reduction, so it
    /// still waits. Prefrontal never falls back to the next run for it.
    NextViewUnsupported,
    /// Prefrontal refused it. `busy` when it said it was only busy for now.
    Refused { busy: bool },
    /// The request never left this computer, in words for the person.
    Unreached(String),
    /// No answer came, or one this app can't read, so the plan may or may
    /// not have been applied. In words for the person.
    Unknown(String),
}

/// The code Prefrontal refuses with for an Alfonso that has no runner.
const NOT_ON_RUNNER: &str = "runner_head_not_runner_head";
/// The code Prefrontal refuses a next-view request with when the runner
/// can't apply a plan at its next context reduction.
const NEXT_VIEW_UNSUPPORTED: &str = "next_view_unsupported";

/// Prefrontal's refusal of Apply now, or a failure to hear its answer, as
/// [`NotApplied`]. A refusal is logged with its code.
pub fn refused(error: &CallError) -> NotApplied {
    match error {
        CallError::Module(refusal) => {
            super::log_write_refusal("prefrontal", Op::CoreRunnerHeadFlush.name(), refusal);
            if refusal.code == "pending_changed" {
                NotApplied::Changed
            } else if refusal.code == NEXT_VIEW_UNSUPPORTED {
                NotApplied::NextViewUnsupported
            } else if refusal.code == NOT_ON_RUNNER {
                NotApplied::NotOnRunner
            } else {
                NotApplied::Refused {
                    busy: super::transient_refusal(refusal.detail.as_ref()),
                }
            }
        }
        error if maybe_sent(error) => NotApplied::Unknown(out_of_reach("prefrontal", error)),
        other => NotApplied::Unreached(out_of_reach("prefrontal", other)),
    }
}

/// A `runner_head.flush` success body, wrapped as Prefrontal's route sends
/// it.
pub fn flushed(body: &[u8]) -> Result<Flushed, NotApplied> {
    decode(body).map_err(|error| {
        log_line!("plan change: a flush answer this app cannot read: {error}");
        NotApplied::Unknown("The answer couldn’t be read.".into())
    })
}

/// Apply now for `agent`, and the operation the input gate must let
/// through for one press to send it.
pub fn flush(agent: &str, generation: Option<u64>) -> (Request, Operation) {
    let mut params = json!({ "agent_id": agent });
    if let Some(generation) = generation {
        params["pending_generation"] = generation.into();
    }
    let request = Request::new(Op::CoreRunnerHeadFlush, agent, params);
    let operation = request.operation();
    (request, operation)
}

/// The request to apply `agent`'s waiting plan at the runner's next context
/// reduction, guarded by the generation the person reviewed, and the
/// operation the input gate must let through for one press to send it. It
/// is its own operation: a pass for Apply now never sends it.
pub fn flush_next_view(agent: &str, generation: u64) -> (Request, Operation) {
    let params = json!({
        "agent_id": agent,
        "pending_generation": generation,
        "when": "next_view",
    });
    let request = Request::new(Op::CoreRunnerHeadFlush, agent, params);
    let operation = request.operation();
    (request, operation)
}

/// What Apply now's call, or the next-view request's, came to.
pub fn flush_reply(reply: Result<Vec<u8>, CallError>) -> Result<Flushed, NotApplied> {
    match reply {
        Ok(bytes) => flushed(&bytes),
        Err(error) => Err(refused(&error)),
    }
}

/// Sends `request` once through a supplied sender and reads its answer. The
/// sender is called at most once, whatever comes back: a lost answer is
/// never sent again by the app.
pub async fn flush_using<F, Fut>(request: &Request, send: F) -> Result<Flushed, NotApplied>
where
    F: FnOnce(Op, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
{
    flush_reply(send(request.op(), request.params().clone()).await)
}

#[cfg(test)]
mod tests;
