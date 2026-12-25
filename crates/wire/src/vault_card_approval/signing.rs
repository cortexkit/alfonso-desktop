use std::sync::Arc;

use super::PreparedAllow;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignError {
    Cancelled,
    Failed,
}

/// The exact canonical envelope authorized by one consumed press.
///
/// Callers cannot manufacture a signing input:
/// ```compile_fail,E0423
/// use alfonso_wire::vault_card_approval::SigningInput;
/// let input = SigningInput(b"different envelope");
/// ```
/// Nor can they clone one:
/// ```compile_fail,E0599
/// use alfonso_wire::vault_card_approval::SigningInput;
/// fn copy(input: SigningInput<'_>) -> SigningInput<'_> { input.clone() }
/// ```
/// The signer takes it by value, so a second call cannot use the same input:
/// ```compile_fail,E0382
/// use alfonso_wire::vault_card_approval::{Signer, SigningInput};
/// fn twice(signer: impl Signer, input: SigningInput<'_>) {
///     let _ = signer.sign(input);
///     let _ = signer.sign(input);
/// }
/// ```
pub struct SigningInput<'a>(&'a [u8]);

impl SigningInput<'_> {
    pub fn as_bytes(&self) -> &[u8] {
        self.0
    }
}

/// Run the computer's check and sign with the paired approval key.
pub trait Signer {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError>;
}

/// Work authorized by one press, run apart from the rules so the live card
/// and registration can change while the signer waits for the person's check.
pub struct SigningJob {
    pub(super) prepared: PreparedAllow,
    pub(super) attempt: Arc<()>,
}

impl SigningJob {
    pub fn run(self, signer: &impl Signer) -> SigningResult {
        let signature = signer.sign(SigningInput(self.prepared.envelope.bytes()));
        self.finish(signature)
    }

    /// Return a job cancelled before it ran, so the rules release its round.
    pub fn cancel(self) -> SigningResult {
        self.finish(Err(SignError::Cancelled))
    }

    fn finish(self, signature: Result<Vec<u8>, SignError>) -> SigningResult {
        SigningResult {
            prepared: self.prepared,
            attempt: self.attempt,
            signature,
        }
    }
}

pub struct SigningResult {
    pub(super) prepared: PreparedAllow,
    pub(super) attempt: Arc<()>,
    pub(super) signature: Result<Vec<u8>, SignError>,
}
