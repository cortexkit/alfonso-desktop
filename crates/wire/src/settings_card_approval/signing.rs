use std::sync::Arc;

use super::Prepared;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignError {
    /// The person declined this computer's check.
    Cancelled,
    /// This computer couldn't ask.
    Unavailable,
    Failed,
}

/// The one statement a press authorised, with the key it must be signed by.
///
/// A signer can't be given anything else to sign:
/// ```compile_fail,E0451
/// use alfonso_wire::settings_card_approval::SigningInput;
/// let input = SigningInput { statement: b"another plan", public: b"" };
/// ```
/// Nor can it sign twice from one input:
/// ```compile_fail,E0382
/// use alfonso_wire::settings_card_approval::{Signer, SigningInput};
/// fn twice(signer: impl Signer, input: SigningInput<'_>) {
///     let _ = signer.sign(input);
///     let _ = signer.sign(input);
/// }
/// ```
pub struct SigningInput<'a> {
    statement: &'a [u8],
    public: &'a [u8],
}

impl SigningInput<'_> {
    pub fn as_bytes(&self) -> &[u8] {
        self.statement
    }

    /// The registered public key. A key store that holds another one must
    /// not even ask the person.
    pub fn public(&self) -> &[u8] {
        self.public
    }
}

/// Asks the person through this computer's own check, then signs.
pub trait Signer {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError>;
}

/// Work one press authorised, run apart from the rules so the card and the
/// registration can change while the person is asked.
pub struct SigningJob {
    pub(super) prepared: Prepared,
    pub(super) attempt: Arc<()>,
}

impl SigningJob {
    pub fn run(self, signer: &impl Signer) -> SigningResult {
        let signature = signer.sign(SigningInput {
            statement: self.prepared.statement.as_bytes(),
            public: self.prepared.review.binding.approval_key().public(),
        });
        self.finish(signature)
    }

    /// Gives back a job that never ran.
    pub fn cancel(self) -> SigningResult {
        self.finish(Err(SignError::Failed))
    }

    fn finish(self, signature: Result<Vec<u8>, SignError>) -> SigningResult {
        SigningResult {
            prepared: self.prepared,
            attempt: self.attempt,
            signature,
        }
    }
}

/// A signer's reply. It becomes an answer only through the rules.
pub struct SigningResult {
    pub(super) prepared: Prepared,
    pub(super) attempt: Arc<()>,
    pub(super) signature: Result<Vec<u8>, SignError>,
}

impl SigningResult {
    /// Where this signature can go if the current review still matches.
    pub fn paired(&self) -> Option<&super::Paired> {
        self.prepared.review.paired()
    }
}
