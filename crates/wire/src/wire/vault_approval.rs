//! The approval the person gives Claustrum, the vault, when they allow an
//! agent or a flow to use a secret, or allow a bot binding. The vault builds
//! a statement of what is asked and the requester carries it on its approval
//! card unchanged. Allowing it means sending the vault an envelope that names
//! each statement by its SHA-256, with the duration the person picked, before
//! the card itself is answered.
//!
//! The envelope is the phone's, byte for byte: the vault refuses anything
//! but its canonical JSON (RFC 8785: sorted keys, no whitespace), so each
//! envelope is a struct whose fields are declared in sorted order and
//! serialized compactly. Every value is ASCII text or an integer, for which
//! that is all RFC 8785 asks.
//!
//! The phone signs its envelope with a key in its secure hardware. This
//! computer's envelope carries no signature: it names the fingerprint the
//! vault gave for this computer, and the vault asks the person here to
//! confirm it's them before it grants anything. There is no approval without
//! one of the two.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Serialize;
use sha2::{Digest as _, Sha256};

pub mod paired;

/// What the vault says about taking approvals from this computer. Only
/// [`Authority::Confirm`] lets this computer offer one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Authority {
    /// The vault takes them once the person here confirms it's them. Each
    /// envelope names this fingerprint.
    Confirm(String),
    /// Somebody switched approving on this computer off.
    Off,
    /// The vault said something this app can't read, a mode it doesn't know
    /// included. Also a fleet's vault that says nothing: its reply shows
    /// where the vault is, not that it takes approvals here.
    Unreadable,
    /// The vault hasn't answered yet, or is an older one that doesn't say.
    #[default]
    Unknown,
}

impl Authority {
    /// Whether this computer can approve: only where the vault asks the
    /// person here to confirm.
    pub fn confirms(&self) -> bool {
        matches!(self, Self::Confirm(_))
    }

    fn fingerprint(&self) -> Result<&str, String> {
        match self {
            Self::Confirm(id) if is_fingerprint(id) => Ok(id),
            _ => Err("This computer’s vault isn’t set up to confirm approvals.".into()),
        }
    }
}

pub(super) fn is_fingerprint(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The most statements one envelope may name: a flow install asks for each
/// of its secrets at once, up to this many.
pub const MOST_ITEMS: usize = 16;

/// How long an approval lasts, as the statement offers it and the card
/// lets the person pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duration {
    Once,
    Hour,
    Session,
    Permanent,
    /// Until the flow's next version: offered only to flows.
    Version,
}

impl Duration {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "once" => Self::Once,
            "hour" => Self::Hour,
            "session" => Self::Session,
            "permanent" => Self::Permanent,
            "version" => Self::Version,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Once => "once",
            Self::Hour => "hour",
            Self::Session => "session",
            Self::Permanent => "permanent",
            Self::Version => "version",
        }
    }

    /// When the grant ends, exactly as the vault checks it: a fixed span
    /// after `issued_at_ms`, or 0 for a grant that ends otherwise.
    pub fn expires_at_ms(self, issued_at_ms: i64) -> i64 {
        match self {
            Self::Once => issued_at_ms + 600_000,
            Self::Hour => issued_at_ms + 3_600_000,
            Self::Session => issued_at_ms + 86_400_000,
            Self::Permanent | Self::Version => 0,
        }
    }
}

/// One statement the card carries, as the vault built it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    pub request_id: String,
    pub statement_b64url: String,
}

impl Statement {
    /// The statement's own bytes, which its digest is taken of.
    pub(crate) fn bytes(&self) -> Result<Vec<u8>, String> {
        statement_bytes(&self.statement_b64url)
    }
}

fn statement_bytes(statement_b64url: &str) -> Result<Vec<u8>, String> {
    URL_SAFE_NO_PAD
        .decode(statement_b64url.trim_end_matches('='))
        .map_err(|_| "The approval's statement can't be read.".to_string())
}

/// The lowercase hex SHA-256 of a statement's decoded bytes, which is how
/// an envelope names it.
pub fn statement_sha256(statement_b64url: &str) -> Result<String, String> {
    Ok(Sha256::digest(statement_bytes(statement_b64url)?)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// When a delete approval ends: the `request_expires_at_ms` every delete
/// statement it names carries. The vault refuses a delete envelope whose
/// `grant_expires_at_ms` is anything else, so it is copied, never worked
/// out from the time of the press as an allow's is. None when a statement
/// can't be read, carries no such time, or the statements disagree.
pub fn delete_expires_at_ms(statements: &[Statement]) -> Option<i64> {
    let mut expiry = None;
    for statement in statements {
        let bytes = URL_SAFE_NO_PAD
            .decode(statement.statement_b64url.trim_end_matches('='))
            .ok()?;
        let document: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
        let at = document.get("request_expires_at_ms")?.as_i64()?;
        if expiry.is_some_and(|known| known != at) {
            return None;
        }
        expiry = Some(at);
    }
    expiry
}

#[derive(Serialize)]
struct Item<'a> {
    request_id: &'a str,
    statement_sha256: String,
}

#[derive(Serialize)]
struct SecretUseEnvelope<'a> {
    decision: &'static str,
    device_fingerprint: &'a str,
    duration: &'static str,
    grant_expires_at_ms: i64,
    issued_at_ms: i64,
    items: Vec<Item<'a>>,
    v: &'static str,
}

#[derive(Serialize)]
struct ManifestEnvelope<'a> {
    decision: &'static str,
    device_fingerprint: &'a str,
    issued_at_ms: i64,
    proposal_id: &'a str,
    statement_sha256: String,
    v: &'static str,
}

#[derive(Serialize)]
struct AccessEnvelope<'a> {
    decision: &'static str,
    device_fingerprint: &'a str,
    issued_at_ms: i64,
    request_id: &'a str,
    statement_sha256: String,
    v: &'static str,
}

fn encode(envelope: &impl Serialize) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(envelope).expect("an envelope encodes"))
}

/// Reads the public contents of an envelope captured during a test.
#[cfg(feature = "test-support")]
pub fn test_envelope(encoded: &str) -> serde_json::Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).expect("encoded envelope"))
        .expect("envelope JSON")
}

/// The envelope that allows an agent's or a flow's use of secrets: every
/// statement named, for one duration. There is no envelope for a refusal:
/// the person declines on the card alone, and the vault's request expires.
pub(crate) fn use_envelope(
    statements: &[Statement],
    duration: Duration,
    issued_at_ms: i64,
    authority: &Authority,
) -> Result<String, String> {
    secret_envelope(
        statements,
        "allow",
        duration.as_str(),
        duration.expires_at_ms(issued_at_ms),
        issued_at_ms,
        authority,
    )
}

pub(super) fn delete_envelope(
    statements: &[Statement],
    issued_at_ms: i64,
    authority: &Authority,
) -> Result<String, String> {
    let expires_at_ms = delete_expires_at_ms(statements)
        .ok_or_else(|| "The deletion's statement can't be read.".to_string())?;
    secret_envelope(
        statements,
        "delete",
        "none",
        expires_at_ms,
        issued_at_ms,
        authority,
    )
}

fn secret_envelope(
    statements: &[Statement],
    decision: &'static str,
    duration: &'static str,
    grant_expires_at_ms: i64,
    issued_at_ms: i64,
    authority: &Authority,
) -> Result<String, String> {
    if statements.is_empty() || statements.len() > MOST_ITEMS {
        return Err(format!(
            "An approval names 1 to {MOST_ITEMS} secrets; this one names {}.",
            statements.len()
        ));
    }
    let mut items = Vec::with_capacity(statements.len());
    for statement in statements {
        if items
            .iter()
            .any(|item: &Item| item.request_id == statement.request_id)
        {
            return Err("The approval names the same secret twice.".into());
        }
        items.push(Item {
            request_id: &statement.request_id,
            statement_sha256: statement_sha256(&statement.statement_b64url)?,
        });
    }
    Ok(encode(&SecretUseEnvelope {
        decision,
        device_fingerprint: authority.fingerprint()?,
        duration,
        grant_expires_at_ms,
        issued_at_ms,
        items,
        v: "ck-secret-use-envelope/v1",
    }))
}

/// The envelope that allows a bot binding the vault proposed.
pub(super) fn binding_envelope(
    proposal_id: &str,
    statement_b64url: &str,
    issued_at_ms: i64,
    authority: &Authority,
) -> Result<String, String> {
    Ok(encode(&ManifestEnvelope {
        decision: "allow",
        device_fingerprint: authority.fingerprint()?,
        issued_at_ms,
        proposal_id,
        statement_sha256: statement_sha256(statement_b64url)?,
        v: "ck-manifest-binding-envelope/v1",
    }))
}

/// An approval of a plugin enrollment or access grant.
pub(super) fn access_envelope(
    request_id: &str,
    statement_b64url: &str,
    issued_at_ms: i64,
    authority: &Authority,
) -> Result<String, String> {
    Ok(encode(&AccessEnvelope {
        decision: "allow",
        device_fingerprint: authority.fingerprint()?,
        issued_at_ms,
        request_id,
        statement_sha256: statement_sha256(statement_b64url)?,
        v: "ck-vault-access-envelope/v1",
    }))
}

#[cfg(test)]
mod fleet_reader_tests;

/// The fingerprint a vault that asks for a confirmation gives in its
/// recorded replies.
#[cfg(test)]
pub(crate) const CONFIRMING: &str = "00000000000000000000000000000011";

/// `envelope_b64url`, one this app built for [`CONFIRMING`], with
/// `fingerprint` written over that one value and every other byte as it was.
///
/// The vault's oldest recordings come from a version that took approvals
/// without asking anyone, under a fingerprint of 32 zeros. This app builds no
/// such envelope, so only this way can the rest of its bytes be held against
/// the ones the vault wrote.
#[cfg(test)]
pub(crate) fn naming(envelope_b64url: &str, fingerprint: &str) -> String {
    let text = String::from_utf8(URL_SAFE_NO_PAD.decode(envelope_b64url).unwrap()).unwrap();
    let field = |id: &str| format!(r#""device_fingerprint":"{id}""#);
    assert_eq!(text.matches(&field(CONFIRMING)).count(), 1, "{text}");
    URL_SAFE_NO_PAD.encode(text.replace(&field(CONFIRMING), &field(fingerprint)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn confirm() -> Authority {
        Authority::Confirm(CONFIRMING.into())
    }

    fn sample(name: &str) -> Value {
        let bytes: &[u8] = match name {
            "agent" => &fixture_bytes!("desktop-dev-approval-vectors-v1/agent.json")[..],
            "flow" => &fixture_bytes!("desktop-dev-approval-vectors-v1/flow.json")[..],
            _ => &fixture_bytes!("desktop-dev-approval-vectors-v1/manifest.json")[..],
        };
        serde_json::from_slice(bytes).unwrap()
    }

    fn text<'a>(value: &'a Value, path: &[&str]) -> &'a str {
        path.iter()
            .fold(value, |value, key| &value[*key])
            .as_str()
            .unwrap()
    }

    /// The agent and flow envelopes this app builds are the bytes the vault
    /// itself produced, but for the fingerprint ([`naming`]), so the vault's
    /// canonical check passes.
    #[test]
    fn a_secret_use_envelope_is_the_vaults_own_bytes() {
        for (name, duration) in [("agent", Duration::Hour), ("flow", Duration::Version)] {
            let sample = sample(name);
            let statement = Statement {
                request_id: text(&sample, &["statement", "request_id"]).into(),
                statement_b64url: text(&sample, &["statement", "statement_b64url"]).into(),
            };
            assert_eq!(
                statement_sha256(&statement.statement_b64url).unwrap(),
                text(&sample, &["statement", "statement_sha256"]),
                "{name}: statement digest"
            );
            let issued = sample["envelope"]["issued_at_ms"].as_i64().unwrap();
            let ours = use_envelope(&[statement], duration, issued, &confirm()).unwrap();
            assert_eq!(
                naming(&ours, text(&sample, &["envelope", "device_fingerprint"])),
                text(&sample, &["request", "params", "envelope_b64url"]),
                "{name}: envelope bytes"
            );
        }
    }

    #[test]
    fn a_manifest_envelope_is_the_vaults_own_bytes() {
        let sample = sample("manifest");
        let issued = sample["envelope"]["issued_at_ms"].as_i64().unwrap();
        let ours = binding_envelope(
            text(&sample, &["envelope", "proposal_id"]),
            text(&sample, &["statement_b64url"]),
            issued,
            &confirm(),
        )
        .unwrap();
        assert_eq!(
            naming(&ours, text(&sample, &["envelope", "device_fingerprint"])),
            text(&sample, &["request", "params", "envelope_b64url"])
        );
    }

    /// Without a vault that asks the person here to confirm there is no
    /// envelope of any kind, so nothing can be sent.
    #[test]
    fn only_a_confirming_vault_gets_an_envelope() {
        let sample = sample("flow");
        let statement = Statement {
            request_id: text(&sample, &["statement", "request_id"]).into(),
            // {"request_expires_at_ms":1700000599999}
            statement_b64url: "eyJyZXF1ZXN0X2V4cGlyZXNfYXRfbXMiOjE3MDAwMDA1OTk5OTl9".into(),
        };
        let one = std::slice::from_ref(&statement);
        for (authority, built) in [
            (confirm(), true),
            (Authority::Confirm("not a fingerprint".into()), false),
            (Authority::Off, false),
            (Authority::Unreadable, false),
            (Authority::Unknown, false),
            (Authority::default(), false),
        ] {
            for envelope in [
                use_envelope(one, Duration::Version, 0, &authority),
                delete_envelope(one, 0, &authority),
                binding_envelope(
                    &statement.request_id,
                    &statement.statement_b64url,
                    0,
                    &authority,
                ),
                access_envelope(
                    &statement.request_id,
                    &statement.statement_b64url,
                    0,
                    &authority,
                ),
            ] {
                assert_eq!(envelope.is_ok(), built, "{authority:?}");
            }
        }
    }

    /// Each duration ends exactly where the vault's contract puts it; one
    /// a millisecond off is refused there.
    #[test]
    fn each_duration_ends_where_the_vault_expects() {
        let at = 1_700_000_000_000;
        assert_eq!(Duration::Once.expires_at_ms(at), at + 600_000);
        assert_eq!(Duration::Hour.expires_at_ms(at), at + 3_600_000);
        assert_eq!(Duration::Session.expires_at_ms(at), at + 86_400_000);
        assert_eq!(Duration::Permanent.expires_at_ms(at), 0);
        assert_eq!(Duration::Version.expires_at_ms(at), 0);
        for name in ["once", "hour", "session", "permanent", "version"] {
            assert_eq!(Duration::parse(name).unwrap().as_str(), name);
        }
        assert_eq!(Duration::parse("forever"), None);
    }

    #[test]
    fn an_envelope_names_one_to_sixteen_distinct_statements() {
        let sample = sample("flow");
        let one = Statement {
            request_id: "01HF7YAT000000000000000001".into(),
            statement_b64url: text(&sample, &["statement", "statement_b64url"]).into(),
        };
        let envelope =
            |statements: &[Statement]| use_envelope(statements, Duration::Version, 0, &confirm());
        assert!(envelope(&[]).is_err());
        assert!(envelope(&[one.clone(), one.clone()]).is_err());
        let many: Vec<Statement> = (0..17)
            .map(|i| Statement {
                request_id: format!("request-{i}"),
                ..one.clone()
            })
            .collect();
        assert!(envelope(&many[..16]).is_ok());
        assert!(envelope(&many).is_err());
        assert!(statement_sha256("not base64!").is_err());
    }
}
