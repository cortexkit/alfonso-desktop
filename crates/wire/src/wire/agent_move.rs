//! Moving an Alfonso to another of the person's computers. Fonsos and
//! Projects runs the whole move on both computers. The app
//! starts it (`agent.move`), may stop it before the other computer starts
//! taking it over (`agent.move_abort`, which also retries a stop that got
//! stuck), and reads it (`agent.moves` for the moves this computer holds,
//! `agent.move_status` for one). Entorhinal's location watch
//! (`agent.where_watch`) carries no move itself, only a sign that something
//! changed, so the app reads the move again at each of its notices.
//!
//! The computers a move may go to come from `agent.archive_targets`: every
//! computer the Alfonso's computers share, with whether its modules can read
//! the Alfonso's data. That is advice only; the move checks again at start.
//!
//! Replies come wrapped in `{"result": …}`; a refusal carries a code and, for
//! some codes, a detail the app words itself. Entorhinal's lists of steps,
//! statuses, hold codes and warning codes may gain words: a word this app
//! doesn't know is kept as it came, and never costs the rest of the record.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::agent_details::Request;
use super::archive::Targets;
use super::{Op, decode};

/// Entorhinal's refusal, or no readable answer. The refusal's message goes
/// in the log, never on the screen; its code and detail are worded by the
/// app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused { code: String, detail: Option<Value> },
    Unanswered,
}

impl Failure {
    pub fn cannot_ask(&self) -> bool {
        matches!(self, Self::Refused { code, detail } if super::projects::cannot_ask(code, detail.as_ref()))
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            Self::Refused { code, .. } => Some(code),
            Self::Unanswered => None,
        }
    }

    /// A text member of the refusal's detail.
    pub fn detail_text(&self, member: &str) -> Option<&str> {
        match self {
            Self::Refused {
                detail: Some(detail),
                ..
            } => detail.get(member)?.as_str(),
            _ => None,
        }
    }

    /// The first entry of an `agent_busy` refusal's list of what keeps the
    /// Alfonso busy.
    pub fn busy(&self) -> Option<Busy> {
        let Self::Refused {
            code,
            detail: Some(detail),
        } = self
        else {
            return None;
        };
        Busy::of(code, Some(detail))
    }
}

/// One thing that keeps an Alfonso from moving: a session or a module's own
/// reason.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Busy {
    /// The module that answered for it.
    #[serde(default)]
    pub participant: Option<String>,
    /// `session_active`, `liveness_unknown`, `busy_unknown` or a module's
    /// own code, such as `run_active`.
    #[serde(default)]
    pub reason_code: Option<String>,
}

impl Busy {
    /// The first entry of what keeps an Alfonso busy, in a refusal `code` of a
    /// move or an archive with `detail`.
    pub fn of(code: &str, detail: Option<&Value>) -> Option<Self> {
        if code != "agent_busy" {
            return None;
        }
        let refs = detail?.get("refs")?.as_array()?;
        refs.iter().find_map(|entry| Self::deserialize(entry).ok())
    }

    /// What the person can end or settle themselves, for the Alfonso `name`,
    /// so that `then` helps: `None` for a reply or a read that ends by itself.
    pub fn yours_to_settle(&self, name: &str, then: &str) -> Option<String> {
        let first = match (self.reason_code.as_deref()?, self.participant.as_deref()) {
            // A card without a deadline can wait for months.
            ("approval_open", _) => format!(
                "An approval for one of {name}\u{2019}s automations still waits for you. Answer it \
                 under Approvals"
            ),
            ("reconcile_open", _) => format!(
                "One of {name}\u{2019}s automations isn\u{2019}t through with its last run yet. Look at \
                 it under Flows"
            ),
            ("run_active", Some("basal")) => {
                return Some(format!(
                    "One of {name}\u{2019}s automations is running. Try again when it ends."
                ));
            }
            _ => return None,
        };
        Some(format!("{first}, then {then}."))
    }
}

/// Starts moving `agent` to the computer `to` names, its 32-hex member id.
/// The request key stays the same across tries of the same move, so a try
/// whose answer was lost returns the move it started instead of a second.
pub fn start(agent: &str, to: &str, request_key: &str) -> Request {
    Request::new(
        Op::AgentMove,
        agent,
        json!({"agent_id": agent, "to": to, "request_key": request_key}),
    )
}

/// Asks this computer's side of the move `cut_id` to stop and undo its part,
/// or, for a stop that got stuck, to try undoing it once more.
pub fn abort(agent: &str, cut_id: &str, request_key: &str) -> Request {
    Request::new(
        Op::AgentMoveAbort,
        agent,
        json!({"cut_id": cut_id, "request_key": request_key}),
    )
}

/// One read of the move `cut_id`, for `agent`'s dialog.
pub fn status(agent: &str, cut_id: &str) -> Request {
    Request::new(Op::AgentMoveStatus, agent, json!({"cut_id": cut_id}))
}

/// The moves this computer holds, read for `agent`'s dialog.
pub fn moves(agent: &str) -> Request {
    Request::new(Op::AgentMoves, agent, json!({}))
}

/// The computers `agent` may move to, and whether each can read its data.
pub fn targets(agent: &str) -> Request {
    Request::new(
        Op::AgentArchiveTargets,
        agent,
        super::archive::targets_params(agent),
    )
}

/// Entorhinal's answer to an accepted start: the move's id and its first
/// step.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Started {
    pub cut_id: String,
    pub step: String,
}

/// One move as this computer holds it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Move {
    pub cut_id: String,
    pub agent_id: String,
    /// `source` while the Alfonso leaves this computer, `receiver` while it
    /// comes to it.
    pub side: String,
    /// The other computer's member id.
    #[serde(default)]
    pub peer: Option<String>,
    /// The other computer's display name, when it has one.
    #[serde(default)]
    pub peer_name: Option<String>,
    /// The source's steps are `preparing`, `exported`, `sealed`,
    /// `published`, `releasing` and then `released`, or `aborted`.
    pub step: String,
    /// Older services omit this member; only its presence is meaningful.
    #[serde(default, deserialize_with = "member_present")]
    pub kept_chat_copy: bool,
    /// `waiting_for_target` while the other computer hasn't taken it up,
    /// and the holds `abort_stuck`, `held_as_fork` and `contract_violation`.
    #[serde(default)]
    pub status: Option<String>,
    /// Why a step waits: a module or a call that will be tried again.
    #[serde(default)]
    pub hold: Option<Hold>,
    /// The person, or Entorhinal itself, asked the move to stop.
    #[serde(default)]
    pub abort_requested: Option<AbortRequested>,
    /// Why a move stopped: `operator` when the person stopped it.
    #[serde(default)]
    pub reason: Option<String>,
    /// Interpret this only for the corresponding stop reason. An operator
    /// stop or expiry can carry something different or nothing at all.
    #[serde(default)]
    detail: Option<Box<Value>>,
    /// The request key the start was sent with, on the source's record; a
    /// receiver's record may have none. A start whose answer was lost is
    /// known by it, with its agent and the computer it goes to.
    #[serde(default)]
    pub request_key: Option<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub warnings: Vec<Warning>,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub losses: Vec<Loss>,
}

pub(crate) fn member_present<'de, D: Deserializer<'de>>(de: D) -> Result<bool, D::Error> {
    serde::de::IgnoredAny::deserialize(de)?;
    Ok(true)
}

/// Why a step waits or holds.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Hold {
    pub code: String,
    /// The module that answered, when one did.
    #[serde(default)]
    pub module_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AbortRequested {
    #[serde(default)]
    pub reason: Option<String>,
}

/// Something the person should know about a finished move.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Warning {
    /// `release_not_enforced` when a module on the old computer can't stop
    /// writes to its old copy.
    pub code: String,
    #[serde(default)]
    pub module_id: Option<String>,
}

/// What a module couldn't carry, as it reported it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Loss {
    /// The module.
    pub participant: String,
    /// `optional_participant_absent` when the other computer doesn't run
    /// the module; any other reason is the module's own word.
    pub reason: String,
    pub count: u64,
}

pub const SOURCE: &str = "source";
pub const ABORT_STUCK: &str = "abort_stuck";
pub const HELD_AS_FORK: &str = "held_as_fork";
pub const CONTRACT_VIOLATION: &str = "contract_violation";
pub const RELEASE_NOT_ENFORCED: &str = "release_not_enforced";
pub const OPTIONAL_ABSENT: &str = "optional_participant_absent";

/// A service's final refusal, distinct from a hold while a step is retried.
pub struct Refusal<'a> {
    pub module: Option<&'a str>,
    pub code: Option<&'a str>,
    pub message: Option<&'a str>,
    pub divergence: Option<Divergence>,
}

/// Before takeover, a service checks whether its data for the incoming
/// Fonso has changed on the receiving computer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Divergence {
    Advanced,
    Unknown,
}

impl Move {
    pub fn refusal(&self) -> Option<Refusal<'_>> {
        if self.step != "aborted"
            || !matches!(
                self.reason.as_deref(),
                Some("participant_refused" | "door_refused" | "diverged")
            )
        {
            return None;
        }
        let text = |field: &str| {
            self.detail
                .as_ref()?
                .get(field)?
                .as_str()
                .filter(|s| !s.trim().is_empty())
        };
        if self.reason.as_deref() == Some("diverged") {
            return Some(Refusal {
                module: text("module_id"),
                code: None,
                message: text("reason"),
                divergence: Some(match text("state") {
                    Some("advanced") => Divergence::Advanced,
                    _ => Divergence::Unknown,
                }),
            });
        }
        Some(Refusal {
            module: text("module_id"),
            code: text("code"),
            message: text("reason").or_else(|| text("message")),
            divergence: None,
        })
    }

    /// Whether the move still runs, waits or holds: it hasn't reached an
    /// ending on this computer.
    pub fn open(&self) -> bool {
        !matches!(
            self.step.as_str(),
            "released" | "aborted" | "done" | "taken_over"
        )
    }

    /// The hold that stops the move until someone acts, when it has one.
    pub fn held(&self) -> Option<&str> {
        self.status
            .as_deref()
            .filter(|status| matches!(*status, ABORT_STUCK | HELD_AS_FORK | CONTRACT_VIOLATION))
    }
}

fn null_as_empty<'de, D, T>(d: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}

pub fn start_reply(result: Result<Vec<u8>, CallError>) -> Result<Started, Failure> {
    reply(Op::AgentMove, result)
}

/// The move as a stop left it, or a refusal such as `invalid_state` once
/// the other computer has started taking it over.
pub fn abort_reply(result: Result<Vec<u8>, CallError>) -> Result<Move, Failure> {
    reply(Op::AgentMoveAbort, result)
}

pub fn status_reply(result: Result<Vec<u8>, CallError>) -> Result<Move, Failure> {
    reply(Op::AgentMoveStatus, result)
}

#[derive(Deserialize)]
struct Listed {
    moves: Vec<Value>,
}

/// The moves this computer holds; one this app can't read is logged and
/// left out, so it never costs the others.
pub fn moves_reply(result: Result<Vec<u8>, CallError>) -> Result<Vec<Move>, Failure> {
    moves_listing(result).map(|listing| listing.moves)
}

/// The moves a computer holds, with how many of its rows this app couldn't
/// read: a move in one of those may be the one looked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub moves: Vec<Move>,
    pub unreadable: usize,
}

pub fn moves_listing(result: Result<Vec<u8>, CallError>) -> Result<Listing, Failure> {
    let listed: Listed = reply(Op::AgentMoves, result)?;
    let mut listing = Listing::default();
    for row in listed.moves {
        match Move::deserialize(&row) {
            Ok(record) => listing.moves.push(record),
            Err(error) => {
                log_line!("agent.moves: passed over a move this app cannot read: {error}");
                listing.unreadable += 1;
            }
        }
    }
    Ok(listing)
}

pub fn targets_reply(result: Result<Vec<u8>, CallError>) -> Result<Targets, Failure> {
    reply(Op::AgentArchiveTargets, result)
}

/// The open move that takes `agent` away from this computer, among `moves`.
pub fn leaving<'a>(moves: &'a [Move], agent: &str) -> Option<&'a Move> {
    moves
        .iter()
        .find(|record| record.agent_id == agent && record.side == SOURCE && record.open())
}

/// The one move among `listing` that the start of `agent` to the computer
/// `to`, sent with `request_key`, began on the computer that lists it: its
/// source record names that agent, key and computer. None when no record
/// does, more than one does, or a row couldn't be read and might be it.
pub fn started_by<'a>(
    listing: &'a Listing,
    agent: &str,
    request_key: &str,
    to: &str,
) -> Option<&'a Move> {
    if listing.unreadable > 0 {
        return None;
    }
    let mut found = listing.moves.iter().filter(|record| {
        record.side == SOURCE
            && record.agent_id == agent
            && record.request_key.as_deref() == Some(request_key)
            && record.peer.as_deref() == Some(to)
    });
    let record = found.next()?;
    found.next().is_none().then_some(record)
}

fn reply<T: DeserializeOwned>(op: Op, result: Result<Vec<u8>, CallError>) -> Result<T, Failure> {
    let bytes = match result {
        Ok(bytes) => bytes,
        Err(CallError::Module(refusal)) => {
            log_line!("{}: {}: {}", op.name(), refusal.code, refusal.message);
            return Err(Failure::Refused {
                code: refusal.code,
                detail: refusal.detail,
            });
        }
        Err(error) => {
            log_line!("{}: {error}", op.name());
            return Err(Failure::Unanswered);
        }
    };
    decode(&bytes).map_err(|error| {
        log_line!("{} reply: {error}", op.name());
        Failure::Unanswered
    })
}

#[cfg(any(test, feature = "test-support"))]
pub mod samples;
#[cfg(test)]
mod tests;
