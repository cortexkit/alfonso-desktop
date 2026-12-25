//! Deleting the CortexKit account from this desktop. The calls go through
//! fed-client's single-attempt client: each is sent once, never retried on
//! its own, and never follows a redirect.
//!
//! A deletion request needs a fresh sign-in made for it (see
//! [`crate::login::LoginClient::for_account_deletion`]). Reading and
//! cancelling a pending deletion also work with this desktop's own device
//! credential, through [`crate::FedRuntime::read_deletion`] and
//! [`crate::FedRuntime::cancel_deletion`].

use std::{
    fmt,
    sync::Arc,
    time::{Duration, Instant},
};

use cortexkit_fed_client::account_deletion::{self as client, AccountDeletionClient};
pub use cortexkit_fed_client::account_deletion::{
    ACCOUNT_DELETE_INTENT, AppleRevocation, DeletionError, DeletionHold, DeletionReadReply,
    DeletionRequestReply, DeletionRequestStatus, DeletionState, DeletionView, TerminalReason,
};
use zeroize::Zeroize;

#[cfg(any(test, feature = "test-support"))]
pub mod samples;
#[cfg(test)]
mod tests;

/// How long the account service accepts a deletion sign-in's attestation.
const ATTESTATION_LIFETIME: Duration = Duration::from_secs(5 * 60);

/// The account token and attestation a completed deletion sign-in returns.
/// They stay in memory only and are wiped when dropped.
pub struct DeletionSignIn {
    credentials: client::DeletionSignIn,
    received_at: Instant,
}

impl DeletionSignIn {
    /// Read a completed `/v1/login/poll` or `/v1/login/verify` reply.
    pub(crate) fn parse(body: &[u8], received_at: Instant) -> Result<Self, DeletionError> {
        Ok(Self {
            credentials: client::parse_deletion_sign_in(body)?,
            received_at,
        })
    }

    pub fn received_at(&self) -> Instant {
        self.received_at
    }

    /// When the attestation runs out, counted from when this app received
    /// it. The service can refuse it sooner; a request after this is refused.
    pub fn deadline(&self) -> Instant {
        self.received_at + ATTESTATION_LIFETIME
    }

    /// The same sign-in as received at `received_at`, for a test that plays
    /// back a recorded reply as though it arrived then.
    #[cfg(any(test, feature = "test-support"))]
    pub fn received(mut self, received_at: Instant) -> Self {
        self.received_at = received_at;
        self
    }
}

impl Drop for DeletionSignIn {
    fn drop(&mut self) {
        self.credentials.account_jwt.zeroize();
        self.credentials.attestation.zeroize();
    }
}

impl fmt::Debug for DeletionSignIn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeletionSignIn")
            .field("received_at", &self.received_at)
            .finish_non_exhaustive()
    }
}

/// The account service's deletion request, made with a deletion sign-in.
#[derive(Clone)]
pub struct Deletions {
    client: Arc<AccountDeletionClient>,
}

impl Deletions {
    pub fn new() -> Result<Self, DeletionError> {
        crate::tls::install_provider();
        Ok(Self {
            client: Arc::new(AccountDeletionClient::new()?),
        })
    }

    /// Ask once for the account's deletion. Asking again with the same
    /// sign-in while that deletion waits returns it unchanged, which is how a
    /// reply that never arrived is found again.
    pub async fn request(
        &self,
        sign_in: &DeletionSignIn,
    ) -> Result<DeletionRequestReply, DeletionError> {
        self.client.request(&sign_in.credentials).await
    }

    /// Hand the account service an Apple sign-in for the waiting deletion,
    /// after its request's reply offered it. The deletion itself is unchanged.
    pub async fn attach_apple(
        &self,
        original: &DeletionSignIn,
        apple: &DeletionSignIn,
    ) -> Result<DeletionRequestReply, DeletionError> {
        self.client
            .attach_apple_revocation(&original.credentials, &apple.credentials)
            .await
    }
}

/// Why a call with this desktop's device credential didn't answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceCallError {
    /// This desktop holds no usable device credential: it isn't joined, or
    /// its saved credential can't be read.
    NoCredential,
    Call(DeletionError),
}

impl From<DeletionError> for DeviceCallError {
    fn from(error: DeletionError) -> Self {
        Self::Call(error)
    }
}

/// The deletion read and cancel routes on the rendezvous service, which take
/// the device credential.
pub(crate) async fn device_call(
    token: &str,
    cancel: bool,
) -> Result<Option<DeletionView>, DeviceCallError> {
    crate::tls::install_provider();
    let client = AccountDeletionClient::new()?;
    Ok(if cancel {
        Some(client.cancel_device(token).await?)
    } else {
        client.read_device(token).await?
    })
}
