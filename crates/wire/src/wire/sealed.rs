//! One-use text sealed for the approval's recipient. Plaintext has a single
//! owner and is erased when sealing finishes, including on an error.

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hpke::{
    Deserializable, OpModeS, Serializable,
    aead::ChaCha20Poly1305,
    kdf::HkdfSha256,
    kem::X25519HkdfSha256,
    rand_core::{CryptoRng, OsRng, RngCore},
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::{Op, request_route};

pub const SUITE: &str = "X25519-HKDF-SHA256/HKDF-SHA256/ChaCha20-Poly1305";
// RFC 8785 numbers must be exactly representable as IEEE 754 doubles.
pub(super) const MAX_ROUND: u64 = 9_007_199_254_740_991;

/// Text moved out of the input field. Intentionally has no formatting,
/// serialization, cloning or plaintext-reading API.
pub struct SecretText(Zeroizing<String>);

impl SecretText {
    pub fn new(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Move the field's one value into the request for its current session.
    pub fn encode_login_complete(
        self,
        session: &str,
        submission: LoginSubmission,
    ) -> serde_json::Result<LoginCompleteRequest> {
        #[derive(Serialize)]
        struct Envelope<'a> {
            method: &'static str,
            params: Params<'a>,
        }

        #[derive(Serialize)]
        struct Params<'a> {
            session: &'a str,
            #[serde(flatten)]
            input: Input<'a>,
        }

        #[derive(Serialize)]
        #[serde(rename_all = "snake_case")]
        enum Input<'a> {
            Key(&'a str),
            Callback(&'a str),
        }

        let op = Op::VaultLoginComplete;
        let message = Envelope {
            method: op.name(),
            params: Params {
                session,
                input: match submission {
                    LoginSubmission::Key => Input::Key(&self.0),
                    LoginSubmission::Callback => Input::Callback(&self.0),
                },
            },
        };

        #[derive(Default)]
        struct Count(usize);
        impl std::io::Write for Count {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0 += bytes.len();
                Ok(bytes.len())
            }

            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        // Count escaped bytes before writing so growth can't leave a copy behind.
        let mut size = Count::default();
        serde_json::to_writer(&mut size, &message)?;
        let mut body = Zeroizing::new(Vec::with_capacity(size.0));
        serde_json::to_writer(&mut *body, &message)?;
        let (target, identity) = request_route(op);
        Ok((target, identity, LoginCompleteBody(body)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginSubmission {
    Key,
    Callback,
}

pub type LoginCompleteRequest = (
    subc_protocol::RouteTarget,
    subc_protocol::BindIdentity,
    LoginCompleteBody,
);

/// A pre-sized request body that erases its bytes on drop and cannot be cloned.
pub struct LoginCompleteBody(Zeroizing<Vec<u8>>);

impl AsRef<[u8]> for LoginCompleteBody {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for LoginCompleteBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LoginCompleteBody([redacted])")
    }
}

#[cfg(test)]
#[test]
fn login_complete_encodes_one_secret_without_printing_it() {
    use serde_json::{Value, json};
    use subc_protocol::RouteTarget;

    let text = "SECRET-MARKER \"\\\n\u{0001}é";
    // Credential Vault's wire contract §21 forbids sending key and callback
    // together (https://github.com/cortexkit/claustrum).
    for (submission, expected) in [
        (LoginSubmission::Key, json!({"session":"one", "key":text})),
        (
            LoginSubmission::Callback,
            json!({"session":"one", "callback":text}),
        ),
    ] {
        let (target, _, body) = SecretText::new(text.into())
            .encode_login_complete("one", submission)
            .unwrap();
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "claustrum".into()
            }
        );
        assert_eq!(
            serde_json::from_slice::<Value>(body.as_ref()).unwrap(),
            json!({"method":"login.complete", "params":expected})
        );
        assert_eq!(body.0.len(), body.0.capacity());
        assert_eq!(format!("{body:?}"), "LoginCompleteBody([redacted])");
    }
}

/// The public input definition, never the text the person enters.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct InputSpec {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub max_bytes: u16,
    pub hpke: HpkeKey,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct HpkeKey {
    pub suite: String,
    pub public_key: String,
}

impl InputSpec {
    pub fn supported(&self) -> bool {
        self.kind == "sealed_text"
            && self.hpke.suite == SUITE
            && !self.id.trim().is_empty()
            && !self.label.trim().is_empty()
            && (1..=4096).contains(&self.max_bytes)
            && URL_SAFE_NO_PAD
                .decode(&self.hpke.public_key)
                .is_ok_and(|key| key.len() == 32)
    }
}

/// The only text-related values an answer may send. No Debug implementation:
/// even encrypted inputs belong only in the in-memory request, not in logs.
#[derive(Serialize)]
pub struct SealedInput {
    pub(super) id: String,
    pub(super) enc: String,
    pub(super) ciphertext: String,
    #[serde(skip)]
    pub(super) card: String,
    #[serde(skip)]
    pub(super) round: u64,
    #[serde(skip)]
    pub(super) public_key: String,
}

#[derive(Debug, PartialEq)]
pub enum SealError {
    Unsupported,
    Empty,
    TooLong,
    Failed,
}

impl std::fmt::Display for SealError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unsupported => super::consent::UNSUPPORTED_INPUT,
            Self::Empty => "Enter the requested text.",
            Self::TooLong => "The text is too long for this approval.",
            Self::Failed => "The text could not be protected. Please try again.",
        })
    }
}

impl std::error::Error for SealError {}

/// RFC 8785 for this fixed object: lexically sorted ASCII keys, JSON-escaped
/// strings and an exactly representable nonnegative integer, with no spaces.
fn info(card: &str, field: &str, round: u64) -> Vec<u8> {
    format!(
        "{{\"card\":{},\"field\":{},\"round\":{round},\"v\":\"ck-sealed-text/v1\"}}",
        serde_json::to_string(card).expect("a string encodes"),
        serde_json::to_string(field).expect("a string encodes"),
    )
    .into_bytes()
}

/// Consumes and erases the plaintext on every path. The context is built here
/// so a caller cannot accidentally seal a value without its card binding.
pub fn seal(
    input: &InputSpec,
    card: &str,
    round: u64,
    secret: SecretText,
    rng: &mut (impl CryptoRng + RngCore),
) -> Result<SealedInput, SealError> {
    if !input.supported() || card.is_empty() || round > MAX_ROUND {
        return Err(SealError::Unsupported);
    }
    if secret.is_empty() {
        return Err(SealError::Empty);
    }
    if secret.len() > usize::from(input.max_bytes) {
        return Err(SealError::TooLong);
    }
    let key = URL_SAFE_NO_PAD
        .decode(&input.hpke.public_key)
        .map_err(|_| SealError::Unsupported)?;
    let key = <X25519HkdfSha256 as hpke::Kem>::PublicKey::from_bytes(&key)
        .map_err(|_| SealError::Unsupported)?;
    let (enc, ciphertext) =
        hpke::single_shot_seal::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256, _>(
            &OpModeS::Base,
            &key,
            &info(card, &input.id, round),
            secret.0.as_bytes(),
            b"",
            rng,
        )
        .map_err(|_| SealError::Failed)?;
    Ok(SealedInput {
        id: input.id.clone(),
        enc: URL_SAFE_NO_PAD.encode(enc.to_bytes()),
        ciphertext: URL_SAFE_NO_PAD.encode(ciphertext),
        card: card.to_string(),
        round,
        public_key: input.hpke.public_key.clone(),
    })
}

/// Production sealing always uses operating-system randomness.
pub fn seal_os(
    input: &InputSpec,
    card: &str,
    round: u64,
    secret: SecretText,
) -> Result<SealedInput, SealError> {
    seal(input, card, round, secret, &mut OsRng)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hpke::{Kem, OpModeR, rand_core::SeedableRng};
    use rand_chacha::ChaCha20Rng;

    fn spec() -> InputSpec {
        let value: serde_json::Value =
            serde_json::from_str(fixture!("sealed-text-v1/desktop-card-reply.json")).unwrap();
        serde_json::from_value(value["result"]["inputs"][0].clone()).unwrap()
    }

    fn sealed(round: u64) -> SealedInput {
        seal(
            &spec(),
            "el_1",
            round,
            SecretText::new("invented-sudo-password".into()),
            &mut ChaCha20Rng::from_seed([42; 32]),
        )
        .unwrap()
    }

    fn open(input: &SealedInput, info: &[u8]) -> Result<Vec<u8>, hpke::HpkeError> {
        let (private, public) = X25519HkdfSha256::derive_keypair(&[41; 32]);
        assert_eq!(
            URL_SAFE_NO_PAD.encode(public.to_bytes()),
            spec().hpke.public_key
        );
        let enc = <X25519HkdfSha256 as Kem>::EncappedKey::from_bytes(
            &URL_SAFE_NO_PAD.decode(&input.enc).unwrap(),
        )
        .unwrap();
        hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(
            &OpModeR::Base,
            &private,
            &enc,
            info,
            &URL_SAFE_NO_PAD.decode(&input.ciphertext).unwrap(),
            b"",
        )
    }

    #[test]
    fn bound_seal_round_trips_to_fixture_recipient() {
        let sealed = sealed(0);
        // Independent literal, not the production context builder: this is
        // the recipient's contract, including sorted keys and no whitespace.
        let context = br#"{"card":"el_1","field":"password","round":0,"v":"ck-sealed-text/v1"}"#;
        assert_eq!(open(&sealed, context).unwrap(), b"invented-sudo-password");
        assert!(open(&sealed, b"").is_err(), "empty info must not open");
        assert!(
            open(
                &sealed,
                br#"{"card":"el_1","field":"other","round":0,"v":"ck-sealed-text/v1"}"#
            )
            .is_err(),
            "another field must not open"
        );
        assert!(
            open(
                &sealed,
                br#"{"card":"el_2","field":"password","round":0,"v":"ck-sealed-text/v1"}"#
            )
            .is_err(),
            "another card must not open"
        );
        assert_eq!(URL_SAFE_NO_PAD.decode(&sealed.enc).unwrap().len(), 32);
        assert_eq!(
            URL_SAFE_NO_PAD.decode(&sealed.ciphertext).unwrap().len(),
            22 + 16
        );
    }

    #[test]
    fn sealed_info_binds_the_round() {
        let first = sealed(0);
        assert!(
            open(
                &first,
                br#"{"card":"el_1","field":"password","round":1,"v":"ck-sealed-text/v1"}"#
            )
            .is_err(),
            "another round must not open"
        );
        let next = sealed(1);
        assert!(
            open(
                &next,
                br#"{"card":"el_1","field":"password","round":0,"v":"ck-sealed-text/v1"}"#
            )
            .is_err(),
            "a later seal must not open in the first round"
        );
        assert_eq!(
            open(
                &next,
                br#"{"card":"el_1","field":"password","round":1,"v":"ck-sealed-text/v1"}"#
            )
            .unwrap(),
            b"invented-sudo-password"
        );
    }

    struct NoRandomness;
    impl RngCore for NoRandomness {
        fn next_u32(&mut self) -> u32 {
            panic!("sealing must not start")
        }
        fn next_u64(&mut self) -> u64 {
            panic!("sealing must not start")
        }
        fn fill_bytes(&mut self, _: &mut [u8]) {
            panic!("sealing must not start")
        }
        fn try_fill_bytes(&mut self, _: &mut [u8]) -> Result<(), hpke::rand_core::Error> {
            panic!("sealing must not start")
        }
    }
    impl CryptoRng for NoRandomness {}

    #[test]
    fn max_bytes_refuses_utf8_before_sealing() {
        let mut spec = spec();
        spec.max_bytes = 3;
        // Two characters are four UTF-8 bytes, not two bytes.
        let result = seal(
            &spec,
            "el_1",
            0,
            SecretText::new("éé".into()),
            &mut ChaCha20Rng::from_seed([42; 32]),
        );
        assert!(
            matches!(result, Err(SealError::TooLong)),
            "UTF-8 byte limit must refuse the secret"
        );
        assert!(matches!(
            seal(
                &spec,
                "el_1",
                0,
                SecretText::new("éé".into()),
                &mut NoRandomness
            ),
            Err(SealError::TooLong)
        ));
        spec.max_bytes = 4;
        assert!(
            seal(
                &spec,
                "el_1",
                0,
                SecretText::new("éé".into()),
                &mut ChaCha20Rng::from_seed([42; 32])
            )
            .is_ok()
        );
        assert!(matches!(
            seal(
                &spec,
                "el_1",
                0,
                SecretText::new(String::new()),
                &mut NoRandomness
            ),
            Err(SealError::Empty)
        ));
    }

    #[test]
    fn unsupported_specs_never_start_sealing() {
        let mut spec = spec();
        spec.hpke.suite = "future-suite".into();
        assert!(matches!(
            seal(
                &spec,
                "el_1",
                0,
                SecretText::new("secret".into()),
                &mut NoRandomness
            ),
            Err(SealError::Unsupported)
        ));
        spec = self::spec();
        for max_bytes in [0, 4097] {
            spec.max_bytes = max_bytes;
            assert!(matches!(
                seal(
                    &spec,
                    "el_1",
                    0,
                    SecretText::new("secret".into()),
                    &mut NoRandomness
                ),
                Err(SealError::Unsupported)
            ));
        }
    }

    #[test]
    fn context_escapes_strings_canonically() {
        assert_eq!(
            info("é\n\"", "\\\t", 2),
            "{\"card\":\"é\\n\\\"\",\"field\":\"\\\\\\t\",\"round\":2,\"v\":\"ck-sealed-text/v1\"}"
                .as_bytes()
        );
    }

    #[test]
    fn v1_1_fixture_opens_with_readme_private_key_and_bound_info_only() {
        let sample: serde_json::Value =
            serde_json::from_str(fixture!("sealed-text-v1.1/approve-request.json")).unwrap();
        let input = &sample["params"]["inputs"][0];
        let private = <X25519HkdfSha256 as Kem>::PrivateKey::from_bytes(
            &hex::decode("005f1745058397e767449339f0e3910c1f945e96456260f688182a904313412c")
                .unwrap(),
        )
        .unwrap();
        let enc = <X25519HkdfSha256 as Kem>::EncappedKey::from_bytes(
            &URL_SAFE_NO_PAD
                .decode(input["enc"].as_str().unwrap())
                .unwrap(),
        )
        .unwrap();
        let ciphertext = URL_SAFE_NO_PAD
            .decode(input["ciphertext"].as_str().unwrap())
            .unwrap();
        let open = |info: &[u8]| {
            hpke::single_shot_open::<ChaCha20Poly1305, HkdfSha256, X25519HkdfSha256>(
                &OpModeR::Base,
                &private,
                &enc,
                info,
                &ciphertext,
                b"",
            )
        };
        let context = br#"{"card":"el_1","field":"password","round":0,"v":"ck-sealed-text/v1"}"#;
        assert_eq!(open(context).unwrap(), b"invented-sudo-password");
        assert!(
            open(b"").is_err(),
            "the producer's ciphertext must not open without its binding"
        );
    }
}
