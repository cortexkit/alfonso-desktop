use serde::{Deserialize, Serialize};

use super::{Decimal, Detail, Provider, RefusalCode, codes};
use crate::wire::{Op, Request, request};

#[derive(Default, Deserialize, Serialize)]
pub struct Scope {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
}

impl Scope {
    pub fn read(&self) -> Request {
        request(Op::MailAssignmentsRead, self)
    }

    pub fn watch(&self) -> Request {
        request(Op::MailAssignmentsWatch, self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Rule {
    AllNew {
        all_new: True,
    },
    Filter {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        from: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        subject_contains: Option<String>,
    },
}

impl Rule {
    pub fn valid(&self) -> bool {
        match self {
            Self::AllNew { .. } => true,
            Self::Filter {
                from,
                subject_contains,
            } => {
                (!from.is_empty() || subject_contains.is_some())
                    && subject_contains
                        .as_ref()
                        .is_none_or(|text| !text.trim().is_empty())
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "bool", into = "bool")]
pub struct True;

impl TryFrom<bool> for True {
    type Error = &'static str;

    fn try_from(value: bool) -> Result<Self, Self::Error> {
        value.then_some(Self).ok_or("expected true")
    }
}

impl From<True> for bool {
    fn from(_: True) -> Self {
        true
    }
}

codes!(SyncState { Current => "current", Stale => "stale", Offline => "offline" });
codes!(AssignmentState { Active => "active", Pending => "pending", Removed => "removed" });
codes!(WaitingReason {
    Unreachable => "unreachable",
    Restarting => "restarting",
    TooOld => "too_old",
    NotConfirmed => "not_confirmed",
});

#[derive(Debug, Deserialize)]
pub struct Assignments {
    pub agent_id: Option<String>,
    pub sync_state: SyncState,
    pub log_position: Decimal,
    pub assignments: Vec<Assignment>,
    pub limit: Option<Limit>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Assignment {
    pub agent_id: String,
    pub assignment_id: String,
    pub revision: Decimal,
    pub address: String,
    pub normalized_address: Option<String>,
    pub address_id: String,
    pub source: Provider,
    pub computer_id: String,
    pub module_id: String,
    pub rule: Rule,
    pub state: AssignmentState,
    #[serde(default)]
    pub waiting: Vec<Waiting>,
}

#[derive(Debug, Deserialize)]
pub struct Limit {
    pub restricted: bool,
    pub restriction_revision: Decimal,
    pub active: Vec<OnComputer>,
    pub waiting: Vec<Waiting>,
}

#[derive(Debug, Deserialize)]
pub struct OnComputer {
    pub computer_id: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Waiting {
    pub computer_id: String,
    pub reason: WaitingReason,
    pub module_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Assign {
        address_id: String,
        computer_id: String,
        module_id: String,
        source: Provider,
        rule: Rule,
    },
    Move {
        address_id: String,
        computer_id: String,
        module_id: String,
        source: Provider,
        assignment_id: String,
        expected_revision: Decimal,
        expected_owner: String,
        rule: Rule,
    },
    Edit {
        assignment_id: String,
        expected_revision: Decimal,
        rule: Rule,
    },
    Unassign {
        assignment_id: String,
        expected_revision: Decimal,
    },
    LiftLimit,
}

impl Change {
    pub fn kind(&self) -> ChangeKind {
        match self {
            Self::Assign { .. } => ChangeKind::Assign,
            Self::Move { .. } => ChangeKind::Move,
            Self::Edit { .. } => ChangeKind::Edit,
            Self::Unassign { .. } => ChangeKind::Unassign,
            Self::LiftLimit => ChangeKind::LiftLimit,
        }
    }
}

codes!(ChangeKind {
    Assign => "assign", Move => "move", Edit => "edit", Unassign => "unassign",
    LiftLimit => "lift_limit",
});
codes!(Direction { None => "none", Wider => "wider", Narrower => "narrower" });

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Prepare {
    pub agent_id: String,
    pub change: Change,
}

impl Prepare {
    pub fn request(&self) -> Request {
        request(Op::MailPrepare, self)
    }
}

#[derive(Debug, Deserialize)]
pub struct Prepared {
    pub review_id: String,
    pub digest: String,
    pub expires_at_ms: i64,
    pub agent_id: String,
    pub change: Change,
    pub change_kind: ChangeKind,
    pub address: Option<String>,
    pub previous: Option<Owner>,
    pub limits_now: Vec<LimitedTool>,
    pub waiting: Vec<Waiting>,
    pub needs_presence: bool,
    pub rule_change: Direction,
    pub effective_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Owner {
    pub agent_id: String,
    pub assignment_id: String,
    pub revision: Decimal,
}

#[derive(Debug, Deserialize)]
pub struct LimitedTool {
    pub source: Provider,
    pub module_id: String,
    pub computer_id: String,
}

#[derive(Deserialize, Serialize)]
pub struct Commit {
    pub review_id: String,
    pub digest: String,
    pub request_id: String,
}

impl Commit {
    pub fn request(&self) -> Request {
        request(Op::MailCommit, self)
    }
}

#[derive(Deserialize, Serialize)]
pub struct ResultRequest {
    pub request_id: String,
}

impl ResultRequest {
    pub fn request(&self) -> Request {
        request(Op::MailResult, self)
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Outcome {
    Done {
        #[serde(flatten)]
        change: Completed,
    },
    NotDone {
        code: Option<RefusalCode>,
        cause: Option<RefusalCode>,
        detail: Option<Box<Detail>>,
    },
    Unknown,
    #[serde(other)]
    Unrecognized,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "change_kind", rename_all = "snake_case")]
pub enum Completed {
    #[serde(rename = "assign", alias = "move", alias = "edit")]
    Assignment {
        assignment_id: String,
        revision: Decimal,
        restriction_revision: Decimal,
        state: AssignmentState,
        effective_ms: Option<i64>,
    },
    /// The service said `removed: true` before it said `state`, and a saved
    /// answer keeps its form.
    Unassign {
        assignment_id: String,
        revision: Option<Decimal>,
        restriction_revision: Decimal,
        state: Option<AssignmentState>,
        removed: Option<bool>,
        effective_ms: Option<i64>,
    },
    LiftLimit {
        agent_id: String,
        limit: Limit,
    },
}
