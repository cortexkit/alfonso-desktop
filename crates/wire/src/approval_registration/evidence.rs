use crate::{
    approval_registration::{ApprovalKey, Fingerprint, LocalState, LocalTarget, Rules, Slot},
    wire::{
        paired_approval::local::{LocalRegistration, LocalStatus},
        projects::computers::is_machine_id,
    },
};

/// Registration and store observations have different sources. A read may
/// name a key that the store does not hold, and a store observation can
/// contradict a frozen registration before the connection's read answers.
pub struct LocalEvidence<'a> {
    pub target: Option<&'a LocalTarget>,
    pub version: u64,
    pub state: Option<LocalState>,
    pub read_pending: bool,
    pub challenge_pending: bool,
    pub local_work_pending: bool,
    pub deletion_pending: bool,
    pub paired_approval_work_pending: bool,
    pub last_read_failed: bool,
    pub registration: Option<&'a LocalStatus>,
    pub slot: Slot<(&'a ApprovalKey, Fingerprint)>,
}

/// The local registration a review was created with. Epoch and version belong
/// to each fresh observation, not to the identity that it is compared against.
pub struct RegistrationIdentity {
    pub machine_id: String,
    pub target_fingerprint: String,
    pub key_fingerprint: String,
    pub registered_at_ms: u64,
}

/// The result of comparing current local evidence with a frozen registration.
pub enum RegistrationObservation<'a> {
    Replaced,
    Unavailable,
    Eligible(CheckedRegistration<'a>),
}

/// The current registration matches a found approval key and has no competing
/// work. This borrows Rules so the result cannot outlive a change to the rules.
pub struct CheckedRegistration<'a> {
    key: &'a ApprovalKey,
    epoch: u64,
    version: u64,
}

impl CheckedRegistration<'_> {
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn verify(&self, signing_input: &[u8], signature: &[u8]) -> bool {
        self.key.verify(signing_input, signature)
    }
}

impl RegistrationIdentity {
    /// Freeze only a currently usable registration. The caller supplies the
    /// machine id from the local daemon, not the transport fingerprint.
    pub fn from_rules(rules: &Rules, machine_id: &str) -> Option<Self> {
        if !is_machine_id(machine_id) {
            return None;
        }
        let evidence = rules.local_evidence();
        let registration = evidence.registration()?;
        let target = evidence.target?;
        evidence.checked_registration()?;
        Some(Self {
            machine_id: machine_id.to_owned(),
            target_fingerprint: target.computer.clone(),
            key_fingerprint: registration.fingerprint.clone(),
            registered_at_ms: registration.registered_at_ms,
        })
    }

    /// Classify fresh evidence. Callers must act on every delivered replacement:
    /// a later observation describes current facts, not earlier transitions.
    pub fn observe<'a>(&self, rules: &'a Rules, machine_id: &str) -> RegistrationObservation<'a> {
        let evidence = rules.local_evidence();
        let registration_replaced = match evidence.registration {
            Some(LocalStatus::Absent { .. }) => true,
            Some(LocalStatus::Registered(registration)) => {
                registration.fingerprint != self.key_fingerprint
                    || registration.registered_at_ms != self.registered_at_ms
            }
            None => false,
        };
        let slot_replaced = match evidence.slot {
            Slot::Found((_, fingerprint)) => hex::encode(fingerprint) != self.key_fingerprint,
            Slot::Missing | Slot::HalfMade(_) => true,
            Slot::Blocked(_) => false,
        };
        if (is_machine_id(machine_id) && machine_id != self.machine_id)
            || evidence
                .target
                .is_some_and(|target| target.computer != self.target_fingerprint)
            || registration_replaced
            || slot_replaced
        {
            return RegistrationObservation::Replaced;
        }
        if !is_machine_id(machine_id) {
            return RegistrationObservation::Unavailable;
        }
        match evidence.checked_registration() {
            Some(checked) => RegistrationObservation::Eligible(checked),
            None => RegistrationObservation::Unavailable,
        }
    }
}

impl<'a> LocalEvidence<'a> {
    fn registration(&self) -> Option<&'a LocalRegistration> {
        match self.registration {
            Some(LocalStatus::Registered(registration)) => Some(registration),
            _ => None,
        }
    }

    fn checked_registration(&self) -> Option<CheckedRegistration<'a>> {
        if self.state != Some(LocalState::On)
            || self.read_pending
            || self.challenge_pending
            || self.local_work_pending
            || self.deletion_pending
            || self.paired_approval_work_pending
            || self.last_read_failed
        {
            return None;
        }
        let target = self.target?;
        let registration = self.registration()?;
        let Slot::Found((key, fingerprint)) = self.slot else {
            return None;
        };
        (hex::encode(fingerprint) == registration.fingerprint).then_some(CheckedRegistration {
            key,
            epoch: target.epoch,
            version: self.version,
        })
    }
}
