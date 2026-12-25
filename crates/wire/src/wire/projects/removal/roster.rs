//! Which computers review a project's removal. The removal plan lists only
//! the computers that report folders for the project, and a computer with no
//! folder can still hold the project's chats and memories, so no folder list
//! is the roster. A project kept on this computer alone is reviewed here
//! only, without reading the hub. A shared project is reviewed on every
//! computer that is still a member of the hub, as this computer's own
//! `hub.members` reply reads it, whether or not that computer is on the
//! pairing roster at the moment.
//!
//! The reply also carries each member's signing keys. They are skipped
//! while decoding and nothing here keeps, shows or logs them.

use std::collections::BTreeSet;

use serde::{Deserialize, de::IgnoredAny};
use serde_json::json;

use super::{Op, Plan, Registration, Request, selection, status::Object};
use crate::wire::projects::computers::is_machine_id;

/// The most computers one removal review can cover. The review reads two
/// modules on each computer and holds at most 32 entries, so
/// `selection::Reading::start` refuses a longer roster.
pub const MAX_COMPUTERS: usize = selection::MAX_ENTRIES / 2;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Problem {
    /// The plan removes a workspace. Only a project's removal is reviewed
    /// computer by computer.
    NotProject,
    /// This computer's id, as `node.self` gave it, is not a machine id.
    NoThisComputer,
    /// A shared project needs this computer's `hub.members` reply.
    NoMembers,
    /// A project kept on this computer alone is never checked against the
    /// hub, so a `hub.members` reply for it is a caller's mistake.
    NotShared,
    /// Not a `hub.members` reply: the wrong envelope, a missing or mistyped
    /// member, a flag that isn't a boolean, or a member this app doesn't know.
    Unreadable,
    /// The hub's members were read before the hub's log had caught up.
    Stale,
    /// The reply names no hub.
    NoHub,
    /// The reply doesn't say how far the hub's log has been verified.
    NoPosition,
    /// The reply speaks for another computer than `node.self` named.
    DifferentComputer,
    /// A member's id is not a machine id.
    InvalidMember,
    /// Two members share an id.
    DuplicateMember,
    /// No computer is still a member of the hub.
    Empty,
    /// This computer is not, or no longer, a member of the hub.
    NotAMember,
    /// More computers than one review can cover.
    TooMany,
    /// A computer with the project's folders is not among the computers
    /// read, so the roster cannot be the whole of the project's computers.
    UnknownFolderComputer,
}

/// The hub a shared roster was read from, and how far its log had been
/// verified then. A later read compares against these to tell whether the
/// membership may have changed since.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hub {
    id: String,
    verified_through: u64,
}

impl Hub {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn verified_through(&self) -> u64 {
        self.verified_through
    }
}

/// Every computer a project's removal reviews, with this computer among
/// them. Holds machine ids only: names come from the reviews themselves.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Roster {
    this_computer: String,
    /// Sorted and without repeats.
    computers: Vec<String>,
    /// Only a shared project's roster is read from the hub.
    hub: Option<Hub>,
}

impl Roster {
    pub fn this_computer(&self) -> &str {
        &self.this_computer
    }

    /// The roster `selection::Reading::start` takes.
    pub fn computers(&self) -> &[String] {
        &self.computers
    }

    pub fn hub(&self) -> Option<&Hub> {
        self.hub.as_ref()
    }
}

/// This computer, as its own `node.self` reply names it.
#[derive(Clone, Eq, PartialEq)]
pub struct ThisComputer {
    pub id: String,
    /// Absent while sharing between computers is off, or before the
    /// computer is named.
    pub name: Option<String>,
}

/// The read that names this computer.
pub fn this_computer_read() -> Request {
    Request::new(Op::NodeSelf, json!({}))
}

/// Reads a `node.self` reply. Its `box_id` is this computer's machine id;
/// Entorhinal leaves it out until it knows it, and versions from before the
/// member never send it. Without it no computer's review can be told from
/// another's.
pub fn this_computer(bytes: &[u8]) -> Result<ThisComputer, Problem> {
    #[derive(Deserialize)]
    struct Node {
        box_id: Option<String>,
        display_name: Option<String>,
    }
    let node: Node = crate::wire::decode(bytes).map_err(|_| Problem::NoThisComputer)?;
    let id = node
        .box_id
        .filter(|id| is_machine_id(id))
        .ok_or(Problem::NoThisComputer)?;
    Ok(ThisComputer {
        id,
        name: node.display_name.filter(|name| !name.trim().is_empty()),
    })
}

/// The read a project's removal needs before its reviews: `hub.members {}`
/// on this computer for a shared project, and none for a project kept on
/// this computer alone.
pub fn members_read(plan: &Plan) -> Result<Option<Request>, Problem> {
    project(plan)?;
    Ok(plan.shared.then(|| Request::new(Op::HubMembers, json!({}))))
}

/// The computers a project's removal reviews. `this_computer` is this
/// computer's id from `node.self`. `members` is this computer's
/// `hub.members` reply, given exactly when the plan is shared.
pub fn roster(plan: &Plan, this_computer: &str, members: Option<&[u8]>) -> Result<Roster, Problem> {
    project(plan)?;
    if !is_machine_id(this_computer) {
        return Err(Problem::NoThisComputer);
    }
    let (computers, hub) = match (plan.shared, members) {
        (false, None) => (vec![this_computer.to_owned()], None),
        (false, Some(_)) => return Err(Problem::NotShared),
        (true, None) => return Err(Problem::NoMembers),
        (true, Some(bytes)) => {
            let (computers, hub) = from_hub(this_computer, bytes)?;
            (computers, Some(hub))
        }
    };
    if plan
        .computers
        .iter()
        .any(|computer| computers.binary_search(&computer.machine_id).is_err())
    {
        return Err(Problem::UnknownFolderComputer);
    }
    Ok(Roster {
        this_computer: this_computer.to_owned(),
        computers,
        hub,
    })
}

fn project(plan: &Plan) -> Result<(), Problem> {
    match plan.registration {
        Registration::Project { .. } => Ok(()),
        Registration::Workspace { .. } => Err(Problem::NotProject),
    }
}

/// Every member that has not been removed, whether or not it is on the
/// pairing roster now: one that left the pairing can still hold the
/// project's records.
fn from_hub(this_computer: &str, bytes: &[u8]) -> Result<(Vec<String>, Hub), Problem> {
    let Object(Envelope {
        result: Object(reply),
    }) = serde_json::from_slice(bytes).map_err(|_| Problem::Unreadable)?;
    if reply.stale {
        return Err(Problem::Stale);
    }
    let id = reply
        .installed_hub_id
        .filter(|id| !id.trim().is_empty())
        .ok_or(Problem::NoHub)?;
    let verified_through = reply.verified_through.ok_or(Problem::NoPosition)?;
    if reply.this_machine_id != this_computer {
        return Err(Problem::DifferentComputer);
    }
    let mut seen = BTreeSet::new();
    let mut current = BTreeSet::new();
    for Object(member) in &reply.members {
        if !is_machine_id(&member.machine_id) {
            return Err(Problem::InvalidMember);
        }
        if !seen.insert(member.machine_id.as_str()) {
            return Err(Problem::DuplicateMember);
        }
        if !member.removed {
            current.insert(member.machine_id.as_str());
        }
    }
    if current.is_empty() {
        return Err(Problem::Empty);
    }
    if !current.contains(this_computer) {
        return Err(Problem::NotAMember);
    }
    if current.len() > MAX_COMPUTERS {
        return Err(Problem::TooMany);
    }
    let computers = current.into_iter().map(str::to_owned).collect();
    Ok((
        computers,
        Hub {
            id,
            verified_through,
        },
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    result: Object<Reply>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    /// Absent while sharing between computers is off.
    installed_hub_id: Option<String>,
    members: Vec<Object<Member>>,
    stale: bool,
    this_machine_id: String,
    /// Absent until the hub's log has been verified at all.
    verified_through: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    machine_id: String,
    /// Required to be a boolean but not read: a member off the pairing
    /// roster is still reviewed.
    #[serde(rename = "on_roster")]
    _on_roster: bool,
    removed: bool,
    /// The member's signing keys, skipped unread.
    #[serde(default, rename = "key")]
    _key: IgnoredAny,
    #[serde(default, rename = "writer_episode")]
    _writer_episode: IgnoredAny,
}

#[cfg(test)]
mod tests;
