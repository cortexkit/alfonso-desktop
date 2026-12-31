//! What the page says of a module whose permissions couldn't be read: one
//! line over the list and, where the list gives its rows as they were last
//! read, a mark on each of them.

use chrono::Datelike as _;

use super::{Grant, REVOKE_PENDING, Revoke, SharedRow, Shown, lists, module_name};
use crate::phrases::capitalized;
use crate::wire::permissions::{Inventory, Missing, Permissions};

/// Whether the page lists a row of `module` from its last read, workers'
/// folded rows included. The line that says so stands over the list then.
pub(super) fn has_rows(inventory: &Inventory, module: &str, shown: &Shown<'_>) -> bool {
    inventory.last_read_of(module).is_some_and(|kept| {
        kept.grants
            .iter()
            .any(|grant| lists(&grant.holder, shown.alfonso))
    })
}

/// What the page says of a `missing` module. When the list gives its rows as
/// they were last read, the line says when that was: those rows are on the
/// page, and a revoke pressed on one waits for the module. It never says the
/// module stopped: one that runs and didn't answer in time reads the same.
///
/// A page about one Alfonso names such a module only over a row of it, or,
/// when the page would otherwise be empty (`bare`), to say that the module
/// held nothing for that Alfonso then. None when it says nothing.
pub(super) fn missing_line(
    missing: &Missing,
    inventory: &Inventory,
    bare: bool,
    now: i64,
    shown: &Shown<'_>,
) -> Option<String> {
    let name = module_name(shown.names, &missing.module);
    let Some(kept) = inventory.last_read_of(&missing.module) else {
        return Some(match missing.status.as_str() {
            "unsupported" => {
                format!("{name} can\u{2019}t list its permissions, so they aren\u{2019}t shown.")
            }
            _ => {
                format!("{name} couldn\u{2019}t be read, so its permissions aren\u{2019}t shown.")
            }
        });
    };
    let on = shown
        .computer
        .map(|computer| format!(" on {computer}"))
        .unwrap_or_default();
    let at = Time::of(kept.read_at_ms, now, shown).at();
    let held = if has_rows(inventory, &missing.module, shown) {
        if inventory.module_omitted(&missing.module) {
            return Some(format!(
                "{name} can’t be reached{on} right now. These are its permissions as read {at}."
            ));
        }
        format!(
            "These are its permissions as read {at}. What you revoke now takes effect when \
             it\u{2019}s back."
        )
    } else if inventory.module_omitted(&missing.module) {
        return None;
    } else if shown.alfonso.is_none() {
        format!("It had no permissions when it was read {at}.")
    } else if bare {
        format!("{} it had no permissions for this Fonso.", capitalized(&at))
    } else {
        return None;
    };
    Some(format!(
        "{name} can\u{2019}t be reached{on} right now. {held}"
    ))
}

/// [`missing_line`] for a module on the other computer `name`, which it
/// always says: this computer has a module of that name, too.
pub(super) fn missing_there(
    missing: &Missing,
    inventory: &Inventory,
    now: i64,
    shown: &Shown<'_>,
    name: &str,
) -> Option<String> {
    if inventory.last_read_of(&missing.module).is_some() {
        return missing_line(missing, inventory, false, now, shown);
    }
    let module = module_name(shown.names, &missing.module);
    let why = match missing.status.as_str() {
        "unsupported" => "can\u{2019}t list its permissions, so they",
        _ => "couldn\u{2019}t be read, so its permissions",
    };
    Some(format!("{module} on {name} {why} aren\u{2019}t shown."))
}

/// What the row of `grant` says when it comes from its module's last read,
/// which tells the rows the line over the list means: "Not checked since
/// 18:05". None once a revoke was sent for it that may still go through:
/// the row then says how that goes. A refused or lost one leaves the row as
/// it was.
pub(super) fn unchecked(
    held: &Permissions,
    inventory: &Inventory,
    grant: &Grant,
    shared: Option<&SharedRow>,
    now: i64,
    shown: &Shown<'_>,
) -> Option<String> {
    let kept = inventory
        .last_read_of(&grant.module)
        .filter(|_| inventory.from_last_read(grant))?;
    let revoked = match shared {
        Some(SharedRow::Card(card)) => card.summary == REVOKE_PENDING,
        Some(SharedRow::Flagged) => false,
        None => {
            grant.revoke_pending
                || !matches!(
                    held.revoke_of(grant),
                    None | Some(Revoke::Refused(_) | Revoke::CheckNotCompleted | Revoke::Unknown)
                )
        }
    };
    (!revoked).then(|| {
        let since = Time::of(kept.read_at_ms, now, shown).since();
        format!("Not checked since {since}")
    })
}

/// An earlier time within a sentence, by the day it was on.
enum Time {
    Today(String),
    Yesterday(String),
    /// "20 December at 18:05", with the year when it isn't this one.
    Dated(String),
}

impl Time {
    fn of(ms: i64, now: i64, shown: &Shown<'_>) -> Self {
        let clock = crate::model::clock(ms, shown.zone);
        let (Some(at), Some(today)) = (shown.zone.at(ms), shown.zone.at(now)) else {
            return Self::Today(clock);
        };
        let (day, today) = (at.date_naive(), today.date_naive());
        if day == today {
            Self::Today(clock)
        } else if Some(day) == today.pred_opt() {
            Self::Yesterday(clock)
        } else if day.year() == today.year() {
            Self::Dated(format!("{} at {clock}", day.format("%-d %B")))
        } else {
            Self::Dated(format!("{} at {clock}", day.format("%-d %B %Y")))
        }
    }

    /// When something happened: "at 18:05", "yesterday at 18:05", "on 20
    /// December at 18:05".
    fn at(self) -> String {
        match self {
            Self::Today(clock) => format!("at {clock}"),
            Self::Yesterday(clock) => format!("yesterday at {clock}"),
            Self::Dated(date) => format!("on {date}"),
        }
    }

    /// What something has been so since: "18:05", "yesterday at 18:05",
    /// "20 December at 18:05".
    fn since(self) -> String {
        match self {
            Self::Today(clock) => clock,
            Self::Yesterday(clock) => format!("yesterday at {clock}"),
            Self::Dated(date) => date,
        }
    }
}

#[cfg(test)]
mod tests;
