use ecdsa::{Signature, hazmat::verify_prehashed};
use p256::{NistP256, PublicKey};
use sha2::{Digest as _, Sha256};

/// Verify exact bytes with an uncompressed SEC1 P-256 key and a low-S DER
/// signature. The verifier hashes the bytes with SHA-256, once.
pub fn verify_p256(key: &[u8; 65], bytes: &[u8], signature: &[u8]) -> bool {
    let Ok(key) = PublicKey::from_sec1_bytes(key) else {
        return false;
    };
    let Ok(signature) = Signature::from_der(signature) else {
        return false;
    };
    signature.normalize_s().is_none()
        && verify_prehashed::<NistP256>(&key.to_projective(), &Sha256::digest(bytes), &signature)
            .is_ok()
}
