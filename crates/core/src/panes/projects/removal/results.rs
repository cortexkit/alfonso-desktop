//! Match one service's reported outcomes to that service's selected groups.
//! Group names and removal ids alone cannot identify the service.

use std::collections::{BTreeMap, BTreeSet};

use crate::wire::projects::removal::status::{Group, Outcome, Scope, Status};

/// One chosen group, not a row discovered in a status reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedGroup {
    pub group: String,
    pub scope: Scope,
    pub issuer: String,
    /// For shared groups, the same sorted roster with the issuer first.
    /// For local groups, empty.
    pub shared_with: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionError {
    EmptyGroup,
    EmptyIssuer,
    DuplicateGroup,
    InvalidSharedRoster,
    InconsistentSharedRoster,
    LocalHasSharedRoster,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupResult {
    pub group: String,
    pub scope: Scope,
    pub issuer: ComputerResult,
    /// The other computers in the reviewed roster, in roster order.
    pub recipients: Vec<ComputerResult>,
}

impl GroupResult {
    /// The positive count of deletions the issuer cannot propagate, even if
    /// other deletions are still being sent or recipients are still waiting.
    pub fn delivery_warning(&self) -> Option<u64> {
        match self.issuer.state {
            State::Reported(Outcome::Sending { not_sent, .. })
            | State::Reported(Outcome::Done {
                not_sent: Some(not_sent),
                ..
            }) if not_sent > 0 => Some(not_sent),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerResult {
    pub computer: String,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The computer answered that it has no receipt yet.
    Waiting,
    /// No answer, or the reported outcome does not fit the computer's role.
    Unconfirmed,
    /// The receipt is known, but has no outcome for this exact group and scope.
    NotApplied,
    /// An outcome valid for this computer's role. Counts describe only it.
    Reported(Outcome),
}

impl State {
    /// Whether this computer has explicitly reported unfinished work.
    pub fn is_in_progress(&self) -> bool {
        matches!(
            self,
            Self::Reported(Outcome::Pending | Outcome::Sending { .. })
        )
    }
}

/// Return one row per selected group, in review order. Call separately for
/// Magic Context and Agent Coordination. `latest` is keyed by
/// computer ID; the caller must have used [`status::decode`] to match each
/// reply to that computer and the same removal ID. A missing key is no answer.
///
/// [`status::decode`]: crate::wire::projects::removal::status::decode
pub fn project(
    selection: &[SelectedGroup],
    latest: &BTreeMap<String, Status>,
) -> Result<Vec<GroupResult>, SelectionError> {
    validate(selection)?;
    Ok(selection
        .iter()
        .map(|entry| {
            let result = |computer: &str, role| ComputerResult {
                computer: computer.to_owned(),
                state: state(entry, role, latest.get(computer)),
            };
            GroupResult {
                group: entry.group.clone(),
                scope: entry.scope,
                issuer: result(&entry.issuer, Role::Issuer),
                recipients: entry
                    .shared_with
                    .iter()
                    .skip(1)
                    .map(|computer| result(computer, Role::Recipient))
                    .collect(),
            }
        })
        .collect())
}

fn validate(selection: &[SelectedGroup]) -> Result<(), SelectionError> {
    let mut seen = BTreeSet::new();
    let mut shared_roster = None;
    for entry in selection {
        if entry.group.is_empty() {
            return Err(SelectionError::EmptyGroup);
        }
        if entry.issuer.is_empty() {
            return Err(SelectionError::EmptyIssuer);
        }
        if !seen.insert((&entry.issuer, entry.scope, &entry.group)) {
            return Err(SelectionError::DuplicateGroup);
        }
        let roster = entry.shared_with.as_slice();
        match entry.scope {
            Scope::Local if !roster.is_empty() => return Err(SelectionError::LocalHasSharedRoster),
            Scope::Local => {}
            Scope::Shared => {
                if roster.first() != Some(&entry.issuer) || roster.windows(2).any(|p| p[0] >= p[1])
                {
                    return Err(SelectionError::InvalidSharedRoster);
                }
                if shared_roster.get_or_insert(roster) != &roster {
                    return Err(SelectionError::InconsistentSharedRoster);
                }
            }
        }
    }
    Ok(())
}

enum Role {
    Issuer,
    Recipient,
}

fn state(entry: &SelectedGroup, role: Role, status: Option<&Status>) -> State {
    let groups = match status {
        None => return State::Unconfirmed,
        Some(Status::NoReceipt) => return State::Waiting,
        Some(Status::Known(groups)) => groups,
    };
    let Some(Group { outcome, .. }) = groups
        .iter()
        .find(|group| group.scope == entry.scope && group.group == entry.group)
    else {
        return State::NotApplied;
    };
    match (role, outcome) {
        (Role::Issuer, Outcome::Received { .. })
        | (Role::Recipient, Outcome::Done { .. } | Outcome::Sending { .. }) => State::Unconfirmed,
        (_, outcome) => State::Reported(outcome.clone()),
    }
}

#[cfg(test)]
mod tests;
