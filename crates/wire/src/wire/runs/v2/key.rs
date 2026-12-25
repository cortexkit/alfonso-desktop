//! An execution's identity as Spending Tracker gives it, and as it must be
//! given back: the answering computer's machine id, then a job or a run.

use serde::{Deserialize, Serialize};

/// One execution: a job with its member runs, or one standalone run. The
/// computer is the machine id of the daemon that answered; Spending Tracker
/// serves only its own computer's executions, so the id belongs to the key
/// and is never matched against another computer's.
///
/// Only keys whose job kind and runner this app knows can be read: one it
/// doesn't know can't be represented, so it is never sent back. A key read
/// from a reply never has an empty member; one built in code is checked
/// again before it is sent.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "Wire")]
pub struct ExecutionKey {
    pub computer: String,
    #[serde(flatten)]
    pub id: ExecutionId,
}

/// The `kind` and `id` members of a key.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum ExecutionId {
    /// A worker, seat or sidekick job, with every run it made.
    Job { job_kind: JobKind, id: String },
    /// A run that belongs to no job.
    Run(RunHandle),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Worker,
    Seat,
    Sidekick,
}

/// A run by its runner's own handle: Model Runner's run id, or Thalamus's
/// turn id, which is derived and is not the run id its transcript uses.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "runner", rename_all = "snake_case")]
pub enum RunHandle {
    Broca { run_id: String },
    Thalamus { turn_id: String },
}

/// The members as they arrive, before the check for empty ones.
#[derive(Deserialize)]
struct Wire {
    computer: String,
    #[serde(flatten)]
    id: ExecutionId,
}

impl TryFrom<Wire> for ExecutionKey {
    type Error = &'static str;

    fn try_from(wire: Wire) -> Result<Self, Self::Error> {
        let key = ExecutionKey {
            computer: wire.computer,
            id: wire.id,
        };
        if key.has_empty_member() {
            Err("an execution key with an empty member")
        } else {
            Ok(key)
        }
    }
}

impl ExecutionKey {
    /// Spending Tracker refuses a key with an empty computer or handle, so
    /// such a key is never read from a reply and never sent.
    pub(super) fn has_empty_member(&self) -> bool {
        let handle = match &self.id {
            ExecutionId::Job { id, .. } => id,
            ExecutionId::Run(RunHandle::Broca { run_id }) => run_id,
            ExecutionId::Run(RunHandle::Thalamus { turn_id }) => turn_id,
        };
        self.computer.is_empty() || handle.is_empty()
    }
}
