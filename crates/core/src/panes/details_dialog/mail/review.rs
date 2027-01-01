use super::{
    Address, Addresses, Assignment, Assignments, Computer, Draft, Field, Limits, Mailbox, Overview,
    Owner, Revision, Rule, Source, SourceRead,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Assign {
        address: String,
        rule: Rule,
    },
    Move {
        address: String,
        from: Owner,
        rule: Rule,
    },
    Rules {
        assignment: Revision,
        rule: Rule,
    },
    Unassign {
        assignment: Revision,
    },
    LiftLimit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepare {
    pub agent: String,
    pub change: Change,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewKey {
    pub id: String,
    pub digest: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Wider,
    Narrower,
    Neither,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessLimit {
    pub to: Vec<super::Source>,
    pub from_ms: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub key: ReviewKey,
    pub expires_ms: i64,
    pub request: Prepare,
    pub mailbox: Option<Mailbox>,
    pub previous_owner: Option<Owner>,
    pub affected_sources: Vec<super::Source>,
    pub affected_computers: Vec<Computer>,
    pub limit: Option<AccessLimit>,
    pub direction: Direction,
    pub verifies: bool,
    pub wider_access: Option<WiderAccess>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WiderAccess {
    pub gmail: crate::wire::mail::Permission,
    pub gmail_account: Option<String>,
    pub apple_mail: crate::wire::mail::Permission,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub review: ReviewKey,
    pub request_id: String,
    /// What was asked for, to recognize it in the list when no answer says
    /// what became of it.
    pub change: Change,
}

impl Commit {
    /// Whether `current`, a complete list, shows that the change was made.
    pub fn stands_in(&self, current: &Assignments) -> bool {
        let rows = &current.rows;
        match &self.change {
            Change::Assign { address, rule } | Change::Move { address, rule, .. } => rows
                .iter()
                .any(|row| row.mailbox.address == *address && row.rule == *rule),
            Change::Rules { assignment, rule } => rows.iter().any(|row| {
                row.key.assignment_id == assignment.assignment_id
                    && row.key.revision != assignment.revision
                    && row.rule == *rule
            }),
            Change::Unassign { assignment } => rows
                .iter()
                .all(|row| row.key.assignment_id != assignment.assignment_id),
            Change::LiftLimit => !current.limit.active,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GapSeen {
    pub assignment: Revision,
    pub gap_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Overview {
        agent: String,
    },
    Addresses {
        agent: String,
        source: Source,
    },
    Prepare(Prepare),
    Commit(Commit),
    Result {
        request_id: String,
    },
    GapSeen(GapSeen),
    AskAutomation {
        epoch: Option<u64>,
        until: std::time::Instant,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    AddressTaken {
        owner: String,
    },
    AssignmentsPresent(Vec<String>),
    NotRestricted,
    Changed,
    Expired,
    NotVerified,
    /// The service has lost the main computer and can't say how things stand.
    Offline,
    TooMany(usize),
    NotAnAddress,
    SubjectTooLong(usize),
    Unreachable(Computer),
    TooOld(Computer),
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    NotDone(Option<Refusal>),
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Overview(Result<Assignments, Refusal>),
    Addresses(Result<SourceRead, Refusal>),
    AppleAddresses {
        read: SourceRead,
        computer: String,
        permission: crate::wire::permission_setup::mail::Answer,
    },
    Prepared(Box<Result<Prepared, Refusal>>),
    Commit(Outcome),
    Result(Outcome),
    GapSeen(Result<(), Refusal>),
    Automation(crate::wire::permission_setup::mail::Answer),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    New(Box<Address>),
    Existing(Box<Assignment>),
}

impl Target {
    pub fn mailbox(&self) -> &Mailbox {
        match self {
            Self::New(address) => &address.mailbox,
            Self::Existing(assignment) => &assignment.mailbox,
        }
    }

    pub fn changed(&self, overview: &Overview, addresses: &Addresses) -> Option<Conflict> {
        match self {
            Self::New(address) => match addresses.get(&address.id) {
                None => Some(Conflict::AddressChanged),
                Some(current) if current != address.as_ref() => Some(Conflict::AddressChanged),
                _ => None,
            },
            Self::Existing(original) => match overview.assignment(&original.key.assignment_id) {
                None => Some(Conflict::Ended),
                Some(current)
                    if current.key != original.key
                        || current.rule != original.rule
                        || current.mailbox != original.mailbox =>
                {
                    Some(Conflict::AssignmentChanged)
                }
                _ => None,
            },
        }
    }

    pub fn prepare(&self, agent: &str, rule: Rule, unassign: bool) -> Option<Prepare> {
        let change = match (self, unassign) {
            (Self::New(address), false) if address.selectable(agent) => {
                if address.availability != super::Availability::Available {
                    return None;
                }
                match &address.owner {
                    Some(owner) => Change::Move {
                        address: address.id.clone(),
                        from: owner.clone(),
                        rule,
                    },
                    None => Change::Assign {
                        address: address.id.clone(),
                        rule,
                    },
                }
            }
            (Self::Existing(assignment), false) if assignment.rule != rule => Change::Rules {
                assignment: assignment.key.clone(),
                rule,
            },
            (Self::Existing(assignment), true) => Change::Unassign {
                assignment: assignment.key.clone(),
            },
            _ => return None,
        };
        Some(Prepare {
            agent: agent.into(),
            change,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conflict {
    AddressChanged,
    AssignmentChanged,
    Ended,
}

/// A stamp marks the facts supplied to a prepare, not merely its form text.
/// A refresh that gives the same facts keeps the stamp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    pub overview: u64,
    pub addresses: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub prepared: Prepared,
    facts: Facts,
    pub visit: u64,
}

impl Review {
    pub fn take(
        prepared: Prepared,
        request: &Prepare,
        target: &Target,
        facts: Facts,
        visit: u64,
    ) -> Option<Self> {
        let owner_matches = match &request.change {
            Change::Assign { .. } => prepared.previous_owner.is_none(),
            Change::Move { from, .. } => prepared.previous_owner.as_ref().is_some_and(|owner| {
                owner.agent.id == from.agent.id && owner.assignment == from.assignment
            }),
            Change::Rules { assignment, .. } | Change::Unassign { assignment } => {
                matches!(target, Target::Existing(row) if row.key == *assignment)
                    && prepared.previous_owner.as_ref().is_none_or(|owner| {
                        owner.agent.id == request.agent && owner.assignment == *assignment
                    })
            }
            Change::LiftLimit => return None,
        };
        (prepared.request == *request
            && prepared.mailbox.as_ref() == Some(target.mailbox())
            && owner_matches
            && !prepared.key.id.is_empty()
            && !prepared.key.digest.is_empty())
        .then_some(Self {
            prepared,
            facts,
            visit,
        })
    }

    pub fn take_lift(
        prepared: Prepared,
        request: &Prepare,
        facts: Facts,
        visit: u64,
    ) -> Option<Self> {
        (request.change == Change::LiftLimit
            && prepared.request == *request
            && prepared.mailbox.is_none()
            && prepared.previous_owner.is_none()
            && prepared.verifies
            && prepared.wider_access.is_some()
            && !prepared.key.id.is_empty()
            && !prepared.key.digest.is_empty())
        .then_some(Self {
            prepared,
            facts,
            visit,
        })
    }

    /// The caller still needs the window's gate before issuing this commit.
    /// Recheck the drawn answer, its parent data and expiry at the actual press.
    pub fn commit(
        &self,
        drawn: &Self,
        facts: Facts,
        now: i64,
        id: impl FnOnce() -> String,
    ) -> Option<Commit> {
        (self == drawn && self.facts == facts && now < self.prepared.expires_ms).then(|| Commit {
            review: self.prepared.key.clone(),
            request_id: id(),
            change: self.prepared.request.change.clone(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editing {
    pub target: Target,
    pub draft: Draft,
    pub unassign: bool,
}

impl Editing {
    pub fn new(target: Target) -> Self {
        let draft = match &target {
            Target::New(_) => Draft::default(),
            Target::Existing(assignment) => Draft::new(&assignment.rule),
        };
        Self {
            target,
            draft,
            unassign: false,
        }
    }

    pub fn dirty(&self) -> bool {
        match &self.target {
            Target::New(_) => self.draft.dirty(&Rule::default()),
            Target::Existing(row) => self.draft.dirty(&row.rule),
        }
    }

    pub fn prepare(&self, agent: &str, limits: Limits) -> Option<Prepare> {
        self.target
            .prepare(agent, self.draft.rule(limits)?, self.unassign)
    }
}

impl Refusal {
    pub fn field(&self) -> Option<Field> {
        match self {
            Self::NotAnAddress => Some(Field::From),
            Self::SubjectTooLong(_) => Some(Field::Subject),
            _ => None,
        }
    }
}
