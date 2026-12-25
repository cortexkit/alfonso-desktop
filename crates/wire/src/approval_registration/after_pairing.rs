//! Set-up for a computer that was paired from this app a moment ago, on the
//! person's yes to that pairing. The system's question named this app and its
//! approval key, so the confirmation goes out with the pairing's window in
//! place of a question of its own. Everything after it is set-up as after a
//! press.

use super::{
    Action, ApprovalKey, ConfirmReason, ConnectedDevices, DeviceFailure, Failure, Fingerprint,
    Record, Rules, Slot,
};

/// How set-up on a pairing's yes stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterPairing {
    /// A step of it is out.
    Working,
    /// The computer isn't connected yet. Nothing was asked, sent or used up,
    /// so the same confirmation may go again.
    NotConnected,
    /// This desktop is registered there with its current key.
    Registered,
    /// It ended any other way. Only a press goes on from here.
    Ended,
}

fn not_connected(devices: &ConnectedDevices) -> bool {
    matches!(
        devices,
        ConnectedDevices::Failed(DeviceFailure::Confirm(Failure::Refused(
            ConfirmReason::PeerUnreachable {
                retryable: Some(true)
            }
        )))
    )
}

impl Record {
    /// Whether nothing is out, waits or is unanswered here, and the computer
    /// said that it holds no key of this desktop.
    fn is_fresh(&self) -> bool {
        self.pending.is_none()
            && self.challenge.is_none()
            && self.revouch.is_none()
            && !self.waiting_for_store
            && !self.needs_status
            && !self.conflict
            && self.observed
            && (self.devices == ConnectedDevices::NotRegistered || not_connected(&self.devices))
    }
}

impl Rules {
    /// The approval key's slot once the key store was really looked at.
    pub fn seen_approval(&self) -> Option<&Slot<ApprovalKey>> {
        self.keys_seen.then_some(&self.keys.approval)
    }

    /// Whether `computer` has said what it holds for this desktop, so that
    /// set-up can start or is known to be impossible.
    pub fn knows(&self, computer: &str) -> bool {
        self.records
            .get(computer)
            .is_some_and(|record| record.observed)
    }

    /// Starts set-up for `computer` on the yes to the pairing in `window`,
    /// which named the device key and the approval key given. Nothing starts,
    /// and nothing may be sent, when either is another one now, or when the
    /// computer isn't known to hold no key of this desktop.
    ///
    /// The caller answers for the yes: it is one press, which the input gate
    /// let through with both keys named in its operation.
    pub fn start_after_pairing(
        &mut self,
        computer: &str,
        window: u64,
        device_key: &[u8; 32],
        approval: Fingerprint,
    ) -> Option<Action> {
        let named = self
            .keys
            .approval
            .found()
            .is_some_and(|key| key.fingerprint() == approval);
        // A half-made or unreadable deposit key takes a press to go on with.
        let deposit = matches!(self.keys.deposit, Slot::Found(_) | Slot::Missing);
        if !named || !deposit || self.deleting() {
            return None;
        }
        let record = self.records.get_mut(computer)?;
        if !record.is_fresh() || record.pairing.device_key != *device_key {
            return None;
        }
        record.devices = ConnectedDevices::NotRegistered;
        record.setup_failure = None;
        record.window = Some(window);
        let action = self.advance_setup(computer);
        if action.is_none()
            && let Some(record) = self.records.get_mut(computer)
        {
            record.window = None;
        }
        action
    }

    /// How that set-up stands now.
    pub fn after_pairing(&self, computer: &str) -> AfterPairing {
        let Some(record) = self.records.get(computer) else {
            return AfterPairing::Ended;
        };
        if record.pending.is_some() {
            AfterPairing::Working
        } else if self.presence_binding(computer).is_some() {
            AfterPairing::Registered
        } else if not_connected(&record.devices) {
            AfterPairing::NotConnected
        } else {
            AfterPairing::Ended
        }
    }

    /// Ends that set-up where it stands: no further step goes out, and one
    /// that is out counts as possibly applied until the computer is read.
    pub fn stop_after_pairing(&mut self, computer: &str) {
        if let Some(record) = self.records.get_mut(computer)
            && record.pending.is_some()
        {
            record.abandon();
        }
    }
}
