use std::{
    fmt,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

/// The keys computers are known by: the account lists each computer to pair
/// with by one.
pub use fed_core::identity::PublicKey;
use tokio::sync::watch;
use zeroize::Zeroizing;

use crate::{FedStore, KeyListCall, login::SignIn, signing_keys::SigningKeys};

use cortexkit_fed_client::AppVersion;
pub use cortexkit_fed_client::{OlderSide, remote_pairing::PairingTarget};
pub use link::{
    CatalogKind, CatalogOp, CatalogView, CatalogWatch, ChangeOrder, Link, LinkError, LinkWatch,
    PairedComputer, PairingLoss, PresenceReplyRoute, PresenceWatchMode,
};
pub use pairing::{
    Attempt, NotGrantedReason, PairingDetails, PairingFailure, PairingOutcome, PairingPrompt,
    PairingReceipt, PairingResponder, PairingSession, PairingStartError, PairingState,
    PairingStatus, PromptId, ProviderError,
};

mod dev;
mod link;
mod pairing;

/// The desktop platforms accepted by account enrollment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinPlatform {
    MacOs,
    Windows,
    Linux,
}

impl TryFrom<&str> for JoinPlatform {
    type Error = RuntimeError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "macos" => Ok(Self::MacOs),
            "windows" => Ok(Self::Windows),
            "linux" => Ok(Self::Linux),
            _ => Err(RuntimeError::InvalidPlatform),
        }
    }
}

/// The id of the account `account_jwt` signs in to, or none when it can't be
/// read as a token.
pub(crate) fn account_of(account_jwt: &str) -> Option<String> {
    dev::account_id(account_jwt)
}

/// The one-use sign-in handoff and the device details to publish.
pub struct JoinInput {
    proof: JoinProof,
    signed_in_at: Instant,
    platform: JoinPlatform,
    device_name: String,
}

enum JoinProof {
    SignIn {
        account_jwt: Zeroizing<String>,
        signin_context: Zeroizing<String>,
    },
    Companion {
        account: String,
        authorization: Zeroizing<String>,
        identity: CompanionKeys,
    },
}

/// Only the public parts of the saved app identity.
#[derive(PartialEq, Eq)]
pub struct CompanionKeys {
    pub device_key: String,
    pub ed25519_key: String,
}

impl CompanionKeys {
    fn of(key: &fed_core::identity::DeviceKeypair) -> Option<Self> {
        Some(Self {
            device_key: key.public().to_hex(),
            ed25519_key: key.cloud_signing_public_hex()?,
        })
    }
}

impl JoinInput {
    pub fn new(
        account_jwt: String,
        signin_context: String,
        signed_in_at: Instant,
        platform: JoinPlatform,
        device_name: String,
    ) -> Self {
        let account_jwt = Zeroizing::new(account_jwt);
        let signin_context = Zeroizing::new(signin_context);
        Self {
            proof: JoinProof::SignIn {
                account_jwt,
                signin_context,
            },
            signed_in_at,
            platform,
            device_name,
        }
    }

    pub fn from_sign_in(sign_in: SignIn, platform: JoinPlatform, device_name: String) -> Self {
        Self::new(
            sign_in.account_jwt().into(),
            sign_in.signin_context().into(),
            sign_in.received_at(),
            platform,
            device_name,
        )
    }

    pub fn from_companion(
        account: String,
        authorization: Zeroizing<String>,
        identity: CompanionKeys,
        authorized_at: Instant,
        platform: JoinPlatform,
        device_name: String,
    ) -> Self {
        Self {
            proof: JoinProof::Companion {
                account,
                authorization,
                identity,
            },
            signed_in_at: authorized_at,
            platform,
            device_name,
        }
    }
}

/// An enrollment that has ended without installing a credential.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnrollmentEnd {
    Denied,
    Withdrawn,
    /// This app gave the request up without learning how it stands. The
    /// account may still hold it, or have taken this app in.
    Unconfirmed,
    /// Part of the join's key is gone from the system's key store, so the join
    /// was given up. The account may have taken this app in already.
    KeyLost,
}

/// What happened when an enrollment was cancelled, including a poll that won the race.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancelEnrollment {
    Joined,
    Ended(EnrollmentEnd),
}

/// What is left of a join that the person stopped ([`FedRuntime::stop_join`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoppedJoin {
    /// Nothing: no request arrived, or it was withdrawn.
    Gone,
    /// The answer never came, or the withdrawal failed, so the account may
    /// still list this app. The app itself has forgotten the request.
    MayBeListed,
    /// The join goes on, or left something behind on this computer that the
    /// runtime's state names.
    Failed(RuntimeError),
}

#[derive(Clone, PartialEq, Eq)]
pub struct PendingApproval {
    /// The account this request was made to join.
    pub account_id: String,
    /// The account's id for this request to join, as the enroll reply gave it
    /// (a 26-character uppercase ULID: a sortable unique id). Another device's list of requests to
    /// approve names the request by the same id.
    pub enrollment_id: String,
    /// The approval fingerprint of this device's two public keys (64 lowercase
    /// hex), as the enroll reply gave it. The code is derived from it, and a
    /// list of requests to approve carries it for each request.
    pub fingerprint: String,
    pub code: Option<String>,
    /// The account’s latest time for letting the request in without an answer.
    pub activate_after_ms: Option<i64>,
    pub expires_at: Option<SystemTime>,
    /// The next scheduled poll, or none if the service's delay exceeds the clock's range.
    pub next_poll_at: Option<Instant>,
}

impl fmt::Debug for PendingApproval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingApproval")
            .field("activate_after_ms", &self.activate_after_ms)
            .field("expires_at", &self.expires_at)
            .field("next_poll_at", &self.next_poll_at)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuntimeState {
    NotJoined {
        reason: Option<EnrollmentEnd>,
    },
    Starting,
    Pending(PendingApproval),
    Installing,
    Joined {
        device_list_revision: u64,
        pairing: Option<PairingState>,
    },
    CleanupRequired,
    Unavailable,
}

impl RuntimeState {
    fn joined() -> Self {
        Self::Joined {
            device_list_revision: 0,
            pairing: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeError {
    Closed,
    Busy,
    AlreadyJoined,
    NotJoined,
    NotPending,
    CleanupRequired,
    Unavailable,
    InvalidAccount,
    InvalidPlatform,
    InvalidDeviceName,
    SignInExpired,
    EnrollmentRefused,
    /// The account refused the join and named how long to wait before another.
    EnrollmentRefusedRetry(Duration),
    /// This account is still waiting before it accepts a new request from these keys.
    EnrollmentCooldown(Duration),
    /// This computer still belongs to another account, or waits there to be
    /// approved. Its key, which its pairings hang on, can be in one account at
    /// a time.
    EnrolledElsewhere,
    /// The account holds as many computers, phones and apps as it can.
    AccountFull,
    /// The person asked for the account to be deleted, and until that is done
    /// or cancelled no device can join it.
    AccountBeingDeleted,
    /// The account was deleted after the person signed in to it.
    AccountDeleted,
    /// The service no longer takes requests from an app this old. Nothing
    /// saved was removed.
    AppTooOld,
    /// This computer couldn't check that an enrollment answer came from
    /// CortexKit. Nothing of the reply was saved; trying again from another
    /// network is the way to go on.
    AccountKeyUnproven,
    /// The service couldn't be reached, or its answer was lost. Trying again
    /// helps.
    ServiceUnreachable,
    /// The service is unavailable and named how long to wait before retrying.
    ServiceUnreachableRetry(Duration),
    PairingTargetUnavailable,
    NotPaired,
    TooLateToCancelPairing,
    UnknownOutcome,
    LeaveMarkerWriteFailed,
    IncompleteLeave(LeaveFailures),
}

/// Whether the account still lists this app as one of its devices, as far as a
/// leave could learn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveEnd {
    /// The service took this app off the list, or no longer knew the app or
    /// the account.
    Gone,
    /// The service didn't say, or was never reached, so the app may still be
    /// in the list.
    Unsure,
    /// Nothing was asked: this computer has no saved sign-in or no device key
    /// to ask with, or the account itself was deleted.
    NotAsked,
}

/// How a leave ended. The two parts are independent: what is saved on this
/// computer is erased whatever the service answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left {
    /// Whether this computer forgot the account.
    pub result: Result<(), RuntimeError>,
    pub end: LeaveEnd,
}

impl Left {
    fn refused(error: RuntimeError) -> Self {
        Self {
            result: Err(error),
            end: LeaveEnd::NotAsked,
        }
    }
}

/// Which deletions failed while leaving the account. The marker is only
/// attempted if the other deletions succeed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LeaveFailures {
    pub device_key: bool,
    pub credential: bool,
    pub transition: bool,
    pub pending: bool,
    pub store: bool,
    pub marker: bool,
}

impl fmt::Display for RuntimeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Closed => "The connection has been shut down.",
            Self::Busy => "An account operation is already in progress.",
            Self::AlreadyJoined => "This computer is already joined.",
            Self::NotJoined => "This computer is not joined.",
            Self::NotPending => "There is no enrollment to cancel.",
            Self::CleanupRequired => "Leave the account before trying to join again.",
            Self::Unavailable => "The saved account information could not be read.",
            Self::InvalidAccount => "The sign-in response did not identify an account.",
            Self::InvalidPlatform => "This platform is not supported for joining.",
            Self::InvalidDeviceName => "The device name must be 1 to 256 bytes.",
            Self::SignInExpired => "Sign in again to join this computer.",
            Self::EnrollmentRefused
            | Self::EnrollmentRefusedRetry(_)
            | Self::EnrollmentCooldown(_) => "The service refused enrollment.",
            Self::EnrolledElsewhere => "This computer still belongs to another account.",
            Self::AccountFull => "The account has no room for another device.",
            Self::AccountBeingDeleted => "The account is being deleted.",
            Self::AccountDeleted => "The account was deleted.",
            Self::AppTooOld => "This app is too old for the account service.",
            Self::AccountKeyUnproven => ACCOUNT_KEY_UNPROVEN_WORDS,
            Self::ServiceUnreachable | Self::ServiceUnreachableRetry(_) => {
                "The account service can’t be reached right now."
            }
            Self::PairingTargetUnavailable => "That computer is no longer available to pair.",
            Self::NotPaired => "This computer isn’t paired with that one.",
            Self::TooLateToCancelPairing => "The match was already sent. Wait for the result.",
            Self::UnknownOutcome => {
                "The service may have received the request, but no result is known."
            }
            Self::LeaveMarkerWriteFailed => {
                "Leaving the account couldn’t start, so nothing was removed."
            }
            Self::IncompleteLeave(_) => "Leaving the account didn’t finish. Try leaving again.",
        })
    }
}

impl std::error::Error for RuntimeError {}

/// The sentence for [`RuntimeError::AccountKeyUnproven`], also shown on the
/// account card.
pub(crate) const ACCOUNT_KEY_UNPROVEN_WORDS: &str = "This computer couldn’t check that the answer came from CortexKit, so nothing was saved. Try again from another network.";

/// Why the proxy set on this computer kept this app's connection to the
/// account from opening.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountProxyFault {
    /// The proxy didn't answer, or its connection couldn't be trusted.
    Unreachable,
    /// The proxy answered, but wouldn't connect to the account service.
    Refused,
    /// The proxy wants a sign-in it wasn't given, or can't take.
    WantsSignIn,
    /// The proxy's setting itself can't be used, or its answer isn't one a
    /// proxy gives (an address that can't be understood, an unsupported kind).
    Unusable,
}

/// A final answer about this desktop’s saved sign-in, not about the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountEnded {
    Removed,
    SignInEnded,
}

/// This app's side of a batch that pairs it with several computers at once.
/// Dropping it stops the run; a pin already being saved may still land.
pub struct BatchRun {
    handle: Arc<cortexkit_fed_client::remote_pairing::BatchHandle>,
}

impl BatchRun {
    /// The run's latest state, on each change.
    pub fn states(&self) -> watch::Receiver<crate::batch::BatchProgress> {
        self.handle.states()
    }

    /// Stops the computers not yet paired.
    pub fn cancel(&self) {
        self.handle.cancel();
    }
}

impl Drop for BatchRun {
    fn drop(&mut self) {
        self.handle.cancel();
    }
}

/// A computer in the account's device list that advertises a route for pairing.
#[derive(Clone, Debug)]
pub struct ListedComputer {
    pub target: PairingTarget,
    /// The computer had been removed from the account before it joined again
    /// with the same key. Show this to the person before they pair with it.
    pub joined_again: bool,
}

/// Owns the account connection for one desktop store. Create and use one per store.
pub struct FedRuntime {
    dev: dev::Runtime,
}

impl FedRuntime {
    /// Open the saved account state on the Tokio runtime that will run the
    /// connection tasks. Starting or resuming a join asks `key_list` for a
    /// newer signed list. The client must verify the account key even when
    /// only the list shipped with the app is available.
    pub fn new(
        control_url: String,
        store: Arc<FedStore>,
        key_list: KeyListCall,
        app_version: Option<AppVersion>,
    ) -> Self {
        Self {
            dev: dev::Runtime::new(
                control_url,
                store,
                SigningKeys::shipped(key_list),
                app_version,
            ),
        }
    }

    #[cfg(test)]
    fn with_custody(
        control_url: String,
        store: Arc<FedStore>,
        keys: Arc<SigningKeys>,
        factory: impl FnOnce() -> crate::store::Result<crate::secrets::CustodyItems>,
    ) -> Self {
        Self {
            dev: dev::Runtime::with_custody(control_url, store, keys, factory),
        }
    }

    pub fn watch(&self) -> watch::Receiver<RuntimeState> {
        self.dev.watch()
    }

    /// Turns `true` when the service says the joined account was deleted:
    /// the control connection closed with 4011, or a credential renewal was
    /// refused with `account_deleted`. The connection has stopped by then.
    pub fn account_deleted(&self) -> watch::Receiver<bool> {
        self.dev.account_deleted()
    }

    pub fn account_ended(&self) -> watch::Receiver<Option<AccountEnded>> {
        self.dev.account_ended()
    }

    /// Changes each time the control connection brings a notice that the
    /// account's deletion was asked for or cancelled. A notice carries no
    /// current state: read it with [`Self::read_deletion`].
    pub fn deletion_notices(&self) -> watch::Receiver<u64> {
        self.dev.deletion_notices()
    }

    /// Whether an approved request waits because this computer couldn't check
    /// that the account's signing key comes from CortexKit
    /// ([`RuntimeError::AccountKeyUnproven`]). The request stays saved and is
    /// tried again by itself; [`Self::collect`] has that done at once.
    pub fn key_unproven(&self) -> watch::Receiver<bool> {
        self.dev.key_unproven()
    }

    /// Try now to finish a request that waits as [`Self::key_unproven`] says.
    pub fn collect(&self) {
        self.dev.collect();
    }

    /// Who has to be updated while the account service and this app share no
    /// version of their protocol. The app stays joined, or goes on waiting to
    /// be let in, and connects again once that is done.
    pub fn too_old(&self) -> watch::Receiver<Option<OlderSide>> {
        self.dev.too_old()
    }

    /// Which way the proxy set on this computer is blocking the account's
    /// connection, once more than one attempt in a row has failed on it; `None`
    /// once an attempt ends another way.
    pub fn proxy_fault(&self) -> watch::Receiver<Option<AccountProxyFault>> {
        self.dev.proxy_fault()
    }

    /// Read the account's waiting or recently cancelled deletion with this
    /// desktop's device credential, once.
    pub async fn read_deletion(
        &self,
    ) -> Result<Option<crate::deletion::DeletionView>, crate::deletion::DeviceCallError> {
        self.dev.device_deletion(false).await
    }

    /// Cancel the account's waiting deletion with this desktop's device
    /// credential, once. The reply is the cancelled deletion.
    pub async fn cancel_deletion(
        &self,
    ) -> Result<crate::deletion::DeletionView, crate::deletion::DeviceCallError> {
        self.dev
            .device_deletion(true)
            .await?
            .ok_or(crate::deletion::DeviceCallError::Call(
                crate::deletion::DeletionError::InvalidReply,
            ))
    }

    /// Name the computer this desktop runs on, using the current credential
    /// only if it still belongs to `account`. Does not retry or renew a token.
    pub async fn name_host(
        &self,
        account: &str,
        host: &str,
    ) -> Result<crate::device_host::Outcome, crate::device_host::Failure> {
        self.dev.name_host(account, host).await
    }

    /// Open the saved account anew, as a start of the app does, while its
    /// state is [`RuntimeState::Unavailable`]; otherwise do nothing. It only
    /// reads what is saved: a joined account, its key and its pairings come
    /// back as they were, and a join that waited goes on waiting. The state
    /// stays as it is when the details still can't be read.
    ///
    /// It returns only once the key store has answered, which can take as
    /// long as the person needs to unlock it. Don't drop it before: the
    /// answer would be lost.
    pub async fn reopen(&self) {
        self.dev.reopen().await;
    }

    /// Request enrollment once. A pending approval is published through `watch`.
    pub async fn start(&self, input: JoinInput) -> Result<(), RuntimeError> {
        self.dev.start(input).await
    }

    /// Wait for an in-flight poll before deciding whether to send a withdrawal.
    /// Before the service's first answer, wait for that first.
    pub async fn cancel_enrollment(&self) -> Result<CancelEnrollment, RuntimeError> {
        self.dev.cancel_enrollment().await
    }

    /// Stop a join at any point, also before the service's first answer: that
    /// can take 45 seconds and more, after which a request that did arrive is
    /// withdrawn. A `start` made meanwhile waits for the end of this one.
    pub async fn stop_join(&self) -> StoppedJoin {
        self.dev.stop_join().await
    }

    /// Read the joined account's computers that advertise a route for pairing.
    pub async fn devices(&self) -> Result<Vec<PairingTarget>, RuntimeError> {
        let computers = self.dev.computers().await?;
        Ok(computers
            .into_iter()
            .map(|computer| computer.target)
            .collect())
    }

    /// The same computers as [`Self::devices`], each with whether it had been
    /// removed from the account and joined it again.
    pub async fn computers(&self) -> Result<Vec<ListedComputer>, RuntimeError> {
        self.dev.computers().await
    }

    /// This desktop's device fingerprint while it is joined: the id the
    /// account's other devices know it by, which a computer confirming its
    /// pairing picks it by.
    pub fn device_fingerprint(&self) -> Result<String, RuntimeError> {
        self.dev.device_fingerprint()
    }

    /// This desktop's account key while it is joined, 64 lowercase hex
    /// characters: what a batch open names this app by.
    pub fn device_key(&self) -> Result<String, RuntimeError> {
        self.dev.device_key()
    }

    pub async fn companion_keys(&self) -> Result<CompanionKeys, RuntimeError> {
        self.dev.companion_keys().await
    }

    /// The id of the account this desktop is joined to. It names the account
    /// and opens nothing: no credential comes with it.
    pub fn account_id(&self) -> Result<String, RuntimeError> {
        self.dev.account_id()
    }

    /// Runs this app's side of the batch this computer's open `reply` names,
    /// over `route`, the app's local route to that computer's Callosum. The
    /// reply must echo `request_id`, the one-use id the press sent.
    pub async fn pair_with_all(
        &self,
        reply: serde_json::Value,
        request_id: &str,
        route: Arc<dyn crate::batch::LocalRoute>,
    ) -> Result<BatchRun, RuntimeError> {
        self.dev.pair_with_all(reply, request_id, route).await
    }

    /// The fingerprints of the computers this desktop is paired with: those
    /// whose key a granted pairing pinned.
    pub fn paired(&self) -> Result<Vec<String>, RuntimeError> {
        self.dev.paired()
    }

    /// The computers this desktop is paired with, each with its box id when
    /// one is known.
    pub fn paired_computers(&self) -> Result<Vec<PairedComputer>, RuntimeError> {
        self.dev.paired_computers()
    }

    /// The link to the paired computer with this fingerprint, made on first
    /// use. It is answered even when the computer can't be reached now.
    pub async fn link(&self, fingerprint: &str) -> Result<Link, RuntimeError> {
        self.dev.link(fingerprint).await
    }

    /// Check the account connection and the link to every paired computer now,
    /// all at the same time: one that waits for its next try dials at once,
    /// and a dead one is replaced. Call this when the computer wakes up, its
    /// network changes or a window comes to the front after a pause. It returns
    /// at once, from any thread, and calling it often costs nothing. It does
    /// nothing while this desktop isn't joined.
    pub fn check_connections(&self) {
        self.dev.check_connections();
    }

    /// Start a ceremony with a computer in the current account device list.
    pub async fn pair(&self, key: PublicKey) -> Result<PairingSession, RuntimeError> {
        self.dev.pair(key).await
    }

    /// Read the unexpired receipt for the computer with this key, if a matched
    /// attempt with it still has no known result.
    pub async fn receipt(&self, target: PublicKey) -> Result<Option<PairingReceipt>, RuntimeError> {
        self.dev.receipt(target).await
    }

    /// Check the exact saved attempt without starting another ceremony.
    pub async fn status(
        &self,
        key: PublicKey,
        attempt: Attempt,
    ) -> Result<PairingStatus, RuntimeError> {
        self.dev.status(key, attempt).await
    }

    /// Take this app off the account's device list, then erase this desktop's
    /// saved account and pairings. Its peers aren't told. The service gets at
    /// most 15 seconds, and whatever it answers the rest is erased.
    pub async fn leave(&self) -> Left {
        self.dev.leave(dev::DeviceList::Ask).await
    }

    /// Erase the same after the service said that the account was deleted. A
    /// deleted account has no device list left, so nothing is asked.
    pub async fn forget_deleted_account(&self) -> Result<(), RuntimeError> {
        self.dev.leave(dev::DeviceList::Skip).await.result
    }

    /// Remove the saved sign-in and pairings without asking the account service.
    pub async fn forget_ended_account(&self) -> Result<(), RuntimeError> {
        self.dev.leave(dev::DeviceList::Skip).await.result
    }

    /// Stop accepting work. Wait for a leave already in progress, then stop the
    /// remaining connection tasks without erasing anything.
    pub async fn shutdown(&self) {
        self.dev.shutdown().await;
    }
}

#[cfg(test)]
mod tests;
