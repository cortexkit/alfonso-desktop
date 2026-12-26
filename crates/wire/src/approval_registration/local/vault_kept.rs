//! Which key is this computer's own, where the Credential Vault can keep one.
//!
//! A computer without a key store of its own (Windows without Windows Hello,
//! Linux without a keyring) has its approval key made and kept by the vault.
//! Everywhere else the system's store keeps it and the vault is never asked,
//! with one exception: when Connected Devices names a key here that the store
//! doesn't hold, the vault is asked once whether that key is its own. A
//! person who set up Windows Hello after the vault made a key goes on using
//! that key until they turn approvals off. A named key that neither of them
//! has is gone, and Set up again puts a new one in its place.
//!
//! A key counts as this computer's only while two answers agree: the last
//! status read here names it, and the vault says that it holds the same one.

use super::*;
use crate::wire::paired_approval::vault_kept::{self as calls, KeyRefusal, KeyState};

/// Whether this app has the vault sign answers. While it doesn't, a request
/// on a computer whose key the vault keeps offers no Allow and says where to
/// answer instead. Read it only through [`vault_key_signs`].
const VAULT_KEY_SIGNS: bool = true;

pub fn vault_key_signs() -> bool {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(on) = SWITCHED.get() {
        return on;
    }
    VAULT_KEY_SIGNS
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// What a test set on this thread in place of [`VAULT_KEY_SIGNS`].
    static SWITCHED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Turns [`vault_key_signs`] on or off on this thread until [`Switched`] is
/// dropped.
#[cfg(any(test, feature = "test-support"))]
pub fn switch_signing(on: bool) -> Switched {
    Switched(SWITCHED.replace(Some(on)))
}

/// Puts the switch back, even when a failed check unwinds past it.
#[cfg(any(test, feature = "test-support"))]
pub struct Switched(Option<bool>);

#[cfg(any(test, feature = "test-support"))]
impl Drop for Switched {
    fn drop(&mut self) {
        SWITCHED.set(self.0);
    }
}

/// What the vault said over the current connection about the key it keeps.
#[derive(Default)]
pub(super) struct Kept {
    held: Held,
    read: Option<Ticket>,
    /// The registration the vault was last asked about because the store
    /// doesn't hold its key: each is asked about once.
    asked: Option<LocalRegistration>,
    /// Connected Devices couldn't be asked to register a new key. It stands
    /// until the person checks again.
    unavailable: bool,
}

#[derive(Clone, Default, PartialEq, Eq)]
enum Held {
    #[default]
    Unread,
    Nothing,
    Key(ApprovalKey),
    /// The vault or the service here doesn't answer this app.
    NotServed,
    Failed,
}

/// How far a Set up again has come. Where the vault makes the new key, it
/// removes the registration of the other one first, as the vault's own
/// registration never replaces one. A key of the store replaces it in one
/// step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReplaceStep {
    /// Reading whether the key to remove is still the registered one.
    Looking,
    Removing,
    /// Reading whether it is gone.
    Checking,
    /// Reading whether the key that one of the store is to replace is still
    /// the registered one.
    Before,
}

impl Kept {
    /// A status read or a write changed what is known to be registered.
    /// Whatever the vault said before was about something else, unless it
    /// already named the key that is registered now.
    pub(super) fn follow(&mut self, seen: &Seen) {
        let same = match (seen, &self.held) {
            (Seen::Status(LocalStatus::Registered(registration)), Held::Key(key)) => {
                hex::encode(key.fingerprint()) == registration.fingerprint
            }
            (Seen::Failed { .. }, _) => true,
            _ => false,
        };
        if !same {
            self.held = Held::Unread;
            self.read = None;
            self.asked = None;
        }
        self.unavailable = false;
    }

    /// A question the vault couldn't answer may be asked again.
    pub(super) fn retry(&mut self) {
        if self.held == Held::Failed {
            self.held = Held::Unread;
            self.asked = None;
        }
    }

    /// The person checks again: with no store here (`no_store`) the vault is
    /// asked afresh, unless it already named the key in use.
    pub(super) fn check_again(&mut self, no_store: bool) {
        self.unavailable = false;
        self.retry();
        if no_store && !matches!(self.held, Held::Key(_)) {
            self.held = Held::Unread;
        }
    }
}

fn registered(seen: &Seen) -> Option<&LocalRegistration> {
    match seen {
        Seen::Status(LocalStatus::Registered(registration))
        | Seen::Failed {
            own: Some(registration),
        } => Some(registration),
        _ => None,
    }
}

impl Rules {
    /// Whether this computer has no key store of its own, so that only the
    /// vault can keep its approval key.
    pub fn no_key_store(&self) -> bool {
        self.keys.approval == Slot::Blocked(KeyFailure::NoStore)
    }

    /// Whether the vault keeps this computer's own approval key, or would
    /// make it: there is no store here, or the registered key is the vault's.
    pub fn vault_keeps_key(&self) -> bool {
        self.no_key_store() || self.kept_key().is_some()
    }

    /// Whether this computer's own permission and secret requests can only
    /// be answered elsewhere, because its key is the vault's and this app
    /// doesn't have it sign ([`vault_key_signs`]).
    pub fn answered_elsewhere(&self) -> bool {
        !vault_key_signs()
            && self.vault_keeps_key()
            && self.local_state() != Some(LocalState::NotServed)
    }

    /// Whether Connected Devices couldn't be asked to register a new key at
    /// the last set-up. Only the person's own Check again goes on from there.
    pub fn local_setup_unavailable(&self) -> bool {
        self.local.kept.unavailable
    }

    /// The vault's key, while it is the one registered here.
    pub(in crate::approval_registration) fn kept_key(&self) -> Option<&ApprovalKey> {
        let Held::Key(key) = &self.local.kept.held else {
            return None;
        };
        let registration = registered(&self.local.seen)?;
        (hex::encode(key.fingerprint()) == registration.fingerprint).then_some(key)
    }

    pub(super) fn kept_registration(&self) -> Option<LocalRegistration> {
        self.kept_key()?;
        registered(&self.local.seen).cloned()
    }

    /// What a status answer means on a computer without a store.
    pub(super) fn kept_state(&self, status: &LocalStatus) -> LocalState {
        let kept = &self.local.kept;
        match (&kept.held, status) {
            _ if kept.unavailable => LocalState::CheckFailed,
            (Held::Unread, _) => LocalState::Reading,
            (Held::Failed, _) => LocalState::CheckFailed,
            (Held::NotServed, _) => LocalState::NotServed,
            (Held::Nothing | Held::Key(_), LocalStatus::Absent { .. }) => LocalState::Off,
            _ if self.kept_key().is_some() => LocalState::On,
            _ => LocalState::DifferentKey,
        }
    }

    /// A key registered here that the store was looked at and doesn't hold.
    /// A store that is locked or failed says nothing about it.
    fn unknown_registration(&self) -> Option<&LocalRegistration> {
        let Seen::Status(LocalStatus::Registered(registration)) = &self.local.seen else {
            return None;
        };
        let known = match &self.keys.approval {
            Slot::Found(key) => hex::encode(key.fingerprint()) == registration.fingerprint,
            Slot::HalfMade(Some(public)) => hex::encode(public) == registration.fingerprint,
            Slot::Missing | Slot::HalfMade(None) => false,
            Slot::Blocked(_) => true,
        };
        (self.keys_seen && !known).then_some(registration)
    }

    /// What a registered key that the store was looked at and doesn't hold
    /// means: nothing yet, until the vault has said whether the key is its
    /// own. None for any other registration, and beside a half-made key.
    pub(super) fn unknown_state(&self) -> Option<LocalState> {
        self.unknown_registration()?;
        let state = match &self.keys.approval {
            Slot::Missing => LocalState::KeyGone,
            Slot::Found(_) => LocalState::DifferentKey,
            Slot::HalfMade(_) | Slot::Blocked(_) => return None,
        };
        Some(match self.local.kept.held {
            Held::Unread => LocalState::Reading,
            Held::Failed => LocalState::CheckFailed,
            // A vault that keeps no key for this app keeps not this one either.
            Held::Nothing | Held::Key(_) | Held::NotServed => state,
        })
    }

    /// Whether the last read says that the key `over`, or else none, is
    /// registered here.
    pub(super) fn registered_as(&self, over: Option<&str>) -> bool {
        match (&self.local.seen, over) {
            (Seen::Status(LocalStatus::Registered(registration)), Some(over)) => {
                registration.fingerprint == over
            }
            (seen, _) => seen.absent(),
        }
    }

    /// Whether the vault has to be asked now which key it holds.
    pub fn vault_question_due(&self) -> bool {
        let local = &self.local;
        if local.work.is_some()
            || local.kept.read.is_some()
            || !matches!(local.seen, Seen::Status(_))
        {
            return false;
        }
        if self.no_key_store() {
            return local.kept.held == Held::Unread;
        }
        self.unknown_registration()
            .is_some_and(|registration| local.kept.asked.as_ref() != Some(registration))
    }

    /// Whether the vault's word on the registered key is still to come.
    pub(super) fn vault_question_open(&self) -> bool {
        self.local.kept.read.is_some() || self.vault_question_due()
    }

    /// The one read of the vault that is due, if any. A computer whose own
    /// store holds the registered key, or that has a store and no key
    /// registered, never gets one.
    pub fn read_vault_key(&mut self) -> Option<LocalAction> {
        if !self.vault_question_due() {
            return None;
        }
        let target = self.local.target.clone()?;
        let asked = self.unknown_registration().cloned();
        let ticket = self.ticket(&target.computer, Some(target.epoch));
        let kept = &mut self.local.kept;
        kept.asked = asked;
        kept.read = Some(ticket.clone());
        Some(LocalAction::VaultStatus(ticket, calls::key_status()))
    }

    /// The vault said which key it holds. Only the read that is out counts.
    pub fn vault_key_finished(&mut self, ticket: &Ticket, answer: Result<KeyState, KeyRefusal>) {
        if self.local.kept.read.as_ref() != Some(ticket) {
            return;
        }
        self.local.kept.read = None;
        let held = match answer {
            Ok(KeyState::Held(key)) => vault_key(&key).map_or(Held::Failed, Held::Key),
            Ok(KeyState::None) => Held::Nothing,
            Err(KeyRefusal::NotServed) => Held::NotServed,
            Err(_) => Held::Failed,
        };
        if self.local.kept.held != held {
            self.local.kept.held = held;
            self.local.version += 1;
            self.local.grant_changed();
        }
        // After a make whose answer was lost, only this read says which key
        // the set-up made.
        let made = self.kept_key().cloned();
        if let Some(run) = &mut self.local.run
            && run.kept
            && run.read
            && run.key.is_none()
        {
            run.key = made;
        }
    }

    /// The person checks again: what the vault couldn't or wouldn't say is
    /// asked once more. A key it named stays, and with a store of its own this
    /// computer asks nothing new.
    pub fn check_vault_again(&mut self) {
        let no_store = self.no_key_store();
        self.local.kept.check_again(no_store);
        self.local.version += 1;
    }

    /// The vault had no key when it was asked to sign with it, or doesn't
    /// answer this app any more. What it said before no longer counts, and it
    /// is asked again. The caller reads the registration afresh too, because
    /// the key may have gone from both.
    pub fn vault_key_gone(&mut self) {
        let kept = &mut self.local.kept;
        kept.held = Held::Unread;
        kept.read = None;
        kept.asked = None;
        self.local.version += 1;
        self.local.grant_changed();
    }

    pub(super) fn prepare_kept_setup(&self) -> Option<PreparedLocal> {
        let kept = &self.local.kept;
        let ready = matches!(kept.held, Held::Nothing | Held::Key(_)) && !kept.unavailable;
        if !ready || !self.local_idle() || !self.local.seen.absent() || self.deleting() {
            return None;
        }
        self.prepared_local(LocalPress::KeptSetUp)
    }

    pub(super) fn prepare_kept_turn_off(&self) -> Option<PreparedLocal> {
        let registration = self.kept_registration()?;
        self.prepared_local(LocalPress::KeptTurnOff(registration.fingerprint))
    }

    /// Set up again, where a fresh read names a key that neither this
    /// computer's store nor its vault has, such as one from a keyring that is
    /// gone. A store that is locked or can't be read may still have it, so
    /// nothing is offered there. The press names the key it replaces. Pure:
    /// it sends and reserves nothing.
    pub fn prepare_local_replace(&self) -> Option<PreparedLocal> {
        let kept = self.no_key_store();
        if !self.local_idle()
            || self.deleting()
            || !(kept || self.local.check_available)
            || !matches!(
                self.local_state(),
                Some(LocalState::DifferentKey | LocalState::KeyGone)
            )
        {
            return None;
        }
        let Seen::Status(LocalStatus::Registered(registration)) = &self.local.seen else {
            return None;
        };
        let fingerprint = registration.fingerprint.clone();
        self.prepared_local(if kept {
            LocalPress::KeptReplace(fingerprint)
        } else {
            LocalPress::Replace(fingerprint)
        })
    }

    pub(super) fn make_kept(&mut self, target: &LocalTarget) -> LocalAction {
        let ticket = self.local_write_ticket(target);
        if let Some(run) = &mut self.local.run {
            run.step = ticket.clone();
        }
        self.local.work = Some(Work::Make {
            ticket: ticket.clone(),
        });
        LocalAction::VaultCreate(ticket, calls::key_create())
    }

    pub(super) fn delete_kept(&mut self, target: &LocalTarget) -> LocalAction {
        let ticket = self.local_write_ticket(target);
        self.local.work = Some(Work::Delete {
            ticket: ticket.clone(),
        });
        LocalAction::VaultDelete(ticket, calls::key_delete())
    }

    pub(super) fn replace(
        &mut self,
        target: &LocalTarget,
        fingerprint: String,
        step: ReplaceStep,
    ) -> LocalAction {
        let ticket = self.local_write_ticket(target);
        self.local.work = Some(Work::Replace {
            ticket: ticket.clone(),
            fingerprint,
            step,
        });
        match step {
            ReplaceStep::Removing => {
                LocalAction::Remove(ticket, local_wire::local_approval_key_remove())
            }
            ReplaceStep::Looking | ReplaceStep::Checking | ReplaceStep::Before => {
                LocalAction::Look(ticket, local_wire::local_approval_key_status())
            }
        }
    }

    /// The vault answered the make. Its answer is no proof that the key is
    /// this computer's: a status read follows and decides, also after an
    /// answer that was lost. Nothing is sent again.
    pub fn vault_create_finished(
        &mut self,
        ticket: &Ticket,
        answer: Result<KeyState, KeyRefusal>,
    ) -> Option<LocalAction> {
        let Some(Work::Make { .. }) = self.local_work(ticket) else {
            return None;
        };
        self.settle_local_work();
        match answer {
            Ok(state) => {
                if let KeyState::Held(key) = state
                    && let Some(run) = &mut self.local.run
                {
                    run.key = vault_key(&key);
                }
                self.read_after_write(true)
            }
            Err(KeyRefusal::Lost) => self.read_after_write(true),
            Err(KeyRefusal::RegistrationUnavailable | KeyRefusal::Later(_)) => {
                self.local.kept.unavailable = true;
                None
            }
            Err(KeyRefusal::NotServed) => {
                self.local.kept.held = Held::NotServed;
                None
            }
            // Another key is registered. The read says so itself, and the
            // note stays only where it doesn't.
            Err(KeyRefusal::RegistrationRefused {
                fingerprint: Some(_),
            }) => {
                self.local.note = Some(LocalNote::NotConfirmed);
                let target = self.local.target.clone()?;
                Some(self.local_read(&target, true))
            }
            Err(
                KeyRefusal::RegistrationRefused { fingerprint: None }
                | KeyRefusal::Refused(_)
                | KeyRefusal::NotSent,
            ) => {
                self.local.note = Some(LocalNote::NotConfirmed);
                None
            }
        }
    }

    /// The vault answered the removal. Only the read that follows says what
    /// is registered now.
    pub fn vault_delete_finished(
        &mut self,
        ticket: &Ticket,
        answer: Result<KeyState, KeyRefusal>,
    ) -> Option<LocalAction> {
        let Some(Work::Delete { .. }) = self.local_work(ticket) else {
            return None;
        };
        self.settle_local_work();
        match answer {
            Ok(_) | Err(KeyRefusal::Lost) => self.read_after_write(false),
            Err(_) => {
                self.local.note = Some(LocalNote::TurnOffFailed);
                None
            }
        }
    }

    /// A status read inside Set up again answered. For the vault's key, the
    /// removal goes out only for the very key the press named, and the new
    /// key is made only once a read says that none is registered. A key of
    /// the store goes in the place of the very key the press named: the work
    /// on the store that follows takes the key found there now, makes one
    /// where there is none, and ends with nothing sent if it can't be read.
    pub fn local_look_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<LocalStatus, Failure<ConfirmRefusal>>,
    ) -> Option<LocalAction> {
        let Some(Work::Replace {
            fingerprint, step, ..
        }) = self.local_work(ticket)
        else {
            return None;
        };
        let (fingerprint, step) = (fingerprint.clone(), *step);
        if step == ReplaceStep::Removing {
            return None;
        }
        self.settle_local_work();
        let target = self.local.target.clone()?;
        let Ok(status) = result else {
            // After the removal nothing says any more what is registered.
            let seen = match step {
                ReplaceStep::Checking => Seen::Unconfirmed,
                _ => Seen::Failed { own: None },
            };
            self.local_observe(seen);
            return None;
        };
        self.local.read_since_write = true;
        self.local.last_read = Some(Ok(status.clone()));
        let named = match &status {
            LocalStatus::Absent { .. } => None,
            LocalStatus::Registered(registration) => Some(registration.fingerprint.clone()),
        };
        self.local_observe(Seen::Status(status));
        match named {
            None if step == ReplaceStep::Before => {
                Some(self.local_key(&target, KeyAction::MakeIfAbsent, None))
            }
            Some(named) if named == fingerprint && step == ReplaceStep::Before => {
                Some(self.local_key(&target, KeyAction::MakeIfAbsent, Some(fingerprint)))
            }
            None => Some(self.make_kept(&target)),
            Some(named) if named == fingerprint && step == ReplaceStep::Looking => {
                Some(self.replace(&target, fingerprint, ReplaceStep::Removing))
            }
            // It is still there after its removal.
            Some(named) if named == fingerprint => {
                self.local.note = Some(LocalNote::NotConfirmed);
                None
            }
            Some(_) => {
                self.local.note = Some(LocalNote::AnotherSince);
                None
            }
        }
    }

    /// The removal inside Set up again answered.
    pub(super) fn replace_removed(
        &mut self,
        fingerprint: String,
        result: Result<RemoveReply, Failure<ConfirmRefusal>>,
    ) -> Option<LocalAction> {
        self.settle_local_work();
        match result {
            Ok(_) | Err(Failure::Malformed | Failure::Refused(ConfirmRefusal::OutcomeUnknown)) => {
                let target = self.local.target.clone()?;
                self.local_observe(Seen::Unconfirmed);
                Some(self.replace(&target, fingerprint, ReplaceStep::Checking))
            }
            Err(_) => {
                self.local.note = Some(LocalNote::NotConfirmed);
                None
            }
        }
    }
}

fn vault_key(point: &[u8; 65]) -> Option<ApprovalKey> {
    ApprovalKey::from_public(ApprovalPublicKey::P256(point)).ok()
}
