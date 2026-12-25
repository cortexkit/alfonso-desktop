use base64::{Engine as _, engine::general_purpose::STANDARD};
use p256::ecdsa::{Signature, VerifyingKey, signature::Verifier as _};
use p256::pkcs8::{
    ObjectIdentifier,
    der::{Decode, Reader, SliceReader, Tag, Tagged, asn1::UintRef},
    spki::SubjectPublicKeyInfoRef,
};
use sha2::{Digest, Sha256};

use crate::{KeyError, KeyForm};

/// A checked public approval key. Its bytes are exactly the bytes to fingerprint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovalPublic(PublicBytes);

#[derive(Clone, Debug, Eq, PartialEq)]
enum PublicBytes {
    P256([u8; 65]),
    Rsa2048(Vec<u8>),
}

impl ApprovalPublic {
    /// Accept only a 65-byte uncompressed SEC1 P-256 point.
    pub fn from_sec1(bytes: [u8; 65]) -> Result<Self, KeyError> {
        VerifyingKey::from_sec1_bytes(&bytes).map_err(|_| KeyError::Backend)?;
        Ok(Self(PublicBytes::P256(bytes)))
    }

    /// Accept only DER SubjectPublicKeyInfo for an RSA-2048 key.
    pub fn from_spki(bytes: Vec<u8>) -> Result<Self, KeyError> {
        rsa_public_key(&bytes).ok_or(KeyError::Backend)?;
        Ok(Self(PublicBytes::Rsa2048(bytes)))
    }

    pub fn form(&self) -> KeyForm {
        match self.0 {
            PublicBytes::P256(_) => KeyForm::P256,
            PublicBytes::Rsa2048(_) => KeyForm::Rsa2048,
        }
    }

    /// SEC1 for P-256; SubjectPublicKeyInfo DER for RSA-2048.
    pub fn as_bytes(&self) -> &[u8] {
        match &self.0 {
            PublicBytes::P256(bytes) => bytes,
            PublicBytes::Rsa2048(bytes) => bytes,
        }
    }

    pub fn to_base64(&self) -> String {
        STANDARD.encode(self.as_bytes())
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.as_bytes())
    }

    pub fn fingerprint(&self) -> [u8; 32] {
        Sha256::digest(self.as_bytes()).into()
    }

    /// Verify a low-S ECDSA DER or a raw RSA PKCS#1 v1.5 signature over SHA-256.
    pub fn verify(&self, bytes: &[u8], signature: &[u8]) -> bool {
        match &self.0 {
            PublicBytes::P256(public) => {
                let Ok(key) = VerifyingKey::from_sec1_bytes(public) else {
                    return false;
                };
                let Ok(signature) = Signature::from_der(signature) else {
                    return false;
                };
                signature.normalize_s().is_none() && key.verify(bytes, &signature).is_ok()
            }
            PublicBytes::Rsa2048(spki) => {
                let Some(public) = rsa_public_key(spki) else {
                    return false;
                };
                signature.len() == 256
                    && ring::signature::UnparsedPublicKey::new(
                        &ring::signature::RSA_PKCS1_2048_8192_SHA256,
                        public,
                    )
                    .verify(bytes, signature)
                    .is_ok()
            }
        }
    }
}

// ring takes the inner PKCS#1 public key. Check both DER layers, including the
// algorithm and modulus size, so those bytes cannot stand in for another form.
fn rsa_public_key(spki: &[u8]) -> Option<&[u8]> {
    const RSA_ENCRYPTION: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.1.1");
    let spki = SubjectPublicKeyInfoRef::from_der(spki).ok()?;
    let parameters = spki.algorithm.parameters?;
    if spki.algorithm.oid != RSA_ENCRYPTION
        || parameters.tag() != Tag::Null
        || !parameters.value().is_empty()
    {
        return None;
    }
    let pkcs1 = spki.subject_public_key.as_bytes()?;
    let mut reader = SliceReader::new(pkcs1).ok()?;
    let valid = reader
        .sequence(|reader| {
            let modulus = UintRef::decode(reader)?.as_bytes();
            let exponent = UintRef::decode(reader)?.as_bytes();
            Ok(modulus.len() == 256
                && modulus[0] & 0x80 != 0
                && modulus[255] & 1 != 0
                && exponent.len() <= 5
                && exponent
                    .iter()
                    .fold(0_u64, |acc, &b| (acc << 8) | u64::from(b))
                    >= 3
                && exponent.last().is_some_and(|last| last & 1 != 0))
        })
        .ok()?;
    reader.finish(()).ok()?;
    valid.then_some(pkcs1)
}

/// The public half of an X25519 deposit key, with no person check attached.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DepositPublic([u8; 32]);

impl DepositPublic {
    pub fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn to_hex(&self) -> String {
        hex::encode(self.0)
    }

    pub fn fingerprint(&self) -> [u8; 32] {
        Sha256::digest(self.0).into()
    }
}
