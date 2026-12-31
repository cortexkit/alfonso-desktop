//! The rows of a module that can't be reached, as the permissions service
//! last read them. The module may have stopped, or only not have answered.
//! When the app says it can show them ([`FEATURE`]), the list may give an
//! `unreachable` module a `last_read`: when it was read and the rows it held
//! then. The service gives one only when it takes a removal now and
//! keeps it until the module can take it. It marks a row whose removal it
//! keeps with `revoke_pending`, and leaves out the rows that ended or were
//! removed since it read them.
//!
//! These rows are no evidence. The module itself said nothing in this list,
//! so a row here never shows that a removal was refused or undone, and one
//! gone from here never shows that a removal was applied. They stand apart
//! from [`Inventory::grants`] for that reason: whatever settles a removal
//! reads `grants` and `missing`, and only the page, and a press on it, reads
//! both kinds, through [`Inventory::shown`].

use serde_json::Value;

use super::{Grant, Inventory, Missing, read_rows};

/// What the list read declares in `clientFeatures` to be given these rows.
pub(super) const FEATURE: &str = "last-read-permissions";

/// One module's rows from the last time it could be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastRead {
    pub module: String,
    /// When the service read them, in Unix milliseconds: always a time that
    /// can be shown.
    pub read_at_ms: i64,
    /// Empty when the module held no permissions then.
    pub grants: Vec<Grant>,
    /// How many of the inventory's `grants` come from modules listed before
    /// this one, which is where these rows stand among them.
    before: usize,
}

/// The `last_read` of `entry`, the list's entry for the unreachable module
/// `name`, which comes after `before` rows of other modules. A row that
/// can't be read is left out with a line in `unreadable`, as in the ordinary
/// list. None when the entry has none, when it can't be read as a whole, or
/// when none of its rows could be: the module then reads as one with no
/// earlier rows, never as one that had no permissions.
pub(super) fn read(
    entry: &Value,
    name: &str,
    before: usize,
    unreadable: &mut Vec<String>,
) -> Option<LastRead> {
    let value = entry.get("last_read")?;
    let read_at_ms = value
        .get("read_at_ms")
        .and_then(Value::as_i64)
        .filter(|at| *at > 0 && crate::clock::Zone::Utc.at(*at).is_some());
    let rows = value.get("grants").and_then(Value::as_array);
    let (Some(read_at_ms), Some(rows), false) = (read_at_ms, rows, name.trim().is_empty()) else {
        unreadable.push(format!(
            "{name}: skipped its last read, which can’t be read"
        ));
        return None;
    };
    let grants = read_rows(name, rows, unreadable);
    if grants.is_empty() && !rows.is_empty() {
        return None;
    }
    Some(LastRead {
        module: name.into(),
        read_at_ms,
        grants,
        before,
    })
}

impl Inventory {
    /// An incomplete directory says nothing of unnamed modules. Carry their
    /// rows as last-read rows, never as evidence from this reply.
    pub(super) fn keep_omitted_from(&mut self, held: &Self, read_at_ms: i64) {
        let before = self.grants.len();
        let mut keep = |mut last: LastRead| {
            if self.named_modules.contains(&last.module) || last.grants.is_empty() {
                return;
            }
            self.missing.push(Missing {
                module: last.module.clone(),
                status: "unreachable".into(),
            });
            last.before = before;
            self.last_read.push(last);
        };
        let mut live: Vec<LastRead> = Vec::new();
        for grant in &held.grants {
            if self.named_modules.contains(&grant.module) {
                continue;
            }
            if let Some(last) = live.iter_mut().find(|last| last.module == grant.module) {
                last.grants.push(grant.clone());
            } else {
                live.push(LastRead {
                    module: grant.module.clone(),
                    read_at_ms,
                    grants: vec![grant.clone()],
                    before,
                });
            }
        }
        for last in live.into_iter().chain(held.last_read.iter().cloned()) {
            keep(last);
        }
    }

    /// Every row the page lists, in the list's own order: those the modules
    /// gave in this read, and those of a module that can't be reached as it was
    /// last read. For showing rows and for pressing on one, never for
    /// deciding what became of a removal, which only `grants` can say.
    pub fn shown(&self) -> impl Iterator<Item = &Grant> {
        let end = self.grants.len();
        let mut from = 0;
        let last = self.last_read.last().map_or(0, |kept| kept.before.min(end));
        self.last_read
            .iter()
            .flat_map(move |kept| {
                let given = &self.grants[from..kept.before.min(end)];
                from = kept.before.min(end);
                given.iter().chain(&kept.grants)
            })
            .chain(&self.grants[last..])
    }

    /// `module`'s rows from the last time it could be read, while it can't
    /// be and the service gives them.
    pub fn last_read_of(&self, module: &str) -> Option<&LastRead> {
        self.last_read.iter().find(|kept| kept.module == module)
    }

    /// Whether the page lists `grant` from its module's last read, not from
    /// this one.
    pub fn from_last_read(&self, grant: &Grant) -> bool {
        self.last_read_of(&grant.module)
            .is_some_and(|kept| kept.grants.contains(grant))
    }
}

#[cfg(test)]
mod recorded_tests;
#[cfg(test)]
mod tests;
