//! Registration of this app's approval and deposit keys with paired computers,
//! and of its approval key with this computer's own Connected Devices.
//! The caller runs the returned intents; the rules do not open a store or send.

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    gate::{self, Gate, Operation},
    wire::{
        Op,
        paired_approval::{
            PairingFacts, Plan, ReplyError,
            local::{LocalPlan, vault_key_register},
            registration::{
                self as wire, ApprovalPublicKey, ConfirmRefusal, ConfirmReply, ConfirmationToken,
                PhoneKeysRefusal, PhoneKeysReply, RegisteredFacts, RemoveRefusal, RemoveReply,
                StatusObservation, StatusRefusal, StatusReply, VouchRefusal,
            },
            signature::verify_p256,
        },
    },
};

mod binding;
pub mod evidence;
pub mod first_allow;
mod lifetime;
pub mod local;
pub mod permission;
mod route;
mod snapshot;
mod summary;
pub use binding::{GrantBinding, PairingIdentity, PairingStamp};
use binding::{PairedRead, PairedRegistration, ProvenPairedRead};
pub use lifetime::Cleanup;
pub use local::{
    LocalAction, LocalBinding, LocalNote, LocalState, LocalTarget, PreparedLocal, SigningKey,
};
pub use permission::{Permission, PermissionNote, PreparedSetupAgain};
pub(crate) use route::ConnectionIdentity;
pub use route::{LiveRoute, LiveRoutes, RouteGeneration};
mod after_pairing;
pub use after_pairing::AfterPairing;
mod grant_setup;
pub use grant_setup::GrantSetupAction;
pub(crate) use grant_setup::{GrantSetupProof, SetupRegistration};
pub use snapshot::Snapshot;
use summary::summary_is_showable;

#[cfg(test)]
mod tests;

pub type Fingerprint = [u8; 32];

/// A checked wire form. Fingerprint and registration use the full public form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalKey(ApprovalBytes);

#[derive(Clone, Debug, PartialEq, Eq)]
enum ApprovalBytes {
    P256([u8; 65]),
    Rsa(Box<[u8; 294]>),
}

impl ApprovalKey {
    pub fn from_public(key: ApprovalPublicKey<'_>) -> Result<Self, wire::BuildError> {
        match key {
            ApprovalPublicKey::P256(key) if key[0] == 4 => Ok(Self(ApprovalBytes::P256(*key))),
            ApprovalPublicKey::P256(_) => Err(wire::BuildError::NotUncompressedSec1),
            ApprovalPublicKey::Rsa(key) => Ok(Self(ApprovalBytes::Rsa(Box::new(
                *wire::windows_rsa_spki(key)?,
            )))),
        }
    }

    pub fn public(&self) -> &[u8] {
        match self.wire() {
            ApprovalPublicKey::P256(key) => key,
            ApprovalPublicKey::Rsa(key) => key,
        }
    }

    pub fn fingerprint(&self) -> Fingerprint {
        fingerprint(self.public())
    }

    /// The key as Connected Devices takes it in a request.
    pub fn base64(&self) -> String {
        base64::Engine::encode(&base64::engine::general_purpose::STANDARD, self.public())
    }

    pub(crate) fn verify(&self, bytes: &[u8], signature: &[u8]) -> bool {
        match self.wire() {
            ApprovalPublicKey::P256(key) => verify_p256(key, bytes, signature),
            ApprovalPublicKey::Rsa(spki) => {
                // ring takes the inner PKCS#1 sequence, after the 24-byte SPKI wrapper.
                signature.len() == 256
                    && ring::signature::UnparsedPublicKey::new(
                        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
                        &spki[24..],
                    )
                    .verify(bytes, signature)
                    .is_ok()
            }
        }
    }

    /// The call that tells this computer's vault about this key.
    pub fn for_vault(&self) -> Result<LocalPlan, wire::BuildError> {
        vault_key_register(self.wire())
    }

    fn wire(&self) -> ApprovalPublicKey<'_> {
        match &self.0 {
            ApprovalBytes::P256(key) => ApprovalPublicKey::P256(key),
            ApprovalBytes::Rsa(spki) => ApprovalPublicKey::Rsa(spki.as_slice()),
        }
    }
}

pub fn fingerprint(bytes: &[u8]) -> Fingerprint {
    Sha256::digest(bytes).into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyFailure {
    /// This computer has no key store at all, so the Credential Vault keeps
    /// the approval key for its own requests ([`local::vault_kept`]).
    NoStore,
    LockedOrUnavailable,
    CheckUnavailable,
    Cancelled,
    Backend,
    UnsupportedApprovalForm,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Slot<K> {
    /// Confirmed absent, including a key that has never been made.
    Missing,
    Found(K),
    /// The public record's fingerprint, if the public entry exists.
    HalfMade(Option<Fingerprint>),
    Blocked(KeyFailure),
}

impl<K> Slot<K> {
    pub fn found(&self) -> Option<&K> {
        match self {
            Self::Found(key) => Some(key),
            _ => None,
        }
    }

    fn can_observe(&self, current: &Self) -> bool
    where
        K: PartialEq,
    {
        self == current
            || matches!(self, Self::Missing | Self::HalfMade(_)) && current.found().is_some()
    }
}

/// The two public slot observations for this app and user, shared by all records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    pub approval: Slot<ApprovalKey>,
    pub deposit: Slot<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    /// The transport fingerprint; used to select the paired connection.
    pub computer: String,
    /// The other computer's static key, as Callosum spells it in replies.
    pub remote_static_key: String,
    pub pairing_id: String,
    /// This app's public device key, sent to the local daemon on confirm.
    pub device_key: [u8; 32],
}

impl Pairing {
    fn matches(&self, facts: &PairingFacts) -> bool {
        self.remote_static_key == facts.computer && self.pairing_id == facts.pairing_id
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Failure<R> {
    Unreachable,
    Malformed,
    Cancelled,
    Refused(R),
}

impl<R> From<ReplyError<R>> for Failure<R> {
    fn from(error: ReplyError<R>) -> Self {
        match error {
            ReplyError::Malformed => Self::Malformed,
            ReplyError::Refused(reason) => Self::Refused(reason),
        }
    }
}

/// Settled confirmation refusals. The challenge and unknown outcome are states,
/// not reasons to retry a write.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum ConfirmReason {
    AppOnly,
    NotEnrolled,
    NotPaired,
    PeerUnreachable {
        retryable: Option<bool>,
    },
    BadRequest,
    Busy,
    ConfirmationRefused,
    /// The person didn't confirm it on this computer, or couldn't be asked:
    /// the refusal's code, and Connected Devices' own sentence saying why.
    /// A saved record never holds it, since the app version before this one
    /// couldn't read it: [`Snapshot`] saves what the code alone says.
    #[serde(skip)]
    Unconfirmed {
        code: String,
        sentence: String,
    },
    VouchRefused(VouchRefusal),
    ConfirmationStale,
    Unknown(String),
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum DeviceFailure {
    Confirm(Failure<ConfirmReason>),
    ReadStatus(Failure<StatusRefusal>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectedDevices {
    Unknown,
    NotRegistered,
    Confirming,
    TypedConfirmationNeeded,
    ConfirmOutcomeUnknown,
    RegisteredElsewhere(String),
    Registered,
    Failed(DeviceFailure),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Vault {
    None,
    Registering,
    OutcomeUnknown,
    Held,
    Conflict,
    Ready,
    Failed(Failure<PhoneKeysRefusal>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    MakeKey,
    Confirm,
    ConfirmWithToken,
    ReadStatus,
    RegisterWithVault,
    Nothing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresenceBinding {
    pub computer: String,
    pub facts: RegisteredFacts,
    pub approval_key: ApprovalKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultBinding {
    pub presence: PresenceBinding,
    pub deposit_fingerprint: Fingerprint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyKind {
    Approval,
    Deposit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    MakeIfAbsent,
    /// Recheck that the slot is still half-made with this public fingerprint
    /// (or no public record). Delete and make under one hold of the slot lock.
    RepairHalfMade(Option<Fingerprint>),
}

pub enum MadeKey {
    Approval(ApprovalKey),
    Deposit([u8; 32]),
}

/// Correlates a single outstanding action. Tickets cannot be constructed by a
/// caller, and the same sequence number in another set of rules never matches.
#[derive(Clone)]
pub struct Ticket {
    origin: Arc<()>,
    number: u64,
    pub computer: String,
    epoch: Option<u64>,
    link: Option<u64>,
}

impl Ticket {
    /// The computer the ticket's work is for: a paired computer, or this
    /// computer itself as the local inventory names it.
    pub fn computer(&self) -> &str {
        &self.computer
    }

    /// For work bound to the connection to this computer itself, the epoch
    /// of that connection: its call goes out, and its answer counts, only
    /// while the connection is still at that epoch. That is this computer's
    /// own work, a paired computer's Set up again and a confirmation on the
    /// yes to a pairing; none for the rest.
    pub fn epoch(&self) -> Option<u64> {
        self.epoch
    }

    /// For a paired computer's status read, the binding number of the link
    /// it was issued for: it goes out over that link only, never another,
    /// and none means there was no link to send it over.
    pub fn link(&self) -> Option<u64> {
        self.link
    }
}

impl PartialEq for Ticket {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.origin, &other.origin) && self.number == other.number
    }
}

impl Eq for Ticket {}

/// Each request is produced once. A caller reports the result with its ticket
/// before running a follow-up; it must not retry writes from these plans.
pub enum Action {
    Key(Ticket, KeyKind, KeyAction),
    Confirm(Ticket, Plan),
    ReadStatus(Ticket, Plan),
    RegisterWithVault(Ticket, Plan),
    /// Remove this desktop's key from the paired computer (Turn off).
    Remove(Ticket, Plan),
}

impl Action {
    pub fn ticket(&self) -> &Ticket {
        match self {
            Self::Key(ticket, ..)
            | Self::Confirm(ticket, _)
            | Self::ReadStatus(ticket, _)
            | Self::RegisterWithVault(ticket, _)
            | Self::Remove(ticket, _) => ticket,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupError {
    Gate(gate::Refusal),
    Stale,
    Key(KeyFailure),
}

#[derive(Clone, PartialEq, Eq)]
enum Start {
    Work,
    Token(Ticket),
    ReadOnly,
    VaultRetry(u64),
}

/// Pure preparation for a setup press. It carries no token and reserves nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct PreparedSetup {
    pairing: Pairing,
    keys: Keys,
    start: Start,
}

impl PreparedSetup {
    pub fn operation(&self) -> Operation {
        setup_operation(&self.pairing, &self.keys)
    }
}

pub fn setup_operation(pairing: &Pairing, keys: &Keys) -> Operation {
    fn choice<K>(slot: &Slot<K>, digest: impl FnOnce(&K) -> Fingerprint) -> String {
        match slot {
            Slot::Found(key) => hex::encode(digest(key)),
            Slot::Missing | Slot::HalfMade(_) => "new key".into(),
            Slot::Blocked(_) => "unavailable".into(),
        }
    }
    let approval = choice(&keys.approval, ApprovalKey::fingerprint);
    let deposit = choice(&keys.deposit, |key| fingerprint(key));
    Operation {
        kind: "approval_key.setup",
        target: components([&pairing.computer, &pairing.pairing_id]),
        choice: components([&approval, &deposit]),
    }
}

fn components<const N: usize>(parts: [&str; N]) -> String {
    parts.map(|part| format!("{}:{part}", part.len())).concat()
}

struct Challenge {
    ticket: Ticket,
    keys: Keys,
    token: ConfirmationToken,
    summary: String,
    expires: Instant,
}

enum PermissionRead {
    CheckAgain,
    SetupSettlement,
}

enum Flight {
    /// Making or repairing one key, with the keys the work may bind.
    Key(KeyKind, KeyAction, Keys),
    Confirm(Keys),
    Status(Option<Keys>),
    Vault(Keys),
    Remove,
    /// Set up again's confirmation, with the key it names.
    Revouch(ApprovalKey),
    /// A press's read for permissions ([`Rules::permission`]).
    Permission(PermissionRead),
}

struct Pending {
    ticket: Ticket,
    flight: Flight,
    live_read: Option<PairedRead>,
}

struct Record {
    pairing: Pairing,
    approval: Option<Fingerprint>,
    deposit: Option<Fingerprint>,
    facts: Option<RegisteredFacts>,
    devices: ConnectedDevices,
    vault: Vault,
    /// A different local key cannot change which pair the vault already holds
    /// for this pairing. Only re-pairing lifts the write block.
    conflict: bool,
    needs_status: bool,
    waiting_for_store: bool,
    challenge: Option<Challenge>,
    pending: Option<Pending>,
    setup_failure: Option<KeyFailure>,
    /// Whether a reply from Connected Devices has said what it holds for
    /// this desktop since the record was made. Until then this desktop may be
    /// registered there.
    observed: bool,
    /// Why the last Turn off didn't go through; this desktop's key stays.
    turn_off_failure: Option<Failure<RemoveRefusal>>,
    /// What fresh status reads over the selected link said about permission
    /// approvals; never saved.
    fleet: permission::Fleet,
    grant: PairedRegistration,
    /// Set up again's typed confirmation, waiting for Confirm or Cancel.
    revouch: Option<permission::Revouch>,
    /// Why the last Set up again ended without a change.
    note: Option<PermissionNote>,
    /// Moves whenever anything a drawn Set up again or its Confirm depends
    /// on changes, so a press drawn before is stale even if it would name the
    /// same operation.
    version: u64,
    /// Whether that computer said, in a fresh answer over the link and for
    /// the account device key current now, that it holds no key of this
    /// desktop, with nothing sent there since: a read naming this device and
    /// no key, or a settled Turn off. A saved or earlier answer never counts.
    holds_none: bool,
    /// Whether a status read the caller made over the current link is out
    /// ([`Rules::observe_status_read`]), so what is held there is unanswered.
    reading: bool,
    /// The pairing window whose yes covers the next confirmation, once
    /// ([`Rules::start_after_pairing`]).
    window: Option<u64>,
    /// The confirmation that is out runs on such a yes.
    on_pairings_yes: bool,
}

impl Record {
    fn new(pairing: Pairing, incarnation: u64) -> Self {
        Self {
            pairing,
            approval: None,
            deposit: None,
            facts: None,
            devices: ConnectedDevices::NotRegistered,
            vault: Vault::None,
            conflict: false,
            needs_status: false,
            waiting_for_store: false,
            challenge: None,
            pending: None,
            setup_failure: None,
            observed: false,
            turn_off_failure: None,
            fleet: permission::Fleet::Unread,
            grant: PairedRegistration::new(incarnation),
            revouch: None,
            note: None,
            version: 0,
            holds_none: false,
            reading: false,
            window: None,
            on_pairings_yes: false,
        }
    }

    fn reset_devices(&mut self) {
        self.devices = ConnectedDevices::NotRegistered;
        self.facts = None;
        self.vault = Vault::None;
        self.challenge = None;
        self.needs_status = false;
    }

    fn abandon(&mut self) {
        self.grant.set_read(None);
        self.version += 1;
        self.window = None;
        self.on_pairings_yes = false;
        match self.pending.take().map(|pending| pending.flight) {
            Some(Flight::Confirm(_)) if self.devices == ConnectedDevices::Confirming => {
                self.devices = ConnectedDevices::ConfirmOutcomeUnknown;
                self.fleet = permission::Fleet::Unconfirmed(permission::Write::Setup);
            }
            Some(Flight::Vault(_)) if self.vault == Vault::Registering => {
                self.vault = Vault::OutcomeUnknown;
            }
            // A removal that may have reached the computer leaves its key
            // there unknown until Connected Devices is read again.
            Some(Flight::Remove) => {
                self.needs_status = true;
                self.fleet = permission::Fleet::Unconfirmed(permission::Write::TurnOff);
            }
            // Set up again may have reached the computer, and the
            // registration it vouched for again stands either way.
            Some(Flight::Revouch(_)) => {
                self.fleet = permission::Fleet::Unconfirmed(permission::Write::SetupAgain);
            }
            _ => {}
        }
    }

    /// Whether this desktop's key may be registered there, by what the
    /// record holds: anything but a settled answer that it isn't counts.
    fn may_hold_key(&self) -> bool {
        !self.observed
            || self.needs_status
            || self.pending.is_some()
            || !matches!(
                self.devices,
                ConnectedDevices::NotRegistered | ConnectedDevices::TypedConfirmationNeeded
            )
    }

    fn resumes_with_status(&self) -> bool {
        self.needs_status
            || matches!(
                self.devices,
                ConnectedDevices::ConfirmOutcomeUnknown
                    | ConnectedDevices::Failed(DeviceFailure::ReadStatus(_))
            )
    }

    fn sync_keys(&mut self, keys: &Keys) {
        if self.waiting_for_store {
            if matches!(keys.approval, Slot::Blocked(_)) || matches!(keys.deposit, Slot::Blocked(_))
            {
                return;
            }
            self.waiting_for_store = false;
        }
        let approval = keys.approval.found().map(ApprovalKey::fingerprint);
        let deposit = keys.deposit.found().map(|key| fingerprint(key));
        if (approval.is_some() || keys.approval == Slot::Missing)
            && self.approval.is_some()
            && self.approval != approval
        {
            self.reset_devices();
            self.approval = None;
            self.deposit = None;
        }
        if (deposit.is_some() || keys.deposit == Slot::Missing)
            && self.deposit.is_some()
            && self.deposit != deposit
        {
            self.vault = Vault::None;
            self.deposit = None;
        }
        if self.challenge.as_ref().is_some_and(|c| c.keys != *keys) {
            self.challenge = None;
            self.devices = ConnectedDevices::NotRegistered;
        }
        if self
            .revouch
            .as_ref()
            .is_some_and(|challenge| !challenge.is_for(keys))
        {
            self.revouch = None;
        }
    }
}

/// Whether the vault's entry in a computer's module catalog lists
/// `capability` among what it provides. Only a running vault the daemon
/// verified counts, and a missing catalog advertises nothing.
fn vault_advertises(catalog: Option<&subc_client_rs::CatalogList>, capability: &str) -> bool {
    catalog.is_some_and(|catalog| {
        catalog.modules.iter().any(|module| {
            module.module_id == Op::VaultPhoneKeysRegister.module()
                && module.is_running()
                && module.nonce_verified
                && module.capabilities.as_ref().is_some_and(|capabilities| {
                    capabilities
                        .provides
                        .iter()
                        .any(|provided| provided == capability)
                })
        })
    })
}

/// What this computer's own vault advertises, by the daemon connection its
/// module catalog was read on. Another connection may reach another vault,
/// so what an earlier one advertised says nothing about the current one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalVault {
    link: Option<u64>,
    binds_connect_refs: bool,
    moves_sign_ins: bool,
    deletes_elsewhere: bool,
    edits_secrets: bool,
    takes_access_requests: bool,
    transfers_recovery_key: bool,
    asks_to_give_recovery_key: bool,
}

impl LocalVault {
    /// The module catalog read on the connection numbered `link`, or none
    /// when that read failed. While the catalog is being read again there is
    /// nothing to say here: the last one read on the connection stands until
    /// then. True when what the vault advertises changed.
    pub fn observe(&mut self, link: u64, catalog: Option<&subc_client_rs::CatalogList>) -> bool {
        let before = std::mem::replace(
            self,
            Self {
                link: Some(link),
                binds_connect_refs: vault_advertises(catalog, "connect-ref-bound/v1"),
                moves_sign_ins: vault_advertises(catalog, "login-move/v1"),
                deletes_elsewhere: vault_advertises(catalog, "secret-delete-elsewhere/v1")
                    && catalog.is_some_and(|catalog| {
                        crate::wire::served::serves(catalog, Op::VaultSecretDelete)
                    }),
                edits_secrets: vault_advertises(catalog, crate::wire::secrets::edit::FEATURE),
                takes_access_requests: catalog.is_some_and(|catalog| {
                    crate::wire::served::serves(catalog, Op::VaultAccessRequest)
                }),
                transfers_recovery_key: catalog.is_some_and(recovery_transfer_served),
                asks_to_give_recovery_key: vault_advertises(
                    catalog,
                    crate::recovery_transfer_card::CAPABILITY,
                ),
            },
        );
        *self != before
    }

    /// Whether the vault reached over the current connection `link` saves at
    /// most one key under a connection reference and refuses a second.
    /// False while its catalog hasn't been read on that connection.
    pub fn binds_connect_refs(&self, link: Option<u64>) -> bool {
        link.is_some() && self.link == link && self.binds_connect_refs
    }

    /// The vault on this connection can check the person before giving its recovery key.
    pub fn asks_to_give_recovery_key(&self, link: Option<u64>) -> bool {
        link.is_some() && self.link == link && self.asks_to_give_recovery_key
    }

    /// Whether the vault reached over the current connection `link` can let
    /// another of the person's computers keep a sign-in that it keeps.
    /// False while its catalog hasn't been read on that connection.
    pub fn moves_sign_ins(&self, link: Option<u64>) -> bool {
        link.is_some() && self.link == link && self.moves_sign_ins
    }

    /// Older vaults also offer secret.delete, but only for their own secrets.
    pub fn deletes_elsewhere(&self, link: Option<u64>) -> bool {
        link.is_some() && self.link == link && self.deletes_elsewhere
    }

    pub fn edits_secrets(&self, link: Option<u64>) -> bool {
        link.is_some() && self.link == link && self.edits_secrets
    }

    /// The same by the vault's last word, on whichever connection that came:
    /// for what stays on the screen while a connection comes back. Nothing is
    /// sent on it.
    pub fn moved_sign_ins(&self) -> bool {
        self.moves_sign_ins
    }

    /// Whether the vault reached over the current connection `link` takes a
    /// request to give a part of CortexKit a permission
    /// ([`crate::wire::access_request`]). It has no capability for that: its
    /// entry in the module catalog lists the operation.
    pub fn takes_access_requests(&self, link: Option<u64>) -> bool {
        link.is_some() && self.link == link && self.takes_access_requests
    }

    pub fn transfers_recovery_key(&self, link: Option<u64>) -> bool {
        link.is_some() && self.link == link && self.transfers_recovery_key
    }
}

fn recovery_transfer_served(catalog: &subc_client_rs::CatalogList) -> bool {
    use subc_protocol::manifest::ProviderRole;
    let mut vaults = catalog
        .modules
        .iter()
        .filter(|module| module.module_id == crate::wire::recovery::VAULT && module.is_running());
    let Some(vault) = vaults
        .next()
        .filter(|vault| vault.nonce_verified && vaults.next().is_none())
    else {
        return false;
    };
    if vault
        .roles
        .iter()
        .any(|role| matches!(role, ProviderRole::ManagementSurface { .. }))
    {
        [
            Op::VaultRecoveryTransferStatus,
            Op::VaultRecoveryTransferStart,
            Op::VaultRecoveryTransferCancel,
        ]
        .into_iter()
        .all(|op| crate::wire::served::serves(catalog, op))
    } else {
        vault_advertises(Some(catalog), crate::wire::recovery::transfer::CAPABILITY)
    }
}

/// One set of records for an app's shared approval and deposit key slots.
pub struct Rules {
    pub keys: Keys,
    /// The key store was really looked at: until then `keys` holds only what
    /// these rules started from.
    keys_seen: bool,
    records: BTreeMap<String, Record>,
    /// This computer's own registration, beside the paired computers'.
    local: local::Local,
    /// The binding number of the link to each paired computer selected now
    /// ([`Self::observe_links`]).
    links: BTreeMap<String, u64>,
    /// The deletion of both keys once nothing uses them, while it is
    /// planned or under way ([`Self::queue_cleanup`]).
    deletion: Option<lifetime::Deletion>,
    origin: Arc<()>,
    sequence: u64,
    pairing_sequence: u64,
    approval_revision: u64,
}

impl Rules {
    pub fn new(keys: Keys) -> Self {
        Self {
            keys,
            keys_seen: false,
            records: BTreeMap::new(),
            local: local::Local::default(),
            links: BTreeMap::new(),
            deletion: None,
            origin: Arc::new(()),
            sequence: 0,
            pairing_sequence: 0,
            approval_revision: 0,
        }
    }

    /// Add or replace one computer's pairing, without touching the shared keys.
    pub fn pair(&mut self, pairing: Pairing) {
        if self
            .records
            .get(&pairing.computer)
            .is_some_and(|record| record.pairing == pairing)
        {
            return;
        }
        let incarnation = self.next_pairing_incarnation();
        if let Some(record) = self.records.get_mut(&pairing.computer)
            && record.pairing.pairing_id == pairing.pairing_id
            && record.pairing.remote_static_key == pairing.remote_static_key
        {
            record.pairing.device_key = pairing.device_key;
            record.needs_status |= record.devices == ConnectedDevices::Registered;
            record.forget_permission();
            record.grant = PairedRegistration::new(incarnation);
        } else {
            self.records
                .insert(pairing.computer.clone(), Record::new(pairing, incarnation));
        }
    }

    pub fn unpair(&mut self, computer: &str) {
        if self.records.remove(computer).is_some() {
            self.next_pairing_incarnation();
        }
    }

    /// Refresh the public slot observations before applying a result that could
    /// advance setup. If another setup made a missing key, all live attempts
    /// that authorized creation may bind the stored result, never a replacement.
    pub fn observe_keys(&mut self, keys: Keys) {
        if keys.approval != self.keys.approval {
            binding::advance_revision(&mut self.approval_revision);
        }
        for record in self.records.values_mut() {
            if keys.approval != self.keys.approval {
                record.version += 1;
                record.grant.advance();
            }
            record.sync_keys(&keys);
            let current = match record.pending.as_mut().map(|p| &mut p.flight) {
                Some(Flight::Key(_, _, expected)) => {
                    let current = expected.approval.can_observe(&keys.approval)
                        && expected.deposit.can_observe(&keys.deposit);
                    if current {
                        expected.clone_from(&keys);
                    }
                    current
                }
                Some(
                    Flight::Confirm(expected)
                    | Flight::Status(Some(expected))
                    | Flight::Vault(expected),
                ) => *expected == keys,
                Some(Flight::Status(None)) => self.keys.approval == keys.approval,
                // Set up again names only the approval key.
                Some(Flight::Revouch(expected)) => keys.approval.found() == Some(expected),
                // Removing names no key, and a permission read is matched
                // to the key held when it answers, so what the store holds
                // can't make either stale.
                Some(Flight::Remove | Flight::Permission(_)) | None => true,
            };
            if !current {
                record.abandon();
            }
        }
        self.local_keys_observed(&keys);
        self.keys = keys;
        self.keys_seen = true;
    }

    /// Whether this computer's key store was looked at and holds no approval
    /// key.
    pub fn no_approval_key(&self) -> bool {
        self.keys_seen && self.keys.approval == Slot::Missing
    }

    pub fn connected_devices(&self, computer: &str) -> Option<ConnectedDevices> {
        let record = self.records.get(computer)?;
        if record.waiting_for_store
            || record.needs_status
            || matches!(self.keys.approval, Slot::Blocked(_) | Slot::HalfMade(_))
        {
            Some(ConnectedDevices::Unknown)
        } else {
            Some(record.devices.clone())
        }
    }

    /// Last-known vault state. Use [`Self::vault_binding`] before approving a
    /// paired vault card: readiness also needs verified registration and both
    /// current keys.
    pub fn vault(&self, computer: &str) -> Option<&Vault> {
        Some(&self.records.get(computer)?.vault)
    }

    pub fn last_known_facts(&self, computer: &str) -> Option<&RegisteredFacts> {
        self.records.get(computer)?.facts.as_ref()
    }

    pub fn setup_failure(&self, computer: &str) -> Option<KeyFailure> {
        self.records.get(computer)?.setup_failure
    }

    pub fn presence_binding(&self, computer: &str) -> Option<PresenceBinding> {
        if self.connected_devices(computer)? != ConnectedDevices::Registered {
            return None;
        }
        let record = &self.records[computer];
        let approval_key = self.keys.approval.found()?;
        let facts = record.facts.as_ref()?;
        if record.approval != Some(approval_key.fingerprint())
            || !record.pairing.matches(&facts.pairing)
        {
            return None;
        }
        Some(PresenceBinding {
            computer: computer.into(),
            facts: facts.clone(),
            approval_key: approval_key.clone(),
        })
    }

    pub fn vault_binding(&self, computer: &str) -> Option<VaultBinding> {
        let record = self.records.get(computer)?;
        let deposit_fingerprint = fingerprint(self.keys.deposit.found()?);
        if record.conflict
            || record.vault != Vault::Ready
            || record.deposit != Some(deposit_fingerprint)
        {
            return None;
        }
        Some(VaultBinding {
            presence: self.presence_binding(computer)?,
            deposit_fingerprint,
        })
    }

    /// The next step, not a permission to run it. Failed writes and held or
    /// unknown vault results stop here until a person presses setup again.
    pub fn step(&self, computer: &str) -> Step {
        let Some(record) = self.records.get(computer) else {
            return Step::Nothing;
        };
        if record.pending.is_some() || record.waiting_for_store {
            return Step::Nothing;
        }
        if (record.needs_status || record.devices == ConnectedDevices::ConfirmOutcomeUnknown)
            && !matches!(self.keys.approval, Slot::HalfMade(_))
        {
            return if self.keys.approval.found().is_some() {
                Step::ReadStatus
            } else {
                Step::Nothing
            };
        }
        if record.conflict
            || record.setup_failure.is_some()
            || self.slot_failure(computer).is_some()
        {
            return Step::Nothing;
        }
        if matches!(record.devices, ConnectedDevices::Failed(_)) {
            return Step::Nothing;
        }
        if self.keys.approval.found().is_none() || self.keys.deposit.found().is_none() {
            return Step::MakeKey;
        }
        match record.devices {
            ConnectedDevices::NotRegistered | ConnectedDevices::RegisteredElsewhere(_) => {
                Step::Confirm
            }
            ConnectedDevices::TypedConfirmationNeeded => Step::ConfirmWithToken,
            ConnectedDevices::Registered if self.vault(computer) == Some(&Vault::None) => {
                Step::RegisterWithVault
            }
            _ => Step::Nothing,
        }
    }

    pub fn confirmation_summary(&self, computer: &str) -> Option<&str> {
        Some(&self.records.get(computer)?.challenge.as_ref()?.summary)
    }

    pub fn expire_tokens(&mut self, now: Instant) {
        self.expire_local(now);
        self.expire_setup_again(now);
        for record in self.records.values_mut() {
            if record
                .challenge
                .as_ref()
                .is_some_and(|challenge| now >= challenge.expires)
            {
                record.challenge = None;
                record.devices = ConnectedDevices::NotRegistered;
            }
        }
    }

    pub fn prepare_setup(&self, computer: &str) -> Option<PreparedSetup> {
        let record = self.records.get(computer)?;
        // Set up again's typed confirmation is the one change waiting there.
        // While the keys are being deleted, set-up waits for the look at the
        // store that follows.
        if record.pending.is_some()
            || record.waiting_for_store
            || record.revouch.is_some()
            || self.deleting()
        {
            return None;
        }
        let start = if let Some(challenge) = &record.challenge {
            Start::Token(challenge.ticket.clone())
        } else if record.resumes_with_status() && !matches!(self.keys.approval, Slot::HalfMade(_)) {
            Start::ReadOnly
        } else if record.conflict || self.vault_binding(computer).is_some() {
            return None;
        } else {
            Start::Work
        };
        Some(PreparedSetup {
            pairing: record.pairing.clone(),
            keys: self.keys.clone(),
            start,
        })
    }

    /// A retry uses the registered approval key as it stands. It cannot
    /// make keys, confirm them again or go on to the vault from a later read.
    pub fn prepare_vault_retry(&self, computer: &str) -> Option<PreparedSetup> {
        let record = self.records.get(computer)?;
        self.presence_binding(computer)?;
        self.keys.deposit.found()?;
        if record.pending.is_some()
            || record.waiting_for_store
            || record.needs_status
            || record.challenge.is_some()
            || record.revouch.is_some()
            || self.deleting()
            || !matches!(
                record.vault,
                Vault::None | Vault::OutcomeUnknown | Vault::Conflict | Vault::Failed(_)
            )
        {
            return None;
        }
        Some(PreparedSetup {
            pairing: record.pairing.clone(),
            keys: self.keys.clone(),
            start: Start::VaultRetry(record.version),
        })
    }

    /// Validate and consume the press before reserving any new action. Reject a
    /// prepared challenge even if a fresh confirm would have the same operation.
    pub fn start_setup(
        &mut self,
        prepared: PreparedSetup,
        gate: &mut Gate,
        now: Instant,
    ) -> Result<Option<Action>, SetupError> {
        self.expire_tokens(now);
        let computer = prepared.pairing.computer.as_str();
        let current = if matches!(prepared.start, Start::VaultRetry(_)) {
            self.prepare_vault_retry(computer)
        } else {
            self.prepare_setup(computer)
        };
        let operation = current.as_ref().unwrap_or(&prepared).operation();
        gate.consume(&operation, now).map_err(SetupError::Gate)?;
        let Some(current) = current.filter(|current| {
            current.pairing == prepared.pairing
                && current.keys == prepared.keys
                && current.start == prepared.start
        }) else {
            return Err(SetupError::Stale);
        };
        if current.start == Start::ReadOnly {
            return Ok(self.read_status(computer));
        }
        if matches!(current.start, Start::VaultRetry(_)) {
            return Ok(self.register_vault_with_retry(computer, true));
        }
        if let Some(error) = self.slot_failure(computer) {
            self.records.get_mut(computer).unwrap().setup_failure = Some(error);
            return Err(SetupError::Key(error));
        }
        let record = self.records.get_mut(computer).unwrap();
        record.setup_failure = None;
        // This press asks for itself; a yes given earlier has no part in it.
        record.window = None;
        if matches!(current.start, Start::Token(_)) {
            let challenge = self
                .records
                .get_mut(computer)
                .unwrap()
                .challenge
                .take()
                .unwrap();
            return Ok(Some(self.confirm(
                computer,
                current.keys,
                Some(&challenge.token),
            )));
        }
        Ok(self.advance_setup(computer))
    }

    /// Check status without authorizing any follow-up writes.
    pub fn read_status(&mut self, computer: &str) -> Option<Action> {
        let record = self.records.get(computer)?;
        if record.pending.is_some()
            || record.challenge.is_some()
            || record.waiting_for_store
            || self.keys.approval.found().is_none()
        {
            return None;
        }
        Some(self.status(computer, None))
    }

    /// Drop the remaining press. A dispatched write with no reply retains an
    /// unknown outcome rather than going back to a definitely unsent state.
    pub fn cancel(&mut self, ticket: &Ticket) {
        if self.flight(ticket).is_some() {
            self.records.get_mut(&ticket.computer).unwrap().abandon();
        } else if let Some(record) = self.records.get_mut(&ticket.computer)
            && record
                .challenge
                .as_ref()
                .is_some_and(|challenge| &challenge.ticket == ticket)
        {
            record.challenge = None;
            record.devices = ConnectedDevices::NotRegistered;
        }
    }

    /// The person turned down a typed confirmation Connected Devices asked
    /// for: its token goes, nothing was sent, and set-up starts over.
    pub fn cancel_confirmation(&mut self, computer: &str) {
        if let Some(record) = self.records.get_mut(computer)
            && record.challenge.take().is_some()
        {
            record.devices = ConnectedDevices::NotRegistered;
        }
    }

    /// Whether a paired computer's action with `ticket` is still the one
    /// out there. An answer for any other, such as a read set aside when the
    /// link was replaced, settles nothing and says nothing worth keeping.
    pub fn is_out(&self, ticket: &Ticket) -> bool {
        self.flight(ticket).is_some()
    }

    /// Why set-up for `computer` can't use the slots now. A half-made key is
    /// deleted and made again only when nothing else may rely on it: a key
    /// some record names, or one this computer or another paired computer
    /// may hold, counts as failed rather than as missing.
    fn slot_failure(&self, computer: &str) -> Option<KeyFailure> {
        fn failure<K>(
            slot: &Slot<K>,
            protected: impl FnOnce(Option<Fingerprint>) -> bool,
        ) -> Option<KeyFailure> {
            match slot {
                Slot::Blocked(error) => Some(*error),
                Slot::HalfMade(public) if protected(*public) => Some(KeyFailure::Backend),
                _ => None,
            }
        }
        let others = !self.repair_is_safe(computer);
        let approval_named = |key: Fingerprint| {
            let hex = hex::encode(key);
            self.records.values().any(|r| {
                r.approval == Some(key)
                    || r.facts
                        .as_ref()
                        .is_some_and(|facts| facts.approval_key_fingerprint == hex)
                    || matches!(&r.devices, ConnectedDevices::RegisteredElsewhere(other) if other == &hex)
            })
        };
        let deposit_named =
            |key: Fingerprint| self.records.values().any(|r| r.deposit == Some(key));
        failure(&self.keys.approval, |public| {
            others || public.is_some_and(approval_named)
        })
        .or_else(|| {
            failure(&self.keys.deposit, |public| {
                others || public.is_some_and(deposit_named)
            })
        })
    }

    fn ticket(&mut self, computer: &str, epoch: Option<u64>) -> Ticket {
        self.sequence = self
            .sequence
            .checked_add(1)
            .expect("registration attempt overflow");
        Ticket {
            origin: self.origin.clone(),
            number: self.sequence,
            computer: computer.into(),
            epoch,
            link: None,
        }
    }

    /// A paired computer's one action. A status read is bound to the link
    /// selected for that computer now, and Set up again's confirmation to
    /// the connection to this computer.
    fn issue(&mut self, computer: &str, flight: Flight) -> Ticket {
        let mut ticket = self.ticket(computer, None);
        let link = self.links.get(computer).copied();
        let epoch = self.local_epoch();
        let record = self.records.get_mut(computer).unwrap();
        if !matches!(flight, Flight::Status(None) | Flight::Permission(_)) {
            record.grant.set_read(None);
            record.grant.advance();
        }
        match &flight {
            Flight::Status(_) | Flight::Permission(_) => ticket.link = link,
            Flight::Revouch(_) => {
                ticket.epoch = epoch;
                record.holds_none = false;
            }
            // What that computer holds after a write is known only from a
            // fresh answer after it.
            Flight::Confirm(_) | Flight::Vault(_) | Flight::Remove => {
                record.holds_none = false;
                // The yes to a pairing counts only on the connection to this
                // computer it was given on.
                if record.on_pairings_yes {
                    ticket.epoch = epoch;
                }
            }
            Flight::Key(..) => {}
        }
        record.pending = Some(Pending {
            ticket: ticket.clone(),
            flight,
            live_read: None,
        });
        ticket
    }

    fn flight(&self, ticket: &Ticket) -> Option<&Flight> {
        let pending = self.records.get(&ticket.computer)?.pending.as_ref()?;
        (&pending.ticket == ticket).then_some(&pending.flight)
    }

    fn take_flight(&mut self, ticket: &Ticket) -> Flight {
        self.records
            .get_mut(&ticket.computer)
            .unwrap()
            .pending
            .take()
            .unwrap()
            .flight
    }

    fn confirm(&mut self, computer: &str, keys: Keys, token: Option<&ConfirmationToken>) -> Action {
        let record = self.records.get_mut(computer).unwrap();
        let key = keys.approval.found().unwrap();
        let device_key = &record.pairing.device_key;
        let window = record.window.take().filter(|_| token.is_none());
        let plan = match window {
            Some(window) => wire::approval_key_confirm_in(window, computer, device_key, key.wire()),
            None => wire::approval_key_confirm(computer, device_key, key.wire(), token),
        }
        .expect("checked approval key form");
        record.on_pairings_yes = window.is_some();
        record.approval = Some(key.fingerprint());
        record.devices = ConnectedDevices::Confirming;
        Action::Confirm(self.issue(computer, Flight::Confirm(keys)), plan)
    }

    fn status(&mut self, computer: &str, follow: Option<Keys>) -> Action {
        let record = self.records.get_mut(computer).unwrap();
        record.approval = self.keys.approval.found().map(ApprovalKey::fingerprint);
        Action::ReadStatus(
            self.issue(computer, Flight::Status(follow)),
            wire::consent_key_status(computer),
        )
    }

    fn advance_setup(&mut self, computer: &str) -> Option<Action> {
        let record = self.records.get(computer)?;
        if record.conflict || record.waiting_for_store {
            return None;
        }
        // A private-only half-slot can be repaired before there is a public
        // key to check. If the repair restored the old key, still verify it.
        if record.resumes_with_status() && self.keys.approval.found().is_some() {
            return self.read_status(computer);
        }
        if let Some(error) = self.slot_failure(computer) {
            self.records.get_mut(computer).unwrap().setup_failure = Some(error);
            return None;
        }
        fn action<K>(slot: &Slot<K>) -> Option<KeyAction> {
            match slot {
                Slot::Missing => Some(KeyAction::MakeIfAbsent),
                Slot::HalfMade(public) => Some(KeyAction::RepairHalfMade(*public)),
                Slot::Found(_) | Slot::Blocked(_) => None,
            }
        }
        let missing = action(&self.keys.approval)
            .map(|a| (KeyKind::Approval, a))
            .or_else(|| action(&self.keys.deposit).map(|a| (KeyKind::Deposit, a)));
        if let Some((kind, action)) = missing {
            let ticket = self.issue(computer, Flight::Key(kind, action, self.keys.clone()));
            return Some(Action::Key(ticket, kind, action));
        }
        if self.presence_binding(computer).is_some() {
            self.register_vault(computer)
        } else {
            Some(self.confirm(computer, self.keys.clone(), None))
        }
    }

    fn register_vault(&mut self, computer: &str) -> Option<Action> {
        self.register_vault_with_retry(computer, false)
    }

    fn register_vault_with_retry(&mut self, computer: &str, retry: bool) -> Option<Action> {
        let binding = self.presence_binding(computer)?;
        let deposit = self.keys.deposit.found()?;
        let record = self.records.get_mut(computer)?;
        if !(retry && record.vault == Vault::Conflict)
            && ((!retry && record.conflict)
                || !matches!(
                    record.vault,
                    Vault::None | Vault::OutcomeUnknown | Vault::Held | Vault::Failed(_)
                ))
        {
            return None;
        }
        let plan = wire::phone_keys_register(computer, deposit, binding.approval_key.wire())
            .expect("checked approval key form");
        record.deposit = Some(fingerprint(deposit));
        record.vault = Vault::Registering;
        Some(Action::RegisterWithVault(
            self.issue(computer, Flight::Vault(self.keys.clone())),
            plan,
        ))
    }

    /// Apply the public key returned by the store's make-if-absent or combined
    /// repair. If a fresh observation already names another key, stop setup.
    pub fn key_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<MadeKey, KeyFailure>,
    ) -> Option<Action> {
        let Some(Flight::Key(kind, ..)) = self.flight(ticket) else {
            return None;
        };
        let kind = *kind;
        self.take_flight(ticket);
        fn install<K: PartialEq>(slot: &mut Slot<K>, key: K) -> Result<(), KeyFailure> {
            match slot {
                Slot::Found(current) if *current == key => Ok(()),
                Slot::Missing | Slot::HalfMade(_) => {
                    *slot = Slot::Found(key);
                    Ok(())
                }
                _ => Err(KeyFailure::Backend),
            }
        }
        let mut keys = self.keys.clone();
        let result = result.and_then(|key| match (kind, key) {
            (KeyKind::Approval, MadeKey::Approval(key)) => install(&mut keys.approval, key),
            (KeyKind::Deposit, MadeKey::Deposit(key)) => install(&mut keys.deposit, key),
            _ => Err(KeyFailure::Backend),
        });
        if let Err(error) = result {
            let record = self.records.get_mut(&ticket.computer).unwrap();
            record.setup_failure = Some(error);
            record.window = None;
            return None;
        }
        self.observe_keys(keys);
        self.advance_setup(&ticket.computer)
    }

    /// A confirmation answered: set-up's, or Set up again's. Only the one
    /// that is out counts. A receipt naming another pairing or key than the
    /// one submitted settles it with nothing installed and nothing more
    /// sent; what the computer holds is left to be read. After a receipt the
    /// vault registration follows when it can, and otherwise a read for
    /// permissions, as a receipt is not a read.
    pub fn confirm_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<ConfirmReply, Failure<ConfirmRefusal>>,
        now: Instant,
    ) -> Option<Action> {
        match self.flight(ticket) {
            Some(Flight::Confirm(_)) => {}
            Some(Flight::Revouch(key)) => {
                let key = key.clone();
                return self.setup_again_finished(ticket, key, result, now);
            }
            _ => return None,
        }
        let computer = ticket.computer.as_str();
        self.take_flight(ticket);
        let record = self.records.get_mut(computer).unwrap();
        record.version += 1;
        let on_pairings_yes = std::mem::take(&mut record.on_pairings_yes);
        if let Ok(
            ConfirmReply::Registered(facts)
            | ConfirmReply::AlreadyRegistered(facts)
            | ConfirmReply::Replaced(facts),
        ) = &result
            && (!record.pairing.matches(&facts.pairing)
                || record
                    .approval
                    .is_none_or(|key| hex::encode(key) != facts.approval_key_fingerprint))
        {
            record.devices = ConnectedDevices::ConfirmOutcomeUnknown;
            record.fleet = permission::Fleet::Unconfirmed(permission::Write::Setup);
            return None;
        }
        match result {
            Ok(
                ConfirmReply::Registered(facts)
                | ConfirmReply::AlreadyRegistered(facts)
                | ConfirmReply::Replaced(facts),
            ) => {
                record.devices = ConnectedDevices::Registered;
                record.facts = Some(facts);
                record.observed = true;
                self.register_vault(computer).or_else(|| {
                    Some(self.permission_read(computer, PermissionRead::SetupSettlement))
                })
            }
            Err(Failure::Refused(ConfirmRefusal::OutcomeUnknown)) => {
                record.devices = ConnectedDevices::ConfirmOutcomeUnknown;
                record.fleet = permission::Fleet::Unconfirmed(permission::Write::Setup);
                Some(self.status(computer, Some(self.keys.clone())))
            }
            Err(Failure::Refused(ConfirmRefusal::TypedConfirmationRequired { token, summary }))
                if summary_is_showable(&summary, summary::TYPED_CONFIRMATION_CODE) =>
            {
                record.devices = ConnectedDevices::TypedConfirmationNeeded;
                record.challenge = Some(Challenge {
                    ticket: ticket.clone(),
                    keys: self.keys.clone(),
                    token,
                    summary,
                    expires: now + Duration::from_secs(120),
                });
                None
            }
            // The yes to the pairing no longer counts, or its connection was
            // gone before this went out. Nothing was asked or sent, and
            // nothing went wrong that the person has to know, so set-up is
            // offered as if this had never been tried.
            Err(Failure::Refused(ConfirmRefusal::ConfirmationStale) | Failure::Unreachable)
                if on_pairings_yes =>
            {
                record.devices = ConnectedDevices::NotRegistered;
                None
            }
            // A confirmation the person can't be shown whole is one they
            // can't give: it counts as refused.
            Err(Failure::Refused(ConfirmRefusal::TypedConfirmationRequired { .. })) => {
                record.devices = ConnectedDevices::Failed(DeviceFailure::Confirm(
                    Failure::Refused(ConfirmReason::ConfirmationRefused),
                ));
                None
            }
            Err(error) => {
                record.devices =
                    ConnectedDevices::Failed(DeviceFailure::Confirm(confirm_failure(error)));
                None
            }
        }
    }

    /// A status read answered, or failed. Only the read that is out counts.
    /// A reply about another pairing settles it with nothing installed and
    /// nothing more sent, and what the computer holds is left to be read.
    /// What a read says for permissions counts only if it went over the link
    /// selected now ([`Self::permission`]). After set-up's answer was lost,
    /// a read that finds this desktop's key goes on to the vault; when the
    /// vault holds the keys already, a read for permissions follows unless
    /// this read already counts for them in full.
    pub fn status_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<StatusObservation, Failure<StatusRefusal>>,
    ) -> Option<Action> {
        if self.live_paired_read(ticket).is_some() {
            return None;
        }
        self.finish_paired_status(ticket, result, None)
    }

    fn finish_paired_status(
        &mut self,
        ticket: &Ticket,
        result: Result<StatusObservation, Failure<StatusRefusal>>,
        read: Option<PairedRead>,
    ) -> Option<Action> {
        let follow = match self.flight(ticket) {
            Some(Flight::Status(follow)) => follow.is_some(),
            Some(Flight::Permission(_)) => return self.permission_finished(ticket, result, read),
            _ => return None,
        };
        let computer = ticket.computer.as_str();
        let current = ticket.link.is_some() && self.links.get(computer) == ticket.link.as_ref();
        self.take_flight(ticket);
        let record = self.records.get_mut(computer).unwrap();
        record.version += 1;
        if current {
            record.observe_fleet(&result, read.map(|read| read.proven(ticket)));
        }
        let pairing = match &result {
            Ok(observation) => match &observation.reply {
                StatusReply::Registered(facts) => Some(&facts.pairing),
                StatusReply::None(pairing) => Some(pairing),
            },
            Err(_) => None,
        };
        if pairing.is_some_and(|facts| !record.pairing.matches(facts)) {
            return None;
        }
        record.needs_status = false;
        record.observed |= result.is_ok();
        match result.map(|observation| observation.reply) {
            Ok(StatusReply::Registered(facts))
                if record
                    .approval
                    .is_some_and(|key| hex::encode(key) == facts.approval_key_fingerprint) =>
            {
                record.devices = ConnectedDevices::Registered;
                record.facts = Some(facts);
                if follow {
                    let counted = current
                        && matches!(record.fleet, permission::Fleet::Read { device: true, .. });
                    return self.register_vault(computer).or_else(|| {
                        (!counted).then(|| {
                            self.permission_read(computer, PermissionRead::SetupSettlement)
                        })
                    });
                }
            }
            Ok(StatusReply::Registered(facts)) => {
                record.devices =
                    ConnectedDevices::RegisteredElsewhere(facts.approval_key_fingerprint);
            }
            Ok(StatusReply::None(_)) => record.devices = ConnectedDevices::NotRegistered,
            Err(error) => {
                record.devices = ConnectedDevices::Failed(DeviceFailure::ReadStatus(error))
            }
        }
        None
    }

    /// The vault registration answered. Whatever it said, set-up then reads
    /// what the computer holds for permissions, once, as the confirmation's
    /// answer was not a read of that.
    pub fn vault_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<PhoneKeysReply, Failure<PhoneKeysRefusal>>,
    ) -> Option<Action> {
        if !matches!(self.flight(ticket), Some(Flight::Vault(_))) {
            return None;
        }
        self.take_flight(ticket);
        let record = self.records.get_mut(&ticket.computer).unwrap();
        record.version += 1;
        record.vault = match result {
            Ok(
                PhoneKeysReply::Stored | PhoneKeysReply::AlreadyStored | PhoneKeysReply::Replaced,
            ) => {
                record.conflict = false;
                Vault::Ready
            }
            Err(Failure::Refused(PhoneKeysRefusal::PhoneKeyConflict)) => {
                record.conflict = true;
                Vault::Conflict
            }
            Err(Failure::Refused(
                PhoneKeysRefusal::ApprovalKeyUnproven | PhoneKeysRefusal::PhoneNotRegistered,
            )) => {
                record.reset_devices();
                Vault::None
            }
            // A named hold is an answer, and a plain `fed_not_exposed` from an
            // older computer is still read as one. Neither warrants an
            // automatic retry; only a new set-up press asks the vault again.
            Err(Failure::Refused(PhoneKeysRefusal::NotExposed | PhoneKeysRefusal::VaultHeld)) => {
                Vault::Held
            }
            Err(Failure::Refused(PhoneKeysRefusal::OutcomeUnknown)) => Vault::OutcomeUnknown,
            Err(error) => Vault::Failed(error),
        };
        Some(self.permission_read(&ticket.computer, PermissionRead::SetupSettlement))
    }

    /// Apply a status read the caller made outside these rules, such as the
    /// one that told it the pairing's facts before [`Self::pair`]. It changes
    /// nothing while an action is out or a typed confirmation waits, and a
    /// reply for another pairing is ignored. It starts nothing.
    pub fn observe_status(&mut self, computer: &str, reply: &StatusReply) {
        let approval = self.keys.approval.found().map(ApprovalKey::fingerprint);
        let Some(record) = self.records.get_mut(computer) else {
            return;
        };
        let pairing = match reply {
            StatusReply::Registered(facts) => &facts.pairing,
            StatusReply::None(pairing) => pairing,
        };
        if record.pending.is_some()
            || record.challenge.is_some()
            || record.waiting_for_store
            || !record.pairing.matches(pairing)
        {
            return;
        }
        record.invalidate_unticketed_grant_read();
        record.observed = true;
        record.needs_status = false;
        match reply {
            StatusReply::Registered(facts)
                if approval
                    .is_some_and(|key| hex::encode(key) == facts.approval_key_fingerprint) =>
            {
                record.approval = approval;
                record.devices = ConnectedDevices::Registered;
                record.facts = Some(facts.clone());
            }
            StatusReply::Registered(facts) => {
                record.devices =
                    ConnectedDevices::RegisteredElsewhere(facts.approval_key_fingerprint.clone());
            }
            StatusReply::None(_) => {
                // A set-up refusal stays to be read; only a state that says a
                // key may be there goes back to none.
                if matches!(
                    record.devices,
                    ConnectedDevices::Registered
                        | ConnectedDevices::RegisteredElsewhere(_)
                        | ConnectedDevices::Unknown
                        | ConnectedDevices::ConfirmOutcomeUnknown
                ) {
                    record.reset_devices();
                }
            }
        }
    }

    /// What is under way for a computer, for words such as "Setting up…".
    /// A status read made on its own, such as after a removal whose answer
    /// was lost, only checks what that computer holds.
    /// Set up again and a press's read for permissions leave the registration
    /// the presence and vault cards rely on as it is, so neither shows here;
    /// [`Self::permission`] says they are under way.
    pub fn busy(&self, computer: &str) -> Option<Busy> {
        let pending = self.records.get(computer)?.pending.as_ref()?;
        Some(match pending.flight {
            Flight::Remove => Busy::TurningOff,
            Flight::Status(None) => Busy::Checking,
            Flight::Revouch(_) | Flight::Permission(_) => return None,
            Flight::Key(..) | Flight::Confirm(_) | Flight::Status(Some(_)) | Flight::Vault(_) => {
                Busy::SettingUp
            }
        })
    }

    /// Why the last Turn off for this computer didn't go through.
    pub fn turn_off_failure(&self, computer: &str) -> Option<&Failure<RemoveRefusal>> {
        self.records.get(computer)?.turn_off_failure.as_ref()
    }

    /// Pure preparation for Turn off: only while this desktop's current key
    /// is registered there and nothing else is under way.
    pub fn prepare_turn_off(&self, computer: &str) -> Option<PreparedTurnOff> {
        let record = self.records.get(computer)?;
        if record.pending.is_some()
            || self.connected_devices(computer)? != ConnectedDevices::Registered
        {
            return None;
        }
        Some(PreparedTurnOff {
            pairing: record.pairing.clone(),
            approval: self.keys.approval.found()?.fingerprint(),
        })
    }

    /// Consume the press, then issue the one removal. Turn off only narrows
    /// what this desktop may do, so it asks for no check of the person.
    pub fn start_turn_off(
        &mut self,
        prepared: PreparedTurnOff,
        gate: &mut Gate,
        now: Instant,
    ) -> Result<Action, SetupError> {
        let computer = prepared.pairing.computer.clone();
        let current = self.prepare_turn_off(&computer);
        let operation = current.as_ref().unwrap_or(&prepared).operation();
        gate.consume(&operation, now).map_err(SetupError::Gate)?;
        if current.is_none_or(|current| current != prepared) {
            return Err(SetupError::Stale);
        }
        let record = self.records.get_mut(&computer).unwrap();
        record.turn_off_failure = None;
        // Set up again's typed confirmation would vouch for the key being
        // removed: it goes, with nothing sent.
        record.end_setup_again();
        let ticket = self.issue(&computer, Flight::Remove);
        Ok(Action::Remove(ticket, wire::consent_key_remove(&computer)))
    }

    /// Settle the removal. Removed, or none there, leaves the computer with
    /// no key for this desktop; a refusal or a lost answer keeps everything
    /// as it was here and says why. True when the computer holds no key now.
    pub fn remove_finished(
        &mut self,
        ticket: &Ticket,
        result: Result<RemoveReply, Failure<RemoveRefusal>>,
    ) -> bool {
        if !matches!(self.flight(ticket), Some(Flight::Remove)) {
            return false;
        }
        self.take_flight(ticket);
        let record = self.records.get_mut(&ticket.computer).unwrap();
        match result {
            Ok(RemoveReply::Removed | RemoveReply::None) => {
                record.reset_devices();
                record.approval = None;
                record.deposit = None;
                record.observed = true;
                record.turn_off_failure = None;
                // The computer's own answer says it holds no key of this
                // desktop now.
                record.holds_none = true;
                // What was read before describes a registration that is
                // gone; the next read says what permissions can rely on.
                record.fleet = permission::Fleet::Unread;
                record.version += 1;
                true
            }
            Err(error) => {
                record.turn_off_failure = Some(error);
                false
            }
        }
    }

    /// Whether any paired computer but `except` may still hold this
    /// desktop's keys, by what is recorded for it. `paired` names every
    /// computer paired now; one with no record counts as holding them, as
    /// does one whose state isn't settled.
    pub fn others_may_hold_keys<'a>(
        &self,
        except: &str,
        paired: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        let records = self.records.keys().map(String::as_str);
        paired
            .into_iter()
            .filter(|computer| *computer != except)
            .any(|computer| self.records.get(computer).is_none_or(Record::may_hold_key))
            || records
                .filter(|computer| *computer != except)
                .any(|computer| self.records[computer].may_hold_key())
    }
}

/// What is under way for one computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    SettingUp,
    TurningOff,
    /// Reading what the computer holds for this desktop, with no write.
    Checking,
}

/// Pure preparation for a Turn off press: which pairing, and which of this
/// desktop's keys it removes there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedTurnOff {
    pairing: Pairing,
    approval: Fingerprint,
}

impl PreparedTurnOff {
    pub fn operation(&self) -> Operation {
        Operation {
            kind: "approval_key.turn_off",
            target: components([&self.pairing.computer, &self.pairing.pairing_id]),
            choice: hex::encode(self.approval),
        }
    }
}

fn confirm_failure(error: Failure<ConfirmRefusal>) -> Failure<ConfirmReason> {
    let reason = match error {
        Failure::Unreachable => return Failure::Unreachable,
        Failure::Malformed => return Failure::Malformed,
        Failure::Cancelled => return Failure::Cancelled,
        Failure::Refused(reason) => reason,
    };
    Failure::Refused(match reason {
        ConfirmRefusal::AppOnly => ConfirmReason::AppOnly,
        ConfirmRefusal::NotEnrolled => ConfirmReason::NotEnrolled,
        ConfirmRefusal::NotPaired => ConfirmReason::NotPaired,
        ConfirmRefusal::PeerUnreachable { retryable } => {
            ConfirmReason::PeerUnreachable { retryable }
        }
        ConfirmRefusal::BadRequest => ConfirmReason::BadRequest,
        ConfirmRefusal::Busy => ConfirmReason::Busy,
        ConfirmRefusal::ConfirmationRefused => ConfirmReason::ConfirmationRefused,
        ConfirmRefusal::Unconfirmed { code, sentence, .. } => {
            ConfirmReason::Unconfirmed { code, sentence }
        }
        ConfirmRefusal::VouchRefused(reason) => ConfirmReason::VouchRefused(reason),
        ConfirmRefusal::ConfirmationStale => ConfirmReason::ConfirmationStale,
        ConfirmRefusal::Unknown(code) => ConfirmReason::Unknown(code),
        ConfirmRefusal::TypedConfirmationRequired { .. } | ConfirmRefusal::OutcomeUnknown => {
            unreachable!("continuations are not settled refusals")
        }
    })
}
