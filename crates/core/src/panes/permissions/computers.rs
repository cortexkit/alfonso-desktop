//! How a shared permission names the computers it was sent to, and the
//! words for each computer's answer. A shared permission is one grant the
//! person approved for several of their computers at once; the list gives
//! each computer's machine id, the name the service knows it by, and its
//! answer to the grant or to a removal of it.
//!
//! A computer is told apart by the start of its machine id (its prefix),
//! long enough that no other computer in the same list starts the same way.
//! A sentence names a computer by its own name only when that name is
//! trustworthy and no other computer has it; otherwise it uses the whole
//! row label, prefix included, so two computers never read alike.

use std::collections::{BTreeMap, BTreeSet};

use crate::clock::Zone;
use crate::model::clock;
use crate::wire::permissions::{Computer, Inventory, RemovalWord, ScopeKind, State};

/// The fewest characters of a machine id shown, unless the id is shorter.
const SHORTEST: usize = 8;

/// The one `name_source` whose name the app trusts: the name a paired
/// computer gave itself. Every other value, including `unknown`, leaves
/// the computer unnamed.
const PAIRED: &str = "paired";

/// What a computer is called when the service gives no name the app
/// trusts.
pub const UNKNOWN_COMPUTER: &str = "Unknown computer";

/// Beside the name of the computer this app runs on, and only that one.
pub const THIS_COMPUTER: &str = "This computer";

/// Between a computer's name and its prefix in a label.
const DOT: &str = " \u{b7} ";

/// The computers of one inventory: each machine id's prefix, and which
/// names more than one machine was given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Machines {
    prefixes: BTreeMap<String, String>,
    /// Names that two or more different machines carry somewhere in the
    /// inventory, whatever their `name_source`.
    repeated: BTreeSet<String>,
}

/// The characters two machine ids share at their start.
fn common(a: &str, b: &str) -> usize {
    a.chars().zip(b.chars()).take_while(|(a, b)| a == b).count()
}

/// The first `count` characters of `id`, or all of it when shorter.
fn first(id: &str, count: usize) -> String {
    id.chars().take(count).collect()
}

impl Machines {
    /// Every computer the page lists from `inventory`, under each shared row's grant
    /// and under its removal.
    pub fn of(inventory: &Inventory) -> Self {
        let computers = inventory
            .shown()
            .filter_map(|grant| grant.shared.as_ref())
            .flat_map(|shared| {
                shared
                    .computers
                    .iter()
                    .chain(shared.removal.iter().flat_map(|r| &r.computers))
            });
        // A mail rule can name a computer with no other permission rows.
        // Include it when choosing how much of an unknown id to show.
        let mut ids = inventory
            .shown()
            .filter_map(|grant| match &grant.scope_kind {
                Some(ScopeKind::Email(Some(scope))) => Some(scope.computer.as_str()),
                _ => None,
            })
            .collect::<BTreeSet<_>>();
        let mut named: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for computer in computers {
            ids.insert(computer.machine_id.as_str());
            if let Some(name) = computer.name.as_deref() {
                named
                    .entry(name)
                    .or_default()
                    .insert(computer.machine_id.as_str());
            }
        }
        // Sorted, the id sharing the longest start with any id is one of
        // its neighbours.
        let sorted: Vec<&str> = ids.into_iter().collect();
        let prefixes = sorted
            .iter()
            .enumerate()
            .map(|(at, id)| {
                let before = at.checked_sub(1).map_or(0, |b| common(id, sorted[b]));
                let after = sorted.get(at + 1).map_or(0, |next| common(id, next));
                let length = SHORTEST.max(before.max(after) + 1);
                ((*id).to_owned(), first(id, length))
            })
            .collect();
        let repeated = named
            .into_iter()
            .filter(|(_, machines)| machines.len() > 1)
            .map(|(name, _)| name.to_owned())
            .collect();
        Self { prefixes, repeated }
    }

    /// The start of `machine`'s id that tells it apart from every other
    /// computer in the inventory: at least eight characters, or the whole
    /// id when it is shorter.
    pub fn prefix(&self, machine: &str) -> String {
        self.prefixes
            .get(machine)
            .cloned()
            .unwrap_or_else(|| first(machine, SHORTEST))
    }

    /// The computer's name as its row shows it before the prefix: its own
    /// name when the service gives one the app trusts, otherwise "Unknown
    /// computer".
    pub fn shown_name(computer: &Computer) -> &str {
        trusted(computer).unwrap_or(UNKNOWN_COMPUTER)
    }

    /// The computer's row label, "{name} · {prefix}" or "Unknown computer ·
    /// {prefix}". A name that already carries the prefix keeps it once.
    pub fn label(&self, computer: &Computer) -> String {
        let name = Self::shown_name(computer);
        let prefix = self.prefix(&computer.machine_id);
        if name.contains(&prefix) {
            name.to_owned()
        } else {
            format!("{name}{DOT}{prefix}")
        }
    }

    /// The prefix the row shows after the name, or none when the name
    /// already carries it.
    pub fn row_prefix(&self, computer: &Computer) -> Option<String> {
        let prefix = self.prefix(&computer.machine_id);
        (!Self::shown_name(computer).contains(&prefix)).then_some(prefix)
    }

    /// The computer's own name when a sentence may use it alone: trusted,
    /// and given to no other computer in the inventory.
    pub fn plain_name(&self, computer: &Computer) -> Option<String> {
        trusted(computer)
            .filter(|name| !self.repeated.contains(*name))
            .map(str::to_owned)
    }

    /// The computer as a sentence names it: its own name, or its row label
    /// when that name can't be used alone.
    pub fn name(&self, computer: &Computer) -> String {
        self.plain_name(computer)
            .unwrap_or_else(|| self.label(computer))
    }

    /// A computer known only by its machine id, such as one a removal was
    /// frozen with that the list no longer shows.
    pub fn unnamed(&self, machine: &str) -> String {
        format!("{UNKNOWN_COMPUTER}{DOT}{}", self.prefix(machine))
    }
}

/// The name the service gives when the app may trust it.
fn trusted(computer: &Computer) -> Option<&str> {
    computer
        .name
        .as_deref()
        .filter(|name| !name.is_empty() && computer.name_source.as_deref() == Some(PAIRED))
}

/// What one computer's answer to the grant reads as. An answer the app
/// doesn't know never reads as applied.
pub fn grant_word(state: &State) -> &'static str {
    match state {
        State::Applied => "Applied",
        State::Refused => "Refused",
        State::Waiting => "Waiting",
        State::Queued => "Queued",
        State::Pending | State::Unconfirmed | State::Other(_) => NO_CONFIRMATION,
        State::Unverifiable => "Can\u{2019}t verify",
        State::Superseded => "Superseded",
        State::Removed => "Removed",
    }
}

/// A computer that hasn't confirmed the grant, or whose answer couldn't be
/// read.
pub const NO_CONFIRMATION: &str = "No confirmation yet";

/// The one sentence a computer's recorded reason adds; none for a reason
/// the app doesn't know, which is never read as the computer being offline.
pub fn reason_sentence(reason: Option<&str>) -> Option<&'static str> {
    match reason? {
        "policy_denied" => Some("This computer doesn\u{2019}t allow this permission."),
        "not_paired" => Some("This computer isn\u{2019}t paired."),
        "key_unknown" => Some("This computer doesn\u{2019}t recognize the approval key."),
        "guard_unavailable" => Some("The required check isn\u{2019}t available on this computer."),
        "signer_unknown" => Some("This computer doesn\u{2019}t recognize who signed the approval."),
        _ => None,
    }
}

/// What one computer's removal reads as.
pub fn removal_word(word: RemovalWord) -> &'static str {
    match word {
        RemovalWord::Pending => REVOKE_PENDING,
        RemovalWord::Refused => "Refused",
        RemovalWord::Removed => "Removed",
    }
}

/// A removal not yet confirmed.
pub const REVOKE_PENDING: &str = "Revoke pending";

/// The line under a computer's answer naming when it gave it, as the
/// computer reports it, in this computer's time zone. None for a time that
/// is missing, not after 1970, or can't be shown.
pub fn answered_line(ms: Option<i64>, zone: Zone) -> Option<String> {
    let at = ms.filter(|ms| *ms > 0)?;
    let time = clock(at, zone);
    (!time.is_empty()).then(|| format!("Answered at {time}"))
}

#[cfg(test)]
mod tests;
