//! What the Permissions page adds for answers that count on several of the
//! person's computers: a permission given by a mere press on one of them
//! that waits here for this computer's check, a "no" that holds on all of
//! them, and a permission such a "no" stops. And the dialog in which the
//! person confirms the first or lifts the second ([`asked`]).
//!
//! The person signs both, a whole record at a time. One record can hold
//! several rows of the page, so its dialog can show more than was pressed.

use std::collections::{BTreeMap, BTreeSet};

use crate::permission_sign::{AT_ONCE, Target};
use crate::wire::permissions::{Effect, Grant, Identity, Inventory};

use super::{Card, HolderGroup, List, Row, SharedRow, scope_line};

pub use crate::permission_sign::Action as Asks;

pub mod asked;

/// A row of the page by its module and that module's own id for it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RowId {
    pub module: String,
    pub id: String,
}

impl RowId {
    pub fn of(identity: &Identity) -> Self {
        Self {
            module: identity.module.clone(),
            id: identity.id.clone(),
        }
    }

    pub fn of_grant(grant: &Grant) -> Self {
        Self {
            module: grant.module.clone(),
            id: grant.id.clone(),
        }
    }

    fn of_target(target: &Target) -> Self {
        Self {
            module: target.module.clone(),
            id: target.id.clone(),
        }
    }

    pub fn names(&self, grant: &Grant) -> bool {
        self.module == grant.module && self.id == grant.id
    }
}

/// What the page is given beside its list.
#[derive(Clone, Debug, Default)]
pub struct Everywhere {
    /// The name of the computer whose permissions the page lists; none when
    /// it is this one.
    pub computer: Option<String>,
    /// The full name of the plugin for the service a row's title names, for
    /// rows that name one.
    pub services: BTreeMap<RowId, String>,
}

/// What a card shows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// It waits, and how many of its computers have it. Both stand on one
    /// line, which also unfolds the computers.
    Waiting {
        line: String,
        computers: String,
        /// Whether the person can confirm it now.
        asks: bool,
    },
    No,
    /// A "no" listed here that this version cannot lift.
    NoLocked,
    /// A "no" that only other computers list, and so can only be lifted on
    /// one of them.
    NoThere {
        line: String,
    },
    Stopped {
        line: String,
        by: RowId,
    },
}

/// The line over the list when more than one permission waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmAll {
    pub line: String,
    pub button: String,
    /// The rows its button is for.
    pub rows: Vec<RowId>,
}

/// The button on a row that waits.
pub const CONFIRM_ROW: &str = "Confirm\u{2026}";
/// The status line of a "no".
pub const NOT_ALLOWED: &str = "Not allowed";
/// A refusal stays in force even when the app can't offer to lift it.
pub const NOT_ALLOWED_LOCKED: &str = "Not allowed. This version of Alfonso can\u{2019}t change it.";
/// The button on a "no".
pub const ALLOW_AGAIN_ROW: &str = "Allow again\u{2026}";

fn groups(list: &mut List) -> impl Iterator<Item = &mut HolderGroup> {
    list.given
        .iter_mut()
        .chain(list.workers.iter_mut().flat_map(|w| &mut w.groups))
}

/// The row of `inventory` that `id` names.
fn listed<'a>(inventory: &'a Inventory, id: &RowId) -> Option<&'a Grant> {
    inventory.shown().find(|grant| id.names(grant))
}

/// The line on a permission that the "no" `by` stops. The "no" gives its own
/// sentence where the list has one; without it, what its row says it covers
/// stands here. No sentence is ever made up here.
fn stopped_line(by: &Grant) -> String {
    match &by.line {
        Some(line) => format!("Stopped by \u{201c}{line}\u{201d}"),
        None if by.scope.trim().is_empty() => "Stopped by a \u{201c}no\u{201d}".to_owned(),
        None => format!("Stopped by a \u{201c}no\u{201d}: {}", scope_line(&by.scope)),
    }
}

impl Everywhere {
    /// Marks the rows of `list`, which shows `inventory`, with what stands
    /// about them there.
    pub fn mark(&self, list: &mut List, inventory: &Inventory, on: Option<&str>, can_sign: bool) {
        let on = on.or(self.computer.as_deref()).unwrap_or("this computer");
        let shown: BTreeSet<RowId> = groups(list)
            .flat_map(|group| group.rows.iter().map(|row| row.id.clone()))
            .collect();
        let mut waiting = Vec::new();
        for group in groups(list) {
            for row in &mut group.rows {
                if row.service.is_none() {
                    row.service = self.services.get(&row.id).cloned();
                }
                let grant = listed(inventory, &row.id).filter(|grant| !grant.flagged());
                let Some(grant) = grant else { continue };
                group.everyone |= grant.holder.is_every_fonso();
                row.standing = standing(grant, row, on, can_sign, &shown, inventory);
                if row.standing.as_ref().is_some_and(Standing::is_no)
                    && let Some(line) = &grant.line
                {
                    // The whole sentence, word for word. It already says what
                    // the "no" covers.
                    row.subject = line.clone();
                    row.scope = String::new();
                }
                if let Some(Standing::Waiting { asks: true, .. }) = row.standing {
                    waiting.push(row.id.clone());
                }
            }
        }
        let count = waiting.len();
        list.confirm = (count > 1).then(|| {
            waiting.truncate(AT_ONCE);
            ConfirmAll {
                line: format!("{count} permissions need your confirmation on {on}"),
                button: if count > AT_ONCE {
                    format!("Confirm the first {AT_ONCE}\u{2026}")
                } else {
                    "Confirm all\u{2026}".into()
                },
                rows: waiting,
            }
        });
    }
}

fn standing(
    grant: &Grant,
    row: &Row,
    on: &str,
    can_sign: bool,
    shown: &BTreeSet<RowId>,
    inventory: &Inventory,
) -> Option<Standing> {
    if grant.is_shared_no() {
        return Some(if can_sign {
            Standing::No
        } else {
            Standing::NoLocked
        });
    }
    if grant.waiting
        && let Some(SharedRow::Card(card)) = &row.shared
    {
        return Some(Standing::Waiting {
            line: format!("Needs your confirmation on {on}"),
            computers: short_summary(card),
            asks: can_sign && Target::of(grant, Asks::Confirm).is_some(),
        });
    }
    // The line leads to the "no", so without that row in the list there
    // is nothing to say.
    let by = RowId {
        module: grant.module.clone(),
        id: grant.stopped_by.clone()?,
    };
    let no = listed(inventory, &by).filter(|no| {
        grant.effect == Effect::Allow && no.effect == Effect::Deny && shown.contains(&by)
    })?;
    Some(Standing::Stopped {
        line: stopped_line(no),
        by,
    })
}

/// What the line of a waiting row says of its computers. The line has just
/// said what is missing, so the count needs fewer words than elsewhere.
fn short_summary(card: &Card) -> String {
    match card.confirmed {
        Some((applied, all)) => format!("{applied} of {all} confirmed"),
        None => card.summary.clone(),
    }
}

impl Standing {
    pub fn is_no(&self) -> bool {
        matches!(self, Self::No | Self::NoLocked | Self::NoThere { .. })
    }

    /// The words of a waiting row's line, whose press unfolds the row's
    /// computers; none for any other row.
    pub fn counted(&self) -> Option<String> {
        match self {
            Self::Waiting {
                line, computers, ..
            } => Some(format!("{line}, {computers}")),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
