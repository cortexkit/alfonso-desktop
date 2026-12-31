//! Flows from basal: scripts that run on events or schedules and write to
//! agents, such as a review digest. The app lists every installed flow, shows
//! one in full with its recent runs, and pauses, resumes or uninstalls one.
//!
//! `flow.overview` lists installed flows and can page through removals separately.
//! `flow.details {flow_id, runs?}` reads one with its installs and runs, and
//! `flow.uninstall {flow_id}` removes one; a flow Prefrontal manages refuses
//! it as `managed_by_core`. `flow.overview_watch` follows the list while it
//! shows (`watch.rs`); the app reads it every [`REREAD`] only while the watch is
//! down. The picked flow is still read on that timer and refreshed after an
//! uninstall.
//! A row this app cannot read is skipped and logged; the rest stay.
//! The contract is basal's `test-vectors/flows-phone-v1/`, pinned at the tag
//! `flows-phone-v1.10`.

use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::persona_flows::{self, ListHeld, ListScope, Override};
use super::{Op, SnapshotEvent, SnapshotWatch, call_options, request};

mod attempt;
pub use attempt::{AskedBy, Attempt, Decline, FirstAttempt, KeyNeeded, KeyTarget, Update};
mod catalog;
pub use catalog::*;
mod place;
pub use place::*;
mod reads;
pub use reads::{HeldKey, ReadFrom, ToggleRead};
mod there;
pub use there::*;
mod toggle;
pub use toggle::{
    AllowedActions, ResumeWait, TOGGLE_WAIT, Toggle, ToggleAttempt, ToggleFollowup, ToggleReply,
    follow_toggle,
};
mod watch;
pub use watch::{Refused, watch_list, watch_list_there, watch_params};
mod when;
pub use when::{Ends, Event, Schedule, When};
#[cfg(test)]
mod pins;

/// How often the picked flow, and the list while its watch is down, are read.
pub const REREAD: Duration = Duration::from_secs(15);

/// Who a flow is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Audience {
    /// Every agent.
    Everyone,
    /// One agent, by registry id.
    Agent(String),
    /// A workspace's agents, by id, with its name when basal knows it.
    Workspace { id: String, name: Option<String> },
    /// A kind this app does not know, as basal names it.
    Other(String),
}

/// How a flow last ran.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastRun {
    pub at: i64,
    /// Such as "succeeded" or "failed"; other words may come.
    pub outcome: String,
}

/// Why a flow runs nothing for now while keeping its state: Prefrontal has not
/// confirmed the version it pins. Basal rechecks with Prefrontal by itself and
/// disables nothing, so the hold ends without anyone acting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallHold {
    /// "catalog_status_stale" (Prefrontal's catalog read is out of date),
    /// "ability_setup_pending" or "ability_permission_denied" (for packs);
    /// other words may come.
    pub reason: String,
    /// When the hold began, when basal knows.
    pub since: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverReason {
    ReminderSkippedByUndo,
    AutomationSkippedByUndo,
    Other(String),
}

/// One installed flow, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flow {
    pub id: String,
    /// Empty only on a row basal marks as an attempt alone
    /// ([`Flow::projected`]) and sends no title for.
    pub title: String,
    pub purpose: String,
    /// "enabled", "disabled", "pending_approval", "needs_reconcile" or
    /// "removed"; other words may come.
    pub state: String,
    /// Why an automation in the history ended, when Automations sends a reason.
    pub over_reason: Option<OverReason>,
    /// When it runs, in words, such as "on plexus pull_request_review".
    pub trigger: String,
    pub version: Option<u64>,
    /// The agent that installed it, when an agent did.
    pub owner: Option<String>,
    /// None when the flow names no audience.
    pub audience: Option<Audience>,
    /// While it is disabled: who disabled it, such as "owner", "persona"
    /// or "operator" (other words may come), and why. Either is `None` when
    /// basal doesn't say.
    pub disabled: Option<(Option<String>, Option<String>)>,
    /// Automations' optional, extensible code for why a moved flow stopped.
    pub disabled_code: Option<String>,
    /// BASAL's review projection, read by the shared automation review rules.
    pub restore: Option<Value>,
    /// `by: operator` also identifies who may resume an automation that
    /// paused automatically when its computer was replaced.
    pub paused_on_replacement: bool,
    /// What became of Resume on an automation that came back from a backup.
    /// Automations asks again for the approval it had, or for its key.
    pub resume: Option<ResumeWait>,
    pub last_run: Option<LastRun>,
    /// Present only while Prefrontal holds the flow's version.
    pub hold: Option<InstallHold>,
    pub display: Display,
    /// Absent on older replies, which leave Uninstall to the app's rule.
    pub allowed_actions: Option<AllowedActions>,
    /// What the overview says of an attempt to install a version, which
    /// [`Flow::first_attempt`] and [`Flow::update`] read.
    pub attempt: Attempt,
}

/// The installed flows, as of when basal read them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overview {
    pub as_of: i64,
    pub flows: Vec<Flow>,
    /// Basal could not read which workspaces the agents belong to, so flows
    /// for a workspace may be missing from an agent's list.
    pub membership_unknown: bool,
    /// Old replies did not include a count; that is not evidence there are none.
    pub removed_count: Option<u64>,
    pub removed_next_cursor: Option<String>,
}

/// One version of a flow asked to be installed, and how that ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub version: u64,
    /// Such as "approved", "pending" or "declined"; other words may come.
    pub state: String,
    pub requested_by: Option<String>,
    pub requested_at: Option<i64>,
    pub decided_at: Option<i64>,
    /// How it was approved, such as "card"; other words may come.
    pub approval: Option<String>,
    /// Why this version was declined, in basal's word for it. It says
    /// nothing of any other version, nor of an attempt under way.
    pub reason: Option<String>,
}

impl Install {
    /// Whether this version was approved and then not installed because of
    /// the keys it needed, so nobody declined the version itself.
    pub fn keys_failed(&self) -> bool {
        self.state == "declined" && self.reason.as_deref().and_then(Decline::named).is_some()
    }
}

/// One run of a flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub id: String,
    pub outcome: String,
    /// What started it, in words.
    pub trigger: String,
    pub started: Option<i64>,
    pub ended: Option<i64>,
    /// The error's kind and first line, for a run that failed.
    pub error: Option<(Option<String>, String)>,
}

/// A flow in full.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Details {
    pub flow: Flow,
    /// The author's description, not a statement the app has verified.
    pub explanation: Option<String>,
    /// The author's description of what changed from the previous version.
    pub changes: Option<String>,
    /// The operations its script may call, as module and op.
    pub ops: Vec<(String, String)>,
    /// The agents its output reaches.
    pub sinks: Vec<String>,
    pub installs: Vec<Install>,
    /// Newest first, as basal sends them.
    pub runs: Vec<Run>,
}

#[derive(Deserialize)]
struct ManifestWords {
    // Older installed versions did not require an author's explanation.
    #[serde(default)]
    explanation: Option<String>,
    // Older versions and a flow's first version have no account of changes.
    #[serde(default)]
    changes: Option<String>,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

fn audience(value: &Value) -> Option<Audience> {
    let kind = text(value, "kind")?;
    Some(match kind.as_str() {
        "global" => Audience::Everyone,
        "agent" => Audience::Agent(text(value, "id").unwrap_or_default()),
        "workspace" => Audience::Workspace {
            id: text(value, "id").unwrap_or_default(),
            name: text(value, "name"),
        },
        _ => Audience::Other(kind),
    })
}

fn over_reason(value: &Value) -> Option<OverReason> {
    let message = value.get("over_reason")?.as_str()?;
    if message.trim().is_empty() {
        return None;
    }
    let known = value["causes"].as_array().and_then(|causes| {
        causes
            .iter()
            .find_map(|cause| match cause["code"].as_str()? {
                "reminder_skipped_by_undo" => Some(OverReason::ReminderSkippedByUndo),
                "automation_skipped_by_undo" => Some(OverReason::AutomationSkippedByUndo),
                _ => None,
            })
    });
    Some(known.unwrap_or_else(|| OverReason::Other(message.to_owned())))
}

/// One flow row, or why this app cannot read it.
fn flow(value: &Value) -> Result<Flow, String> {
    let id = text(value, "flow_id").ok_or("a flow without its id")?;
    let field = |key: &str| text(value, key).ok_or_else(|| format!("flow {id} has no {key}"));
    let display = serde_json::from_value(value.clone())
        .map_err(|error| format!("flow {id} has unreadable display fields: {error}"))?;
    let attempt = Attempt::of(value);
    // A first install basal stores no flow for may have no title yet.
    let untitled = attempt.projected == attempt::Projected::Yes
        && value.get("title").is_none_or(Value::is_null);
    let state = field("state")?;
    let over_reason = if state == "removed" {
        over_reason(value)
    } else {
        None
    };
    Ok(Flow {
        title: if untitled {
            String::new()
        } else {
            field("title")?
        },
        purpose: text(value, "purpose").unwrap_or_default(),
        state,
        over_reason,
        trigger: text(value, "trigger").unwrap_or_default(),
        version: value.get("version").and_then(Value::as_u64),
        owner: text(value, "owner"),
        audience: value
            .get("audience")
            .filter(|a| !a.is_null())
            .and_then(audience),
        disabled: value
            .get("disabled")
            .filter(|d| !d.is_null())
            .map(|d| (text(d, "by"), text(d, "reason"))),
        disabled_code: value.get("disabled").and_then(|d| text(d, "code")),
        restore: value.get("restore").filter(|row| row.is_object()).cloned(),
        paused_on_replacement: value["disabled"]["causes"]
            .as_array()
            .is_some_and(|causes| {
                causes.iter().any(|cause| {
                    cause["code"] == "computer_replaced" && cause["group"] == "settings"
                })
            }),
        resume: ResumeWait::of(value),
        last_run: value
            .get("last_run")
            .filter(|r| !r.is_null())
            .and_then(|r| {
                Some(LastRun {
                    at: r.get("at_ms").and_then(Value::as_i64)?,
                    outcome: text(r, "outcome")?,
                })
            }),
        // A hold without its reason is still a hold: it reads as a plain one.
        hold: value
            .get("install_hold")
            .filter(|h| h.is_object())
            .map(|h| InstallHold {
                reason: text(h, "reason").unwrap_or_default(),
                since: h.get("since_ms").and_then(Value::as_i64),
            }),
        display,
        allowed_actions: value.get("allowed_actions").map(AllowedActions::of),
        attempt,
        id,
    })
}

/// A `flow.overview` reply, with a line for each flow this app cannot read.
pub fn overview(reply: &Value) -> Result<(Overview, Vec<String>), String> {
    let mut unreadable = Vec::new();
    let mut flows = Vec::new();
    let rows = reply
        .get("flows")
        .and_then(Value::as_array)
        .ok_or("a flow list without its flows")?;
    for value in rows {
        match flow(value) {
            Ok(flow) => flows.push(flow),
            Err(line) => unreadable.push(line),
        }
    }
    attempt::mark_repeated(&mut flows, rows);
    Ok((
        Overview {
            as_of: reply.get("as_of_ms").and_then(Value::as_i64).unwrap_or(0),
            flows,
            membership_unknown: reply.get("workspace_membership").and_then(Value::as_str)
                == Some("unavailable"),
            removed_count: reply.get("removed_count").and_then(Value::as_u64),
            removed_next_cursor: text(reply, "removed_next_cursor"),
        },
        unreadable,
    ))
}

/// A `flow.details` reply, with a line for each install or run this app
/// cannot read.
pub fn details(reply: &Value) -> Result<(Details, Vec<String>), String> {
    let mut flow = flow(reply)?;
    // Only the overview says how an attempt stands and which keys it needs:
    // a read in full may be answered long after the overview moved on.
    flow.attempt = Attempt::default();
    let mut unreadable = Vec::new();
    let manifest = reply.get("manifest");
    // The author's words are prose beside the flow's facts: words this app
    // can't read are left out and logged, and the rest of the detail shows.
    let words = match manifest.map(|value| serde_json::from_value::<ManifestWords>(value.clone())) {
        Some(Ok(words)) => Some(words),
        Some(Err(error)) => {
            unreadable.push(format!(
                "an author’s explanation this app cannot read: {error}"
            ));
            None
        }
        None => None,
    };
    let list = |value: Option<&Value>, key: &str| -> Vec<Value> {
        value
            .and_then(|v| v.get(key))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let ops = list(manifest, "ops")
        .iter()
        .filter_map(|op| Some((text(op, "module")?, text(op, "op")?)))
        .collect();
    let sinks = list(manifest, "sinks")
        .iter()
        .filter_map(|sink| text(sink, "agent"))
        .collect();
    let mut installs = Vec::new();
    for value in list(Some(reply), "installs") {
        match (
            value.get("version").and_then(Value::as_u64),
            text(&value, "state"),
        ) {
            (Some(version), Some(state)) => installs.push(Install {
                version,
                state,
                requested_by: text(&value, "requested_by"),
                requested_at: value.get("requested_at_ms").and_then(Value::as_i64),
                decided_at: value.get("decided_at_ms").and_then(Value::as_i64),
                approval: value.get("approval").and_then(|a| text(a, "kind")),
                reason: text(&value, "reason"),
            }),
            _ => unreadable.push(format!("an install this app cannot read: {value}")),
        }
    }
    let mut runs = Vec::new();
    for value in list(Some(reply), "runs") {
        match (text(&value, "run_id"), text(&value, "outcome")) {
            (Some(id), Some(outcome)) => runs.push(Run {
                trigger: text(&value, "trigger").unwrap_or_default(),
                started: value.get("admitted_at_ms").and_then(Value::as_i64),
                ended: value.get("ended_at_ms").and_then(Value::as_i64),
                error: text(&value, "error").map(|line| (text(&value, "error_kind"), line)),
                id,
                outcome,
            }),
            _ => unreadable.push(format!("a run this app cannot read: {value}")),
        }
    }
    Ok((
        Details {
            flow,
            explanation: words.as_ref().and_then(|words| words.explanation.clone()),
            changes: words.and_then(|words| words.changes),
            ops,
            sinks,
            installs,
            runs,
        },
        unreadable,
    ))
}

/// The reply body of a basal call. Basal wraps every success reply as
/// `{"result": body}`, while its samples hold the body alone.
fn body(bytes: &[u8]) -> Result<Value, String> {
    super::decode::<Value>(bytes).map_err(|error| format!("a reply this app cannot read: {error}"))
}

/// Why a call to basal failed or was refused, in words for the person.
fn describe_for(error: &CallError, uninstalling: bool, what: &str, retries: bool) -> String {
    match error {
        CallError::Module(refusal) => {
            if uninstalling {
                super::log_write_refusal("basal", Op::BasalFlowUninstall.name(), refusal);
            }
            match refusal.code.as_str() {
                "not_permitted" | "operator_attestation_required" => concat!(
                    crate::module_name!(BASAL),
                    " doesn\u{2019}t share automations with this app yet."
                )
                .into(),
                "not_found" => "This automation is gone.".into(),
                "managed_by_core" => concat!(
                    crate::module_name!(PREFRONTAL),
                    " manages this automation, so it can\u{2019}t be uninstalled here."
                )
                .into(),
                _ if uninstalling => super::refusal_words(
                    refusal.detail.as_ref(),
                    "This computer refused to uninstall the automation.",
                )
                .into(),
                _ => super::read_refusal(
                    "basal",
                    what,
                    &refusal.code,
                    &refusal.message,
                    retries,
                    None,
                ),
            }
        }
        other => super::out_of_reach("basal", other),
    }
}

/* ---------------------------------------------------------------- reads */

/// Which flows a list holds: every flow, or those that reach one Alfonso,
/// by its registry id.
pub type Scope = Option<String>;

#[derive(Debug)]
pub enum OverviewFailure {
    Damaged(super::DamagedRead),
    Other(String),
}

impl From<String> for OverviewFailure {
    fn from(words: String) -> Self {
        Self::Other(words)
    }
}

impl From<&str> for OverviewFailure {
    fn from(words: &str) -> Self {
        Self::Other(words.into())
    }
}

pub type OverviewAnswer = Result<(Overview, Vec<String>), OverviewFailure>;
pub type OverviewEvent = SnapshotEvent<Overview, OverviewFailure>;

/// What the app has read of the flows.
#[derive(Default)]
pub struct Flows {
    /// Each installed overview, by scope.
    pub lists: HashMap<Scope, Result<Overview, String>>,
    pub overview_damage: HashMap<Scope, super::DamagedRead>,
    /// One demand-driven overview watch and arrival queue per scope.
    pub watches: HashMap<Scope, SnapshotWatch<Overview, OverviewFailure>>,
    /// Each flow read in full, by id.
    pub details: HashMap<String, Result<Details, String>>,
    /// The flow explicitly picked in the place, by id.
    pub picked: Option<String>,
    /// The paired computer that flow is on, by its pairing's fingerprint;
    /// none for a flow of this computer. Two computers can hold flows of one
    /// id, so the id alone names none.
    pub picked_on: Option<String>,
    pub scope: Scope,
    pub tab: Tab,
    pub filter: StateFilter,
    pub picked_template: Option<String>,
    pub opened: std::collections::HashSet<GroupKey>,
    /// The modules whose operations the person opened under a flow's "It
    /// may call", by flow id and module id. Each starts closed.
    pub opened_calls: std::collections::HashSet<(String, String)>,
    pub show_removed: bool,
    pub removed: HashMap<Scope, RemovedPages>,
    pub templates: Option<Result<Vec<Template>, String>>,
    pub templates_reading: bool,
    /// The answer to the newest read of each Alfonso's persona flow list,
    /// by its id, for the binding and persona it is read for now. A failed
    /// read keeps the last good list in `persona_reads`, beside the failure.
    pub personas: HashMap<String, Result<persona_flows::List, persona_flows::Failure>>,
    /// How the last Turn off or Turn on of each Alfonso's persona flow
    /// stands, by the Alfonso's id and the flow's package.
    pub persona_writes: HashMap<(String, String), PersonaWrite>,
    persona_reads: HashMap<String, PersonaReads>,
    /// The flow whose uninstall waits for a second press, and when the first
    /// came.
    pub armed: Option<(String, Instant)>,
    /// The flow being uninstalled.
    pub uninstalling: Option<String>,
    /// The last flow action that did not go through: the flow and why.
    pub failed: Option<(String, String)>,
    /// Pause or Resume waits for Automations to show the new state.
    toggles: HashMap<String, toggle::PendingToggle>,
    next_toggle: u64,
    /// How the reads of each scope's overview stand.
    list_reads: HashMap<Scope, reads::ListReads>,
    /// Where the overviews are read from now, and where each one held was
    /// taken from.
    from: ReadFrom,
    taken_from: HashMap<Scope, ReadFrom>,
    /// The keys each overview in force asks for, and the last number an
    /// offer of one was given.
    offers: HashMap<Scope, reads::Offers>,
    offered: u64,
    /// How many times each flow was first listed as an attempt alone.
    copies: HashMap<String, u64>,
    /// How many times the place moved to another scope.
    visit: u64,
    watch_down: std::collections::HashSet<Scope>,
    asked: HashMap<Scope, Instant>,
    /// Each flow whose read in full is on its way, with whether its answer
    /// still counts.
    reading_details: HashMap<String, bool>,
    asked_details: HashMap<String, Instant>,
}

impl Flows {
    /// Whether a read is owed because the one that would have brought a
    /// change no longer counts, or the watch is down and the timed fallback
    /// is due. No second such read starts while one is on its way.
    pub fn list_due(&self, scope: &Scope) -> bool {
        let timed = || {
            self.watch_down.contains(scope)
                && self
                    .asked
                    .get(scope)
                    .is_none_or(|at| at.elapsed() >= REREAD)
        };
        !self.list_reading(scope) && (self.list_owed(scope) || timed())
    }

    /// Whether flow `id` may be read in full now: the place's overview
    /// doesn't list it as an attempt alone, no read of it is on its way, and
    /// none went out within [`REREAD`].
    pub fn details_due(&self, id: &str) -> bool {
        !self.reading_details.contains_key(id)
            && !self.details_unavailable(id)
            && !self
                .asked_details
                .get(id)
                .is_some_and(|at| at.elapsed() < REREAD)
    }

    /// Records a read of the list for `scope` as under way when one is due;
    /// says whether to read.
    pub fn begin_list(&mut self, scope: &Scope) -> bool {
        if !self.list_due(scope) {
            return false;
        }
        self.timed_read_begins(scope);
        true
    }

    /// The window can read the opening overview without a watch to ask for it.
    pub fn begin_first_list(&mut self, scope: &Scope) -> bool {
        if self.list_reading(scope) {
            return false;
        }
        self.timed_read_begins(scope);
        true
    }

    /// Applies a read of the list for `scope`, unless something newer came
    /// since it began. What was read before stays; a list never read says
    /// why.
    pub fn apply_list(&mut self, scope: Scope, result: Result<(Overview, Vec<String>), String>) {
        self.apply_overview(scope, result.map_err(OverviewFailure::Other));
    }

    fn apply_overview(&mut self, scope: Scope, result: OverviewAnswer) {
        if self.timed_read_ends(&scope, result.is_ok()) {
            self.apply_snapshot(scope, result);
        }
    }

    /// Takes an overview that counts, or keeps the last one beside a failure.
    fn apply_snapshot(&mut self, scope: Scope, result: OverviewAnswer) {
        let damage = match &result {
            Err(OverviewFailure::Damaged(damage)) => Some(damage),
            _ => None,
        };
        if let Some(damage) = damage {
            self.overview_damage.insert(scope.clone(), damage.clone());
        } else {
            self.overview_damage.remove(&scope);
        }
        match result {
            Ok((overview, unreadable)) => {
                for line in unreadable {
                    log_line!("flows: skipped {line}");
                }
                // A renewal that lists the same flows is no change; nor is
                // the first overview, which no list was read against yet.
                if let Some(agent) = &scope
                    && let Some(Ok(held)) = self.lists.get(&scope)
                    && held.flows != overview.flows
                    && let Some(reads) = self.persona_reads.get_mut(agent)
                {
                    reads.overview_changed = true;
                }
                self.observe_toggles(&scope, &overview);
                self.takes_force(&scope, &overview);
                self.lists.insert(scope, Ok(overview));
            }
            Err(failure) => {
                let reason = match failure {
                    OverviewFailure::Damaged(damage) => damage.words(),
                    OverviewFailure::Other(reason) => reason,
                };
                log_line!("flows: {reason}");
                if !matches!(self.lists.get(&scope), Some(Ok(_))) {
                    self.lists.insert(scope, Err(reason));
                }
            }
        }
    }

    /// Watch and request bookkeeping alone does not redraw the place.
    pub fn snapshot_changes(&self, scope: &Scope, event: &OverviewEvent) -> bool {
        let current = self.lists.get(scope);
        match event {
            SnapshotEvent::Read(_) if self.worthless(scope, false) => false,
            SnapshotEvent::HintRead(..) if self.worthless(scope, true) => false,
            SnapshotEvent::Notice(overview, _)
            | SnapshotEvent::Versioned(_, overview, _, _)
            | SnapshotEvent::Read(Ok((overview, _)))
            | SnapshotEvent::HintRead(_, _, Ok((overview, _))) => {
                !self.is_in_force(scope)
                    || self.overview_damage.contains_key(scope)
                    || current.and_then(|read| read.as_ref().ok()) != Some(overview)
                    || self.confirms_toggle(scope, overview)
            }
            SnapshotEvent::Read(Err(failure)) | SnapshotEvent::HintRead(_, _, Err(failure)) => {
                match failure {
                    OverviewFailure::Damaged(damage) => {
                        self.overview_damage.get(scope) != Some(damage)
                    }
                    OverviewFailure::Other(reason) => {
                        self.overview_damage.contains_key(scope)
                            || current.is_none_or(|read| {
                                read.as_ref().err().is_some_and(|held| held != reason)
                            })
                    }
                }
            }
            _ => false,
        }
    }

    /// Applies the shared read/watch queue; a new hint requests one unary
    /// read whose result must return through the same queue. An answer that
    /// something newer replaced changes nothing.
    pub fn apply_event(&mut self, scope: Scope, event: OverviewEvent) -> Option<String> {
        if matches!(event, SnapshotEvent::HintRead(..)) && !self.hinted_read_ends(&scope) {
            return None;
        }
        let watch = self.watches.entry(scope.clone()).or_default();
        watch.status(&event);
        match event {
            SnapshotEvent::Hint(_, digest) => {
                self.watch_down.remove(&scope);
                return self.hinted(&scope, digest);
            }
            SnapshotEvent::Read(result) => self.apply_overview(scope, result),
            SnapshotEvent::HintRead(_, _, result) => {
                if result.is_err() {
                    self.watch_down.insert(scope.clone());
                } else {
                    self.watch_down.remove(&scope);
                }
                self.apply_snapshot(scope, result);
            }
            SnapshotEvent::Notice(overview, unreadable)
            | SnapshotEvent::Versioned(_, overview, unreadable, _) => {
                self.watch_down.remove(&scope);
                self.noticed(&scope);
                self.apply_snapshot(scope, Ok((overview, unreadable)));
            }
            SnapshotEvent::Down(reason) | SnapshotEvent::WatchDown(_, reason) => {
                self.watch_down.insert(scope);
                if let Some(reason) = reason {
                    log_line!("flows: the overview watch ended: {reason}");
                }
            }
            SnapshotEvent::Stopped
            | SnapshotEvent::WatchStopped(_)
            | SnapshotEvent::WatchNotOffered(_) => {
                self.watch_down.remove(&scope);
                self.watch_closed(&scope);
            }
        }
        None
    }

    /// Records a read of flow `id` in full as under way, unless one is on its
    /// way or went out within [`REREAD`]; says whether to read.
    pub fn begin_details(&mut self, id: &str) -> bool {
        if !self.details_due(id) {
            return false;
        }
        self.reading_details.insert(id.to_string(), true);
        self.asked_details.insert(id.to_string(), Instant::now());
        true
    }

    /// Applies a read of flow `id` in full. What was read before stays; a
    /// flow never read says why. An answer about a copy the overview has
    /// since listed as an attempt alone is dropped, even once the id names a
    /// stored flow again.
    pub fn apply_details(&mut self, id: String, result: Result<(Details, Vec<String>), String>) {
        if self.reading_details.remove(&id) == Some(false) || self.details_unavailable(&id) {
            log_line!("flows: {id}: dropped the details of an earlier copy");
            return;
        }
        match result {
            Ok((details, unreadable)) => {
                for line in unreadable {
                    log_line!("flows: {id}: skipped {line}");
                }
                self.details.insert(id, Ok(details));
            }
            Err(reason) => {
                log_line!("flows: {id}: {reason}");
                if !matches!(self.details.get(&id), Some(Ok(_))) {
                    self.details.insert(id, Err(reason));
                }
            }
        }
    }

    /// Records the uninstall of flow `id` as under way.
    pub fn begin_uninstall(&mut self, id: &str) {
        self.uninstalling = Some(id.to_string());
        self.failed = None;
    }

    /// Applies how the uninstall of flow `id` went, and returns every scope
    /// whose list is held: each is read again at once, as is the flow.
    pub fn apply_uninstall(&mut self, id: &str, result: Result<(), String>) -> Vec<Scope> {
        self.uninstalling = None;
        self.asked.clear();
        self.asked_details.remove(id);
        if let Err(reason) = result {
            log_line!("flows: uninstalling {id} did not go through: {reason}");
            self.failed = Some((id.to_string(), reason));
        }
        self.lists.keys().cloned().collect()
    }
}

/* --------------------------------------------- persona flow list reads */

/// How the reads of one Alfonso's persona flow list stand, with the Turn
/// off and Turn on writes answered for it that no list has confirmed yet.
/// Every read of the list, whether a pane in sight or a write asked for
/// it, is numbered as it begins from one count per Alfonso. An answer is
/// placed by when its read began, whatever order the answers arrive in, so
/// an older read never replaces what a later one gave.
#[derive(Default)]
struct PersonaReads {
    /// The number the next read begins as.
    next: u64,
    /// Reads numbered below this began for an earlier binding or persona:
    /// their answers are dropped. It only grows, and rises each time the
    /// binding or persona changes, so a write's answer counts only while
    /// this number is the same as when the write was sent.
    scope_from: u64,
    /// Reads numbered below this began before the persona's version or the
    /// configuration's revision last changed: their list still shows, but
    /// gives no count, split or switch.
    current_from: u64,
    /// The read a pane or page in sight asked for, while it is on its way.
    reading: Option<u64>,
    /// The number of the read whose answer [`Flows::personas`] holds.
    answered: Option<u64>,
    /// The number of the read whose list is held: in [`Flows::personas`],
    /// or in `kept` while a later read failed.
    good: Option<u64>,
    /// The last good list, kept beside the failure of a later read for the
    /// same binding and persona.
    kept: Option<persona_flows::List>,
    /// The packages whose write answered and that no list begun after that
    /// answer has confirmed yet, each with the first read number that may.
    awaiting: HashMap<String, u64>,
    /// What the reads are for, as last seen.
    scope: Option<ListScope>,
    /// The overview of the Alfonso's own flows changed since its list was
    /// last begun.
    overview_changed: bool,
}

impl PersonaReads {
    /// Takes the next read number.
    fn begin(&mut self) -> u64 {
        let read = self.next;
        self.next += 1;
        self.overview_changed = false;
        read
    }

    /// Whether `held`, the answer [`Flows::personas`] holds, may give
    /// counts, splits and switches.
    fn current(&self, held: Option<&Result<persona_flows::List, persona_flows::Failure>>) -> bool {
        matches!(held, Some(Ok(_))) && self.good.is_some_and(|good| good >= self.current_from)
    }
}

impl Flows {
    /// The Alfonsos whose persona flow list was read or switched here.
    pub fn persona_agents(&self) -> impl Iterator<Item = &str> {
        self.persona_reads.keys().map(String::as_str)
    }

    /// Records what `agent`'s persona flow list is read for now. A new
    /// binding or persona discards at once what was held for the old one:
    /// its list, the answers on their way and the writes awaiting a list.
    /// A write still on its way stays, so no second one is offered before
    /// it answers. A new persona version or configuration revision keeps
    /// the list, which gives no count, split or switch until a read begun
    /// after the change answers. A configuration that isn't held now says
    /// nothing either way. Says whether either change came: the list is
    /// then due again, and what a pane shows of it may differ.
    pub fn persona_scope(&mut self, agent: &str, seen: ListScope) -> bool {
        let reads = self.persona_reads.entry(agent.to_owned()).or_default();
        let Some(held) = reads.scope.take() else {
            reads.scope = Some(seen);
            return false;
        };
        let configuration = seen.configuration.or(held.configuration.clone());
        let (persona, revised) = match (&held.configuration, &configuration) {
            (Some(before), Some(now)) => (before.persona != now.persona, before != now),
            _ => (false, false),
        };
        let moved = persona || held.binding != seen.binding;
        reads.scope = Some(ListScope {
            binding: seen.binding,
            configuration,
        });
        if moved {
            log_line!("persona flows: {agent} is read for another binding or persona now");
            reads.next += 1;
            reads.scope_from = reads.next;
            reads.current_from = reads.next;
            reads.reading = None;
            reads.answered = None;
            reads.good = None;
            reads.kept = None;
            reads.awaiting.clear();
            reads.overview_changed = false;
            self.personas.remove(agent);
            self.persona_writes
                .retain(|(of, _), write| of != agent || *write == PersonaWrite::Sending);
        } else if revised {
            reads.current_from = reads.next;
        }
        moved || revised
    }

    /// Numbers a read of `agent`'s list that a pane or page in sight asks
    /// for, and records it as on its way; none while another such read is.
    pub fn begin_persona(&mut self, agent: &str) -> Option<u64> {
        let reads = self.persona_reads.entry(agent.to_owned()).or_default();
        if reads.reading.is_some() {
            return None;
        }
        let read = reads.begin();
        reads.reading = Some(read);
        Some(read)
    }

    /// Applies the answer to the read of `agent`'s list numbered `read`.
    /// A list confirms every write whose answer came before its read began,
    /// even when a later read already answered. It is held unless a later
    /// read already gave a list; beside a later read's failure it is kept
    /// as the last good one. A failure is held unless a later read already
    /// answered, and keeps the last good list beside it; it is never a
    /// write's refusal. An answer to a read begun for an earlier binding or
    /// persona is dropped. Says whether what a pane shows changed.
    pub fn apply_persona(
        &mut self,
        agent: String,
        read: u64,
        result: Result<persona_flows::List, persona_flows::Failure>,
    ) -> bool {
        let Some(reads) = self.persona_reads.get_mut(&agent) else {
            return false;
        };
        if reads.reading == Some(read) {
            reads.reading = None;
        }
        if read < reads.scope_from {
            log_line!("persona flows: dropped a list of {agent} read for its earlier binding");
            return false;
        }
        let was_current = reads.current(self.personas.get(&agent));
        let mut changed = false;
        if result.is_ok() {
            let confirmed: Vec<String> = reads
                .awaiting
                .iter()
                .filter(|(_, first)| read >= **first)
                .map(|(package, _)| package.clone())
                .collect();
            for package in confirmed {
                reads.awaiting.remove(&package);
                let key = (agent.clone(), package);
                if self.persona_writes.get(&key) == Some(&PersonaWrite::Rereading) {
                    self.persona_writes.remove(&key);
                    changed = true;
                }
            }
        }
        let newest = reads.answered.is_none_or(|answered| read > answered);
        match result {
            Ok(list) if newest => {
                reads.answered = Some(read);
                reads.good = Some(read);
                changed |= reads.kept.take().is_some();
                if !matches!(self.personas.get(&agent), Some(Ok(held)) if *held == list) {
                    self.personas.insert(agent.clone(), Ok(list));
                    changed = true;
                }
            }
            Ok(list) => {
                let failed = matches!(self.personas.get(&agent), Some(Err(_)));
                if failed && reads.good.is_none_or(|good| read > good) {
                    reads.good = Some(read);
                    reads.kept = Some(list);
                    changed = true;
                }
            }
            Err(failure) if newest => {
                log_line!("persona flows: reading the list of {agent} failed: {failure:?}");
                reads.answered = Some(read);
                match self.personas.insert(agent.clone(), Err(failure)) {
                    Some(Ok(list)) => {
                        reads.kept = Some(list);
                        changed = true;
                    }
                    Some(Err(held)) => changed |= held != failure,
                    None => changed = true,
                }
            }
            Err(failure) => {
                log_line!("persona flows: an earlier read of {agent}'s list failed: {failure:?}");
            }
        }
        changed || was_current != reads.current(self.personas.get(&agent))
    }

    /// Records a Turn off or Turn on of `request`'s package as on its way,
    /// and gives the number its answer is checked against. None, and
    /// nothing is to be sent, while a write of that package is on its way
    /// or awaits a list: no second one is offered before then.
    pub fn begin_persona_write(&mut self, request: &Override) -> Option<u64> {
        let key = (request.agent.clone(), request.package.clone());
        if !self.persona_switch_open(&key.0, &key.1) {
            return None;
        }
        self.persona_writes.insert(key, PersonaWrite::Sending);
        let reads = self.persona_reads.entry(request.agent.clone()).or_default();
        Some(reads.scope_from)
    }

    /// Applies the answer to the write for `request` sent as `sent`. The
    /// switch is busy no longer. A refusal is the package's own; otherwise
    /// it awaits a list begun after this answer before it may be switched
    /// again. Gives the number of the read of the list to begin now, after
    /// the answer; none once the Alfonso's binding or persona changed since
    /// the write was sent, when what it said is no longer held.
    pub fn persona_written(&mut self, request: &Override, sent: u64, refused: bool) -> Option<u64> {
        let key = (request.agent.clone(), request.package.clone());
        let reads = self.persona_reads.entry(request.agent.clone()).or_default();
        if reads.scope_from != sent {
            if self.persona_writes.get(&key) == Some(&PersonaWrite::Sending) {
                self.persona_writes.remove(&key);
            }
            return None;
        }
        if refused {
            reads.awaiting.remove(&request.package);
            self.persona_writes.insert(key, PersonaWrite::Refused);
        } else {
            reads.awaiting.insert(request.package.clone(), reads.next);
            self.persona_writes.insert(key, PersonaWrite::Rereading);
        }
        Some(reads.begin())
    }

    /// What the app holds of `agent`'s persona flow list for its current
    /// binding and persona.
    pub fn persona_held(&self, agent: &str) -> ListHeld<'_> {
        let reads = self.persona_reads.get(agent);
        let held = self.personas.get(agent);
        match held {
            Some(Ok(list)) => ListHeld {
                list: Some(list),
                failed: None,
                current: reads.is_none_or(|reads| reads.current(held)),
            },
            Some(Err(failure)) => ListHeld {
                list: reads.and_then(|reads| reads.kept.as_ref()),
                failed: Some(*failure),
                current: false,
            },
            None => ListHeld {
                list: None,
                failed: None,
                current: false,
            },
        }
    }

    /// The configuration the persona list is being read for, when known.
    pub fn persona_configured_at(&self, agent: &str) -> Option<&persona_flows::ConfiguredAt> {
        self.persona_reads
            .get(agent)?
            .scope
            .as_ref()?
            .configuration
            .as_ref()
    }

    /// Whether a Turn off or Turn on of `package` may be offered for
    /// `agent`: no write of it is on its way, and none answered that a list
    /// begun since has yet to confirm. A refused one may be pressed again.
    pub fn persona_switch_open(&self, agent: &str, package: &str) -> bool {
        !matches!(
            self.persona_writes
                .get(&(agent.to_owned(), package.to_owned())),
            Some(PersonaWrite::Sending | PersonaWrite::Rereading)
        )
    }

    /// Whether `agent`'s list is due again because its own overview changed
    /// since the list was last begun, while a declaration in the list held
    /// is pending or while `marked`. A page that turned a flow on keeps
    /// such a mark until the flow's copy shows in a list, and the copy
    /// shows in the overview first.
    pub fn persona_followup(&self, agent: &str, marked: bool) -> bool {
        if !self
            .persona_reads
            .get(agent)
            .is_some_and(|reads| reads.overview_changed)
        {
            return false;
        }
        marked
            || self.persona_held(agent).list.is_some_and(|list| {
                list.flows
                    .iter()
                    .any(|row| row.state == persona_flows::State::Pending)
            })
    }
}

/// Normal overview reads and watches never ask for removed rows.
pub fn overview_params(scope: &Scope) -> Value {
    let mut params = serde_json::json!({});
    if let Some(agent) = scope {
        params["agent_id"] = Value::String(agent.clone());
    }
    params
}

pub const REMOVED_PAGE_SIZE: u64 = 20;

/// A page of removed flows: with `only`, those alone, and otherwise every
/// installed flow beside them, which is all an older basal offers.
pub fn removed_params(scope: &Scope, cursor: Option<&str>, only: bool) -> Value {
    let mut params = overview_params(scope);
    let rows = if only {
        "only_removed"
    } else {
        "include_removed"
    };
    params[rows] = true.into();
    params["removed_limit"] = REMOVED_PAGE_SIZE.into();
    if let Some(cursor) = cursor {
        params["removed_cursor"] = cursor.into();
    }
    params
}

pub fn overview_reply(bytes: &[u8]) -> Result<(Overview, Vec<String>), String> {
    body(bytes).and_then(|reply| overview(&reply))
}

/// A frame of the overview's watch that stands by itself: a whole overview,
/// or a hint to read one. Basal sends both bare, as app-read-watch-v1 has it.
pub fn overview_notice(bytes: &[u8]) -> Result<OverviewEvent, String> {
    super::read_snapshot_with(bytes, Op::BasalFlowOverviewWatch, overview_reply)
}

/// Reads the list for `scope` from basal.
pub async fn fetch_list(
    consumer: &SubcConsumer,
    scope: &Scope,
) -> Result<(Overview, Vec<String>), String> {
    overview_answer(call_overview(consumer, overview_params(scope)).await)
}

/// Keeps the refusal for the page's overview without changing the
/// post-write read that only checks whether a change took effect.
pub async fn fetch_overview(consumer: &SubcConsumer, scope: &Scope) -> OverviewAnswer {
    let answer = call_overview(consumer, overview_params(scope)).await;
    if let Err(error) = &answer
        && let Some(damage) = super::DamagedRead::from_call("basal", error)
    {
        return Err(OverviewFailure::Damaged(damage));
    }
    overview_answer(answer).map_err(OverviewFailure::Other)
}

/// Reads the page of removed flows after `cursor`, or the first. `refused`
/// remembers whether basal knows how to send them alone.
pub async fn fetch_removed(
    consumer: &SubcConsumer,
    refused: &Refused,
    scope: &Scope,
    cursor: Option<&str>,
) -> Result<(Overview, Vec<String>), String> {
    let link = consumer.current_epoch();
    let answer = removed_page(refused, link, scope, cursor, |params| {
        call_overview(consumer, params)
    })
    .await;
    overview_answer(answer)
}

/// What [`fetch_removed`] is answered, with `read` in place of the connection
/// numbered `link`.
async fn removed_page<F: Future<Output = Result<Vec<u8>, CallError>>>(
    refused: &Refused,
    link: u64,
    scope: &Scope,
    cursor: Option<&str>,
    read: impl Fn(Value) -> F,
) -> Result<Vec<u8>, CallError> {
    let only = !refused.only_removed.holds(link);
    let mut answer = read(removed_params(scope, cursor, only)).await;
    if only && matches!(&answer, Err(error) if watch::refuses_params(error)) {
        answer = read(removed_params(scope, cursor, false)).await;
        if answer.is_ok() {
            refused.only_removed.note(link);
        }
    }
    answer
}

async fn call_overview(consumer: &SubcConsumer, params: Value) -> Result<Vec<u8>, CallError> {
    let (target, identity, body_bytes) = request(Op::BasalFlowOverview, &params);
    super::call(consumer, target, identity, body_bytes, call_options()).await
}

fn overview_answer(answer: Result<Vec<u8>, CallError>) -> Result<(Overview, Vec<String>), String> {
    match answer {
        Ok(bytes) => overview_reply(&bytes),
        Err(error) => Err(describe_for(&error, false, "the automations", false)),
    }
}

/// Reads flow `id` in full from basal.
pub async fn fetch_details(
    consumer: &SubcConsumer,
    id: &str,
) -> Result<(Details, Vec<String>), String> {
    let params = serde_json::json!({ "flow_id": id });
    let (target, identity, body_bytes) = request(Op::BasalFlowDetails, &params);
    match super::call(consumer, target, identity, body_bytes, call_options()).await {
        Ok(bytes) => body(&bytes).and_then(|reply| details(&reply)),
        Err(error) => Err(describe_for(&error, false, "this automation", false)),
    }
}

/// The params of `flow.uninstall` for the flow `id`.
fn uninstall_params(id: &str) -> Value {
    serde_json::json!({ "flow_id": id })
}

/// Asks basal to uninstall flow `id`.
pub async fn send_uninstall(consumer: &SubcConsumer, id: &str) -> Result<(), String> {
    send_uninstall_using(id, |op, params| async move {
        let (target, identity, body_bytes) = request(op, &params);
        super::call(consumer, target, identity, body_bytes, call_options()).await
    })
    .await
}

/// Runs the same uninstall request and decoder with a supplied sender.
pub async fn send_uninstall_using(
    id: &str,
    call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
) -> Result<(), String> {
    uninstall_outcome(call(Op::BasalFlowUninstall, uninstall_params(id)).await)
}

/// Reads the result of uninstalling a flow, with no module text on a refusal.
pub fn uninstall_outcome(result: Result<Vec<u8>, CallError>) -> Result<(), String> {
    match result {
        Ok(bytes) => body(&bytes).map(|_| ()),
        Err(error) => Err(describe_for(&error, true, "this automation", false)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> Value {
        let text = match name {
            "overview" => fixture!("flows-phone-v1/overview.json"),
            "overview-watch" => fixture!("flows-phone-v1/overview-watch.json"),
            "overview-membership-unavailable" => {
                fixture!("flows-phone-v1/overview-membership-unavailable.json")
            }
            "details" => fixture!("flows-phone-v1/details.json"),
            "overview-held" => fixture!("flows-phone-v1/overview-held.json"),
            "overview-held-no-since" => fixture!("flows-phone-v1/overview-held-no-since.json"),
            "details-held" => fixture!("flows-phone-v1/details-held.json"),
            "details-held-no-since" => fixture!("flows-phone-v1/details-held-no-since.json"),
            "uninstall" => fixture!("flows-phone-v1/uninstall.json"),
            other => panic!("no sample {other}"),
        };
        serde_json::from_str(text).unwrap()
    }

    fn watch_notice(frame: &Value) -> OverviewEvent {
        overview_notice(&serde_json::to_vec(frame).unwrap()).unwrap()
    }

    #[test]
    fn overview_watch_snapshots_apply_the_unary_overview_body() {
        let sample = sample("overview-watch");
        let mut flows = Flows::default();
        let scope = Some("agent_phone_owner".into());
        // Basal's v1.5 change renames a copy rather than turning a flow
        // off, so the two answers are told apart by when they were read.
        for (frame, read, as_of) in [
            ("snapshot", "read", 1777593600000),
            ("changed", "changedRead", 1777593600001),
        ] {
            assert_eq!(sample[frame]["body"], sample[read]);
            let expected = overview_reply(
                &serde_json::to_vec(&serde_json::json!({ "result": sample[read] })).unwrap(),
            )
            .unwrap();
            assert!(expected.1.is_empty());
            assert_eq!(expected.0.as_of, as_of);
            assert_eq!(expected.0.flows[0].id, "flow-watch-synthetic");
            flows.apply_event(scope.clone(), watch_notice(&sample[frame]));
            assert_eq!(flows.lists.get(&scope), Some(&Ok(expected.0)));
            assert!(flows.watches[&scope].live());
            assert!(flows.watches[&scope].has_digest(sample[frame]["digest"].as_str().unwrap()));
        }
    }

    #[test]
    fn overview_watch_hint_requests_one_reread_and_applies_it() {
        let sample = sample("overview-watch");
        let mut flows = Flows::default();
        flows.apply_event(None, watch_notice(&sample["snapshot"]));
        let digest = sample["changed"]["digest"].as_str().unwrap();
        let hint = serde_json::json!({ "frame": "hint", "digest": digest });
        assert_eq!(
            flows.apply_event(None, watch_notice(&hint)),
            Some(digest.to_string()),
            "a new hint must request a unary overview read"
        );
        assert_eq!(flows.apply_event(None, watch_notice(&hint)), None);
        assert_eq!(flows.lists[&None].as_ref().unwrap().as_of, 1777593600000);
        let result = overview_reply(
            &serde_json::to_vec(&serde_json::json!({ "result": sample["changedRead"] })).unwrap(),
        );
        flows.apply_event(
            None,
            SnapshotEvent::HintRead(
                Op::BasalFlowOverviewWatch,
                digest.into(),
                result.map_err(Into::into),
            ),
        );
        assert_eq!(flows.lists[&None].as_ref().unwrap().as_of, 1777593600001);
        assert_eq!(flows.apply_event(None, watch_notice(&hint)), None);
    }

    #[test]
    fn overview_watch_refuses_wrapped_notices_and_wrapped_snapshot_bodies() {
        let sample = sample("overview-watch");
        for frame in [
            sample["snapshot"].clone(),
            serde_json::json!({ "frame": "hint", "digest": "large-overview" }),
        ] {
            let wrapped = serde_json::to_vec(&serde_json::json!({ "result": frame })).unwrap();
            assert!(
                super::super::read_snapshot(Op::BasalFlowOverviewWatch, &wrapped, overview_reply)
                    .is_err()
            );
        }
        let mut nested = sample["snapshot"].clone();
        nested["body"] = serde_json::json!({ "result": nested["body"] });
        assert!(
            super::super::read_snapshot(
                Op::BasalFlowOverviewWatch,
                &serde_json::to_vec(&nested).unwrap(),
                overview_reply,
            )
            .is_err()
        );
    }

    #[test]
    fn overview_watch_suppresses_timed_reads_until_down() {
        let sample = sample("overview-watch");
        let mut flows = Flows::default();
        flows.asked.insert(None, Instant::now() - REREAD);
        assert!(
            !flows.list_due(&None),
            "first give the watching snapshot a chance"
        );
        for down in [
            SnapshotEvent::WatchDown(Op::BasalFlowOverviewWatch, None),
            SnapshotEvent::WatchDown(
                Op::BasalFlowOverviewWatch,
                Some("watch_limit_reached".into()),
            ),
        ] {
            flows.apply_event(None, watch_notice(&sample["snapshot"]));
            assert!(
                !flows.list_due(&None),
                "a healthy overview watch must suppress the timed reread"
            );
            assert!(!flows.list_due(&Some("another-agent".into())));
            flows.apply_event(None, down);
            assert!(
                flows.list_due(&None),
                "a down watch must restore timed reads"
            );
            assert_eq!(
                flows.lists[&None].as_ref().unwrap().flows[0].state,
                "enabled"
            );
        }
        flows.apply_event(None, watch_notice(&sample["snapshot"]));
        flows.apply_uninstall("flow-watch-synthetic", Ok(()));
        assert!(
            !flows.list_due(&None),
            "the working watch also delivers uninstall changes"
        );
    }

    #[test]
    fn overview_watch_keeps_inflight_reads_and_last_good_data() {
        let sample = sample("overview-watch");
        let mut flows = Flows::default();
        flows.apply_event(
            None,
            SnapshotEvent::WatchDown(Op::BasalFlowOverviewWatch, None),
        );
        assert!(flows.begin_list(&None));
        flows.apply_event(None, watch_notice(&sample["snapshot"]));
        assert!(flows.list_reading(&None));
        flows.apply_event(
            None,
            SnapshotEvent::HintRead(
                Op::BasalFlowOverviewWatch,
                "failed-read".into(),
                Err("read failed".into()),
            ),
        );
        assert!(flows.list_reading(&None));
        assert!(!flows.watches[&None].live());
        // The snapshot came after this read began, so its answer is no news.
        flows.apply_event(
            None,
            SnapshotEvent::Read(overview(&sample["changedRead"]).map_err(Into::into)),
        );
        assert!(!flows.list_reading(&None));
        assert_eq!(flows.lists[&None].as_ref().unwrap().as_of, 1777593600000);
        flows.apply_event(
            None,
            SnapshotEvent::Read(overview(&sample["changedRead"]).map_err(Into::into)),
        );
        assert_eq!(flows.lists[&None].as_ref().unwrap().as_of, 1777593600001);
        flows.apply_event(None, SnapshotEvent::Read(Err("route lost".into())));
        assert_eq!(flows.lists[&None].as_ref().unwrap().as_of, 1777593600001);
    }

    #[test]
    fn overview_watch_uses_the_same_scope_params_and_management_route_as_reads() {
        for scope in [None, Some("agent_phone_owner".into())] {
            let params = overview_params(&scope);
            assert_eq!(watch_params(&scope, false), params);
            let (read_target, _, read) = request(Op::BasalFlowOverview, &params);
            let (watch_target, _, watch) = request(Op::BasalFlowOverviewWatch, &params);
            assert!(matches!(
                watch_target,
                subc_protocol::RouteTarget::ManagementSurface { ref module_id } if module_id == "basal"
            ));
            assert_eq!(watch_target, read_target);
            let read: Value = serde_json::from_slice(&read).unwrap();
            let watch: Value = serde_json::from_slice(&watch).unwrap();
            assert_eq!(watch["method"], "flow.overview_watch");
            assert_eq!(watch["params"], read["params"]);
            assert!(watch["params"].get("include_removed").is_none());
            assert_eq!(
                watch["params"].get("agent_id").and_then(Value::as_str),
                scope.as_deref()
            );
        }
    }

    #[test]
    fn the_list_reads_each_flow_with_who_it_is_for_and_how_it_last_ran() {
        let (overview, unreadable) = overview(&sample("overview")).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let audiences: Vec<(&str, Option<&Audience>)> = overview
            .flows
            .iter()
            .map(|f| (f.id.as_str(), f.audience.as_ref()))
            .collect();
        assert_eq!(
            audiences,
            [
                ("flow-phone-global", Some(&Audience::Everyone)),
                (
                    "flow-phone-other",
                    Some(&Audience::Agent("agent_phone_other".into()))
                ),
                ("flow-phone-owned", None),
                (
                    "flow-phone-workspace",
                    Some(&Audience::Workspace {
                        id: "workspace_phone_synthetic".into(),
                        name: Some("Synthetic workspace".into())
                    })
                ),
            ]
        );
        let owned = &overview.flows[2];
        assert_eq!(owned.owner.as_deref(), Some("agent_phone_owner"));
        assert_eq!(
            owned.last_run,
            Some(LastRun {
                at: 1777593600002,
                outcome: "failed".into()
            })
        );
        assert!(!overview.membership_unknown);
        let (partial, _) = super::overview(&sample("overview-membership-unavailable")).unwrap();
        assert!(
            partial.membership_unknown,
            "an unknown membership is not a full list"
        );
    }

    /// A flow Prefrontal holds keeps its state and carries the hold's reason,
    /// with when it began only when basal knows; a flow not held carries none.
    #[test]
    fn a_held_flow_reads_its_hold_in_the_list_and_in_full() {
        let held = |name: &str| {
            let (overview, unreadable) = overview(&sample(name)).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            overview.flows[0].clone()
        };
        let full = |name: &str| details(&sample(name)).unwrap().0.flow;
        let since = InstallHold {
            reason: "catalog_status_stale".into(),
            since: Some(1777593540000),
        };
        let unknown_since = InstallHold {
            since: None,
            ..since.clone()
        };
        let flow = held("overview-held");
        assert_eq!(flow.state, "enabled");
        assert_eq!(flow.hold.as_ref(), Some(&since));
        assert_eq!(
            held("overview-held-no-since").hold,
            Some(unknown_since.clone())
        );
        assert_eq!(full("details-held").hold, Some(since));
        assert_eq!(full("details-held-no-since").hold, Some(unknown_since));
        let (plain, _) = overview(&sample("overview")).unwrap();
        assert!(plain.flows.iter().all(|flow| flow.hold.is_none()));
        assert_eq!(full("details").hold, None);
    }

    #[test]
    fn a_flow_in_full_reads_its_ops_sinks_installs_and_runs() {
        let (details, unreadable) = details(&sample("details")).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            details.ops,
            [
                ("mock".to_string(), "echo".to_string()),
                ("mock".to_string(), "send".to_string())
            ]
        );
        assert_eq!(details.sinks, ["Target"]);
        assert_eq!(
            (
                details.installs[0].state.as_str(),
                details.installs[0].approval.as_deref()
            ),
            ("approved", Some("card"))
        );
        let run = &details.runs[0];
        assert_eq!(
            (run.outcome.as_str(), run.trigger.as_str()),
            ("failed", "schedule")
        );
        assert_eq!(
            run.error,
            Some((
                Some("script".into()),
                "Synthetic failure second line".into()
            ))
        );
    }

    #[test]
    fn a_flow_reads_its_authors_explanation_from_the_pinned_and_live_details() {
        let reply = sample("details");
        let (pinned, unreadable) = details(&reply).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!(
            pinned.explanation.as_deref(),
            Some(
                "Exercises the declared trigger and grants for a test, without additional effects."
            )
        );
        assert_eq!(pinned.changes, None);
        let wrapped = serde_json::to_vec(&serde_json::json!({ "result": reply })).unwrap();
        assert_eq!(details(&body(&wrapped).unwrap()).unwrap().0, pinned);
    }

    #[test]
    fn older_flow_details_have_no_author_words() {
        let mut reply = sample("details");
        reply["manifest"]
            .as_object_mut()
            .unwrap()
            .remove("explanation");
        let (older, unreadable) = details(&reply).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        assert_eq!((older.explanation, older.changes), (None, None));
    }

    #[test]
    fn flow_author_words_are_plain_strings_with_line_breaks() {
        let mut reply = sample("details");
        let explanation = "**Author's words**\nNot Markdown.";
        let changes = "Added a trigger.\nKept the grants.";
        reply["manifest"]["explanation"] = explanation.into();
        reply["manifest"]["changes"] = changes.into();
        let (full, _) = details(&reply).unwrap();
        assert_eq!(full.explanation.as_deref(), Some(explanation));
        assert_eq!(full.changes.as_deref(), Some(changes));
        for field in ["explanation", "changes"] {
            let mut malformed = reply.clone();
            malformed["manifest"][field] = serde_json::json!({ "text": "not a string" });
            let (shown, unreadable) = details(&malformed).expect("the rest of the detail shows");
            assert_eq!((shown.explanation, shown.changes), (None, None), "{field}");
            assert_eq!(shown.ops, full.ops, "{field} cost the flow's other facts");
            assert_eq!(unreadable.len(), 1, "{field} was not logged");
        }
    }

    #[test]
    fn a_live_reply_arrives_inside_its_result_and_reads_as_the_sample() {
        let wrapped =
            serde_json::to_vec(&serde_json::json!({ "result": sample("overview") })).unwrap();
        let (live, _) = overview(&body(&wrapped).unwrap()).unwrap();
        let (pinned, _) = overview(&sample("overview")).unwrap();
        assert_eq!(live, pinned);
        // The bare body alone is not what basal sends.
        assert!(body(&serde_json::to_vec(&sample("overview")).unwrap()).is_err());
    }

    #[test]
    fn a_flow_row_this_app_cannot_read_leaves_the_rest() {
        let mut reply = sample("overview");
        reply["flows"][1].as_object_mut().unwrap().remove("title");
        let (overview, unreadable) = overview(&reply).unwrap();
        assert_eq!((overview.flows.len(), unreadable.len()), (3, 1));
        assert_eq!(
            uninstall_params("flow-phone-owned"),
            serde_json::json!({ "flow_id": "flow-phone-owned" })
        );
        assert_eq!(overview_params(&None), serde_json::json!({}));
        assert_eq!(
            overview_params(&Some("agent_phone_owner".into())),
            serde_json::json!({ "agent_id": "agent_phone_owner" })
        );
        assert_eq!(sample("uninstall")["flow_id"], "flow-phone-owned");
    }

    /// Whatever keeps a copy in place reads as kept, even a keeper this app
    /// can't read; only an absent or null `managed_by` leaves the copy free.
    #[test]
    fn a_keeper_this_app_cannot_name_still_keeps_the_copy() {
        let keeper = |managed_by: Option<Value>| {
            let mut reply = sample("overview");
            if let Some(managed_by) = managed_by {
                reply["flows"][0]["managed_by"] = managed_by;
            }
            let (read, unreadable) = overview(&reply).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            read.flows[0].display.managed_by.clone()
        };
        assert_eq!(keeper(None), None);
        assert_eq!(keeper(Some(Value::Null)), None);
        assert_eq!(
            keeper(Some(
                serde_json::json!({"kind":"persona","persona_id":"alfonso"})
            )),
            Some(Keeper::Persona {
                persona_id: "alfonso".into(),
                title: None
            })
        );
        for unknown in [
            serde_json::json!({"kind":"service","service":"later"}),
            serde_json::json!({"kind":"persona"}),
            serde_json::json!({"module":"magic-context"}),
            serde_json::json!("magic-context"),
        ] {
            assert_eq!(
                keeper(Some(unknown.clone())),
                Some(Keeper::Unknown),
                "{unknown}"
            );
        }
    }

    /// Who disabled a flow reads as basal names it: a word this app knows,
    /// one it doesn't, or nobody named at all, each keeping the row and its
    /// reason. Absent is not a name.
    #[test]
    fn who_disabled_a_flow_reads_as_basal_names_it() {
        let disabled = |disabled: Option<Value>| {
            let mut reply = sample("overview");
            match disabled {
                Some(disabled) => reply["flows"][0]["disabled"] = disabled,
                None => {
                    reply["flows"][0]
                        .as_object_mut()
                        .unwrap()
                        .remove("disabled");
                }
            }
            let (read, unreadable) = overview(&reply).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            assert_eq!(read.flows.len(), 4);
            read.flows[0].disabled.clone()
        };
        let why = || Some("Synthetic reason".to_owned());
        for by in ["owner", "persona", "operator", "synthetic_later_word"] {
            assert_eq!(
                disabled(Some(
                    serde_json::json!({"by": by, "reason": "Synthetic reason"})
                )),
                Some((Some(by.to_owned()), why())),
                "{by}"
            );
        }
        assert_eq!(
            disabled(Some(serde_json::json!({"reason": "Synthetic reason"}))),
            Some((None, why()))
        );
        assert_eq!(
            disabled(Some(serde_json::json!({"by": null}))),
            Some((None, None))
        );
        assert_eq!(disabled(Some(Value::Null)), None);
        assert_eq!(disabled(None), None);
    }

    /// Run facts this app can't read leave the trigger words to say when the
    /// flow runs, and never cost the row. An ending this app doesn't know is
    /// still a declared ending.
    #[test]
    fn run_facts_this_app_cannot_read_leave_the_trigger_words_and_the_row() {
        let read = |member: &str, value: Option<Value>| {
            let mut reply = sample("overview");
            match value {
                Some(value) => reply["flows"][0][member] = value,
                None => {
                    reply["flows"][0].as_object_mut().unwrap().remove(member);
                }
            }
            let (read, unreadable) = overview(&reply).unwrap();
            assert!(unreadable.is_empty(), "{unreadable:?}");
            assert_eq!(read.flows.len(), 4);
            assert_eq!(read.flows[0].trigger, "on plexus pull_request_review");
            read.flows[0].display.clone()
        };
        assert!(read("when", None).when.is_none());
        for unreadable in [
            serde_json::json!(null),
            serde_json::json!("on review"),
            serde_json::json!({"repeats": "yes"}),
            serde_json::json!({"events": [{"module": "plexus"}], "repeats": true}),
            serde_json::json!({"schedule": {"cron": 5}, "repeats": true}),
        ] {
            assert_eq!(
                read("when", Some(unreadable.clone())).when,
                None,
                "{unreadable}"
            );
        }
        // A `when` without `repeats` says nothing either way about it.
        let events_only = read(
            "when",
            Some(
                serde_json::json!({"events": [{"module": "plexus", "name": "pull_request_review"}]}),
            ),
        );
        assert_eq!(events_only.when.unwrap().repeats, None);
        for (sent, ends) in [
            (None, None),
            (Some(Value::Null), None),
            (
                Some(serde_json::json!("first_match")),
                Some(Ends::FirstMatch),
            ),
            (
                Some(serde_json::json!("after_three")),
                Some(Ends::Other("after_three".into())),
            ),
            (
                Some(serde_json::json!({"after": 3})),
                Some(Ends::Other(r#"{"after":3}"#.into())),
            ),
        ] {
            assert_eq!(read("ends", sent.clone()).ends, ends, "{sent:?}");
        }
        let at = |at: Option<&str>| {
            Schedule {
                cron: None,
                interval: None,
                at: at.map(str::to_owned),
                tz: None,
            }
            .at_ms()
        };
        assert_eq!(at(Some("2026-05-01T00:30:00Z")), Some(1_777_595_400_000));
        assert_eq!(
            at(Some("2026-05-01T02:30:00+02:00")),
            Some(1_777_595_400_000)
        );
        assert_eq!(at(Some("tomorrow at ten")), None);
        assert_eq!(at(None), None);
    }
}

/// How the answers to an Alfonso's persona flow list reads, and to its Turn
/// off and Turn on writes, are placed whatever order they arrive in. The
/// lists are Agent Coordination's recorded replies
/// (`fixtures/persona-flows-v1/`), read as recorded.
#[cfg(test)]
mod persona_read_tests {
    use super::*;
    use crate::wire::persona_flows::{ConfiguredAt, Failure, List};

    const AGENT: &str = "agent_sample_sage";
    const CALENDAR: &str = "sample-calendar";
    const CLEANUP: &str = "sample-cleanup";

    fn recorded(name: &str) -> List {
        let text = match name {
            "list" => fixture!("persona-flows-v1/list.json"),
            "after-disable" => fixture!("persona-flows-v1/list-after-disable.json"),
            "after-clear" => fixture!("persona-flows-v1/list-after-clear.json"),
            other => panic!("no list {other}"),
        };
        let vector: Value = serde_json::from_str(text).unwrap();
        persona_flows::list_reply(&serde_json::to_vec(&vector["reply"]).unwrap()).unwrap()
    }

    fn switch(package: &str) -> Override {
        Override {
            agent: AGENT.into(),
            package: package.into(),
            clear: false,
        }
    }

    fn bound(binding: u64) -> ListScope {
        ListScope {
            binding: Some(binding),
            configuration: None,
        }
    }

    fn configured(persona: &str, revision: u64) -> ListScope {
        ListScope {
            binding: Some(1),
            configuration: Some(ConfiguredAt {
                persona: persona.into(),
                version: Some("1.0.0".into()),
                revision: Some(revision),
            }),
        }
    }

    fn write<'a>(held: &'a Flows, package: &str) -> Option<&'a PersonaWrite> {
        held.persona_writes.get(&(AGENT.into(), package.into()))
    }

    /// The Alfonso's list read once and held, as a page in sight reads it
    /// when it comes into view.
    fn read_once(scope: ListScope) -> Flows {
        let mut held = Flows::default();
        assert!(
            !held.persona_scope(AGENT, scope),
            "the first sight is no change"
        );
        let read = held.begin_persona(AGENT).unwrap();
        assert!(held.apply_persona(AGENT.into(), read, Ok(recorded("list"))));
        assert!(held.persona_held(AGENT).current);
        held
    }

    /// Sends a write of `package` and lands its answer; gives the number
    /// of the read the answer began.
    fn written(held: &mut Flows, package: &str, refused: bool) -> u64 {
        let sent = held.begin_persona_write(&switch(package)).unwrap();
        assert_eq!(write(held, package), Some(&PersonaWrite::Sending));
        held.persona_written(&switch(package), sent, refused)
            .unwrap()
    }

    #[test]
    fn an_older_read_never_replaces_a_later_list() {
        let mut held = read_once(bound(1));
        let older = held.begin_persona(AGENT).unwrap();
        let later = written(&mut held, CALENDAR, false);
        assert!(held.apply_persona(AGENT.into(), later, Ok(recorded("after-disable"))));
        assert!(!held.apply_persona(AGENT.into(), older, Ok(recorded("list"))));
        assert!(!held.apply_persona(AGENT.into(), older, Err(Failure::Unanswered)));
        let shown = held.persona_held(AGENT);
        assert_eq!(shown.list, Some(&recorded("after-disable")));
        assert_eq!(shown.failed, None);
        assert!(shown.current);
    }

    #[test]
    fn a_failed_read_keeps_the_last_good_list_only_beside_its_failure() {
        let mut held = read_once(bound(1));
        let read = held.begin_persona(AGENT).unwrap();
        assert!(held.apply_persona(AGENT.into(), read, Err(Failure::Unanswered)));
        assert_eq!(held.personas[AGENT], Err(Failure::Unanswered));
        let shown = held.persona_held(AGENT);
        assert_eq!(shown.list, Some(&recorded("list")), "the last good facts");
        assert_eq!(shown.failed, Some(Failure::Unanswered));
        assert!(!shown.current, "no count, split or switch from them");

        let read = held.begin_persona(AGENT).unwrap();
        assert!(held.apply_persona(AGENT.into(), read, Ok(recorded("after-clear"))));
        let shown = held.persona_held(AGENT);
        assert_eq!(shown.list, Some(&recorded("after-clear")));
        assert_eq!(shown.failed, None);
        assert!(shown.current);
    }

    #[test]
    fn a_switch_is_busy_until_its_answer_and_reopens_only_after_a_later_list() {
        let mut held = read_once(bound(1));
        let before = held.begin_persona(AGENT).unwrap();
        let sent = held.begin_persona_write(&switch(CALENDAR)).unwrap();
        assert!(!held.persona_switch_open(AGENT, CALENDAR));
        assert_eq!(
            held.begin_persona_write(&switch(CALENDAR)),
            None,
            "no second switch while one is on its way"
        );
        let reread = held
            .persona_written(&switch(CALENDAR), sent, false)
            .unwrap();
        assert_eq!(
            write(&held, CALENDAR),
            Some(&PersonaWrite::Rereading),
            "busy ends at the write's answer"
        );
        assert_eq!(held.begin_persona_write(&switch(CALENDAR)), None);
        // A read begun before the answer cannot confirm it.
        held.apply_persona(AGENT.into(), before, Ok(recorded("list")));
        assert_eq!(write(&held, CALENDAR), Some(&PersonaWrite::Rereading));
        assert!(!held.persona_switch_open(AGENT, CALENDAR));
        assert!(held.apply_persona(AGENT.into(), reread, Ok(recorded("after-disable"))));
        assert_eq!(write(&held, CALENDAR), None);
        assert!(held.persona_switch_open(AGENT, CALENDAR));
    }

    #[test]
    fn only_a_writes_own_answer_refuses_it() {
        let mut held = read_once(bound(1));
        let after_refusal = written(&mut held, CALENDAR, true);
        assert_eq!(write(&held, CALENDAR), Some(&PersonaWrite::Refused));
        assert!(held.persona_switch_open(AGENT, CALENDAR), "pressed again");
        let after_answer = written(&mut held, CLEANUP, false);
        assert!(held.apply_persona(AGENT.into(), after_answer, Err(Failure::Unanswered)));
        assert_eq!(
            write(&held, CLEANUP),
            Some(&PersonaWrite::Rereading),
            "a failed reread is the list's failure, not the write's"
        );
        assert!(!held.persona_switch_open(AGENT, CLEANUP));
        assert_eq!(held.persona_held(AGENT).failed, Some(Failure::Unanswered));
        held.apply_persona(AGENT.into(), after_refusal, Ok(recorded("list")));
        assert_eq!(
            write(&held, CALENDAR),
            Some(&PersonaWrite::Refused),
            "a list leaves a refusal as it was"
        );
        let read = held.begin_persona(AGENT).unwrap();
        assert!(held.apply_persona(AGENT.into(), read, Ok(recorded("after-clear"))));
        assert_eq!(write(&held, CLEANUP), None, "a later list confirms it");
        assert_eq!(write(&held, CALENDAR), Some(&PersonaWrite::Refused));
    }

    /// Two switches on different packages, each answered, then their
    /// rereads: the second's began after both answers, the first's
    /// between them.
    fn two_switches() -> (Flows, u64, u64) {
        let mut held = read_once(bound(1));
        let first = held.begin_persona_write(&switch(CALENDAR)).unwrap();
        let second = held.begin_persona_write(&switch(CLEANUP)).unwrap();
        let first = held
            .persona_written(&switch(CALENDAR), first, false)
            .unwrap();
        let second = held
            .persona_written(&switch(CLEANUP), second, false)
            .unwrap();
        (held, first, second)
    }

    #[test]
    fn a_later_list_confirming_both_switches_outlasts_the_earlier_reads_late_failure() {
        let (mut held, first, second) = two_switches();
        assert!(held.apply_persona(AGENT.into(), second, Ok(recorded("after-disable"))));
        assert!(!held.apply_persona(AGENT.into(), first, Err(Failure::Unanswered)));
        for package in [CALENDAR, CLEANUP] {
            assert_eq!(write(&held, package), None, "{package} is confirmed");
            assert!(held.persona_switch_open(AGENT, package));
        }
        let shown = held.persona_held(AGENT);
        assert_eq!(shown.list, Some(&recorded("after-disable")));
        assert_eq!(shown.failed, None);
        assert!(shown.current);
    }

    #[test]
    fn when_only_the_later_reread_fails_the_earlier_list_confirms_only_its_own_switch() {
        for later_first in [false, true] {
            let (mut held, first, second) = two_switches();
            let landed = [
                (first, Ok(recorded("after-disable"))),
                (second, Err(Failure::Unanswered)),
            ];
            let landed = if later_first {
                [landed[1].clone(), landed[0].clone()]
            } else {
                landed
            };
            for (read, result) in landed {
                held.apply_persona(AGENT.into(), read, result);
            }
            assert_eq!(write(&held, CALENDAR), None, "{later_first}");
            assert_eq!(
                write(&held, CLEANUP),
                Some(&PersonaWrite::Rereading),
                "{later_first}: an earlier list cannot confirm the later write"
            );
            assert!(!held.persona_switch_open(AGENT, CLEANUP));
            let shown = held.persona_held(AGENT);
            assert_eq!(shown.failed, Some(Failure::Unanswered), "{later_first}");
            assert_eq!(
                shown.list,
                Some(&recorded("after-disable")),
                "{later_first}"
            );
            assert!(!shown.current);

            let read = held.begin_persona(AGENT).unwrap();
            assert!(held.apply_persona(AGENT.into(), read, Ok(recorded("after-clear"))));
            assert_eq!(write(&held, CLEANUP), None, "{later_first}");
            assert!(held.persona_switch_open(AGENT, CLEANUP));
            assert!(held.persona_held(AGENT).current);
        }
    }

    #[test]
    fn a_new_binding_or_persona_drops_what_was_held_and_what_is_on_its_way() {
        for moved in [bound(2), configured("another-persona", 7)] {
            let mut held = read_once(configured("sample-sage", 7));
            let on_its_way = held.begin_persona(AGENT).unwrap();
            let refused = held.begin_persona_write(&switch(CLEANUP)).unwrap();
            held.persona_written(&switch(CLEANUP), refused, true);
            let sending = held.begin_persona_write(&switch(CALENDAR)).unwrap();
            assert!(held.persona_scope(AGENT, moved.clone()), "{moved:?}");
            assert_eq!(held.persona_held(AGENT).list, None, "{moved:?}");
            assert!(!held.personas.contains_key(AGENT));
            assert_eq!(write(&held, CLEANUP), None, "{moved:?}: its refusal goes");
            assert_eq!(
                write(&held, CALENDAR),
                Some(&PersonaWrite::Sending),
                "{moved:?}: still on its way, so not offered again"
            );
            assert!(!held.apply_persona(AGENT.into(), on_its_way, Ok(recorded("list"))));
            assert!(!held.personas.contains_key(AGENT), "{moved:?}");
            assert_eq!(
                held.persona_written(&switch(CALENDAR), sending, false),
                None,
                "{moved:?}: the earlier binding's answer begins no read"
            );
            assert_eq!(write(&held, CALENDAR), None, "{moved:?}");
            let read = held.begin_persona(AGENT).unwrap();
            assert!(held.apply_persona(AGENT.into(), read, Ok(recorded("after-clear"))));
            assert!(held.persona_held(AGENT).current, "{moved:?}");
        }
    }

    #[test]
    fn a_new_revision_withholds_the_held_list_until_a_read_begun_after_it() {
        let mut held = read_once(configured("sample-sage", 7));
        let on_its_way = held.begin_persona(AGENT).unwrap();
        assert!(
            !held.persona_scope(AGENT, bound(1)),
            "a configuration no longer held is no change"
        );
        assert!(held.persona_scope(AGENT, configured("sample-sage", 8)));
        let shown = held.persona_held(AGENT);
        assert_eq!(shown.list, Some(&recorded("list")), "its facts still show");
        assert!(!shown.current, "but it gives no switch");
        held.apply_persona(AGENT.into(), on_its_way, Ok(recorded("after-disable")));
        assert_eq!(
            held.persona_held(AGENT).list,
            Some(&recorded("after-disable"))
        );
        assert!(
            !held.persona_held(AGENT).current,
            "a read begun before the change is no newer evidence"
        );
        let read = held.begin_persona(AGENT).unwrap();
        assert!(held.apply_persona(AGENT.into(), read, Ok(recorded("after-disable"))));
        assert!(held.persona_held(AGENT).current);
    }

    /// Agent Coordination's recorded list with every pending declaration
    /// left out, the one change made to it, for a list that waits for no
    /// flow to show.
    fn settled() -> List {
        let mut list = recorded("list");
        list.flows
            .retain(|row| row.state != persona_flows::State::Pending);
        list
    }

    #[test]
    fn an_overview_change_makes_the_list_due_while_a_declaration_is_pending_or_marked() {
        let recorded_overview: Value =
            serde_json::from_str(fixture!("flows-phone-v1/overview.json")).unwrap();
        let (overview, _) = overview(&recorded_overview).unwrap();
        assert!(!overview.flows.is_empty());
        let mut changed = overview.clone();
        changed.flows.pop();
        changed.as_of += 1;
        let mut renewed = overview.clone();
        renewed.as_of += 2;
        let scope = Some(AGENT.to_owned());

        let mut held = read_once(bound(1));
        held.apply_list(scope.clone(), Ok((overview.clone(), vec![])));
        assert!(!held.persona_followup(AGENT, false), "the first overview");
        held.apply_list(scope.clone(), Ok((renewed, vec![])));
        assert!(!held.persona_followup(AGENT, false), "a renewal");
        held.apply_list(scope.clone(), Ok((changed.clone(), vec![])));
        assert!(held.persona_followup(AGENT, false), "pending declarations");
        held.begin_persona(AGENT).unwrap();
        assert!(!held.persona_followup(AGENT, false), "a list begun since");

        let read = held.begin_persona(AGENT);
        assert_eq!(read, None, "one read at a time");
        let mut held = Flows::default();
        held.persona_scope(AGENT, bound(1));
        let read = held.begin_persona(AGENT).unwrap();
        held.apply_persona(AGENT.into(), read, Ok(settled()));
        held.apply_list(scope.clone(), Ok((overview, vec![])));
        held.apply_list(scope, Ok((changed, vec![])));
        assert!(!held.persona_followup(AGENT, false), "nothing waits");
        assert!(held.persona_followup(AGENT, true), "a page keeps a mark");
    }
}
