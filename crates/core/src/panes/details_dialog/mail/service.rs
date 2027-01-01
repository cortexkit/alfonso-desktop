//! Turns the registry's and providers' separate answers into page facts.

use crate::wire::mail as wire;

use super::{
    AccessLimit, Address, Addresses, Agent, Assignments, Availability, Change, Check, Computer,
    Direction, Gap, Limit, Limits, Mailbox, Outcome, Owner, Prepare, Prepared, Refusal, ReviewKey,
    Revision, Rule, SavedAssignment, SignIn, Source, Status, Unreachable, Waiting, WaitingFor,
};

#[cfg(test)]
mod tests;

pub trait Names {
    fn computer(&self, id: &str) -> Computer;
    fn agent(&self, id: &str) -> Agent;
}

// These are the limits of the version the app speaks, not a count from a read.
pub const LIMITS: Limits = Limits {
    assignments: Some(32),
    from: Some(32),
    subject: Some(256),
};

impl Source {
    pub fn provider(self) -> wire::Provider {
        match self {
            Self::Gmail => wire::Provider::Gmail,
            Self::AppleMail => wire::Provider::AppleMail,
        }
    }
}

impl From<wire::Provider> for Source {
    fn from(provider: wire::Provider) -> Self {
        match provider {
            wire::Provider::Gmail => Self::Gmail,
            wire::Provider::AppleMail => Self::AppleMail,
        }
    }
}

impl Revision {
    pub fn source_request(&self) -> Result<wire::SourceStateRequest, Refusal> {
        Ok(wire::SourceStateRequest {
            assignment_id: self.assignment_id.clone(),
            revision: decimal(self)?,
        })
    }
}

pub fn decimal(key: &Revision) -> Result<wire::Decimal, Refusal> {
    key.revision.clone().try_into().map_err(|_| Refusal::Other)
}

fn revision(id: String, version: &wire::Decimal) -> Revision {
    Revision {
        assignment_id: id,
        revision: version.as_str().into(),
    }
}

fn words_rule(rule: wire::Rule) -> Rule {
    match rule {
        wire::Rule::AllNew { .. } => Rule::default(),
        wire::Rule::Filter {
            from,
            subject_contains,
        } => Rule {
            from,
            subject: subject_contains,
        },
    }
}

fn wire_rule(rule: &Rule) -> wire::Rule {
    if rule.from.is_empty() && rule.subject.is_none() {
        wire::Rule::AllNew {
            all_new: wire::True,
        }
    } else {
        wire::Rule::Filter {
            from: rule.from.clone(),
            subject_contains: rule.subject.clone(),
        }
    }
}

pub fn refusal(error: &wire::Error, names: &impl Names) -> Refusal {
    match error {
        wire::Error::Unreadable => Refusal::Other,
        wire::Error::Refused(error) => refused(
            &error.code,
            error.cause.as_ref(),
            error.detail.as_deref(),
            names,
        ),
    }
}

fn refused(
    code: &wire::RefusalCode,
    cause: Option<&wire::RefusalCode>,
    detail: Option<&wire::Detail>,
    names: &impl Names,
) -> Refusal {
    use wire::RefusalCode as Code;
    match code {
        Code::AddressTaken => {
            detail
                .and_then(|detail| detail.agent_id.as_ref())
                .map_or(Refusal::Other, |id| Refusal::AddressTaken {
                    owner: names.agent(id).name,
                })
        }
        Code::Changed => Refusal::Changed,
        Code::AssignmentsPresent => Refusal::AssignmentsPresent(
            detail
                .and_then(|detail| detail.addresses.clone())
                .unwrap_or_default(),
        ),
        Code::NotRestricted => Refusal::NotRestricted,
        Code::Expired => Refusal::Expired,
        Code::NotVerified
        | Code::OperatorDeclined
        | Code::ConfirmationDeclined
        | Code::PresenceUnavailable => {
            // The registry can refuse before it shows a question, including
            // when the words for the question don’t meet the daemon’s rules.
            let cause = cause
                .or_else(|| detail.and_then(|d| d.cause.as_ref()))
                .unwrap_or(code);
            let reason = detail.and_then(|d| d.reason.as_ref());
            match (cause, reason) {
                (_, Some(wire::Reason::CallerCancelled)) => Refusal::Other,
                (Code::OperatorDeclined | Code::ConfirmationDeclined, _)
                | (Code::PresenceUnavailable, Some(wire::Reason::Timeout)) => Refusal::NotVerified,
                _ => Refusal::Other,
            }
        }
        Code::TooMany => Refusal::TooMany(detail.and_then(|d| d.max).unwrap_or(32)),
        Code::NotAnAddress => Refusal::NotAnAddress,
        Code::SubjectTooLong => Refusal::SubjectTooLong(detail.and_then(|d| d.max).unwrap_or(256)),
        Code::Unreachable => detail
            .and_then(|detail| detail.computer_id.as_ref())
            .map_or(Refusal::Other, |id| {
                Refusal::Unreachable(names.computer(id))
            }),
        Code::TooOld => detail
            .and_then(|detail| detail.computer_id.as_ref())
            .map_or(Refusal::Other, |id| Refusal::TooOld(names.computer(id))),
        _ => Refusal::Other,
    }
}

pub fn outcome(
    agent: &str,
    value: Result<wire::Outcome, wire::Error>,
    names: &impl Names,
) -> Outcome {
    match value {
        Ok(wire::Outcome::Done {
            change:
                wire::Completed::Assignment {
                    assignment_id,
                    state: wire::AssignmentState::Active | wire::AssignmentState::Pending,
                    ..
                }
                | wire::Completed::Unassign {
                    assignment_id,
                    state: Some(wire::AssignmentState::Removed),
                    ..
                }
                | wire::Completed::Unassign {
                    assignment_id,
                    state: None,
                    removed: Some(true),
                    ..
                },
        }) if !assignment_id.is_empty() => Outcome::Done,
        Ok(wire::Outcome::Done {
            change: wire::Completed::LiftLimit { agent_id, limit },
        }) if agent_id == agent && !limit.restricted => Outcome::Done,
        Ok(wire::Outcome::NotDone {
            code,
            cause,
            detail,
        }) => Outcome::NotDone(
            code.as_ref()
                .map(|code| refused(code, cause.as_ref(), detail.as_deref(), names)),
        ),
        Err(wire::Error::Refused(error)) => {
            // A service being restarted can report a refusal after forwarding
            // a commit. Only an explicit rejection of the change proves it did not run.
            match error.code {
                wire::RefusalCode::AddressTaken
                | wire::RefusalCode::AssignmentsPresent
                | wire::RefusalCode::NotRestricted
                | wire::RefusalCode::Changed
                | wire::RefusalCode::Expired
                | wire::RefusalCode::NotVerified
                | wire::RefusalCode::OperatorDeclined
                | wire::RefusalCode::ConfirmationDeclined
                | wire::RefusalCode::PresenceUnavailable
                | wire::RefusalCode::SummaryInvalid
                | wire::RefusalCode::TooMany
                | wire::RefusalCode::NotAnAddress
                | wire::RefusalCode::SubjectTooLong
                | wire::RefusalCode::TooOld
                | wire::RefusalCode::CallerForbidden
                | wire::RefusalCode::UnknownOperation => Outcome::NotDone(Some(refused(
                    &error.code,
                    error.cause.as_ref(),
                    error.detail.as_deref(),
                    names,
                ))),
                _ => Outcome::Unknown,
            }
        }
        _ => Outcome::Unknown,
    }
}

pub fn assignments(
    agent: &str,
    value: wire::Assignments,
    names: &impl Names,
) -> Result<Assignments, Refusal> {
    if value.sync_state == wire::SyncState::Offline {
        return Err(Refusal::Offline);
    }
    if value.sync_state != wire::SyncState::Current || value.agent_id.as_deref() != Some(agent) {
        return Err(Refusal::Other);
    }
    let limit = value.limit.ok_or(Refusal::Other)?;
    let mut waiting = limit.waiting;
    let mut rows = Vec::new();
    for row in value.assignments {
        if row.agent_id != agent
            || row.assignment_id.is_empty()
            || row.address.is_empty()
            || row.computer_id.is_empty()
            || row.module_id != row.source.module()
            || !row.rule.valid()
            || rows
                .iter()
                .any(|held: &SavedAssignment| held.key.assignment_id == row.assignment_id)
        {
            return Err(Refusal::Other);
        }
        let pending = match row.state {
            wire::AssignmentState::Active => false,
            wire::AssignmentState::Pending => true,
            _ => return Err(Refusal::Other),
        };
        if pending {
            waiting.extend(row.waiting);
        }
        rows.push(SavedAssignment {
            key: revision(row.assignment_id, &row.revision),
            mailbox: Mailbox {
                address: row.address,
                source: row.source.into(),
                computer: names.computer(&row.computer_id),
            },
            rule: words_rule(row.rule),
            pending,
        });
    }
    let mut waiting: Vec<_> = waiting
        .into_iter()
        .map(|row| Waiting {
            computer: names.computer(&row.computer_id),
            for_what: match row.reason {
                wire::WaitingReason::TooOld => WaitingFor::Update,
                wire::WaitingReason::Unreachable => WaitingFor::Unreachable,
                wire::WaitingReason::Restarting | wire::WaitingReason::NotConfirmed => {
                    WaitingFor::Confirmation
                }
                wire::WaitingReason::Other(_) => WaitingFor::Unreachable,
            },
        })
        .collect();
    waiting.sort_by(|a, b| (&a.computer.id, a.for_what).cmp(&(&b.computer.id, b.for_what)));
    waiting.dedup_by(|a, b| a.computer.id == b.computer.id);
    Ok(Assignments {
        rows,
        limit: Limit {
            active: limit.restricted,
            revision: limit.restriction_revision.as_str().into(),
            waiting,
        },
        limits: LIMITS,
    })
}

fn address_key(provider: wire::Provider, address_id: &str) -> String {
    // Opaque provider IDs need not be unique across the two sources.
    serde_json::to_string(&(provider, address_id)).expect("the picker key encodes")
}

/// The source's addresses, with who has each where `fleet` says it. Without that
/// an address can still be picked: the review refuses one that another Fonso
/// has, and names it.
pub fn addresses(
    value: wire::Addresses,
    fleet: Option<wire::Assignments>,
    computer: &Computer,
    names: &impl Names,
) -> Addresses {
    let mut owners = std::collections::HashMap::new();
    let ownership_known = fleet.is_some_and(|fleet| {
        fleet.sync_state == wire::SyncState::Current
            && fleet.agent_id.is_none()
            && fleet.assignments.into_iter().all(|row| {
                let Some(normalized) = row
                    .normalized_address
                    .filter(|address| address == &row.address.to_ascii_lowercase())
                else {
                    return false;
                };
                !row.assignment_id.is_empty()
                    && !row.agent_id.is_empty()
                    && matches!(
                        row.state,
                        wire::AssignmentState::Active | wire::AssignmentState::Pending
                    )
                    && owners
                        .insert(
                            normalized,
                            Owner {
                                agent: names.agent(&row.agent_id),
                                assignment: revision(row.assignment_id, &row.revision),
                            },
                        )
                        .is_none()
            })
    });
    // A row that can't be told from another one, or names no address, is left
    // out on its own; the others stay usable, and the list says that it lacks
    // some.
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for row in &value.addresses {
        *seen.entry(row.address_id.clone()).or_default() += 1;
    }
    let listed = value.addresses.len();
    let usable: Vec<wire::Address> = value
        .addresses
        .into_iter()
        .filter(|row| {
            !row.address_id.is_empty() && !row.address.is_empty() && seen[&row.address_id] == 1
        })
        .collect();
    let complete = !value.left_out && usable.len() == listed;
    let rows = usable
        .into_iter()
        .map(|row| {
            let availability = match (row.can_assign, row.reason) {
                (true, None) => Availability::Available,
                (false, Some(wire::Reason::UseGmail)) => Availability::UseGmail,
                (false, Some(wire::Reason::Twice))
                    if row
                        .count
                        .is_some_and(|n| n >= 2 && n == row.account_names.len()) =>
                {
                    Availability::Twice {
                        accounts: row.account_names,
                    }
                }
                (false, Some(wire::Reason::MailClosed)) => Availability::MailClosed,
                (false, Some(wire::Reason::NotReadable)) => Availability::NotReadable,
                (false, Some(wire::Reason::Unreachable)) => Availability::Unreachable,
                (false, Some(wire::Reason::TooOld)) => Availability::TooOld,
                (false, Some(wire::Reason::NotYet)) => Availability::NotYet,
                _ => Availability::Unknown,
            };
            let owner = if ownership_known {
                owners.get(&row.address.to_ascii_lowercase()).cloned()
            } else {
                None
            };
            Address {
                id: address_key(value.source, &row.address_id),
                mailbox: Mailbox {
                    address: row.address,
                    source: value.source.into(),
                    computer: computer.clone(),
                },
                account_name: (!row.account_name.trim().is_empty()).then_some(row.account_name),
                owner,
                availability,
            }
        })
        .collect();
    let mut addresses = Addresses {
        rows,
        incomplete: if complete {
            vec![]
        } else {
            vec![computer.clone()]
        },
        not_yet: value.not_yet,
    };
    addresses.sort();
    addresses
}

pub fn check(
    key: &Revision,
    value: wire::SourceState,
    provider: Source,
    names: &impl Names,
) -> Option<Check> {
    if key.assignment_id != value.assignment_id || key.revision != value.revision.as_str() {
        return None;
    }
    if value.gap.as_ref().is_some_and(|gap| {
        gap.assignment_id != key.assignment_id
            || gap.revision.as_str() != key.revision
            || gap.gap_id.is_empty()
    }) {
        return None;
    }
    let gap = value.gap.map(|gap| Gap {
        id: gap.gap_id,
        span: gap.from_ms.zip(gap.to_ms),
    });
    let s = value.state;
    let status = match s.code {
        wire::StateCode::Ok => Status::Ok,
        wire::StateCode::Pending => Status::Pending,
        wire::StateCode::Starting => Status::Starting,
        wire::StateCode::MailClosed if provider == Source::AppleMail => Status::MailClosed,
        wire::StateCode::SignInNeeded if provider == Source::Gmail => Status::SignInNeeded(match s
            .credential_id
            .filter(|id| !id.is_empty())
        {
            Some(credential) => match s.home_computer_id.as_deref().map(|id| names.computer(id)) {
                Some(computer) if !computer.here => SignIn::Copy(computer),
                _ => SignIn::Here { credential },
            },
            None => SignIn::Removed,
        }),
        wire::StateCode::SignInNeeded if s.credential_id.is_none() => {
            Status::SignInNeeded(SignIn::Removed)
        }
        wire::StateCode::LimitReached if provider == Source::Gmail => Status::LimitReached {
            resumes: s.retry_at_ms,
        },
        wire::StateCode::Unreachable => Status::Unreachable(Unreachable::Unknown),
        wire::StateCode::MayHaveMissed if gap.is_some() => Status::Ok,
        wire::StateCode::FonsoElsewhere => s.computer_id.as_deref().map_or(Status::Unknown, |id| {
            Status::FonsoElsewhere(names.computer(id))
        }),
        wire::StateCode::PermissionMissing if provider == Source::AppleMail => {
            use super::PermissionState;
            use crate::wire::permission_setup::mail::PERMISSION;
            let state = match (s.permission.as_deref(), s.permission_state.as_deref()) {
                (Some(PERMISSION), Some("not_requested")) => Some(PermissionState::NotRequested),
                (Some(PERMISSION), Some("denied")) => Some(PermissionState::Denied),
                _ => None,
            };
            Status::PermissionMissing(state)
        }
        wire::StateCode::TooOld => Status::TooOld,
        wire::StateCode::ClockWrong => Status::ClockWrong,
        _ => Status::Unknown,
    };
    let mut problems = vec![status];
    problems.extend(gap.map(Status::Missed));
    Some(Check {
        key: key.clone(),
        last_checked: value.last_checked_ms,
        checks_less_often: s.checks_less_often,
        problems,
    })
}

pub struct ReviewRequest {
    pub wire: wire::Prepare,
    request: Prepare,
    mailbox: Option<Mailbox>,
}

impl ReviewRequest {
    pub fn new(
        request: Prepare,
        addresses: &Addresses,
        assignments: &Assignments,
    ) -> Result<Self, Refusal> {
        let (mailbox, change) = match &request.change {
            Change::Assign { address, rule } | Change::Move { address, rule, .. } => {
                let row = addresses
                    .get(address)
                    .filter(|row| {
                        row.availability == Availability::Available
                            && row.selectable(&request.agent)
                    })
                    .ok_or(Refusal::Changed)?;
                let mailbox = &row.mailbox;
                let (source, address_id): (wire::Provider, String) =
                    serde_json::from_str(address).map_err(|_| Refusal::Changed)?;
                if !mailbox.computer.here || source != mailbox.source.provider() {
                    return Err(Refusal::Changed);
                }
                let (computer_id, module_id, rule) = (
                    mailbox.computer.id.clone(),
                    source.module().into(),
                    wire_rule(rule),
                );
                let change = match (&request.change, &row.owner) {
                    (Change::Assign { .. }, None) => wire::Change::Assign {
                        address_id,
                        computer_id,
                        module_id,
                        source,
                        rule,
                    },
                    (Change::Move { from, .. }, Some(owner)) if from == owner => {
                        wire::Change::Move {
                            address_id,
                            computer_id,
                            module_id,
                            source,
                            rule,
                            assignment_id: owner.assignment.assignment_id.clone(),
                            expected_revision: decimal(&owner.assignment)?,
                            expected_owner: owner.agent.id.clone(),
                        }
                    }
                    _ => return Err(Refusal::Changed),
                };
                (Some(mailbox), change)
            }
            Change::Rules { assignment, .. } | Change::Unassign { assignment } => {
                let row = assignments
                    .rows
                    .iter()
                    .find(|row| row.key == *assignment)
                    .ok_or(Refusal::Changed)?;
                let assignment_id = assignment.assignment_id.clone();
                let expected_revision = decimal(assignment)?;
                let change = match &request.change {
                    Change::Rules { rule, .. } => wire::Change::Edit {
                        assignment_id,
                        expected_revision,
                        rule: wire_rule(rule),
                    },
                    _ => wire::Change::Unassign {
                        assignment_id,
                        expected_revision,
                    },
                };
                (Some(&row.mailbox), change)
            }
            Change::LiftLimit => (None, wire::Change::LiftLimit),
        };
        Ok(Self {
            wire: wire::Prepare {
                agent_id: request.agent.clone(),
                change,
            },
            request,
            mailbox: mailbox.cloned(),
        })
    }

    pub fn prepared(self, answer: wire::Prepared, names: &impl Names) -> Result<Prepared, Refusal> {
        let wire::Prepared {
            review_id,
            digest,
            expires_at_ms,
            agent_id,
            change,
            change_kind,
            address,
            previous,
            limits_now,
            waiting,
            needs_presence,
            rule_change,
            effective_ms,
        } = answer;
        if review_id.is_empty()
            || digest.is_empty()
            || agent_id != self.wire.agent_id
            || change_kind != self.wire.change.kind()
            || change != self.wire.change
            || address.as_ref().is_some_and(|address| {
                self.mailbox
                    .as_ref()
                    .is_none_or(|mailbox| address != &mailbox.address)
            })
        {
            return Err(Refusal::Changed);
        }
        let previous_owner = previous.map(|owner| Owner {
            agent: names.agent(&owner.agent_id),
            assignment: revision(owner.assignment_id, &owner.revision),
        });
        let owner_matches = match &self.request.change {
            Change::Assign { .. } => address.is_some() && previous_owner.is_none(),
            Change::Move { from, .. } => {
                address.is_some()
                    && previous_owner.as_ref().is_some_and(|owner| {
                        owner.agent.id == from.agent.id && owner.assignment == from.assignment
                    })
            }
            Change::Rules { assignment, .. } | Change::Unassign { assignment } => previous_owner
                .as_ref()
                .is_none_or(|owner| owner.agent.id == agent_id && owner.assignment == *assignment),
            Change::LiftLimit => {
                previous_owner.is_none() && address.is_none() && limits_now.is_empty()
            }
        };
        let direction = match rule_change {
            wire::Direction::None => Direction::Neither,
            wire::Direction::Narrower => Direction::Narrower,
            wire::Direction::Wider | wire::Direction::Other(_) => Direction::Wider,
        };
        if !owner_matches
            || (!needs_presence
                && (!limits_now.is_empty()
                    || direction == Direction::Wider
                    || matches!(
                        self.request.change,
                        Change::Assign { .. } | Change::Move { .. } | Change::LiftLimit
                    )))
        {
            return Err(Refusal::Changed);
        }
        let mut sources = Vec::new();
        let mut computers = Vec::new();
        for tool in &limits_now {
            if tool.computer_id.is_empty() || tool.module_id != tool.source.module() {
                return Err(Refusal::Other);
            }
            sources.push(tool.source.into());
            computers.push(tool.computer_id.clone());
        }
        computers.extend(waiting.into_iter().map(|row| row.computer_id));
        computers.sort();
        computers.dedup();
        sources.sort();
        sources.dedup();
        Ok(Prepared {
            key: ReviewKey {
                id: review_id,
                digest,
            },
            expires_ms: expires_at_ms,
            request: self.request,
            mailbox: self.mailbox,
            previous_owner,
            affected_sources: sources.clone(),
            affected_computers: computers.iter().map(|id| names.computer(id)).collect(),
            limit: (!sources.is_empty()).then_some(AccessLimit {
                to: sources,
                from_ms: effective_ms,
            }),
            direction,
            verifies: needs_presence,
            wider_access: None,
        })
    }
}
