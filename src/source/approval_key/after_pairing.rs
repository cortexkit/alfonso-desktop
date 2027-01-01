//! Setting this computer up for a computer it was paired with a moment ago,
//! on the person's yes to that pairing: the system's question named the
//! approval key, so no press and no question of its own comes before this.
//! `source::computer_pairing::together` says when; the rules plan the
//! calls and the poll runs them as after a press.

use alfonso_core::approval_registration::{AfterPairing, ApprovalKey, Slot};
use alfonso_core::panes::computers::together::KeyAnswer;

use super::{ApprovalKeys, FIRST_PAUSE, Keys, Planned, StoreChanges, store};

impl ApprovalKeys {
    pub(in crate::source) fn companion_key_changed(&mut self, computer: &str) {
        if let Some(held) = self.computers.get_mut(computer) {
            held.wanted = true;
        }
    }

    pub(in crate::source) fn prepare_companion_key(
        &self,
        out: super::super::Out,
    ) -> impl FnOnce() -> Option<ApprovalKey> + use<> {
        let (changes, store, opener) = (
            self.changes.clone(),
            self.store.clone(),
            self.opener.clone(),
        );
        move || {
            let (approval, found, password_only) = make(&changes, &store, &opener);
            out.change(move |data| data.approval_keys.looked_at(found, password_only));
            approval
        }
    }

    /// The approval key's place in the key store as last looked at, for what
    /// a pairing can take along; none before the first look.
    pub(crate) fn approval_slot(&self) -> Option<&Slot<ApprovalKey>> {
        let _ = self.seen();
        self.registration.seen_approval()
    }

    /// Makes the approval key where the store has none, for a pairing whose
    /// "They match" allowed that. [`Self::take_made`] gives it once it is
    /// there.
    pub(crate) fn make_for_pairing(&mut self) {
        self.made_for_pairing = None;
        self.planned.push(Planned::MakeForPairing);
        self.changed();
    }

    /// The key made for a pairing, once that is over: none inside when it
    /// couldn't be made.
    pub(crate) fn take_made(&mut self) -> Option<Option<ApprovalKey>> {
        self.made_for_pairing.take()
    }

    pub(super) fn made(
        &mut self,
        (key, found, password_only): (Option<ApprovalKey>, Keys, Option<bool>),
    ) {
        self.looked = true;
        self.looked_at(found, password_only);
        self.made_for_pairing = Some(key);
    }

    /// Starts set-up for `computer` on the yes to its pairing in `window`,
    /// for the device key and the approval key that yes named. None when it
    /// started, or how it stands when nothing could go out.
    pub(crate) fn start_after_pairing(
        &mut self,
        computer: &str,
        window: u64,
        device_key: &str,
        approval: &ApprovalKey,
    ) -> Option<KeyAnswer> {
        if self.registration.after_pairing(computer) == AfterPairing::Working {
            return Some(KeyAnswer::NotYet);
        }
        if !self.registration.knows(computer) {
            // What it holds is read once there is a link to it. A read that
            // failed twice in a row says that waiting longer won't help.
            let failed = self
                .computers
                .get(computer)
                .and_then(|held| held.status_retry)
                .is_some_and(|(_, pause)| pause > FIRST_PAUSE);
            return Some(if failed {
                KeyAnswer::Ended
            } else {
                KeyAnswer::NotYet
            });
        }
        let device = hex::decode(device_key)
            .ok()
            .and_then(|key| <[u8; 32]>::try_from(key).ok());
        let Some(device) = device else {
            return Some(KeyAnswer::Ended);
        };
        let action = self.registration_changed(|rules| {
            rules.start_after_pairing(computer, window, &device, approval.fingerprint())
        });
        if action.is_none() {
            return Some(KeyAnswer::Ended);
        }
        self.plan(action);
        None
    }

    /// How that set-up stands; none while a step of it is out.
    pub(crate) fn after_pairing(&self, computer: &str) -> Option<KeyAnswer> {
        match self.registration.after_pairing(computer) {
            AfterPairing::Working => None,
            AfterPairing::NotConnected => Some(KeyAnswer::NotYet),
            AfterPairing::Registered => Some(KeyAnswer::Registered),
            AfterPairing::Ended => Some(KeyAnswer::Ended),
        }
    }

    /// Sends nothing more of that set-up. What the computer holds is then
    /// read once.
    pub(crate) fn stop_after_pairing(&mut self, computer: &str) {
        self.registration_changed(|rules| rules.stop_after_pairing(computer));
        if let Some(held) = self.computers.get_mut(computer) {
            held.wanted = true;
        }
        self.changed();
    }

    /// Runs the planned making of a key at once, as the poll does with a
    /// connection.
    #[cfg(test)]
    pub(crate) fn test_make_for_pairing(&mut self) {
        let at = self
            .planned
            .iter()
            .position(|work| matches!(work, Planned::MakeForPairing))
            .expect("a key to make");
        self.planned.remove(at);
        let made = make(&self.changes, &self.store, &self.opener);
        self.made(made);
    }
}

/// Makes the approval key in a change's turn if there is none, and looks at
/// the store after it. A half-made key is left as it is: repairing one
/// deletes something, which takes a press of its own.
pub(super) fn make(
    changes: &StoreChanges,
    store: &store::Store,
    opener: &store::Opener,
) -> (Option<ApprovalKey>, Keys, Option<bool>) {
    let _turn = changes.take();
    let made = store::make_grant_approval(store, opener)
        .ok()
        .map(|(key, _)| key);
    let (found, password_only) = store::look(store, opener);
    let made = made.filter(|key| found.approval.found() == Some(key));
    (made, found, password_only)
}
