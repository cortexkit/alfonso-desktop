//! Whether a paired computer counts this desktop's registered approval key
//! for permission approvals, and Set up again: the same key vouched for
//! again from this computer after the computer that vouched for it lost the
//! right to confirm desktops.
//!
//! Only a fresh status read counts, made over the link to that computer
//! selected now, answering for the current pairing and for this desktop's
//! account device. Nothing here is saved, a confirmation's receipt is not a
//! read, and a new link, device key or pairing starts from no answer. Set up
//! again is tracked beside the registration the presence and vault exchanges
//! rely on and never changes it: a refusal, cancellation, expiry or lost
//! answer leaves that registration, Turn off and the keys' protection as
//! they were.

use super::{
    local::CONFIRMATION_LIFETIME,
    summary::{TYPED_CONFIRMATION_CODE, summary_is_showable},
    *,
};
use crate::wire::paired_approval::registration::{Eligibility, StatusObservation};

/// What the Computers row may say about permission approvals on one paired
/// computer, beside what [`Rules::busy`] says is under way there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    /// No fresh read over the selected link has answered for the current
    /// pairing and device yet, or a press's own read is out.
    Reading,
    /// A fresh read says no key is registered there for this desktop.
    Off,
    /// This desktop's current key is registered there and counts for
    /// permission approvals.
    Eligible,
    /// This desktop's current key is registered there, but the computer that
    /// vouched for it lost the right to confirm desktops: Set up again may
    /// restore it.
    Lost,
    /// This desktop's key is registered there for other approvals, but
    /// nothing shows that it counts for permissions: a reply that proves
    /// nothing either way, one that names another device identity, or a Set
    /// up again that may have applied with no read since.
    Unverified,
    /// A fresh read names another key than this desktop's.
    RegisteredElsewhere,
    /// A fresh read names a key, but this desktop's approval key is locked or
    /// half-made, so the two can't be matched.
    KeyUnavailable,
    /// The last read failed or couldn't be read, answered for another
    /// pairing, or answered for another device identity than this desktop's.
    CheckFailed,
    /// Set-up's confirmation may have reached Connected Devices, and no read
    /// since has said what it left.
    SetupUnconfirmed,
    /// Turn off may have reached Connected Devices, and no read since has
    /// said what it left.
    TurnOffUnconfirmed,
    /// Set up again's confirmation is out.
    SettingUpAgain,
    /// Set up again's typed confirmation waits for its Confirm or Cancel
    /// ([`Rules::setup_again_confirmation`]).
    ConfirmingAgain,
}

/// A short note beneath the row after a Set up again that ended without a
/// change. The registration stays as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionNote {
    /// The confirmation went stale, or its two minutes ran out.
    Expired,
    /// Connected Devices was busy with another change.
    Wait,
    /// The paired computer won't take this computer's confirmation of a
    /// desktop (`fed_approval_key_refused` with reason `not_allowed`).
    VoucherRefused,
    /// The person didn't confirm it on this computer, or couldn't be asked:
    /// Connected Devices' own sentence saying why.
    Unconfirmed(String),
    /// Cancelled, refused or not sent, or a typed confirmation whose summary
    /// can't be shown.
    NotConfirmed,
}

/// A write that went out, or may have, with no read since to say what it
/// left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Write {
    Setup,
    SetupAgain,
    TurnOff,
}

/// What the last fresh status read over the selected link said, for one
/// paired computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Fleet {
    #[default]
    Unread,
    Read {
        /// The fingerprint of the key registered there; none if no key is.
        key: Option<String>,
        eligibility: Eligibility,
        /// Whether the reply's `device_fingerprint` names this desktop's
        /// account device key.
        device: bool,
    },
    Failed,
    Unconfirmed(Write),
}

/// Set up again's typed confirmation, waiting for Confirm or Cancel. Its
/// token never leaves these rules except inside the one confirmation a
/// Confirm sends.
pub(super) struct Revouch {
    /// The confirmation that was answered with it.
    attempt: Ticket,
    key: ApprovalKey,
    token: ConfirmationToken,
    summary: String,
    expires: Instant,
}

impl Revouch {
    /// Whether `keys` still hold the key the confirmation was asked for.
    pub(super) fn is_for(&self, keys: &Keys) -> bool {
        keys.approval.found() == Some(&self.key)
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Again {
    SetUp,
    /// Confirm on the typed confirmation that answered this attempt.
    Confirm(Ticket),
}

/// A Set up again, or its Confirm, as it was drawn: bound to the pairing,
/// the link to that computer, the connection to this one, the key and what
/// the record said then. Prepare it when the control is drawn and start it
/// on the press; it carries no token and reserves nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedSetupAgain {
    pairing: Pairing,
    link: u64,
    epoch: u64,
    key: ApprovalKey,
    version: u64,
    press: Again,
}

impl PreparedSetupAgain {
    pub fn operation(&self) -> Operation {
        Operation {
            kind: "approval_key.setup_again",
            target: components([&self.pairing.computer, &self.pairing.pairing_id]),
            choice: hex::encode(self.key.fingerprint()),
        }
    }
}

/// The `device_fingerprint` Connected Devices gives this desktop: the first
/// 16 bytes of the SHA-256 of its account device key, in lower-case hex.
pub(super) fn device_fingerprint(device_key: &[u8; 32]) -> String {
    hex::encode(&fingerprint(device_key)[..16])
}

impl Record {
    /// Record what a fresh read over the selected link said. A failure, or
    /// a reply about another pairing, leaves a write's unknown outcome as it
    /// was. A different answer than before makes every drawn press stale,
    /// ends a waiting typed confirmation and clears the last note.
    pub(super) fn observe_fleet(
        &mut self,
        result: &Result<StatusObservation, Failure<StatusRefusal>>,
        proof: Option<ProvenPairedRead>,
    ) {
        let read = result.as_ref().ok().and_then(|observation| {
            let (pairing, key) = match &observation.reply {
                StatusReply::Registered(facts) => {
                    (&facts.pairing, Some(facts.approval_key_fingerprint.clone()))
                }
                StatusReply::None(pairing) => (pairing, None),
            };
            self.pairing.matches(pairing).then(|| Fleet::Read {
                key,
                eligibility: observation.eligibility,
                device: pairing.device_fingerprint == device_fingerprint(&self.pairing.device_key),
            })
        });
        // Only an answer about this pairing that names this desktop's device
        // and no key shows that none of this desktop's keys is held there.
        self.holds_none = matches!(
            read,
            Some(Fleet::Read {
                key: None,
                device: true,
                ..
            })
        );
        self.grant.set_read(proof.filter(|_| read.is_some()));
        let fleet = match read {
            Some(read) => read,
            None if matches!(self.fleet, Fleet::Unconfirmed(_)) => return,
            None => Fleet::Failed,
        };
        if self.fleet != fleet {
            self.fleet = fleet;
            self.grant.advance();
            self.revouch = None;
            self.note = None;
            self.version += 1;
        }
    }

    /// Set up again ends where it stands: one still out can settle nothing,
    /// though it may have applied, and its typed confirmation goes.
    pub(super) fn end_setup_again(&mut self) {
        if matches!(
            self.pending.as_ref().map(|pending| &pending.flight),
            Some(Flight::Revouch(_))
        ) {
            self.abandon();
        }
        self.revouch = None;
        self.version += 1;
    }

    /// Changing the connection or device ends the pending setup or removal.
    /// Even a local confirmation must not start work on the new connection.
    /// A write that may already have reached the other computer stays unconfirmed.
    /// Nothing read before says what is held for the new link or device.
    pub(super) fn forget_permission(&mut self) {
        self.grant.forget_link();
        if self.pending.is_some() {
            self.abandon();
        }
        if self.challenge.take().is_some() {
            self.devices = ConnectedDevices::NotRegistered;
        }
        self.revouch = None;
        self.version += 1;
        if !matches!(self.fleet, Fleet::Unconfirmed(_)) {
            self.fleet = Fleet::Unread;
        }
        self.note = None;
        self.holds_none = false;
        self.reading = false;
    }
}

impl Rules {
    /// The link to each paired computer selected now, by its binding number;
    /// a computer `links` leaves out has none. A computer whose link changed
    /// or went forgets what was read over the old one. Its old requests
    /// cannot start a follow-up on the new link. True when any link changed.
    pub fn observe_links<'a>(&mut self, links: impl IntoIterator<Item = (&'a str, u64)>) -> bool {
        let links: BTreeMap<String, u64> = links
            .into_iter()
            .map(|(computer, link)| (computer.to_owned(), link))
            .collect();
        if links == self.links {
            return false;
        }
        for (computer, record) in &mut self.records {
            if links.get(computer) != self.links.get(computer) {
                record.forget_permission();
            }
        }
        self.links = links;
        true
    }

    /// The caller sent a status read of `computer` over link `link`. Until
    /// [`Self::observe_fresh_status`] has its answer, what that computer
    /// holds is unanswered, and nothing relies on an earlier answer to delete
    /// a key.
    pub fn observe_status_read(&mut self, computer: &str, link: u64) {
        if self.links.get(computer) == Some(&link)
            && let Some(record) = self.records.get_mut(computer)
        {
            record.invalidate_unticketed_grant_read();
            record.reading = true;
        }
    }

    /// A status read the caller made over link `link` answered, or failed.
    /// It counts for permissions only over the link selected now, and not
    /// while a registration or removal is out, whose own read decides. The
    /// registration takes the same reply through [`Self::observe_status`].
    pub fn observe_fresh_status(
        &mut self,
        computer: &str,
        link: u64,
        result: &Result<StatusObservation, Failure<StatusRefusal>>,
    ) {
        if self.links.get(computer) != Some(&link) {
            return;
        }
        let Some(record) = self.records.get_mut(computer) else {
            return;
        };
        record.reading = false;
        if record.pending.as_ref().is_some_and(|pending| {
            matches!(
                pending.flight,
                Flight::Confirm(_) | Flight::Revouch(_) | Flight::Remove
            )
        }) {
            return;
        }
        record.invalidate_unticketed_grant_read();
        record.observe_fleet(result, None);
    }

    /// What the row may say about permission approvals on `computer`; none
    /// before it is paired here.
    pub fn permission(&self, computer: &str) -> Option<Permission> {
        let record = self.records.get(computer)?;
        match record.pending.as_ref().map(|pending| &pending.flight) {
            Some(Flight::Revouch(_)) => return Some(Permission::SettingUpAgain),
            Some(Flight::Permission(_)) => return Some(Permission::Reading),
            _ => {}
        }
        if record.revouch.is_some() {
            return Some(Permission::ConfirmingAgain);
        }
        Some(match &record.fleet {
            Fleet::Unread => Permission::Reading,
            Fleet::Failed => Permission::CheckFailed,
            Fleet::Unconfirmed(Write::Setup) => Permission::SetupUnconfirmed,
            Fleet::Unconfirmed(Write::TurnOff) => Permission::TurnOffUnconfirmed,
            // Set up again only runs over a registration that stands, so
            // until a read answers it is on for other approvals only.
            Fleet::Unconfirmed(Write::SetupAgain) => Permission::Unverified,
            Fleet::Read {
                key,
                eligibility,
                device,
            } => self.read_permission(key.as_deref(), *eligibility, *device),
        })
    }

    /// What the last answer over this pairing says, even while a newer
    /// status request is out. Unknown and failed reads make no assertion.
    pub fn last_permission(&self, computer: &str) -> Option<Permission> {
        let record = self.records.get(computer)?;
        Some(match &record.fleet {
            Fleet::Unread => Permission::Reading,
            Fleet::Failed => Permission::CheckFailed,
            Fleet::Unconfirmed(Write::Setup) => Permission::SetupUnconfirmed,
            Fleet::Unconfirmed(Write::TurnOff) => Permission::TurnOffUnconfirmed,
            Fleet::Unconfirmed(Write::SetupAgain) => Permission::Unverified,
            Fleet::Read {
                key,
                eligibility,
                device,
            } => self.read_permission(key.as_deref(), *eligibility, *device),
        })
    }

    fn read_permission(
        &self,
        key: Option<&str>,
        eligibility: Eligibility,
        device: bool,
    ) -> Permission {
        let Some(key) = key else {
            return if device {
                Permission::Off
            } else {
                Permission::CheckFailed
            };
        };
        let ours = match &self.keys.approval {
            Slot::Found(ours) => hex::encode(ours.fingerprint()) == key,
            Slot::Missing => false,
            Slot::HalfMade(_) | Slot::Blocked(_) if device => return Permission::KeyUnavailable,
            Slot::HalfMade(_) | Slot::Blocked(_) => return Permission::CheckFailed,
        };
        match (ours, device, eligibility) {
            (false, true, _) => Permission::RegisteredElsewhere,
            (false, false, _) => Permission::CheckFailed,
            (true, false, _) | (true, true, Eligibility::Unverified) => Permission::Unverified,
            (true, true, Eligibility::Eligible { .. }) => Permission::Eligible,
            (true, true, Eligibility::Lost) => Permission::Lost,
        }
    }

    /// Why the last Set up again on `computer` ended without a change, until
    /// the next press, a new link or device key, or a different answer.
    pub fn permission_note(&self, computer: &str) -> Option<PermissionNote> {
        self.records.get(computer)?.note.clone()
    }

    /// Set up again's typed confirmation waiting on `computer`: the attempt
    /// it answered, which only its owner holds, and the summary to show
    /// whole in place of the status.
    pub fn setup_again_confirmation(&self, computer: &str) -> Option<(&Ticket, &str)> {
        let challenge = self.records.get(computer)?.revouch.as_ref()?;
        Some((&challenge.attempt, &challenge.summary))
    }

    /// Set up again, only where a fresh read over the selected link says
    /// this desktop's current key is registered for this device and pairing
    /// and the computer that vouched for it lost the right to confirm
    /// desktops (`fleet_records: false` with a null `fleet_since_ms`), while
    /// that registration stands, the connection to this computer is known
    /// and nothing else is under way there. Pure: it sends and reserves
    /// nothing.
    pub fn prepare_setup_again(&self, computer: &str) -> Option<PreparedSetupAgain> {
        let record = self.records.get(computer)?;
        if record.pending.is_some()
            || record.challenge.is_some()
            || record.revouch.is_some()
            || self.permission(computer)? != Permission::Lost
            || self.connected_devices(computer)? != ConnectedDevices::Registered
        {
            return None;
        }
        self.prepared_again(computer, Again::SetUp)
    }

    /// Confirm on Set up again's typed confirmation, while the key it was
    /// asked for is still this desktop's. Its operation is Set up again's,
    /// so the press authorizes the confirmation afresh.
    pub fn prepare_setup_again_confirm(&self, computer: &str) -> Option<PreparedSetupAgain> {
        let record = self.records.get(computer)?;
        let challenge = record.revouch.as_ref()?;
        if record.pending.is_some() || !challenge.is_for(&self.keys) {
            return None;
        }
        self.prepared_again(computer, Again::Confirm(challenge.attempt.clone()))
    }

    fn prepared_again(&self, computer: &str, press: Again) -> Option<PreparedSetupAgain> {
        // It vouches again for the key a deletion under way is removing.
        if self.deleting() {
            return None;
        }
        Some(PreparedSetupAgain {
            pairing: self.records.get(computer)?.pairing.clone(),
            link: *self.links.get(computer)?,
            epoch: self.local_epoch()?,
            key: self.keys.approval.found()?.clone(),
            version: self.records[computer].version,
            press,
        })
    }

    /// Spend the authorization for exactly the operation the press showed,
    /// then send the one confirmation only if what it was drawn from is
    /// unchanged; any change makes it stale. The confirmation goes to
    /// Connected Devices on this computer, naming the paired computer, with
    /// the key already registered there. It makes no key, writes nothing to
    /// the vault and removes nothing.
    pub fn start_setup_again(
        &mut self,
        prepared: PreparedSetupAgain,
        gate: &mut Gate,
        now: Instant,
    ) -> Result<Action, SetupError> {
        self.expire_tokens(now);
        gate.consume(&prepared.operation(), now)
            .map_err(SetupError::Gate)?;
        let computer = prepared.pairing.computer.clone();
        let current = match &prepared.press {
            Again::SetUp => self.prepare_setup_again(&computer),
            Again::Confirm(_) => self.prepare_setup_again_confirm(&computer),
        };
        if current.as_ref() != Some(&prepared) {
            return Err(SetupError::Stale);
        }
        let record = self
            .records
            .get_mut(&computer)
            .expect("prepared for a record");
        let token = match prepared.press {
            Again::SetUp => None,
            Again::Confirm(_) => Some(
                record
                    .revouch
                    .take()
                    .expect("prepared on a typed confirmation")
                    .token,
            ),
        };
        record.note = None;
        record.version += 1;
        let plan = wire::approval_key_confirm(
            &computer,
            &record.pairing.device_key,
            prepared.key.wire(),
            token.as_ref(),
        )
        .expect("checked approval key form");
        let ticket = self.issue(&computer, Flight::Revouch(prepared.key));
        Ok(Action::Confirm(ticket, plan))
    }

    /// The person turned down Set up again's typed confirmation that
    /// answered `attempt`: its token goes and nothing is sent. A Cancel drawn
    /// for an older confirmation changes nothing.
    pub fn cancel_setup_again(&mut self, attempt: &Ticket) -> bool {
        let Some(record) = self.records.get_mut(attempt.computer()) else {
            return false;
        };
        if record
            .revouch
            .as_ref()
            .is_none_or(|challenge| &challenge.attempt != attempt)
        {
            return false;
        }
        record.revouch = None;
        record.note = Some(PermissionNote::NotConfirmed);
        record.version += 1;
        true
    }

    /// Check again: one read of what `computer` holds for this desktop,
    /// shown as reading until it answers. It needs no key or earlier answer,
    /// writes nothing, never goes on to the vault and resumes no earlier
    /// write.
    pub fn check_again(&mut self, computer: &str) -> Option<Action> {
        let record = self.records.get(computer)?;
        if record.pending.is_some() || record.challenge.is_some() || record.revouch.is_some() {
            return None;
        }
        Some(self.permission_read(computer, PermissionRead::CheckAgain))
    }

    /// The read that settles what a press left, for permissions: it shows as
    /// reading, and neither it nor its failure changes what the presence and
    /// vault cards rely on.
    pub(super) fn permission_read(&mut self, computer: &str, purpose: PermissionRead) -> Action {
        Action::ReadStatus(
            self.issue(computer, Flight::Permission(purpose)),
            wire::consent_key_status(computer),
        )
    }

    /// A press's permission read answered. Over the link selected now, its
    /// answer about this pairing counts for permissions and, when it names
    /// this desktop's device, for the registration too; over an old link it
    /// settles the read and changes nothing. A failure changes nothing the
    /// presence and vault cards rely on.
    pub(super) fn permission_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<StatusObservation, Failure<StatusRefusal>>,
        read: Option<PairedRead>,
    ) -> Option<Action> {
        let computer = ticket.computer();
        let current = ticket.link.is_some() && self.links.get(computer) == ticket.link.as_ref();
        self.take_flight(ticket);
        let approval = self.keys.approval.found().map(ApprovalKey::fingerprint);
        let record = self.records.get_mut(computer).expect("a flight's record");
        record.version += 1;
        if !current {
            return None;
        }
        record.observe_fleet(&result, read.map(|read| read.proven(ticket)));
        let Ok(observation) = result else {
            return None;
        };
        let pairing = match &observation.reply {
            StatusReply::Registered(facts) => &facts.pairing,
            StatusReply::None(pairing) => pairing,
        };
        // A reply about another pairing, or one for another device that says
        // nothing is registered, proves nothing about this desktop.
        if !record.pairing.matches(pairing)
            || matches!(
                record.fleet,
                Fleet::Read {
                    key: None,
                    device: false,
                    ..
                }
            )
        {
            return None;
        }
        record.needs_status = false;
        record.observed = true;
        match observation.reply {
            StatusReply::Registered(facts)
                if approval
                    .is_some_and(|key| hex::encode(key) == facts.approval_key_fingerprint) =>
            {
                record.approval = approval;
                record.devices = ConnectedDevices::Registered;
                record.facts = Some(facts);
            }
            StatusReply::Registered(facts) => {
                record.devices =
                    ConnectedDevices::RegisteredElsewhere(facts.approval_key_fingerprint);
            }
            StatusReply::None(_) => record.devices = ConnectedDevices::NotRegistered,
        }
        None
    }

    /// Set up again's confirmation answered. A receipt is not a read: after
    /// it, or after an answer that may hide an applied change, one read
    /// follows and decides, and until one answers the registration counts as
    /// on for other approvals only. A receipt naming another pairing or key
    /// than the one submitted installs nothing and starts nothing. A typed
    /// confirmation waits for Confirm only if its summary can be shown in
    /// full. A refusal keeps everything as it was and notes why; nothing is
    /// sent again.
    pub(super) fn setup_again_finished(
        &mut self,
        ticket: &Ticket,
        key: ApprovalKey,
        result: Result<ConfirmReply, Failure<ConfirmRefusal>>,
        now: Instant,
    ) -> Option<Action> {
        self.take_flight(ticket);
        let record = self
            .records
            .get_mut(ticket.computer())
            .expect("a flight's record");
        record.version += 1;
        match result {
            Ok(
                ConfirmReply::Registered(facts)
                | ConfirmReply::AlreadyRegistered(facts)
                | ConfirmReply::Replaced(facts),
            ) => {
                record.fleet = Fleet::Unconfirmed(Write::SetupAgain);
                if !record.pairing.matches(&facts.pairing)
                    || facts.approval_key_fingerprint != hex::encode(key.fingerprint())
                {
                    return None;
                }
            }
            Err(Failure::Malformed | Failure::Refused(ConfirmRefusal::OutcomeUnknown)) => {
                record.fleet = Fleet::Unconfirmed(Write::SetupAgain);
            }
            Err(Failure::Refused(ConfirmRefusal::TypedConfirmationRequired { token, summary }))
                if summary_is_showable(&summary, TYPED_CONFIRMATION_CODE) =>
            {
                record.revouch = Some(Revouch {
                    attempt: ticket.clone(),
                    key,
                    token,
                    summary,
                    expires: now + CONFIRMATION_LIFETIME,
                });
                return None;
            }
            Err(error) => {
                record.note = Some(setup_again_note(&error));
                return None;
            }
        }
        Some(self.permission_read(ticket.computer(), PermissionRead::SetupSettlement))
    }

    /// Typed confirmations for Set up again whose two minutes ran out go,
    /// saying so.
    pub(super) fn expire_setup_again(&mut self, now: Instant) {
        for record in self.records.values_mut() {
            if record
                .revouch
                .as_ref()
                .is_some_and(|challenge| now >= challenge.expires)
            {
                record.revouch = None;
                record.note = Some(PermissionNote::Expired);
                record.version += 1;
            }
        }
    }

    /// The connection to this computer, which Set up again's confirmation
    /// goes over, changed: every Set up again ends, and so does every set-up
    /// on the yes to a pairing, which counted only on that connection.
    pub(super) fn local_transport_changed(&mut self) {
        for record in self.records.values_mut() {
            record.end_setup_again();
            if record.window.is_some() || record.on_pairings_yes {
                record.abandon();
            }
        }
    }
}

/// The note for a Set up again that was refused, never sent, or whose typed
/// confirmation couldn't be shown.
fn setup_again_note(error: &Failure<ConfirmRefusal>) -> PermissionNote {
    match error {
        Failure::Refused(ConfirmRefusal::ConfirmationStale) => PermissionNote::Expired,
        Failure::Refused(ConfirmRefusal::Busy) => PermissionNote::Wait,
        Failure::Refused(ConfirmRefusal::Unconfirmed { sentence, .. }) => {
            PermissionNote::Unconfirmed(sentence.clone())
        }
        Failure::Refused(ConfirmRefusal::VouchRefused(VouchRefusal::NotAllowed)) => {
            PermissionNote::VoucherRefused
        }
        _ => PermissionNote::NotConfirmed,
    }
}
