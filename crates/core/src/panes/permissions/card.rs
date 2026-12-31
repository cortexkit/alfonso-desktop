//! What a shared permission's card shows: the summary its disclosure reads
//! while folded, a line for each computer when unfolded, the notes under
//! them, and which removal scopes Revoke… offers. A shared permission is
//! one grant the person approved for several of their computers at once.
//! Every part comes from one projection of the row and the app's record of
//! its removals ([`Removals`]), so the summary, the rows, the keyboard and
//! a screen reader never disagree.

use std::collections::BTreeSet;

use crate::wire::permissions::{
    Computer, Effect, Grant, Identity, Inventory, ListSource, Permissions, Progress, RemovalScope,
    RemovalWord, Removing, Shared, State,
};

use super::computers::{
    Machines, NO_CONFIRMATION, REVOKE_PENDING, THIS_COMPUTER, grant_word, reason_sentence,
    removal_word,
};
use super::retention::{NOT_CONFIRMED, Removals, machines, same_record};

/// What a shared row says when it can't be read completely, or lacks both
/// what it is for and what it covers, in place of anything to act on.
pub const INCOMPLETE: &str = "This permission couldn\u{2019}t be read completely.";

/// What the disclosure of a "no" on every computer reads while the list
/// gives none of them.
pub const COMPUTERS_UNKNOWN: &str = "Its computers aren\u{2019}t known right now";

/// The card's note while the service couldn't read the other computers'
/// answers.
pub const STATUS_UNAVAILABLE: &str = "Not all computers\u{2019} results could be checked.";

/// What the card's message says, above its computers, once a removal on
/// every computer ended as failed: its summary names the one computer the
/// removal is confirmed on, and this sentence says what is left to do.
pub const FAILED_ELSEWHERE: &str = "Its removal elsewhere couldn\u{2019}t be confirmed. Remove it \
     on any computer below where it\u{2019}s still active.";

/// A computer's answer when the grant's lifetime ran out there.
const EXPIRED: &str = "Expired";

/// A shared row, as its card shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SharedRow {
    /// The row couldn't be read completely: it shows [`INCOMPLETE`], with
    /// no disclosure and no Revoke….
    Flagged,
    Card(Box<Card>),
}

/// A shared row that was read completely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    /// What names the row across reads: its disclosure, focus, controls and
    /// keys follow this, never its place in the list.
    pub identity: Identity,
    /// What the disclosure reads, folded or not.
    pub summary: String,
    /// How many of its computers have the permission, and how many there
    /// are, while `summary` counts them because some don't have it yet.
    pub confirmed: Option<(usize, usize)>,
    /// Once removal is underway or complete, the grant date describes
    /// history. Its original lifetime no longer describes current access.
    pub(super) historical: bool,
    /// [`STATUS_UNAVAILABLE`] while the other computers' answers couldn't
    /// be read; shown under the summary, folded or not.
    pub note: Option<&'static str>,
    /// One line per computer the grant was sent to, in the order listed.
    pub computers: Vec<ComputerLine>,
    /// The sentences under the computers while unfolded.
    pub notes: Vec<String>,
    /// Neither what the permission is for nor what it covers could be
    /// read: the row shows [`INCOMPLETE`] and offers no review.
    pub incomplete: bool,
    /// The removal scopes Revoke… offers; none when it is not offered.
    pub scopes: Option<Scopes>,
    /// The sentence about the last send for this row, or [`FAILED_ELSEWHERE`]
    /// once a removal everywhere ended as failed. While `scopes` is none it
    /// stands where Revoke… would be, otherwise beside it.
    pub message: Option<&'static str>,
    /// The computers show before any press unfolds them: a removal
    /// everywhere ended as failed, so the computers where the grant may
    /// still be active are in sight from the start. A press still folds
    /// them.
    pub starts_unfolded: bool,
}

/// How a screen reader hears whether a row's computers are unfolded.
pub(super) fn fold(expanded: bool) -> &'static str {
    if expanded { "expanded" } else { "collapsed" }
}

/// One computer under an unfolded card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerLine {
    pub machine_id: String,
    /// What it is called on every page, or "Unknown computer" and the start
    /// of its id.
    pub name: String,
    /// [`THIS_COMPUTER`] on the computer this app runs on, and only there.
    pub this_computer: Option<&'static str>,
    /// Its answer to the grant, or to the removal once one is asked for.
    pub word: &'static str,
    /// The one sentence its recorded reason adds to its answer to the
    /// grant.
    pub reason: Option<String>,
    /// When it gave the answer shown, as it reports it, in Unix
    /// milliseconds; none when it reports no time.
    pub answered_at: Option<i64>,
}

/// The removal scopes a review may offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scopes {
    /// The computer this app runs on may be chosen alone.
    pub this_computer: bool,
    /// The serving Approvals and the row both allow removing it everywhere.
    pub all_computers: bool,
}

impl Scopes {
    /// Whether `scope` may be reviewed and sent.
    pub fn allows(self, scope: RemovalScope) -> bool {
        match scope {
            RemovalScope::AllComputers => self.all_computers,
            RemovalScope::ThisComputer => self.this_computer,
        }
    }
}

/// What the row and the record set together say about one row's removals.
struct Facts {
    /// A removal is held that nothing has confirmed.
    unresolved: bool,
    /// The removal everywhere, folded across reads, with the computers it
    /// is for.
    everywhere: Option<(Progress, BTreeSet<String>)>,
    /// The computers of a completed removal everywhere.
    complete: Option<BTreeSet<String>>,
    /// The computer a local removal is proven on.
    local_removed: Option<String>,
    /// The computers of a local removal not yet proven.
    local_pending: BTreeSet<String>,
    /// A local removal is held or listed, proven or not.
    any_local: bool,
    /// An unresolved removal everywhere, or the legacy marker, shows in
    /// the row itself.
    row_blocks: bool,
    /// A removal everywhere ended as failed, as this row or an earlier read
    /// reported it, and no read named a record for this identity.
    failed: bool,
}

fn facts(grant: &Grant, identity: &Identity, removals: &Removals) -> Facts {
    let removing = grant.removing().unwrap_or(Removing::None);
    let everywhere = match removing {
        Removing::AllComputers(removal) => removals
            .everywhere_of(identity, removal.record.as_ref())
            .map(|(progress, frozen)| (progress.clone(), frozen.clone()))
            .or_else(|| {
                // Nothing held yet: this read alone, for every computer the
                // grant was sent to.
                let frozen = machines(grant);
                let mut progress = Progress::default();
                let _ = progress.fold(removal, &frozen);
                Some((progress, frozen))
            }),
        _ => removals
            .everywhere_of(identity, None)
            .map(|(progress, frozen)| (progress.clone(), frozen.clone())),
    };
    let complete = removals
        .completed(identity)
        // The completed removal stands for the row unless the row shows a
        // removal under another record, which is a removal of its own.
        .filter(|_| match removing {
            Removing::AllComputers(removal) => {
                same_record(removals.completed_record(identity), removal.record.as_ref())
            }
            _ => true,
        })
        .cloned()
        .or_else(|| {
            everywhere
                .as_ref()
                .filter(|(progress, _)| progress.complete())
                .map(|(_, frozen)| frozen.clone())
        });
    // The record set decides a local removal it holds; the row alone only
    // when the app holds none.
    let (local_removed, local_pending, unresolved_local) = match removals.local_of(identity) {
        Some((true, frozen)) => (single(frozen), BTreeSet::new(), false),
        Some((false, frozen)) => (None, frozen.clone(), true),
        None => match removing {
            Removing::ThisComputer(Some(local)) => (Some(local.to_owned()), BTreeSet::new(), false),
            Removing::ThisComputer(None) => (None, BTreeSet::new(), true),
            _ => (None, BTreeSet::new(), false),
        },
    };
    let row_blocks = match removing {
        Removing::Unscoped => true,
        Removing::AllComputers(_) => complete.is_none(),
        _ => false,
    };
    // A record read for this identity, before the failure or after it,
    // names a real removal, which wins over the failure.
    let recorded = complete.is_some()
        || everywhere
            .as_ref()
            .is_some_and(|(progress, _)| progress.record().is_some());
    let failed = !recorded && (matches!(removing, Removing::Failed) || removals.failed(identity));
    Facts {
        unresolved: removals.unresolved(identity) || row_blocks || unresolved_local,
        any_local: removals.local_of(identity).is_some()
            || matches!(removing, Removing::ThisComputer(_)),
        everywhere,
        complete,
        local_removed,
        local_pending,
        row_blocks,
        failed,
    }
}

/// The one machine of a set of one.
fn single(frozen: &BTreeSet<String>) -> Option<String> {
    let mut machines = frozen.iter();
    let first = machines.next()?;
    machines.next().is_none().then(|| first.clone())
}

/// A computer's answer to the grant as shown, with the time it reports and
/// the sentence its reason adds. While the other computers' answers
/// couldn't be read, only an explicit answer that this computer applied it
/// stands.
fn grant_answer(
    shared: &Shared,
    computer: &Computer,
    machines: &Machines,
) -> (&'static str, Option<i64>, Option<String>) {
    if shared.status_unavailable && !(computer.this_computer && computer.state == State::Applied) {
        return (NO_CONFIRMATION, None, None);
    }
    (
        grant_word(&computer.state),
        computer.result_at_ms,
        answer_reason(computer, machines),
    )
}

/// The reason under a computer's answer. On another computer's row the
/// sentence names that computer, because "this computer" is always the one the
/// person sits at.
fn answer_reason(computer: &Computer, machines: &Machines) -> Option<String> {
    let reason = computer.reason.as_deref();
    if computer.this_computer {
        return reason_sentence(reason).map(str::to_owned);
    }
    let name = machines.called(computer).unwrap_or("That computer");
    Some(match reason? {
        "policy_denied" => format!("{name} doesn\u{2019}t allow this permission."),
        "not_paired" => format!("{name} isn\u{2019}t paired with this computer."),
        // It hasn't announced the key its answers are checked with.
        "key_unknown" => format!("{name}\u{2019}s answers can\u{2019}t be checked here yet."),
        "guard_unavailable" => format!("{name} can\u{2019}t run the required check."),
        "signer_unknown" => format!("{name} doesn\u{2019}t recognize who signed the approval."),
        _ => return None,
    })
}

/// A computer's answer to the grant once a removal everywhere ended as
/// failed: as [`grant_answer`] reads it, and a grant whose lifetime ran out
/// there as expired.
fn standing_answer(
    shared: &Shared,
    computer: &Computer,
    machines: &Machines,
) -> (&'static str, Option<i64>, Option<String>) {
    match &computer.state {
        State::Other(word) if word == "expired" && !shared.status_unavailable => (
            EXPIRED,
            computer.result_at_ms,
            answer_reason(computer, machines),
        ),
        _ => grant_answer(shared, computer, machines),
    }
}

/// What a computer's line says, and whether it waits on a removal.
fn line(
    shared: &Shared,
    computer: &Computer,
    facts: &Facts,
    machines: &Machines,
) -> (ComputerLine, bool) {
    let machine = computer.machine_id.as_str();
    let removed_here = facts.local_removed.as_deref() == Some(machine);
    let completed = facts
        .complete
        .as_ref()
        .is_some_and(|confirmed| confirmed.contains(machine));
    let (word, answered_at, reason) = match &facts.everywhere {
        // Confirmed by a completed removal everywhere, even once the row
        // returns without it. Its time shows only while the removal's own
        // answers are held: never the grant's.
        _ if completed => {
            let at = facts
                .everywhere
                .as_ref()
                .filter(|(progress, _)| {
                    progress.complete() && progress.word(machine) == RemovalWord::Removed
                })
                .and_then(|(progress, _)| progress.answered_at(machine));
            ("Removed", at, None)
        }
        Some((progress, frozen)) if frozen.contains(machine) => {
            match (progress.word(machine), removed_here) {
                (RemovalWord::Removed, _) => ("Removed", progress.answered_at(machine), None),
                // Proven by the kept local row, which reports no time.
                (_, true) => ("Removed", None, None),
                (word, false) => (removal_word(word), progress.answered_at(machine), None),
            }
        }
        _ if removed_here => ("Removed", None, None),
        _ if facts.local_pending.contains(machine) => (REVOKE_PENDING, None, None),
        _ => grant_answer(shared, computer, machines),
    };
    let waits = word == REVOKE_PENDING;
    (
        ComputerLine {
            machine_id: computer.machine_id.clone(),
            name: machines.label(computer),
            this_computer: computer.this_computer.then_some(THIS_COMPUTER),
            word,
            reason,
            answered_at: answered_at.filter(|at| *at > 0),
        },
        waits,
    )
}

/// How a sentence names the computer with `machine` as its id.
fn named(shared: &Shared, machines: &Machines, machine: &str) -> String {
    shared
        .computers
        .iter()
        .find(|computer| computer.machine_id == machine)
        .map_or_else(|| machines.unnamed(machine), |c| machines.label(c))
}

/// What the folded disclosure reads; the first rule that holds wins.
fn summary(shared: &Shared, facts: &Facts, lines: &[ComputerLine], machines: &Machines) -> String {
    if facts.unresolved {
        return REVOKE_PENDING.into();
    }
    if let Some(frozen) = &facts.complete {
        return match frozen.len() {
            1 => format!(
                "Removed on {}",
                named(
                    shared,
                    machines,
                    frozen.iter().next().map_or("", String::as_str)
                )
            ),
            2 => "Removed on both computers".into(),
            n => format!("Removed on all {n} computers"),
        };
    }
    if let Some(local) = &facts.local_removed {
        return format!("Removed on {}", named(shared, machines, local));
    }
    match shared.computers.as_slice() {
        [one] => machines.label(one),
        [] => COMPUTERS_UNKNOWN.into(),
        all => match confirmed(facts, lines) {
            Some((applied, n)) => format!("{applied} of {n} computers confirmed"),
            None => format!("{} computers", all.len()),
        },
    }
}

/// How many of several computers have the permission, while no removal is
/// under way or done and some don't have it yet.
fn confirmed(facts: &Facts, lines: &[ComputerLine]) -> Option<(usize, usize)> {
    let applied = lines.iter().filter(|line| line.word == "Applied").count();
    let removing = facts.unresolved || facts.complete.is_some() || facts.local_removed.is_some();
    (!removing && lines.len() > 1 && applied < lines.len()).then_some((applied, lines.len()))
}

/// Whether neither what the permission is for nor what it covers can be
/// shown.
pub(super) fn incomplete(grant: &Grant) -> bool {
    super::subject_text(grant).trim().is_empty() && grant.scope.trim().is_empty()
}

/// Which removal scopes Revoke… offers for `grant`, by one rule for
/// opening a review, drawing the row and sending: none on a row that isn't
/// shared (the ordinary single-target Revoke keeps its own rule), flagged,
/// incomplete, read before the latest read failed, or no longer listed as
/// it is; none once every computer reports the grant removed or superseded,
/// or every computer confirmed a removal everywhere; and none while a
/// removal everywhere, the legacy marker, a send or what its reply waits
/// for is unresolved. The serving Approvals and the row must both offer
/// removal everywhere; otherwise only this computer may be offered.
pub fn scopes(
    held: &Permissions,
    removals: &Removals,
    grant: &Grant,
    revoke_all: bool,
) -> Option<Scopes> {
    let inventory = held.inventory.as_ref().filter(|_| held.failed.is_none())?;
    scopes_in(inventory, removals, grant, revoke_all)
}

/// [`scopes`] over the list `inventory`, whether or not the latest read
/// failed: a row that can't be revoked just now still shows what it offers.
pub(super) fn scopes_in(
    inventory: &Inventory,
    removals: &Removals,
    grant: &Grant,
    revoke_all: bool,
) -> Option<Scopes> {
    let shared = grant.shared.as_ref()?;
    let identity = grant.identity()?;
    let listed = inventory.shown().any(|row| row == grant);
    // A "no" is lifted with a signature, never removed.
    if grant.flagged()
        || grant.effect != Effect::Allow
        || grant.revoke_pending
        || !listed
        || inventory.module_omitted(&grant.module)
        || incomplete(grant)
    {
        return None;
    }
    if shared
        .computers
        .iter()
        .all(|computer| matches!(computer.state, State::Removed | State::Superseded))
    {
        return None;
    }
    let facts = facts(grant, &identity, removals);
    if facts.failed
        || facts.complete.is_some()
        || removals.completed(&identity).is_some()
        || facts.row_blocks
        || removals.blocks(&identity)
    {
        return None;
    }
    let local = shared.local().is_some_and(|computer| {
        !matches!(
            computer.state,
            State::Refused | State::Superseded | State::Removed | State::Other(_)
        )
    });
    let all_computers = revoke_all && shared.revoke_all;
    let this_computer = local && !facts.any_local && (!all_computers || shared.computers.len() > 1);
    (this_computer || all_computers).then_some(Scopes {
        this_computer,
        all_computers,
    })
}

/// The card for a shared row; none for an ordinary one.
pub fn shared_row(
    held: &Permissions,
    removals: &Removals,
    machines: &Machines,
    grant: &Grant,
    revoke_all: bool,
) -> Option<SharedRow> {
    let shared = grant.shared.as_ref()?;
    if grant.flagged() {
        return Some(SharedRow::Flagged);
    }
    let identity = grant.identity()?;
    let facts = facts(grant, &identity, removals);
    if facts.failed {
        return Some(SharedRow::Card(Box::new(failed_card(
            held, machines, grant, shared, identity,
        ))));
    }
    let mut notes = Vec::new();
    let mut lines = Vec::new();
    for computer in &shared.computers {
        let (line, waits) = line(shared, computer, &facts, machines);
        if waits {
            notes.push(format!(
                "{} hasn\u{2019}t confirmed the removal. It may still have access.",
                machines.label(computer)
            ));
        }
        lines.push(line);
    }
    if let Some(local) = &facts.local_removed
        && facts.everywhere.is_none()
        && facts.complete.is_none()
    {
        notes.push(format!(
            "Access was removed on {} only.",
            named(shared, machines, local)
        ));
    }
    Some(SharedRow::Card(Box::new(Card {
        summary: summary(shared, &facts, &lines, machines),
        confirmed: confirmed(&facts, &lines),
        historical: facts.unresolved
            || facts.complete.is_some()
            || !shared.computers.is_empty()
                && shared.computers.iter().all(|c| {
                    matches!(c.state, State::Removed | State::Superseded)
                        || facts.local_removed.as_ref() == Some(&c.machine_id)
                }),
        note: shared.status_unavailable.then_some(STATUS_UNAVAILABLE),
        computers: lines,
        notes,
        incomplete: incomplete(grant),
        scopes: scopes(held, removals, grant, revoke_all),
        message: removals.message(&identity).or_else(|| {
            // A removal left unsettled when its module went out of reach:
            // the row is still in sight, so it says what a notice would.
            let kept = held
                .inventory
                .as_ref()
                .is_some_and(|inventory| inventory.from_last_read(grant));
            (kept && removals.unresolved(&identity)).then_some(NOT_CONFIRMED)
        }),
        starts_unfolded: false,
        identity,
    })))
}

/// The card of a removal everywhere that ended as failed. Its summary names
/// where the removal is confirmed, as the route that read the list names
/// that computer, and its message says what is left. Each computer shows
/// its own answer to the grant, never to the removal, which none confirmed;
/// the one its own service marks as this computer reads as removed, with
/// no time, as the failure gives none. Nothing is offered: no Revoke…,
/// no retry and no word of a send.
fn failed_card(
    held: &Permissions,
    machines: &Machines,
    grant: &Grant,
    shared: &Shared,
    identity: Identity,
) -> Card {
    let computers = shared
        .computers
        .iter()
        .map(|computer| {
            let (word, answered_at, reason) = if computer.this_computer {
                ("Removed", None, None)
            } else {
                standing_answer(shared, computer, machines)
            };
            ComputerLine {
                machine_id: computer.machine_id.clone(),
                name: machines.label(computer),
                this_computer: computer.this_computer.then_some(THIS_COMPUTER),
                word,
                reason,
                answered_at: answered_at.filter(|at| *at > 0),
            }
        })
        .collect();
    let source = match &held.source {
        ListSource::ThisComputer => "this computer",
        ListSource::Paired(name) => name.as_str(),
    };
    Card {
        summary: format!("Removed on {source}."),
        confirmed: None,
        historical: true,
        note: shared.status_unavailable.then_some(STATUS_UNAVAILABLE),
        computers,
        notes: Vec::new(),
        incomplete: incomplete(grant),
        scopes: None,
        message: Some(FAILED_ELSEWHERE),
        starts_unfolded: true,
        identity,
    }
}

/// Whether the card of `grant` shows its computers before any press
/// unfolds them ([`Card::starts_unfolded`]), for a key that folds them.
pub fn starts_unfolded(removals: &Removals, grant: &Grant) -> bool {
    !grant.flagged()
        && grant
            .identity()
            .is_some_and(|identity| facts(grant, &identity, removals).failed)
}

/// The computer a local removal was proven on, and the computers of the
/// removal everywhere still to confirm it, for the review.
pub(super) struct Reviewed {
    pub local_removed: Option<String>,
    pub everywhere: BTreeSet<String>,
}

/// What the review of `grant` needs from the projection.
pub(super) fn reviewed(grant: &Grant, removals: &Removals) -> Option<Reviewed> {
    let identity = grant.identity()?;
    let facts = facts(grant, &identity, removals);
    let mut everywhere = machines(grant);
    if let Some(local) = &facts.local_removed {
        everywhere.remove(local);
    }
    Some(Reviewed {
        local_removed: facts.local_removed,
        everywhere,
    })
}

#[cfg(test)]
mod tests;
