//! Makes a password-protected recovery file for a new or saved key.
//! The replies are wrapped in `result`, as for creating a recovery key.

use serde::Serialize;
use subc_client_rs::CallError;

use super::{Failure, passkey};
use crate::wire::Op;
use crate::wire::login::create::{KeyRequest, encode};

pub const MIN_SCALARS: usize = 12;
pub const MAX_BYTES: usize = 1_024;

/// The vault uses the password as typed, with no trimming or normalization.
pub fn file_request(password: &str, create_request_id: Option<&str>) -> KeyRequest {
    #[derive(Serialize)]
    struct Params<'a> {
        #[serde(skip_serializing_if = "Option::is_none")]
        create_request_id: Option<&'a str>,
        password: &'a str,
    }
    encode(
        Op::VaultRecoveryPasswordFileCreate,
        &Params {
            create_request_id,
            password,
        },
    )
}

/// The password file and passkey file have identical reply fields.
pub fn decode_file(reply: Result<Vec<u8>, CallError>) -> Result<passkey::Sealed, Failure> {
    passkey::decode_seal_body(reply)
}

#[cfg(test)]
pub(super) mod tests;
