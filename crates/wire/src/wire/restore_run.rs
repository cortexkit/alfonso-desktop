//! The CortexKit service owns a whole-computer restore, so the desktop app
//! can close and pick up the progress of the same run when it reopens.
//! The latest snapshot replaces the previous one, including its action list.

use serde::Deserialize;
use serde_json::{Map, Value};

pub const CAPABILITY: &str = "restore-run/v1";

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Snapshot {
    pub run: Option<Run>,
    pub recent: Vec<Ended>,
    pub todo: Option<Checklist>,
    /// Only the local control channel may offer actions on a run. The same
    /// JSON from a paired computer, even with a `local` field, cannot.
    #[serde(skip)]
    local: bool,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Run {
    pub run: String,
    /// Keep unrecognized states intact without offering actions on them.
    pub state: String,
    pub lost: Lost,
    pub changed: bool,
    pub lost_removed: bool,
    pub alive: bool,
    /// Absent on a forward restore. A running undo is not a new restore.
    #[serde(default)]
    pub undoing: bool,
    pub step: Option<Step>,
    pub modules: Vec<Part>,
    pub causes: Vec<Cause>,
    can: Vec<String>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Lost {
    pub name: String,
    pub this_computer: bool,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Step {
    pub phase: String,
    pub module: Option<String>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Part {
    pub module: String,
    pub state: String,
    pub done_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub causes: Option<Vec<Cause>>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Cause {
    pub code: String,
    pub group: String,
    pub module: Option<String>,
    pub values: Option<Map<String, Value>>,
    pub started: Option<String>,
}

/// Words for the vault’s recovery-key causes, not diagnostics from the wire.
pub fn recovery_cause_words(
    code: &str,
    group: &str,
    values: Option<&Map<String, Value>>,
) -> Option<cause_words::Told> {
    if !matches!(
        code,
        "recovery_key_earlier"
            | "restore_earlier_recovery_key"
            | "recovery_lock_needs_person"
            | "recovery_lock_mismatch"
            | "recovery_lock_wrong_entry"
    ) {
        return None;
    }
    let cause = serde_json::from_value(serde_json::json!({
        "code": code, "group": group, "values": values.cloned().unwrap_or_default(),
    }))
    .ok()?;
    cause_words::tell(
        &[cause],
        &cause_words::Asked {
            module: "claustrum",
            changes: false,
            same_again: false,
            on: cause_words::Where::Here,
        },
        &cause_words::Reader {
            language: sentences::Language::English,
            names: &(),
        },
    )
    .into_iter()
    .find(|line| line.is_known)
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Ended {
    pub run: String,
    pub state: String,
    pub lost: Previous,
    pub changed: bool,
    pub lost_removed: bool,
    pub ended_at_ms: i64,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Previous {
    pub name: String,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Checklist {
    pub run: String,
    pub rows: Vec<Task>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub module: String,
    pub code: String,
    pub group: String,
    pub values: Map<String, Value>,
    pub done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Stop,
    Undo,
    TryAgain,
    Dismiss,
}

impl Run {
    /// A process that disappeared during a running restore can come back by
    /// itself. This is not a refusal, or permission to launch another process.
    pub fn reconnecting(&self) -> bool {
        self.state == "running" && !self.alive
    }

    fn offers(&self, action: Action) -> bool {
        if self.run.is_empty()
            || !matches!(
                self.state.as_str(),
                "running" | "stopped" | "partial" | "done" | "undone" | "expired"
            )
        {
            return false;
        }
        let name = match action {
            Action::Stop => "stop",
            Action::Undo => "undo",
            Action::TryAgain => "try_again",
            Action::Dismiss => "dismiss",
        };
        self.can.iter().any(|entry| entry == name)
    }
}

impl Snapshot {
    pub fn offers(&self, action: Action) -> bool {
        self.local
            && match &self.run {
                Some(run) => run.offers(action),
                None => action == Action::Dismiss && self.finished().is_some(),
            }
    }

    /// A completed run no longer has a current row. A checklist can outlive
    /// it, but must never take a different computer's name from the first row.
    pub fn finished(&self) -> Option<(&Ended, &[Task])> {
        if self.run.is_some() {
            return None;
        }
        let todo = self.todo.as_ref().filter(|todo| !todo.run.is_empty())?;
        let mut matched = self.recent.iter().filter(|row| row.run == todo.run);
        let finished = matched.next()?;
        (matched.next().is_none() && finished.state == "done").then_some((finished, &todo.rows))
    }
}

/// A read and a watch have different envelopes, but the same display facts.
pub fn status(body: &[u8]) -> Result<Snapshot, serde_json::Error> {
    #[derive(Deserialize)]
    #[serde(tag = "op")]
    enum Reply {
        #[serde(rename = "restore.status")]
        Status(Snapshot),
    }
    let Reply::Status(mut snapshot) = serde_json::from_slice(body)?;
    snapshot.local = true;
    Ok(snapshot)
}

pub fn notice(body: &[u8]) -> Result<Snapshot, serde_json::Error> {
    #[derive(Deserialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum Event {
        Status { status: Snapshot },
    }
    let Event::Status { mut status } = serde_json::from_slice(body)?;
    status.local = true;
    Ok(status)
}

/// Connected Devices passes on just the status object on reads and watches.
/// It can mark a checklist item, but cannot act on the restore itself.
pub fn paired(body: &[u8]) -> Result<Snapshot, serde_json::Error> {
    serde_json::from_slice(body)
}

#[cfg(test)]
mod tests;
