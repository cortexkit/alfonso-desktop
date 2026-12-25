//! Taking the recovery key the person's other computers keep onto this
//! computer: `recovery.key_import {expect_id, …}` on the route the daemon
//! trusts as this app's. The key comes from one of three sources:
//!
//! - `words`: the key's 24 words, as typed.
//! - `password_file_b64url` and `password`: a file `ck auth recovery-key
//!   export` made, and the password it was saved with.
//! - `passkey_file_b64url` and `prf_output_b64url`: a passkey file, and what
//!   its passkey's PRF (its way of turning an input into a secret only it
//!   can make again) gave for the input in the file's header
//!   ([`PasskeyFile`]).
//!
//! `expect_id` is the key the other computers keep (`recovery.status`'s
//! `fleet_recovery_key_id`). The vault opens the source in memory first and
//! refuses one that doesn't open, or opens another key, before it asks this
//! computer's check, so wrong input never costs a check. A key already kept
//! is answered at once, with no check and no write. Success answers the
//! whole state, as `recovery.status` does; refusals are wrapped as the
//! recovery key's are ([`super::Failure`]).
//!
//! Every source is a secret, or opens one: it goes out in a body that erases
//! itself, and nothing here formats or logs it.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use subc_client_rs::CallError;
use zeroize::Zeroizing;

use super::passkey::{PRF_BYTES, PrfOutput};
use super::{Failure, Status, decode_status};
use crate::setup::inputs::RecoveryWords;
use crate::wire::Op;
use crate::wire::login::create::{KeyRequest, encode};

/// The largest file the vault opens, in bytes. The app reads no more of a
/// chosen file than this and one byte beyond, which tells a larger file.
pub const FILE_LIMIT: usize = 16 * 1024;

/// A recovery file's bytes, wiped when dropped: the file holds the key
/// sealed, and nothing of it outlives the dialog that sends it. Never shown
/// by debug formatting.
pub struct FileBytes(Zeroizing<Vec<u8>>);

impl FileBytes {
    /// Holds the bytes of a file made by the vault until it is saved.
    pub fn from_vec(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// Reads `file` whole, if it is no larger than [`FILE_LIMIT`]: none for
    /// a larger one, of which no more than one byte past the limit is read.
    pub fn read(file: impl std::io::Read) -> std::io::Result<Option<Self>> {
        use std::io::Read as _;
        let mut bytes = Zeroizing::new(Vec::new());
        file.take(FILE_LIMIT as u64 + 1).read_to_end(&mut bytes)?;
        Ok((bytes.len() <= FILE_LIMIT).then_some(Self(bytes)))
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for FileBytes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FileBytes({} bytes)", self.0.len())
    }
}

/// The key whose 24 `words` the person typed, if it is `expect_id`.
pub fn words_request(expect_id: &str, words: &RecoveryWords) -> KeyRequest {
    // In the order the vault's samples write them.
    #[derive(Serialize)]
    struct Params<'a> {
        expect_id: &'a str,
        words: &'a str,
    }
    encode(
        Op::VaultRecoveryImport,
        &Params {
            expect_id,
            words: words.as_str(),
        },
    )
}

/// The key in the password file `file`, opened with `password` exactly as
/// typed, if it is `expect_id`.
pub fn password_file_request(expect_id: &str, file: &[u8], password: &str) -> KeyRequest {
    #[derive(Serialize)]
    struct Params<'a> {
        expect_id: &'a str,
        password: &'a str,
        password_file_b64url: &'a str,
    }
    let file = Zeroizing::new(URL_SAFE_NO_PAD.encode(file));
    encode(
        Op::VaultRecoveryImport,
        &Params {
            expect_id,
            password,
            password_file_b64url: &file,
        },
    )
}

/// The key in the passkey file `file`, opened with what its passkey's PRF
/// answered, if it is `expect_id`.
pub fn passkey_file_request(expect_id: &str, file: &[u8], prf_output: &PrfOutput) -> KeyRequest {
    #[derive(Serialize)]
    struct Params<'a> {
        expect_id: &'a str,
        passkey_file_b64url: &'a str,
        prf_output_b64url: &'a str,
    }
    let file = Zeroizing::new(URL_SAFE_NO_PAD.encode(file));
    let output = Zeroizing::new(URL_SAFE_NO_PAD.encode(prf_output.bytes()));
    encode(
        Op::VaultRecoveryImport,
        &Params {
            expect_id,
            passkey_file_b64url: &file,
            prf_output_b64url: &output,
        },
    )
}

/// `recovery.key_import`'s answer: the vault's state with the key kept.
pub fn decode_import(reply: Result<&[u8], &CallError>) -> Result<Status, Failure> {
    decode_status(reply)
}

/// The tag a passkey file starts with, its line end included.
const PASSKEY_TAG: &[u8] = b"ck-recovery-passkey/v1\n";
/// The longest credential id a passkey file carries.
const MAX_CREDENTIAL_ID: usize = 1023;
/// The bytes after the PRF input: the key's id, the nonce, and the sealed
/// key.
const AFTER_INPUT: usize = 16 + 24 + 48;

/// What a passkey file's header says: the passkey that opens it, the input
/// its PRF runs over, and the key the file claims to hold. Nothing in the
/// header is checked until the vault opens the file, so the key's id only
/// names the passkey on screen; the vault compares the key it opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasskeyFile {
    pub credential_id: Vec<u8>,
    pub prf_input: Vec<u8>,
    pub recovery_key_id: String,
}

impl PasskeyFile {
    /// The header of `file`, if the file is laid out whole as the vault
    /// writes one: the tag, a big-endian two-byte length and the credential
    /// id (1 to 1,023 bytes), the PRF input, the key's 16-byte id, the nonce
    /// and the sealed key, and nothing after them.
    pub fn read(file: &[u8]) -> Option<Self> {
        let rest = file.strip_prefix(PASSKEY_TAG)?;
        let (length, rest) = rest.split_first_chunk::<2>()?;
        let length = usize::from(u16::from_be_bytes(*length));
        if !(1..=MAX_CREDENTIAL_ID).contains(&length)
            || rest.len() != length + PRF_BYTES + AFTER_INPUT
        {
            return None;
        }
        let (credential_id, rest) = rest.split_at(length);
        let (prf_input, rest) = rest.split_at(PRF_BYTES);
        Some(Self {
            credential_id: credential_id.to_vec(),
            prf_input: prf_input.to_vec(),
            recovery_key_id: hex::encode(&rest[..16]),
        })
    }
}

#[cfg(test)]
mod tests;
