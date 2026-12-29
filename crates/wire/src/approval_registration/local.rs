//! This computer's own registration of the desktop's approval key with its
//! Connected Devices, kept beside the paired computers' records by the same
//! rules. What is known here is only what a read said over the connection
//! that is current now: nothing is saved, a registration's receipt is not a
//! read, and a new connection starts from no answer at all.

use super::{
    binding::advance_revision,
    summary::{TYPED_CONFIRMATION_CODE, summary_is_showable},
    *,
};
use crate::{
    approval_registration::evidence::LocalEvidence,
    wire::paired_approval::local::{self as local_wire, LocalRegistration, LocalStatus},
};

pub mod vault_kept;

use vault_kept::{Kept, ReplaceStep};

/// How long Connected Devices honours a typed confirmation's token.
pub(super) const CONFIRMATION_LIFETIME: Duration = Duration::from_secs(120);

/// This computer as its own Connected Devices is reached: the identifier the
/// local inventory gives it and the epoch of the connection to it. A new
/// epoch is a new connection, and nothing read over the old one carries over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalTarget {
    pub computer: String,
    pub epoch: u64,
}

/// One step of work for this computer itself, produced once for the caller
/// to run over this computer's own connection, never over a pairing. Report
/// its result with its ticket; nothing here is to be sent again. Each ticket
/// names the connection epoch the step belongs to ([`Ticket::epoch`]).
pub enum LocalAction {
    /// Make or repair this app's approval key for a local set-up. It never
    /// touches the deposit key.
    Key(Ticket, KeyAction),
    /// Read what this computer's own Connected Devices has registered.
    Status(Ticket, LocalPlan),
    /// Register this desktop's approval key there: Set up, or Confirm on a
    /// typed confirmation.
    Register(Ticket, LocalPlan),
    /// Remove that registration (Turn off). It deletes no key.
    Remove(Ticket, LocalPlan),
    /// Read the registration again within a Set up again, whose next step
    /// depends on the answer ([`Rules::local_look_finished`]).
    Look(Ticket, LocalPlan),
    /// Ask the Credential Vault which key it keeps for this computer.
    VaultStatus(Ticket, LocalPlan),
    /// Have the vault make and register the key, on a computer without a key
    /// store of its own.
    VaultCreate(Ticket, LocalPlan),
    /// Have the vault remove its key and the registration.
    VaultDelete(Ticket, LocalPlan),
}

/// What this computer's row may say about its own registration, from the
/// last read over the current connection and the key store's approval slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalState {
    /// No read has answered over the current connection yet, or a press's
    /// own read (after a write, or Check again) is out.
    Reading,
    /// A set-up press's key work or registration is out.
    SettingUp,
    /// A Turn off is out.
    TurningOff,
    /// Connected Devices asked for a typed confirmation, which waits for its
    /// Confirm or Cancel ([`Rules::local_confirmation`]).
    Confirming,
    /// A fresh read says no key is registered.
    Off,
    /// A fresh read names this desktop's own approval key.
    On,
    /// A fresh read names another key than the one this desktop holds, and
    /// the vault here doesn't keep that one either.
    DifferentKey,
    /// A fresh read names a key that this desktop's key store, once looked
    /// at, doesn't hold, and holds none in its place. The vault here doesn't
    /// keep it either.
    KeyGone,
    /// This desktop's approval key is locked, half-made, in a form it can't
    /// use or not looked for yet, so a registration can't be matched to it, or set-up
    /// can't make it without risking a key something else still relies on.
    KeyUnavailable,
    /// The key store can't check the person right now.
    CheckUnavailable,
    /// This computer has no key store, and the Credential Vault here doesn't
    /// keep a key for this app: the vault or the CortexKit service is too old.
    NotServed,
    /// The last read failed, or its answer couldn't be read.
    CheckFailed,
    /// A registration or removal went out, or may have, and no read since
    /// has said what it left.
    Unconfirmed,
}

/// A short note beneath the row after a press that ended without a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalNote {
    /// The confirmation went stale or its two minutes ran out.
    Expired,
    /// Connected Devices was busy with another change.
    Wait,
    /// A Turn off that didn't go through.
    TurnOffFailed,
    /// The person didn't confirm it on this computer, or couldn't be asked:
    /// Connected Devices' own sentence saying why.
    Unconfirmed(String),
    /// Any other set-up that ended without registering the key.
    NotConfirmed,
    /// Set up again found another key registered than the one it was pressed
    /// for, so it changed nothing.
    AnotherSince,
}

/// What the last read over the current connection said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Seen {
    #[default]
    Unread,
    Status(LocalStatus),
    /// The last read failed. `own` is a registration of this desktop's key
    /// that the read before it found, with no write since: it keeps Turn
    /// off, never readiness.
    Failed {
        own: Option<LocalRegistration>,
    },
    /// A write went out, or may have, and no read since has answered.
    Unconfirmed,
}

impl Seen {
    /// A read said that no key is registered.
    fn absent(&self) -> bool {
        matches!(self, Self::Status(LocalStatus::Absent { .. }))
    }
}

/// The one press's work that is out.
enum Work {
    /// Making or repairing the approval key. `disturbed` once a read during
    /// the work answered differently from what the press was drawn on: no key
    /// registered, or for Set up again the key with the fingerprint `over`.
    Key {
        ticket: Ticket,
        action: KeyAction,
        over: Option<String>,
        disturbed: bool,
    },
    Register {
        ticket: Ticket,
        key: ApprovalKey,
        disturbed: bool,
    },
    Remove {
        ticket: Ticket,
    },
    /// The vault makes and registers its key.
    Make {
        ticket: Ticket,
    },
    /// The vault removes its key.
    Delete {
        ticket: Ticket,
    },
    /// Set up again, for the registration of the key `fingerprint`.
    Replace {
        ticket: Ticket,
        fingerprint: String,
        step: ReplaceStep,
    },
}

impl Work {
    fn ticket(&self) -> &Ticket {
        match self {
            Self::Key { ticket, .. }
            | Self::Register { ticket, .. }
            | Self::Remove { ticket }
            | Self::Make { ticket }
            | Self::Delete { ticket }
            | Self::Replace { ticket, .. } => ticket,
        }
    }
}

/// A status read that is out. A press's own read shows as reading; a
/// background read leaves the row as it was until it answers.
struct Read {
    ticket: Ticket,
    own: bool,
    after_setup: bool,
    consumer: Option<ConnectionIdentity>,
}

/// A typed confirmation Connected Devices asked for. Its token never leaves
/// these rules except inside the one registration a Confirm sends.
struct Challenge {
    /// The registration that was answered with it.
    attempt: Ticket,
    key: ApprovalKey,
    token: ConfirmationToken,
    summary: String,
    expires: Instant,
}

/// This computer's own registration, as the rules know it.
#[derive(Default)]
pub(super) struct Local {
    target: Option<LocalTarget>,
    /// Connection-specific confirmation availability, not a feature of the
    /// key slot shared with paired computers. A new target starts unchecked.
    check_available: bool,
    seen: Seen,
    // A write makes the row unconfirmed but is not a new registration read.
    last_read: Option<Result<LocalStatus, ()>>,
    read: Option<Read>,
    work: Option<Work>,
    challenge: Option<Challenge>,
    note: Option<LocalNote>,
    /// Moves whenever anything a drawn press depends on changes: the
    /// connection, what a read said, the approval slot, work starting or
    /// ending, and a confirmation coming or going. A slot that changes and
    /// changes back still moves it.
    version: u64,
    consumer: Option<ConnectionIdentity>,
    grant_read: Option<ConnectionIdentity>,
    grant_revision: u64,
    route_revision: u64,
    /// The set-up a first Allow started, while it is still the newest press
    /// here ([`super::first_allow`]).
    pub(super) run: Option<Run>,
    /// A read has answered since the last write went out. None is out during
    /// a write, and one out before it is set aside, so that read began after
    /// the write had ended.
    read_since_write: bool,
    /// The key the vault keeps for this computer.
    kept: Kept,
}

/// How far the set-up a first Allow started has come.
#[derive(Clone)]
pub(super) struct Run {
    pub(super) id: u64,
    /// Its newest key work, registration or status read.
    pub(super) step: Ticket,
    /// The key it registers, once that is known.
    pub(super) key: Option<ApprovalKey>,
    /// The status read after its registration answered.
    pub(super) read: bool,
    /// The person was asked whether to register the key and said no.
    pub(super) declined: bool,
    /// The vault makes and keeps the key.
    pub(super) kept: bool,
}

impl Local {
    /// The set-up under way goes on with `step`.
    fn follow_run(&mut self, step: &Ticket, key: Option<&ApprovalKey>) {
        if let Some(run) = &mut self.run {
            run.step = step.clone();
            if let Some(key) = key {
                run.key = Some(key.clone());
            }
        }
    }

    fn set_grant_read(&mut self, next: Option<ConnectionIdentity>) {
        if self.grant_read != next {
            self.grant_changed();
            self.grant_read = next;
        }
    }

    fn grant_changed(&mut self) {
        advance_revision(&mut self.grant_revision);
    }
}

/// This desktop's approval key as this computer's own Connected Devices has
/// it registered, with everything a signature for this computer names or
/// rests on. Only these rules make one, from the last read over the current
/// connection. Two are equal only while nothing about the connection, the
/// read, the key or work on them changed in between, not even back again.
#[derive(Clone, PartialEq, Eq)]
pub struct LocalBinding {
    target: LocalTarget,
    consumer: Option<ConnectionIdentity>,
    version: u64,
    approval_key: ApprovalKey,
    registration: LocalRegistration,
    computer: String,
}

impl LocalBinding {
    /// This computer, and the epoch of the connection it was read over.
    pub fn target(&self) -> &LocalTarget {
        &self.target
    }

    pub fn approval_key(&self) -> &ApprovalKey {
        &self.approval_key
    }

    /// The registered key's fingerprint, as the status reply gave it.
    pub fn key_fingerprint(&self) -> &str {
        &self.registration.fingerprint
    }

    /// This computer as the status reply named it.
    pub fn computer(&self) -> &str {
        &self.computer
    }
}

/// This desktop's registered approval key as the Permissions page signs with
/// it: the store's or the Credential Vault's. Two are equal only while nothing
/// about the connection, the read, the key or work on them changed in
/// between, not even back again.
#[derive(Clone, PartialEq, Eq)]
pub struct SigningKey {
    target: LocalTarget,
    consumer: Option<ConnectionIdentity>,
    version: u64,
    approval_key: ApprovalKey,
    the_vaults: bool,
}

impl SigningKey {
    /// The epoch of this computer's connection that it was read over.
    pub fn epoch(&self) -> u64 {
        self.target.epoch
    }

    pub fn approval_key(&self) -> &ApprovalKey {
        &self.approval_key
    }

    /// Whether the Credential Vault keeps the key and has to sign with it.
    pub fn is_the_vaults(&self) -> bool {
        self.the_vaults
    }
}

/// Where the work of a set-up that a first Allow started stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RunStands {
    Out,
    /// Its typed confirmation waits for Confirm.
    Typed,
    Over,
}

#[derive(Clone, PartialEq, Eq)]
enum LocalPress {
    SetUp,
    /// Confirm on the typed confirmation that answered this registration.
    Confirm(Ticket),
    /// Turn off the registration with this fingerprint.
    TurnOff(String),
    /// Have the vault make and register its key.
    KeptSetUp,
    /// Have the vault remove its key, which has this fingerprint.
    KeptTurnOff(String),
    /// Take away the registration with this fingerprint, then have the vault
    /// make and register its key.
    KeptReplace(String),
    /// Register the store's key, made first where there is none, over the
    /// registration with this fingerprint.
    Replace(String),
}

/// A local Set up, Confirm or Turn off as it was drawn: bound to the
/// connection, the read and the approval slot it was drawn from. Prepare it
/// when the control is drawn and start it on the press; it carries no token
/// and reserves nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedLocal {
    target: LocalTarget,
    version: u64,
    approval: Slot<ApprovalKey>,
    press: LocalPress,
}

impl PreparedLocal {
    /// The key this set-up registers, when the press was drawn with one in
    /// the store. Without one it registers the key it makes.
    pub(super) fn key(&self) -> Option<&ApprovalKey> {
        self.approval.found()
    }

    /// Whether this is Set up itself, not a typed confirmation or Turn off.
    pub(super) fn sets_up(&self) -> bool {
        matches!(self.press, LocalPress::SetUp | LocalPress::KeptSetUp)
    }

    /// The fingerprint of the registered key that this press puts another in
    /// the place of; none for any other press.
    pub fn replaces(&self) -> Option<&str> {
        match &self.press {
            LocalPress::Replace(registered) | LocalPress::KeptReplace(registered) => {
                Some(registered)
            }
            _ => None,
        }
    }

    /// Whether the vault makes the key this set-up registers.
    pub fn kept_by_vault(&self) -> bool {
        self.press == LocalPress::KeptSetUp
    }

    pub fn operation(&self) -> Operation {
        let target = components([&self.target.computer, &self.target.epoch.to_string()]);
        let fingerprint = |slot: &Slot<ApprovalKey>| match slot {
            Slot::Found(key) => hex::encode(key.fingerprint()),
            // No usable key yet: set-up makes one, and is only prepared
            // where making it is safe.
            Slot::Missing | Slot::HalfMade(_) | Slot::Blocked(_) => "new key".into(),
        };
        match &self.press {
            LocalPress::SetUp | LocalPress::Confirm(_) => Operation {
                kind: "approval_key.local_setup",
                target,
                choice: fingerprint(&self.approval),
            },
            LocalPress::TurnOff(registered) => Operation {
                kind: "approval_key.local_turn_off",
                target,
                choice: registered.clone(),
            },
            LocalPress::KeptSetUp => Operation {
                kind: "approval_key.vault_setup",
                target,
                choice: "new key".into(),
            },
            LocalPress::KeptTurnOff(registered) => Operation {
                kind: "approval_key.vault_turn_off",
                target,
                choice: registered.clone(),
            },
            LocalPress::KeptReplace(registered) => Operation {
                kind: "approval_key.vault_replace",
                target,
                choice: registered.clone(),
            },
            LocalPress::Replace(registered) => Operation {
                kind: "approval_key.local_replace",
                target,
                choice: components([registered.as_str(), &fingerprint(&self.approval)]),
            },
        }
    }
}

impl Rules {
    pub fn local_evidence(&self) -> LocalEvidence<'_> {
        let local = &self.local;
        let slot = match &self.keys.approval {
            Slot::Found(key) => Slot::Found((key, key.fingerprint())),
            Slot::Missing => Slot::Missing,
            Slot::HalfMade(fingerprint) => Slot::HalfMade(*fingerprint),
            Slot::Blocked(failure) => Slot::Blocked(*failure),
        };
        LocalEvidence {
            target: local.target.as_ref(),
            version: local.version,
            state: self.local_state(),
            read_pending: local.read.is_some(),
            challenge_pending: local.challenge.is_some(),
            local_work_pending: local.work.is_some(),
            deletion_pending: self.deletion.is_some(),
            paired_approval_work_pending: self.records.values().any(|record| {
                record.pending.as_ref().is_some_and(|pending| {
                    matches!(pending.flight, Flight::Key(KeyKind::Approval, ..))
                })
            }),
            last_read_failed: matches!(local.last_read, Some(Err(()))),
            registration: local.last_read.as_ref().and_then(|read| read.as_ref().ok()),
            slot,
        }
    }

    /// The connection to this computer's own Connected Devices changed, or
    /// the inventory renamed this computer; none while there is no
    /// connection, or while the inventory gives this computer no identifier.
    /// Everything known over the old one is forgotten, including a typed
    /// confirmation, and work still out there can settle nothing. A paired
    /// computer's Set up again, whose confirmation goes over this connection,
    /// ends too ([`Self::prepare_setup_again`]).
    pub fn observe_local_target(&mut self, target: Option<LocalTarget>) {
        let target = target.filter(|target| !target.computer.is_empty());
        if self.local.target != target {
            self.replace_local_target(target, None);
        }
    }

    fn replace_local_target(
        &mut self,
        target: Option<LocalTarget>,
        consumer: Option<ConnectionIdentity>,
    ) {
        self.local.grant_changed();
        super::binding::advance_revision(&mut self.local.route_revision);
        self.local = Local {
            target,
            version: self.local.version + 1,
            grant_revision: self.local.grant_revision,
            route_revision: self.local.route_revision,
            consumer,
            ..Local::default()
        };
        self.local_transport_changed();
    }

    /// Observe the selected local consumer without issuing work. A different
    /// consumer cannot inherit registration or check availability, even if it
    /// is already connected at the same epoch.
    pub fn observe_local_consumer(&mut self, routes: &dyn LiveRoutes) {
        self.select_local_consumer(routes);
    }

    fn select_local_consumer(&mut self, routes: &dyn LiveRoutes) -> Option<LiveRoute> {
        let live = routes.here().filter(|live| {
            matches!(live.generation(), RouteGeneration::Here(_)) && live.is_current()
        });
        let consumer = live.as_ref().map(LiveRoute::identity);
        if self.local.consumer != consumer || (consumer.is_none() && self.local.target.is_some()) {
            let target = live.as_ref().and_then(|live| match live.generation() {
                RouteGeneration::Here(epoch) => Some(LocalTarget {
                    computer: live.computer().into(),
                    epoch,
                }),
                RouteGeneration::Paired(_) => None,
            });
            self.replace_local_target(target, consumer);
        }
        live
    }

    pub(super) fn local_grant_revision(
        &self,
        route: &ConnectionIdentity,
        epoch: u64,
    ) -> Option<u64> {
        (self.local_route_revision(route, epoch).is_some()
            && self.local.grant_read.as_ref() == Some(route)
            && self.local.read.is_none()
            && self.local_idle())
        .then_some(self.local.grant_revision)
    }

    pub(super) fn local_route_revision(
        &self,
        route: &ConnectionIdentity,
        epoch: u64,
    ) -> Option<u64> {
        (self.local.consumer.as_ref() == Some(route)
            && self
                .local
                .target
                .as_ref()
                .is_some_and(|target| target.computer == route.computer() && target.epoch == epoch))
        .then_some(self.local.route_revision)
    }

    pub(super) fn local_making_approval(&self, ticket: &Ticket) -> bool {
        matches!(
            self.local_work(ticket),
            Some(Work::Key {
                action: KeyAction::MakeIfAbsent,
                disturbed: false,
                ..
            })
        )
    }

    /// Record whether this connection can check the person. Losing the check
    /// retires local setup even if it comes back before the next frame. Keep
    /// a registration that may already have been sent until its reply: that
    /// reply can call for a status read, but cannot open a new confirmation.
    pub fn observe_local_check(&mut self, available: bool) -> bool {
        let local = &mut self.local;
        if local.target.is_none() || local.check_available == available {
            return false;
        }
        local.check_available = available;
        local.version += 1;
        local.grant_changed();
        if !available {
            local.challenge = None;
            match &mut local.work {
                Some(Work::Key { disturbed, .. } | Work::Register { disturbed, .. }) => {
                    *disturbed = true;
                }
                // The vault's key needs no check of this app's.
                Some(
                    Work::Remove { .. }
                    | Work::Make { .. }
                    | Work::Delete { .. }
                    | Work::Replace { .. },
                )
                | None => {}
            }
        }
        true
    }

    /// A registration can wait in the window's queue before dispatch.
    /// The computer check must have stayed available since the press.
    pub fn local_register_current(&self, ticket: &Ticket) -> bool {
        self.local.check_available
            && matches!(self.local_work(ticket), Some(Work::Register { disturbed: false, key, .. })
                if self.keys.approval.found() == Some(key))
    }

    /// The epoch of the connection to this computer's own Connected Devices,
    /// while one is known.
    pub(super) fn local_epoch(&self) -> Option<u64> {
        self.local.target.as_ref().map(|target| target.epoch)
    }

    /// What the row for this computer itself may say; none without a
    /// connection to it.
    pub fn local_state(&self) -> Option<LocalState> {
        let local = &self.local;
        local.target.as_ref()?;
        Some(match &local.work {
            Some(
                Work::Key { .. } | Work::Register { .. } | Work::Make { .. } | Work::Replace { .. },
            ) => LocalState::SettingUp,
            Some(Work::Remove { .. } | Work::Delete { .. }) => LocalState::TurningOff,
            None if local.challenge.is_some() => LocalState::Confirming,
            None if local.read.as_ref().is_some_and(|read| read.own) => LocalState::Reading,
            None => match &local.seen {
                Seen::Unread => LocalState::Reading,
                Seen::Unconfirmed => LocalState::Unconfirmed,
                Seen::Failed { .. } => LocalState::CheckFailed,
                Seen::Status(status) => self.local_status_state(status),
            },
        })
    }

    fn local_status_state(&self, status: &LocalStatus) -> LocalState {
        // The CortexKit service checks the person for the vault's key, so
        // this app's own check of them doesn't matter to it.
        if self.no_key_store() {
            return self.kept_state(status);
        }
        if self.kept_key().is_some() {
            return LocalState::On;
        }
        if !self.local.check_available {
            return LocalState::CheckUnavailable;
        }
        if let Some(state) = self.unknown_state() {
            return state;
        }
        match (status, &self.keys.approval) {
            (_, Slot::Blocked(KeyFailure::CheckUnavailable)) => LocalState::CheckUnavailable,
            (LocalStatus::Absent { .. }, Slot::Found(_) | Slot::Missing) => LocalState::Off,
            (LocalStatus::Absent { .. }, Slot::HalfMade(_)) if self.local_repair_is_safe() => {
                LocalState::Off
            }
            (LocalStatus::Registered(registration), Slot::Found(key))
                if hex::encode(key.fingerprint()) == registration.fingerprint =>
            {
                LocalState::On
            }
            // What a key the store was looked at and doesn't hold means is
            // said above.
            _ => LocalState::KeyUnavailable,
        }
    }

    /// The registration a signature for this computer itself may rest on:
    /// this desktop's own key, registered here by the last read over the
    /// current connection, with this computer named in that same reply, and
    /// nothing being set up or turned off.
    pub fn local_binding(&self) -> Option<LocalBinding> {
        if self.local_state() != Some(LocalState::On) || self.vault_keeps_key() {
            return None;
        }
        let registration = self.own_registration()?;
        Some(LocalBinding {
            target: self.local.target.clone()?,
            consumer: self.local.consumer.clone(),
            version: self.local.version,
            approval_key: self.keys.approval.found()?.clone(),
            computer: registration.computer.clone()?,
            registration,
        })
    }

    /// The key that signs what the Permissions page confirms or lifts, while a
    /// read over the current connection says that it is registered here and
    /// nothing is being changed.
    pub fn signing_key(&self) -> Option<SigningKey> {
        if self.local_state() != Some(LocalState::On) {
            return None;
        }
        let kept = self.kept_key();
        if kept.is_some() && !vault_kept::vault_key_signs() {
            return None;
        }
        Some(SigningKey {
            target: self.local.target.clone()?,
            consumer: self.local.consumer.clone(),
            version: self.local.version,
            approval_key: kept.or(self.keys.approval.found())?.clone(),
            the_vaults: kept.is_some(),
        })
    }

    /// This desktop's own key, once a read over the current connection said
    /// that it is registered here and while nothing is being changed: the
    /// key the vault on this computer has to know as well.
    pub fn vault_key(&self) -> Option<&ApprovalKey> {
        if self.local.work.is_some() || !matches!(self.local.seen, Seen::Status(_)) {
            return None;
        }
        self.own_registration()?;
        self.keys.approval.found()
    }

    /// Whether a read that began after the last change here had ended names
    /// this desktop's own key as registered. A refused Turn off leaves the
    /// state as an earlier read found it, which doesn't count.
    pub fn local_on_since_change(&self) -> bool {
        self.local.read_since_write && self.local_state() == Some(LocalState::On)
    }

    /// Whether the last read over the current connection named this computer,
    /// so that a key registered here could sign for it.
    pub fn local_computer_named(&self) -> bool {
        matches!(&self.local.seen, Seen::Status(status) if status.computer().is_some())
    }

    /// Whether a status read of this computer's own registration is out.
    pub fn local_read_pending(&self) -> bool {
        self.local.read.is_some()
    }

    /// Why the last local press ended without a change, until the next press,
    /// connection or different answer.
    pub fn local_note(&self) -> Option<LocalNote> {
        self.local.note.clone()
    }

    /// The typed confirmation waiting for its Confirm or Cancel: the
    /// registration attempt it answered, which only its owner holds, and the
    /// summary to show whole in place of the status.
    pub fn local_confirmation(&self) -> Option<(&Ticket, &str)> {
        let challenge = self.local.challenge.as_ref()?;
        Some((&challenge.attempt, &challenge.summary))
    }

    /// A background read of this computer's own registration: at most one is
    /// out, and none while a registration or removal is, whose answer could
    /// arrive after the read was answered. It keeps the row as it is until
    /// it answers.
    pub fn read_local_status(&mut self) -> Option<LocalAction> {
        let target = self.local.target.clone()?;
        if self.local.read.is_some()
            || matches!(
                self.local.work,
                Some(
                    Work::Register { .. }
                        | Work::Remove { .. }
                        | Work::Make { .. }
                        | Work::Delete { .. }
                        | Work::Replace { .. }
                )
            )
        {
            return None;
        }
        Some(self.local_read(&target, false))
    }

    /// Issue the existing status read on the exact selected local consumer.
    /// Execute it over the returned route and finish it with
    /// [`Self::local_status_finished_on`].
    pub fn read_local_status_on(
        &mut self,
        routes: &dyn LiveRoutes,
    ) -> Option<(LiveRoute, LocalAction)> {
        let live = self.select_local_consumer(routes)?;
        let action = self.read_local_status()?;
        self.local.read.as_mut()?.consumer = Some(live.identity());
        Some((live, action))
    }

    /// Bind the status read already planned by a local registration. Do not
    /// issue another read, or move this one to a replacement consumer.
    pub fn bind_local_status_after_setup(
        &mut self,
        ticket: &Ticket,
        routes: &dyn LiveRoutes,
    ) -> Option<LiveRoute> {
        let live = routes.here()?;
        let RouteGeneration::Here(epoch) = live.generation() else {
            return None;
        };
        if !live.is_current() || self.local_route_revision(&live.identity(), epoch).is_none() {
            return None;
        }
        let read = self.local.read.as_mut()?;
        if read.ticket != *ticket || !read.after_setup || read.consumer.is_some() {
            return None;
        }
        read.consumer = Some(live.identity());
        Some(live)
    }

    /// Check again: a read the person asked for, shown as reading until it
    /// answers. A read already out becomes that read rather than a second
    /// one. It writes nothing and resumes no earlier write.
    pub fn check_local_again(&mut self) -> Option<LocalAction> {
        let target = self.local.target.clone()?;
        if self.local.work.is_some() || self.local.challenge.is_some() {
            return None;
        }
        self.check_vault_again();
        if let Some(read) = &mut self.local.read {
            if !read.own {
                read.own = true;
                self.local.grant_changed();
            }
            return None;
        }
        Some(self.local_read(&target, true))
    }

    /// Set up, only on a fresh `registered: false` with an approval key this
    /// desktop holds, or none, or a half-made one nothing else relies on,
    /// and not while the keys are being deleted. Pure: it makes, sends and
    /// reserves nothing.
    pub fn prepare_local_setup(&self) -> Option<PreparedLocal> {
        if self.no_key_store() {
            return self.prepare_kept_setup();
        }
        if !self.local.check_available
            || !self.local_idle()
            || !self.local.seen.absent()
            || self.deleting()
        {
            return None;
        }
        match &self.keys.approval {
            Slot::Found(_) | Slot::Missing => {}
            Slot::HalfMade(_) if self.local_repair_is_safe() => {}
            Slot::HalfMade(_) | Slot::Blocked(_) => return None,
        }
        self.prepared_local(LocalPress::SetUp)
    }

    /// Turn off, only for a registration of this desktop's current approval
    /// key that a read over this connection found. A failed read since keeps
    /// it, as nothing has been written since.
    pub fn prepare_local_turn_off(&self) -> Option<PreparedLocal> {
        if !self.local_idle() {
            return None;
        }
        let Some(registration) = self.own_registration() else {
            return self.prepare_kept_turn_off();
        };
        self.prepared_local(LocalPress::TurnOff(registration.fingerprint))
    }

    /// Confirm on the typed confirmation, only while the key it was asked for
    /// is still this desktop's key. Its operation names that key, so the
    /// press authorizes the registration afresh.
    pub fn prepare_local_confirm(&self) -> Option<PreparedLocal> {
        let challenge = self.local.challenge.as_ref()?;
        if self.local.work.is_some() || self.keys.approval.found() != Some(&challenge.key) {
            return None;
        }
        self.prepared_local(LocalPress::Confirm(challenge.attempt.clone()))
    }

    /// Spend the authorization for exactly the operation the press showed,
    /// then start its one piece of work only if what it was drawn from is
    /// unchanged; any change makes it stale. Set up from an empty or
    /// half-made slot makes the key first and changes nothing in the store
    /// before the gate has accepted the press.
    pub fn start_local(
        &mut self,
        prepared: PreparedLocal,
        gate: &mut Gate,
        now: Instant,
    ) -> Result<LocalAction, SetupError> {
        self.expire_tokens(now);
        gate.consume(&prepared.operation(), now)
            .map_err(SetupError::Gate)?;
        self.start_local_spent(prepared)
    }

    /// The part of [`Self::start_local`] after its press was used at the
    /// gate, by it or by a first Allow, whose one press covers this too.
    pub(super) fn start_local_spent(
        &mut self,
        prepared: PreparedLocal,
    ) -> Result<LocalAction, SetupError> {
        let current = match prepared.press {
            LocalPress::SetUp | LocalPress::KeptSetUp => self.prepare_local_setup(),
            LocalPress::Confirm(_) => self.prepare_local_confirm(),
            LocalPress::TurnOff(_) | LocalPress::KeptTurnOff(_) => self.prepare_local_turn_off(),
            LocalPress::KeptReplace(_) | LocalPress::Replace(_) => self.prepare_local_replace(),
        };
        if current.as_ref() != Some(&prepared) {
            return Err(SetupError::Stale);
        }
        let PreparedLocal {
            target,
            approval,
            press,
            ..
        } = prepared;
        self.local.note = None;
        self.local.version += 1;
        self.local.grant_changed();
        // Confirm goes on with the set-up it answers. Any other press is a
        // new piece of work, which ends one a first Allow started.
        if !matches!(press, LocalPress::Confirm(_)) {
            self.local.run = None;
        }
        Ok(match (press, approval) {
            (LocalPress::SetUp, Slot::Found(key)) => self.local_register(&target, key, None),
            (LocalPress::SetUp, Slot::HalfMade(public)) => {
                self.local_key(&target, KeyAction::RepairHalfMade(public), None)
            }
            (LocalPress::SetUp, _) => self.local_key(&target, KeyAction::MakeIfAbsent, None),
            (LocalPress::Confirm(_), _) => {
                let challenge = self
                    .local
                    .challenge
                    .take()
                    .expect("prepared on a challenge");
                self.local_register(&target, challenge.key, Some(&challenge.token))
            }
            (LocalPress::TurnOff(_), _) => {
                let ticket = self.local_write_ticket(&target);
                self.local.work = Some(Work::Remove {
                    ticket: ticket.clone(),
                });
                LocalAction::Remove(ticket, local_wire::local_approval_key_remove())
            }
            (LocalPress::KeptSetUp, _) => self.make_kept(&target),
            (LocalPress::KeptTurnOff(_), _) => self.delete_kept(&target),
            (LocalPress::KeptReplace(fingerprint), _) => {
                self.replace(&target, fingerprint, ReplaceStep::Looking)
            }
            (LocalPress::Replace(fingerprint), _) => {
                self.replace(&target, fingerprint, ReplaceStep::Before)
            }
        })
    }

    /// The person turned down the typed confirmation `attempt` answered, or
    /// its owner went away: the token is forgotten and nothing is sent. A
    /// Cancel drawn for an older confirmation changes nothing.
    pub fn cancel_local_confirmation(&mut self, attempt: &Ticket) -> bool {
        if self
            .local
            .challenge
            .as_ref()
            .is_none_or(|challenge| &challenge.attempt != attempt)
        {
            return false;
        }
        self.local.challenge = None;
        self.local.note = Some(LocalNote::NotConfirmed);
        self.local.version += 1;
        self.local.grant_changed();
        true
    }

    /// The store's key work for a local set-up is about to begin: ask once
    /// the work holds the key store. A repair deletes what is left of a
    /// half-made key before making it again, so it goes ahead only while the
    /// last read still says no key is registered here, unchanged since the
    /// press, with no read out here that could say otherwise, the slot is
    /// exactly as the press saw it, every computer in `paired` (every
    /// computer paired now) has a record, and nothing else may rely on the
    /// key; otherwise the set-up ends here with nothing deleted or made.
    /// True when the work may go ahead.
    pub fn begin_local_key<'a>(
        &mut self,
        ticket: &Ticket,
        paired: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        let Some(Work::Key {
            action, disturbed, ..
        }) = self.local_work(ticket)
        else {
            return false;
        };
        let (action, disturbed) = (*action, *disturbed);
        if disturbed || !self.local.check_available {
            self.settle_local_work();
            return false;
        }
        let KeyAction::RepairHalfMade(public) = action else {
            return true;
        };
        if self.local.seen.absent()
            && self.local.read.is_none()
            && self.keys.approval == Slot::HalfMade(public)
            && !self.unrecorded(paired)
            && self.local_repair_is_safe()
        {
            return true;
        }
        self.settle_local_work();
        false
    }

    /// The store's key work for a local set-up ended. Look at the store
    /// afterwards and give the look to [`Self::observe_keys`] first: the
    /// registration goes out only with the key the store returned, only while
    /// that look still shows it, and only while the last read still says no
    /// key is registered, or for Set up again the one its press named,
    /// unchanged since. Otherwise it ends here with nothing sent. The key appearing in the slot is the work's own
    /// doing and doesn't stop it.
    pub fn local_key_finished(
        &mut self,
        ticket: &Ticket,
        made: Result<MadeKey, KeyFailure>,
    ) -> Option<LocalAction> {
        let Some(Work::Key {
            disturbed, over, ..
        }) = self.local_work(ticket)
        else {
            return None;
        };
        let (disturbed, over) = (*disturbed, over.clone());
        self.settle_local_work();
        let Ok(MadeKey::Approval(key)) = made else {
            self.local.note = Some(LocalNote::NotConfirmed);
            return None;
        };
        let target = self.local.target.clone()?;
        if disturbed
            || !self.registered_as(over.as_deref())
            || self.keys.approval.found() != Some(&key)
        {
            return None;
        }
        // The registered key is in the store after all.
        if over == Some(hex::encode(key.fingerprint())) {
            return None;
        }
        Some(self.local_register(&target, key, None))
    }

    /// A status read answered. Only the read that is out counts: an older
    /// one, or one over an earlier connection, settles nothing.
    pub fn local_status_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<LocalStatus, Failure<ConfirmRefusal>>,
    ) {
        if self
            .local_read_for(ticket)
            .is_none_or(|read| read.consumer.is_some())
        {
            return;
        }
        self.finish_local_status(result, None);
    }

    /// Whether the status read with exactly this ticket is still out. Its
    /// answer settles nothing once it isn't, so the caller can set it aside
    /// before acting on what it says (looking at the key store, say).
    pub fn local_read_out(&self, ticket: &Ticket) -> bool {
        self.local_read_for(ticket).is_some()
    }

    fn local_read_for(&self, ticket: &Ticket) -> Option<&Read> {
        self.local
            .read
            .as_ref()
            .filter(|read| read.ticket == *ticket)
    }

    /// Apply a typed read only while the same consumer is live at its epoch.
    pub fn local_status_finished_on(
        &mut self,
        routes: &dyn LiveRoutes,
        ticket: &Ticket,
        result: Result<LocalStatus, Failure<ConfirmRefusal>>,
    ) {
        let Some(consumer) = self
            .local_read_for(ticket)
            .and_then(|read| read.consumer.clone())
        else {
            return;
        };
        if self
            .select_local_consumer(routes)
            .is_none_or(|live| live.identity() != consumer)
        {
            return;
        }
        self.finish_local_status(result, Some(consumer));
    }

    fn finish_local_status(
        &mut self,
        result: Result<LocalStatus, Failure<ConfirmRefusal>>,
        consumer: Option<ConnectionIdentity>,
    ) {
        if let Some(read) = self.local.read.take() {
            if let Some(run) = &mut self.local.run
                && read.after_setup
                && run.step == read.ticket
            {
                run.read = true;
            }
            if read.own {
                self.local.grant_changed();
            }
        }
        self.local
            .set_grant_read(consumer.filter(|_| result.is_ok()));
        self.local.last_read = Some(result.as_ref().map_err(|_| ()).cloned());
        self.local.read_since_write |= result.is_ok();
        if result.is_ok() {
            self.local.kept.retry();
        }
        let seen = match result {
            Ok(status) => Seen::Status(status),
            // A write that wasn't confirmed stays unconfirmed until a read
            // answers; an earlier answer never stands in for one.
            Err(_) if self.local.seen == Seen::Unconfirmed => Seen::Unconfirmed,
            Err(_) => Seen::Failed {
                own: self.own_registration().or_else(|| self.kept_registration()),
            },
        };
        self.local_observe(seen);
    }

    /// A registration answered. A receipt is not a read: whatever it says,
    /// and after an answer that may hide an applied change, one read follows
    /// and decides. A typed confirmation waits for Confirm only if its
    /// summary can be shown and the slot still holds the key it was asked
    /// for; one for a key the slot no longer holds could never be confirmed,
    /// so it ends here with nothing sent, as when the key changes while it
    /// waits. A refusal keeps what the last read said and notes why, with
    /// nothing sent again.
    pub fn local_register_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<LocalRegistration, Failure<ConfirmRefusal>>,
        now: Instant,
    ) -> Option<LocalAction> {
        let Some(Work::Register { .. }) = self.local_work(ticket) else {
            return None;
        };
        let Some(Work::Register { key, disturbed, .. }) = self.settle_local_work() else {
            return None;
        };
        match result {
            Ok(_) | Err(Failure::Malformed | Failure::Refused(ConfirmRefusal::OutcomeUnknown)) => {
                return self.read_after_write(true);
            }
            Err(Failure::Refused(ConfirmRefusal::TypedConfirmationRequired { .. }))
                if disturbed || self.keys.approval.found() != Some(&key) => {}
            Err(Failure::Refused(ConfirmRefusal::TypedConfirmationRequired { token, summary }))
                if summary_is_showable(&summary, TYPED_CONFIRMATION_CODE) =>
            {
                self.local.challenge = Some(Challenge {
                    attempt: ticket.clone(),
                    key,
                    token,
                    summary,
                    expires: now + CONFIRMATION_LIFETIME,
                });
            }
            Err(error) => {
                if let Some(run) = &mut self.local.run
                    && matches!(
                        error,
                        Failure::Refused(ConfirmRefusal::Unconfirmed { declined: true, .. })
                    )
                {
                    run.declined = true;
                }
                self.local.note = Some(register_note(&error));
            }
        }
        None
    }

    /// A removal answered. Removed or not, only the read that follows says
    /// what is registered now; a refusal keeps the registration and notes it.
    /// It deletes no key from this desktop's store.
    pub fn local_remove_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<RemoveReply, Failure<ConfirmRefusal>>,
    ) -> Option<LocalAction> {
        match self.local_work(ticket) {
            Some(Work::Remove { .. }) => {}
            Some(Work::Replace {
                fingerprint,
                step: ReplaceStep::Removing,
                ..
            }) => {
                let fingerprint = fingerprint.clone();
                return self.replace_removed(fingerprint, result);
            }
            _ => return None,
        }
        self.settle_local_work();
        match result {
            Ok(RemoveReply::Removed | RemoveReply::None)
            | Err(Failure::Malformed | Failure::Refused(ConfirmRefusal::OutcomeUnknown)) => {
                self.read_after_write(false)
            }
            Err(_) => {
                self.local.note = Some(LocalNote::TurnOffFailed);
                None
            }
        }
    }

    /// A changed approval slot makes every drawn press stale, even if it
    /// changes back before the press, and leaves a typed confirmation for
    /// the old key with nothing to confirm.
    ///
    /// A read bound to the current consumer that is still out when a key this
    /// desktop already held changes or goes was asked for that key; it can't
    /// vouch for the one held now, even if the slot changes back before it
    /// answers. It is set aside with the evidence it would have refreshed,
    /// and nothing else changes. A key found where none was known, an
    /// unbound read (set-up's, or the one after a write) and a read already
    /// answered are left as they are.
    pub(super) fn local_keys_observed(&mut self, keys: &Keys) {
        if keys.approval != self.keys.approval {
            self.local.version += 1;
            self.local.grant_changed();
            if matches!(self.keys.approval, Slot::Found(_))
                && let Some(consumer) = self
                    .local
                    .read
                    .as_ref()
                    .and_then(|read| read.consumer.clone())
            {
                self.local.read = None;
                if self.local.grant_read.as_ref() == Some(&consumer) {
                    self.local.set_grant_read(None);
                }
            }
        }
        if self
            .local
            .challenge
            .as_ref()
            .is_some_and(|challenge| keys.approval.found() != Some(&challenge.key))
        {
            self.local.challenge = None;
            self.local.version += 1;
        }
    }

    pub(super) fn expire_local(&mut self, now: Instant) {
        if self
            .local
            .challenge
            .as_ref()
            .is_some_and(|challenge| now >= challenge.expires)
        {
            self.local.challenge = None;
            self.local.note = Some(LocalNote::Expired);
            self.local.version += 1;
            self.local.grant_changed();
        }
    }

    fn local_idle(&self) -> bool {
        self.local.work.is_none()
            && self.local.challenge.is_none()
            && !self.local.read.as_ref().is_some_and(|read| read.own)
    }

    /// The registration of this desktop's current approval key that the
    /// last answered read found, if no write has gone out since.
    fn own_registration(&self) -> Option<LocalRegistration> {
        let (Seen::Status(LocalStatus::Registered(registration))
        | Seen::Failed {
            own: Some(registration),
        }) = &self.local.seen
        else {
            return None;
        };
        let key = self.keys.approval.found()?;
        (hex::encode(key.fingerprint()) == registration.fingerprint).then(|| registration.clone())
    }

    /// Whether a half-made approval slot may be deleted and made again: no
    /// paired computer may rely on the key, and the keys aren't being
    /// deleted. Only a fresh `registered: false` here makes it safe for this
    /// computer.
    fn local_repair_is_safe(&self) -> bool {
        !self.deleting() && self.records.values().all(|record| !record.relies_on_keys())
    }

    /// Whether this computer's own Connected Devices is known to hold no
    /// registration of this desktop's key: the last read over the connection
    /// current now said `registered: false`, and nothing is out here that
    /// could change that or say otherwise. A new connection starts from no
    /// answer, so it isn't.
    pub(super) fn local_gone(&self) -> bool {
        self.local.seen.absent()
            && self.local.work.is_none()
            && self.local.challenge.is_none()
            && self.local.read.is_none()
    }

    /// The work of the set-up a first Allow started that is still out, or
    /// waits for its Confirm: none once nothing more of it can come.
    pub(super) fn local_run_stands(&self, run: &Run) -> RunStands {
        let local = &self.local;
        if self.local_work(&run.step).is_some()
            || self.local_read_for(&run.step).is_some()
            || run.kept && run.read && self.vault_question_open()
        {
            RunStands::Out
        } else if local
            .challenge
            .as_ref()
            .is_some_and(|challenge| challenge.attempt == run.step)
        {
            RunStands::Typed
        } else {
            RunStands::Over
        }
    }

    /// A first Allow's press started the set-up `id` with the step `first`.
    /// `key` is the key it was drawn with, if the store held one.
    pub(super) fn local_run_begins(
        &mut self,
        id: u64,
        first: &LocalAction,
        key: Option<ApprovalKey>,
    ) {
        let (LocalAction::Key(step, _)
        | LocalAction::Status(step, _)
        | LocalAction::Register(step, _)
        | LocalAction::Remove(step, _)
        | LocalAction::Look(step, _)
        | LocalAction::VaultStatus(step, _)
        | LocalAction::VaultCreate(step, _)
        | LocalAction::VaultDelete(step, _)) = first;
        self.local.run = Some(Run {
            id,
            step: step.clone(),
            key,
            read: false,
            declined: false,
            kept: matches!(first, LocalAction::VaultCreate(..)),
        });
    }

    pub(super) fn local_run(&self) -> Option<&Run> {
        self.local.run.as_ref()
    }

    fn prepared_local(&self, press: LocalPress) -> Option<PreparedLocal> {
        Some(PreparedLocal {
            target: self.local.target.clone()?,
            version: self.local.version,
            approval: self.keys.approval.clone(),
            press,
        })
    }

    fn local_work(&self, ticket: &Ticket) -> Option<&Work> {
        self.local
            .work
            .as_ref()
            .filter(|work| work.ticket() == ticket)
    }

    fn settle_local_work(&mut self) -> Option<Work> {
        self.local.version += 1;
        self.local.grant_changed();
        self.local.work.take()
    }

    fn local_read(&mut self, target: &LocalTarget, own: bool) -> LocalAction {
        let ticket = self.ticket(&target.computer, Some(target.epoch));
        if own {
            self.local.grant_changed();
        }
        self.local.read = Some(Read {
            ticket: ticket.clone(),
            own,
            after_setup: false,
            consumer: None,
        });
        LocalAction::Status(ticket, local_wire::local_approval_key_status())
    }

    /// After a write that went out, nothing read before it describes what is
    /// there: the press's one read follows.
    fn read_after_write(&mut self, after_setup: bool) -> Option<LocalAction> {
        let target = self.local.target.clone()?;
        self.local.set_grant_read(None);
        self.local_observe(Seen::Unconfirmed);
        let action = self.local_read(&target, true);
        self.local.read.as_mut().expect("just issued").after_setup = after_setup;
        if after_setup && let LocalAction::Status(ticket, _) = &action {
            self.local.follow_run(ticket, None);
        }
        Some(action)
    }

    /// Registers `key` here. Connected Devices puts it in the place of a key
    /// registered before, in one step and after one check of the person: with
    /// a check that fails, the earlier one stays registered. A second key of
    /// this app, if it ever registers one, has to be registered here as well:
    /// it ends together with the first one it stands beside.
    fn local_register(
        &mut self,
        target: &LocalTarget,
        key: ApprovalKey,
        token: Option<&ConfirmationToken>,
    ) -> LocalAction {
        let plan = local_wire::local_approval_key_register(key.wire(), token)
            .expect("checked approval key form");
        let ticket = self.local_write_ticket(target);
        self.local.follow_run(&ticket, Some(&key));
        self.local.work = Some(Work::Register {
            ticket: ticket.clone(),
            key,
            disturbed: false,
        });
        LocalAction::Register(ticket, plan)
    }

    fn local_key(
        &mut self,
        target: &LocalTarget,
        action: KeyAction,
        over: Option<String>,
    ) -> LocalAction {
        let ticket = self.ticket(&target.computer, Some(target.epoch));
        self.local.work = Some(Work::Key {
            ticket: ticket.clone(),
            action,
            over,
            disturbed: false,
        });
        LocalAction::Key(ticket, action)
    }

    /// A ticket for a write. A read still out may answer with the state from
    /// before the write lands, so it is set aside.
    fn local_write_ticket(&mut self, target: &LocalTarget) -> Ticket {
        self.local.read = None;
        self.local.read_since_write = false;
        self.ticket(&target.computer, Some(target.epoch))
    }

    /// Record what a read said, or that a write left it unknown. A different
    /// answer than before invalidates every drawn press, any typed
    /// confirmation and key work under way for a set-up, and clears the last
    /// note.
    fn local_observe(&mut self, seen: Seen) {
        if self.local.seen != seen {
            // The same key with a different registration time was registered again.
            self.local.grant_changed();
            self.local.kept.follow(&seen);
            self.local.seen = seen;
            self.local.version += 1;
            self.local.note = None;
            self.local.challenge = None;
            if let Some(Work::Key { disturbed, .. }) = &mut self.local.work {
                *disturbed = true;
            }
        }
    }
}

/// The note for a registration that was refused, never sent, or whose typed
/// confirmation couldn't be shown.
fn register_note(error: &Failure<ConfirmRefusal>) -> LocalNote {
    match error {
        Failure::Refused(ConfirmRefusal::ConfirmationStale) => LocalNote::Expired,
        Failure::Refused(ConfirmRefusal::Busy) => LocalNote::Wait,
        Failure::Refused(ConfirmRefusal::Unconfirmed { sentence, .. }) => {
            LocalNote::Unconfirmed(sentence.clone())
        }
        _ => LocalNote::NotConfirmed,
    }
}
