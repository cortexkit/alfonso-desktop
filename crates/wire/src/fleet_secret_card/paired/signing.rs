//! This computer's check of the person and its signature over one issued
//! paired Allow envelope. The check runs apart from the app's state, so the
//! card, the link and the pairing can change while it waits for the person;
//! the signature counts for nothing until [`super::Issued::verify`] checks
//! it against the very bytes that were issued and the review as it is then.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignError {
    /// The person cancelled or declined the check.
    Cancelled,
    /// This computer couldn't ask the person, or couldn't open its key store.
    Unavailable,
    /// The key store couldn't sign.
    Failed,
}

/// The exact envelope bytes one activation issued, for one signature.
///
/// Callers cannot manufacture a signing input:
/// ```compile_fail,E0423
/// use alfonso_wire::fleet_secret_card::paired::SigningInput;
/// let input = SigningInput(b"different envelope");
/// ```
/// Nor can they clone one:
/// ```compile_fail,E0599
/// use alfonso_wire::fleet_secret_card::paired::SigningInput;
/// fn copy(input: SigningInput<'_>) -> SigningInput<'_> { input.clone() }
/// ```
pub struct SigningInput<'a>(&'a [u8]);

impl SigningInput<'_> {
    pub fn as_bytes(&self) -> &[u8] {
        self.0
    }
}

/// Runs this computer's check of the person and signs with the registered
/// approval key only once the person confirms.
pub trait Signer {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError>;
}

/// A copy of one issued envelope's bytes, taken once from
/// [`super::Issued::signing_job`] to be signed apart from the app's state.
/// It sends nothing and authorizes nothing by itself.
pub struct SigningJob {
    pub(super) bytes: Vec<u8>,
}

impl SigningJob {
    pub fn run(self, signer: &impl Signer) -> Result<Vec<u8>, SignError> {
        signer.sign(SigningInput(&self.bytes))
    }
}
