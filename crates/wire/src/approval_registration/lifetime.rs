//! How long this app's shared approval and deposit keys live. They are
//! deleted only after every computer they were registered with let them go,
//! and a half-made key is deleted and made again only while nothing else
//! may rely on it. Either deletion checks again, as its store work begins,
//! that nothing has come to rely on the keys since it was planned and that
//! the rules still see the slot exactly as they did; otherwise it deletes
//! nothing. While the keys are being deleted no set-up starts, and the look
//! at the store afterwards decides what the next one works from.

use super::*;

/// The deletion of both keys, planned by [`Rules::queue_cleanup`]. Only the
/// rules that planned it can begin or settle it.
#[derive(Clone, PartialEq, Eq)]
pub struct Cleanup(Ticket);

pub(super) enum Deletion {
    /// Planned, for the keys the rules saw then. Set-up may still start
    /// meanwhile; the deletion then finds the keys in use as it begins.
    Queued(Ticket, Keys),
    /// The store work is out: no set-up starts until it reports what the
    /// store holds afterwards.
    Running(Ticket),
}

impl Record {
    /// Whether this computer may rely on this desktop's keys: it may hold
    /// them, has something out or a read unanswered, waits for a typed
    /// confirmation of them, or hasn't said afresh that it holds none.
    pub(super) fn relies_on_keys(&self) -> bool {
        self.may_hold_key() || self.challenge.is_some() || self.reading || !self.holds_none
    }
}

impl Rules {
    /// After a Turn off settled, plan the deletion of both keys, only if
    /// nothing is known to use them any more: every computer in `paired`
    /// (every computer paired now) has a record, every record's computer
    /// said afresh that it holds none, with nothing out, unanswered or
    /// waiting there, and this computer's own Connected Devices said, over
    /// the connection current now, that it holds no registration, with
    /// nothing out there either. A status not read, read and failed, or read
    /// only before the link or device key changed, counts as in use. Nothing
    /// is planned while a deletion is planned or under way, or when the
    /// slots can't be read or hold nothing.
    pub fn queue_cleanup<'a>(
        &mut self,
        paired: impl IntoIterator<Item = &'a str>,
    ) -> Option<Cleanup> {
        if self.deletion.is_some() || !deletable(&self.keys) || self.keys_in_use(paired) {
            return None;
        }
        let ticket = self.ticket("", None);
        self.deletion = Some(Deletion::Queued(ticket.clone(), self.keys.clone()));
        Some(Cleanup(ticket))
    }

    /// The deletion's store work is about to begin. It goes ahead only if
    /// nothing has come to use the keys since it was planned, by the same
    /// count as then over `paired` now, and the rules still see exactly the
    /// keys it was planned for; otherwise it ends here with nothing deleted.
    /// Returns the keys the store must still hold, exactly, for the work to
    /// delete them.
    pub fn begin_cleanup<'a>(
        &mut self,
        cleanup: &Cleanup,
        paired: impl IntoIterator<Item = &'a str>,
    ) -> Option<Keys> {
        let Some(Deletion::Queued(ticket, keys)) = &self.deletion else {
            return None;
        };
        if *ticket != cleanup.0 {
            return None;
        }
        let keys = keys.clone();
        if keys != self.keys || self.keys_in_use(paired) {
            self.deletion = None;
            return None;
        }
        self.deletion = Some(Deletion::Running(cleanup.0.clone()));
        Some(keys)
    }

    /// The deletion's store work ended, deleting or not; `keys` is what a
    /// look at the store found afterwards. Set-up starts again from that
    /// look, so a press drawn on the deleted keys is stale.
    pub fn cleanup_finished(&mut self, cleanup: &Cleanup, keys: Keys) {
        if !matches!(&self.deletion, Some(Deletion::Running(ticket)) if *ticket == cleanup.0) {
            return;
        }
        self.observe_keys(keys);
        self.deletion = None;
    }

    /// A paired computer's key work is about to begin: ask once the work
    /// holds the key store. A repair deletes what is left of a half-made key
    /// before making it again, so it goes ahead only while the rules still
    /// see that slot exactly as when the press planned it, every computer in
    /// `paired` (every computer paired now) has a record, and nothing but
    /// this computer's own set-up may rely on the key
    /// ([`Self::repair_is_safe`]); otherwise the set-up ends here with
    /// nothing deleted or made. True when the work may go ahead.
    pub fn begin_key<'a>(
        &mut self,
        ticket: &Ticket,
        paired: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        let Some(Flight::Key(kind, action, _)) = self.flight(ticket) else {
            return false;
        };
        let (kind, action) = (*kind, *action);
        let KeyAction::RepairHalfMade(public) = action else {
            return true;
        };
        let unchanged = match kind {
            KeyKind::Approval => self.keys.approval == Slot::HalfMade(public),
            KeyKind::Deposit => self.keys.deposit == Slot::HalfMade(public),
        };
        let computer = ticket.computer();
        let unrecorded = self.unrecorded(paired);
        let failure = self.slot_failure(computer);
        if unchanged && !unrecorded && failure.is_none() {
            return true;
        }
        self.take_flight(ticket);
        let record = self.records.get_mut(computer).expect("a flight's record");
        record.version += 1;
        // A half-made key something else may rely on can't be used for
        // set-up; a slot that changed since starts the row afresh from it.
        record.setup_failure = failure.or((unchanged && unrecorded).then_some(KeyFailure::Backend));
        false
    }

    /// Whether the keys are being deleted now, so no set-up may start.
    pub fn deleting(&self) -> bool {
        matches!(self.deletion, Some(Deletion::Running(_)))
    }

    /// Whether a half-made key may be deleted and made again for `computer`'s
    /// set-up: this computer's own Connected Devices is known to hold no
    /// registration of it, no other paired computer may rely on it, and the
    /// keys aren't being deleted.
    pub(super) fn repair_is_safe(&self, computer: &str) -> bool {
        self.local_gone()
            && !self.deleting()
            && self
                .records
                .iter()
                .all(|(other, record)| other == computer || !record.relies_on_keys())
    }

    /// Whether a computer in `paired` has no record here, so nothing is known
    /// of what it holds.
    pub(super) fn unrecorded<'a>(&self, paired: impl IntoIterator<Item = &'a str>) -> bool {
        paired
            .into_iter()
            .any(|computer| !self.records.contains_key(computer))
    }

    fn keys_in_use<'a>(&self, paired: impl IntoIterator<Item = &'a str>) -> bool {
        self.unrecorded(paired)
            || self.records.values().any(Record::relies_on_keys)
            || !self.local_gone()
    }
}

/// Whether there is anything to delete, and the slots were read: a slot
/// that couldn't be read isn't known to hold what a deletion would remove.
fn deletable(keys: &Keys) -> bool {
    let readable =
        !matches!(keys.approval, Slot::Blocked(_)) && !matches!(keys.deposit, Slot::Blocked(_));
    readable && (keys.approval != Slot::Missing || keys.deposit != Slot::Missing)
}
