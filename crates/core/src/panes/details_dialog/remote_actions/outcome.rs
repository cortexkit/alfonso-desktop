//! The result of a confirmed paired change, as the dialog must treat it.
//!
//! Only a change proven never to have left this computer is unsent: it may
//! be pressed again without any risk of making it twice. A change that may
//! have reached the other computer is uncertain until a read settles it,
//! and a module's refusal is that module's answer, kept as it came. A
//! success is read once, by its operation's own decoder, before anything
//! settles: a success that can't be read, or that names another change, is
//! uncertain.

use serde_json::Value;
use subc_client_rs::CallError;

use super::Conflict;
use crate::wire::conn::DetailsUnavailable;
use crate::wire::{Op, agent_details, agent_move, archive, maybe_sent, projects};

/// The code a paired computer refuses an operation it doesn't share with.
const NOT_EXPOSED: &str = "fed_not_exposed";

/// How a confirmed change ended.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome<T = Vec<u8>> {
    /// The module answered with a success.
    Done(T),
    /// The module refused the change.
    Refused(Refusal),
    /// The change never left this computer.
    Unsent(Unsent),
    /// The change may have reached the other computer, and its answer was
    /// lost or couldn't be read.
    Uncertain,
}

/// A module's refusal. Its technical message is not screen copy, so only
/// the code and detail are kept.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub code: String,
    pub detail: Option<Value>,
}

/// Why a change never left this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsent {
    /// The dialog no longer showed what was reviewed.
    Lapsed,
    /// A read the change depends on is no longer valid for the binding.
    Reads,
    /// Another attempt holds the change's conflict key.
    Conflict(Conflict),
    /// No link to the destination, or not the one reviewed.
    NoLink,
    /// The destination no longer shares the operation or one it depends on,
    /// including a late refusal saying so.
    NotShared,
    /// The session or link the offers were reviewed on is no longer live.
    Detached,
    /// The transport proved it was not sent.
    NotSent,
}

/// A readable success of one confirmed change, by its operation.
// These short-lived results are not kept in a collection, so an allocation for
// every stopped move would not save meaningful space.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    /// `agent.move` started the move.
    Moved(agent_move::Started),
    /// `agent.move_abort` left the move as it says.
    Stopped(agent_move::Move),
    /// `agent.archive` started the archive.
    Archiving(archive::Started),
    /// `agent.archive_cancel` answered for the archive it names.
    Cancelling(archive::Cancelled),
    /// `remove_root` removed the requested root from the requested project.
    RootRemoved(projects::RootChanged),
    /// `add_root` added a folder to the requested project.
    RootAdded(projects::RootAdded),
    /// `agent.dispose` retired the Alfonso.
    Disposed(agent_details::Disposed),
}

impl Outcome {
    /// A change sent over a pairing. Every error that path reports as not
    /// sent is raised before the request leaves this computer.
    pub fn paired(result: Result<Vec<u8>, CallError>) -> Self {
        match result {
            Ok(bytes) => Self::Done(bytes),
            Err(CallError::Module(body)) if body.code == NOT_EXPOSED => {
                Self::Unsent(Unsent::NotShared)
            }
            Err(CallError::Module(body)) => Self::Refused(Refusal {
                code: body.code,
                detail: body.detail,
            }),
            Err(CallError::NotSent(source)) if source.is::<DetailsUnavailable>() => {
                Self::Unsent(Unsent::NotShared)
            }
            Err(CallError::NotSent(_)) => Self::Unsent(Unsent::NotSent),
            Err(_) => Self::Uncertain,
        }
    }

    /// A change sent to this computer's daemon. Its transport may report a
    /// request it forwarded as not sent, so only one proven never to have
    /// left is.
    pub fn local(result: Result<Vec<u8>, CallError>) -> Self {
        match result {
            Ok(bytes) => Self::Done(bytes),
            Err(CallError::Module(body)) => Self::Refused(Refusal {
                code: body.code,
                detail: body.detail,
            }),
            Err(error) if !maybe_sent(&error) => Self::Unsent(Unsent::NotSent),
            Err(_) => Self::Uncertain,
        }
    }

    /// Reads the success of `op`, sent with `params`, with that operation's
    /// own decoder. An operation outside the confirmed changes, a success
    /// its decoder can't read or one that names another change is
    /// uncertain; a refusal an archive success frame carries is a refusal.
    pub fn read(self, op: Op, params: &Value) -> Outcome<Done> {
        match self {
            Self::Done(bytes) => read(op, params, bytes),
            Self::Refused(refusal) => Outcome::Refused(refusal),
            Self::Unsent(why) => Outcome::Unsent(why),
            Self::Uncertain => Outcome::Uncertain,
        }
    }
}

fn read(op: Op, params: &Value, bytes: Vec<u8>) -> Outcome<Done> {
    let done = match op {
        Op::AgentMove => agent_move::start_reply(Ok(bytes)).ok().map(Done::Moved),
        Op::AgentMoveAbort => agent_move::abort_reply(Ok(bytes))
            .ok()
            .filter(|moved| params["cut_id"] == moved.cut_id)
            .map(Done::Stopped),
        Op::AgentArchive => {
            return archived(archive::body::<archive::Started>(&bytes))
                .decode(|started| Ok::<_, ()>(Done::Archiving(started)));
        }
        Op::AgentArchiveCancel => {
            return archived(archive::body::<archive::Cancelled>(&bytes)).decode(|cancelled| {
                if params["cut_id"] == cancelled.cut_id {
                    Ok(Done::Cancelling(cancelled))
                } else {
                    Err(())
                }
            });
        }
        Op::ProjectRemoveRoot => match (params["projectId"].as_str(), params["root"].as_str()) {
            (Some(project), Some(root)) => match projects::Write::remove_root(project, root)
                .accept(Ok(bytes))
            {
                Ok(projects::Written::FolderRemoved(removed)) => Some(Done::RootRemoved(removed)),
                _ => None,
            },
            _ => None,
        },
        Op::ProjectAddRoot => match (params["projectId"].as_str(), params["root"].as_str()) {
            (Some(project), Some(root)) => {
                match projects::Write::add_root(project, root).accept(Ok(bytes)) {
                    Ok(projects::Written::FolderAdded(added)) => Some(Done::RootAdded(added)),
                    _ => None,
                }
            }
            _ => None,
        },
        Op::AgentDispose => agent_details::dispose_reply(Ok(bytes))
            .ok()
            .map(Done::Disposed),
        _ => None,
    };
    done.map_or(Outcome::Uncertain, Outcome::Done)
}

/// An archive success frame may carry a refusal instead of a status.
fn archived<T>(read: Result<T, archive::Error>) -> Outcome<T> {
    match read {
        Ok(value) => Outcome::Done(value),
        Err(archive::Error::Refused(refusal)) => Outcome::Refused(Refusal {
            code: refusal.code,
            detail: refusal.detail,
        }),
        Err(_) => Outcome::Uncertain,
    }
}

impl<T> Outcome<T> {
    /// Reads a success. A success that can't be read is uncertain: it may
    /// have made the change.
    pub fn decode<U, E>(self, read: impl FnOnce(T) -> Result<U, E>) -> Outcome<U> {
        match self {
            Self::Done(value) => read(value).map_or(Outcome::Uncertain, Outcome::Done),
            Self::Refused(refusal) => Outcome::Refused(refusal),
            Self::Unsent(why) => Outcome::Unsent(why),
            Self::Uncertain => Outcome::Uncertain,
        }
    }

    /// What the outcome does to the change's conflict key.
    pub fn lock(&self) -> super::LockResult {
        match self {
            Self::Done(_) | Self::Refused(_) => super::LockResult::Verdict,
            Self::Unsent(_) => super::LockResult::Unsent,
            Self::Uncertain => super::LockResult::Uncertain,
        }
    }
}
