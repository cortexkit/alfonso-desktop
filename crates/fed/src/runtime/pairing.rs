use std::{fmt, sync::Arc};

use fed_core::{identity::PublicKey, remote_pair::Class};

pub use cortexkit_fed_client::remote_pairing::{PairingFailure, PairingStartError};
pub use fed_core::identity::ProviderError;
pub use fed_core::remote_pair::Attempt;

use super::RuntimeError;

/// Correlates a session's prompt with its display-only copy in the watch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PromptId(pub(super) u64);

#[derive(Clone, PartialEq, Eq)]
pub struct PairingDetails {
    pub target_name: String,
    pub target_fingerprint: String,
    pub confirmer_name: String,
    pub class: Class,
    pub code: String,
}

impl fmt::Debug for PairingDetails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingDetails").finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingOutcome {
    Granted,
    Declined,
    Cancelled,
    /// The attempt ended without a pin, for the reason the pairing client gave.
    NotGranted(NotGrantedReason),
    Unknown,
}

/// Why an attempt ended without a pin, as the pairing client reported it.
/// The two cases differ in what the target ever saw: a ceremony that ran
/// may have reached it, a start that failed never did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotGrantedReason {
    /// The ceremony ran and ended for this reason.
    Ended(PairingFailure),
    /// The client could not start the ceremony.
    NotStarted(PairingStartError),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingStatus {
    Granted,
    NotGranted,
    Unknown,
    /// No matching receipt remains. The computer may be trusted locally from
    /// another pairing attempt; that does not establish this attempt's result.
    Superseded {
        pinned: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingState {
    Connecting,
    AwaitingConfirmation {
        id: PromptId,
        details: Arc<PairingDetails>,
    },
    AwaitingGrant,
    Finished(PairingOutcome),
    Checking,
    Checked(Result<PairingStatus, RuntimeError>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PairingReceipt {
    pub key: PublicKey,
    pub attempt: Attempt,
}

impl fmt::Debug for PairingReceipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingReceipt").finish_non_exhaustive()
    }
}

pub struct PairingPrompt {
    pub id: PromptId,
    pub details: Arc<PairingDetails>,
    pub responder: PairingResponder,
}

/// Answers only its own prompt. Dropping it unanswered declines the attempt.
pub struct PairingResponder {
    pub(super) control: Arc<super::dev::pairing::Confirmation>,
}

impl PairingResponder {
    /// Returns false if the prompt is no longer waiting for an answer.
    pub fn r#match(self) -> bool {
        self.control
            .answer(fed_core::remote_pair::Decision::Confirm)
    }

    /// Returns false if the prompt is no longer waiting for an answer.
    pub fn mismatch(self) -> bool {
        self.control
            .answer(fed_core::remote_pair::Decision::Decline)
    }
}

impl Drop for PairingResponder {
    fn drop(&mut self) {
        self.control
            .answer(fed_core::remote_pair::Decision::Decline);
    }
}

/// Owns one ceremony. Dropping it requests cancellation unless a match has
/// already been sent, in which case the runtime must still await the result.
pub struct PairingSession {
    pub(super) inner: super::dev::pairing::Session,
}

impl fmt::Debug for PairingSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingSession").finish_non_exhaustive()
    }
}

impl PairingSession {
    /// Waits for a prompt or returns `None` when the ceremony ends.
    pub async fn next_prompt(&mut self) -> Option<PairingPrompt> {
        self.inner.next_prompt().await
    }

    /// An accepted cancellation waits for the ceremony and releases admission.
    pub async fn cancel(&self) -> Result<(), RuntimeError> {
        self.inner.cancel().await
    }

    /// Waits for the outcome, including when there was no confirmation prompt.
    pub async fn result(&mut self) -> PairingOutcome {
        self.inner.result().await
    }
}
