//! The review that removing a shared permission opens, and the operation
//! its red button names to the input gate. A shared permission is one
//! grant the person approved for several of their computers. Revoke… on
//! its row never sends anything: it opens this review of that exact
//! permission, which names who holds it, what it covers and which
//! computers lose it, and only the review's red button sends the removal.

use std::collections::BTreeSet;

use crate::gate::Operation;
use crate::wire::permissions::{
    Computer, Grant, Identity, Permissions, RemovalScope, Shared, State,
};

use super::card::{INCOMPLETE, Reviewed, Scopes, incomplete, reviewed, scopes};
use super::computers::Machines;
use super::retention::{Removals, machines};

/// The review's header.
pub const HEADER: &str = "Permissions";
/// The review's title.
pub const TITLE: &str = "Revoke this permission?";
/// The holder line's name when the group has none to show.
pub const UNKNOWN_HOLDER: &str = "Unknown holder";
/// Under the choices while every computer is chosen.
pub const WARNING: &str =
    "An offline computer may still have access until it reconnects. The removal never expires.";
/// Beside the buttons where the person is asked before anything is removed:
/// only for a removal on another computer, which that computer asks for. On
/// this computer a permission is taken back at the press.
pub const FOOTER: &str = "Verify it\u{2019}s you";
pub const CANCEL: &str = "Cancel";
/// The one button of a review whose permission changed.
pub const CLOSE: &str = "Close";
/// What a review says once anything it showed changed, in place of its
/// body; it can then only close.
pub const INVALIDATED: &str = super::retention::CHANGED;
/// The red button while every computer is chosen.
pub const REVOKE_EVERYWHERE: &str = "Revoke on all computers";
/// The red button for this computer when its name can't stand alone.
pub const REVOKE_HERE: &str = "Revoke on this computer";
/// The choice of this computer alone.
pub const ON_THIS_COMPUTER: &str = "On this computer";
/// The choice of every computer.
pub const ON_ALL_COMPUTERS: &str = "On all computers";

/// One review, as it reads for the scope chosen. Two reviews of the same
/// permission that differ in anything here are different reviews: a press
/// on the older one must send nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub identity: Identity,
    /// The scope chosen.
    pub scope: RemovalScope,
    /// The machine ids the chosen scope removes the permission from.
    pub frozen: BTreeSet<String>,
    pub header: &'static str,
    pub title: String,
    /// The plain lines under the title, each on its own line: who holds
    /// the permission, what it is for and what it covers, or
    /// [`INCOMPLETE`] when neither of the last two can be read.
    pub body: Vec<String>,
    /// The reviewed row with its linked actions, when the removal affects a group.
    pub linked: Option<LinkedReview>,
    /// Two actions may have identical display names. Replacing either
    /// still invalidates the question while confirmation is in progress.
    pub dependents: Vec<crate::wire::permissions::Dependent>,
    /// The provider's explanation of what will change, in its own paragraph.
    pub removal_note: Option<String>,
    /// The scopes offered, this computer first; none for a plain confirmation.
    pub choices: Vec<Choice>,
    /// [`WARNING`] while every computer is chosen.
    pub warning: Option<&'static str>,
    /// [`FOOTER`] where the person is asked.
    pub footer: Option<&'static str>,
    pub cancel: &'static str,
    /// The red button's words; none when the review offers nothing to send.
    pub confirm: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedReview {
    pub rows: super::LinkedRows,
    pub holder: String,
    pub agent: Option<String>,
    pub about: super::About,
    pub plugin: Option<String>,
    pub service: Option<String>,
}

/// One scope the review offers, with the computers it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub scope: RemovalScope,
    pub title: String,
    /// The computers the choice removes the permission from, each as its
    /// row label, joined by "and", then what the choice leaves alone.
    pub description: String,
    pub selected: bool,
}

impl Review {
    /// The operation the red button names to the input gate; none when
    /// the review offers nothing to send.
    pub fn operation(&self) -> Option<Operation> {
        self.confirm
            .is_some()
            .then(|| shared_revoke_operation(&self.identity, &self.frozen, self.scope))
    }
}

/// Each value as its length in UTF-8 bytes, a colon and the value, run
/// together, so no value can pass for two and no two lists of values
/// read alike, whatever characters they hold. The same framing as the
/// approval key's setup operation.
fn framed<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    values
        .into_iter()
        .map(|value| format!("{}:{value}", value.len()))
        .collect()
}

/// The operation a press on a review's red button names to the input gate:
/// the reviewed permission (module, provider id, approved grant id, record
/// digest and row key) and each machine id it is removed from in sorted
/// order, every value framed by its length, with the scope as the choice.
/// It is distinct from the single-target revoke's operation, whose target
/// joins module and id with a slash.
pub fn shared_revoke_operation(
    identity: &Identity,
    frozen: &BTreeSet<String>,
    scope: RemovalScope,
) -> Operation {
    let named = [
        identity.module.as_str(),
        &identity.id,
        &identity.grant_id,
        &identity.record_digest,
        &identity.row_key,
    ];
    Operation {
        kind: "permissions.revoke",
        target: framed(named.into_iter().chain(frozen.iter().map(String::as_str))),
        choice: scope.wire().into(),
    }
}

/// The review of `grant` for `scope`. `holder` is the name of the group
/// the row is shown under. None when Revoke… isn't offered for the row
/// or the scope isn't one it offers. A row with neither what it is for
/// nor what it covers reads as incomplete, with nothing to send.
pub fn review(
    held: &Permissions,
    removals: &Removals,
    names: &Machines,
    grant: &Grant,
    holder: &str,
    scope: RemovalScope,
    revoke_all: bool,
) -> Option<Review> {
    let offered = scopes(held, removals, grant, revoke_all);
    review_offering(removals, names, grant, holder, scope, offered)
}

/// [`review`] where Revoke… offers `offered`.
pub(super) fn review_offering(
    removals: &Removals,
    names: &Machines,
    grant: &Grant,
    holder: &str,
    scope: RemovalScope,
    offered: Option<Scopes>,
) -> Option<Review> {
    let shared = grant.shared.as_ref()?;
    let identity = grant.identity()?;
    let holder = if holder.trim().is_empty() {
        UNKNOWN_HOLDER
    } else {
        holder
    };
    let mut body = vec![format!("For: {holder}")];
    let blank = Review {
        identity,
        scope,
        frozen: BTreeSet::new(),
        header: HEADER,
        title: TITLE.into(),
        body: Vec::new(),
        linked: None,
        dependents: grant.dependents.clone(),
        removal_note: grant.removal_note.clone(),
        choices: Vec::new(),
        warning: None,
        footer: None,
        cancel: CANCEL,
        confirm: None,
    };
    if grant.flagged() {
        return None;
    }
    if incomplete(grant) {
        body.push(INCOMPLETE.into());
        return Some(Review { body, ..blank });
    }
    let offered = offered.filter(|offered| offered.allows(scope))?;
    let subject = super::subject_text(grant);
    if !subject.trim().is_empty() {
        body.push(format!("Permission: {subject}"));
    }
    if super::reply_title(grant).is_none() && !grant.scope.trim().is_empty() {
        body.push(format!("Scope: {}", super::scope_line(&grant.scope)));
    }
    let Reviewed {
        local_removed,
        everywhere,
    } = reviewed(grant, removals)?;
    let local = shared.local();
    let single = match shared.computers.as_slice() {
        [one] if scope == RemovalScope::AllComputers && everywhere.contains(&one.machine_id) => {
            Some(one)
        }
        _ => None,
    };
    let github = grant.service.as_deref() == Some("github") && grant.module == "claustrum";
    let mut title = TITLE.to_owned();
    if let Some(one) = single {
        let computer = names.label(one);
        if github && !subject.trim().is_empty() {
            title = format!("Revoke access to {subject}?");
            body = vec![format!(
                "{holder} will lose this bot’s access on {computer}. Its other repositories won’t change."
            )];
            if !grant.scope.trim().is_empty() {
                body.push(super::scope_line(&grant.scope));
            }
        } else {
            body.push(format!("On {computer}"));
        }
    }
    let linked = super::linked_rows(grant).map(|linked| {
        body.retain(|line| {
            !line.starts_with("For: ")
                && !line.starts_with("Permission: ")
                && !line.starts_with("Scope: ")
                && line != &linked.scope
        });
        LinkedReview {
            rows: linked,
            holder: holder.to_owned(),
            agent: match &grant.holder {
                crate::wire::permissions::Holder::Agent { id, .. }
                | crate::wire::permissions::Holder::Worker(id) => Some(id.clone()),
                _ => None,
            },
            about: super::About::of(grant),
            plugin: grant.plugin.clone(),
            service: grant.service.clone(),
        }
    });
    let mut choices = Vec::new();
    if offered.all_computers
        && offered.this_computer
        && let Some(local) = local
    {
        let mut description = format!("{}.", names.label(local));
        for other in shared.computers.iter().filter(|c| !c.this_computer) {
            if keeps(shared, other) {
                description.push_str(&format!(" {} keeps this permission.", names.label(other)));
            }
        }
        choices.push(Choice {
            scope: RemovalScope::ThisComputer,
            title: ON_THIS_COMPUTER.into(),
            description,
            selected: scope == RemovalScope::ThisComputer,
        });
    }
    let listed: Vec<String> = shared
        .computers
        .iter()
        .filter(|computer| everywhere.contains(&computer.machine_id))
        .map(|computer| names.label(computer))
        .collect();
    let mut sentences = Vec::new();
    if !listed.is_empty() {
        sentences.push(format!("{}.", listed.join(" and ")));
    }
    if let Some(local) = &local_removed {
        let name = shared
            .computers
            .iter()
            .find(|computer| computer.machine_id == *local)
            .map_or_else(|| names.unnamed(local), |c| names.label(c));
        sentences.push(format!("Access was already removed on {name}."));
    }
    if offered.all_computers && single.is_none() {
        choices.push(Choice {
            scope: RemovalScope::AllComputers,
            title: ON_ALL_COMPUTERS.into(),
            description: sentences.join(" "),
            selected: scope == RemovalScope::AllComputers,
        });
    }
    let (frozen, warning, confirm) = match (scope, single) {
        (RemovalScope::AllComputers, Some(one)) => {
            let confirm = names
                .plain(one)
                .map_or_else(|| "Revoke".to_owned(), |name| format!("Revoke on {name}"));
            (
                machines(grant),
                (!one.this_computer).then_some(WARNING),
                confirm,
            )
        }
        (RemovalScope::AllComputers, None) => {
            (machines(grant), Some(WARNING), REVOKE_EVERYWHERE.to_owned())
        }
        (RemovalScope::ThisComputer, _) => {
            let local = local?;
            (
                BTreeSet::from([local.machine_id.clone()]),
                None,
                names.plain(local).map_or_else(
                    || REVOKE_HERE.to_owned(),
                    |name| format!("Revoke on {name}"),
                ),
            )
        }
    };
    Some(Review {
        title,
        frozen,
        body,
        linked,
        choices,
        warning,
        confirm: Some(confirm),
        ..blank
    })
}

/// Whether another computer keeps the permission when only this one drops
/// it: it reports the grant applied, and its answer could be read.
fn keeps(shared: &Shared, computer: &Computer) -> bool {
    computer.state == State::Applied && !shared.status_unavailable
}

#[cfg(test)]
mod tests;
