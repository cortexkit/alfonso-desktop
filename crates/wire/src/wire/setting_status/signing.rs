use crate::vault_card_approval::SignError;

/// The canonical signing message for one approved shared setting or their list.
///
/// A caller cannot choose which bytes to authorize:
/// ```compile_fail,E0423
/// use alfonso_wire::wire::setting_status::SigningInput;
/// let input = SigningInput(b"different message");
/// ```
/// Nor can it duplicate a signing input:
/// ```compile_fail,E0599
/// use alfonso_wire::wire::setting_status::SigningInput;
/// fn copy(input: SigningInput<'_>) -> SigningInput<'_> { input.clone() }
/// ```
/// Passing the input by value prevents handing the same input to a second signer:
/// ```compile_fail,E0382
/// use alfonso_wire::wire::setting_status::{Signer, SigningInput};
/// fn twice(signer: impl Signer, input: SigningInput<'_>) {
///     let _ = signer.sign(input);
///     let _ = signer.sign(input);
/// }
/// ```
pub struct SigningInput<'a>(&'a [u8]);

impl<'a> SigningInput<'a> {
    pub fn new(message: &'a [u8]) -> Self {
        Self(message)
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0
    }
}

/// Run the computer's approval check and sign with its registered approval key.
pub trait Signer {
    fn sign(&self, input: SigningInput<'_>) -> Result<Vec<u8>, SignError>;

    /// Signs the texts that one press authorised: one per setting, or one text
    /// for the whole list. Either all come back signed, in order, or none do. The
    /// person is asked once where the system lets one check cover them all.
    /// `wanted` says whether the signatures are still waited for; a signer
    /// asks nobody, and gives nothing, once they aren't.
    fn sign_each(
        &self,
        inputs: Vec<SigningInput<'_>>,
        wanted: &dyn Fn() -> bool,
    ) -> Result<Vec<Vec<u8>>, SignError> {
        inputs
            .into_iter()
            .map(|input| {
                if wanted() {
                    self.sign(input)
                } else {
                    Err(SignError::Cancelled)
                }
            })
            .collect()
    }
}
