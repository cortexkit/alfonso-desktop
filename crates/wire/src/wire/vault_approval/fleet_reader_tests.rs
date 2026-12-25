//! The vault's own recordings of fleet-mode approvals
//! (`fixtures/secret-fleet-readers-v1`), replayed through this app's
//! envelope builders.
//!
//! In fleet mode the vault takes an allow only when it is signed with a
//! Connected Devices consent key, and the envelope names that key by its
//! 64-hex fingerprint. This app's builders name a device by a 32-hex id,
//! so they can't produce those bytes. The tests below pin exactly how
//! far apart the two are:
//! everything but the fingerprint matches byte for byte, and the
//! fingerprint itself is refused. A delete names the 32-hex device that
//! commits it, so those envelopes are this app's bytes exactly.

use super::paired::{self, PrepareError};
use super::*;
use crate::wire::paired_approval::{PairingFacts, registration::RegisteredFacts};
use serde_json::Value;

const APPROVE: &str = fixture!("secret-fleet-readers-v1.1/approve-envelopes.json");
const ANSWERS: &str = fixture!("secret-fleet-readers-v1.1/card-answers.json");
const FLOWS: &str = fixture!("secret-fleet-readers-v1/flow-requests.json");
const REMOVALS: &str = fixture!("secret-fleet-readers-v1.1/removals.json");
/// A desktop's 32-hex device id, as Connected Devices registers it
/// (`callosum-desktop-approver-v1.1`).
const DEVICE: &str = "99428f8b20c25e950740451df43b4ace";

fn json(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn decoded(encoded: &str) -> Value {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(encoded).unwrap()).unwrap()
}

/// A statement as the vault filed it, named by the request id it carries.
fn statement(encoded: &str) -> Statement {
    Statement {
        request_id: decoded(encoded)["request_id"].as_str().unwrap().into(),
        statement_b64url: encoded.into(),
    }
}

/// What a paired device registered: only the device id is an input to an
/// envelope.
fn facts(device_fingerprint: &str) -> RegisteredFacts {
    RegisteredFacts {
        pairing: PairingFacts {
            computer: "0000000000000000000000000000000a".into(),
            device_fingerprint: device_fingerprint.into(),
            pairing_id: "sample pairing".into(),
        },
        approval_key_fingerprint: device_fingerprint.into(),
    }
}

/// One recorded allow: the statements it names, and its envelope.
struct Allow {
    case: String,
    statements: Vec<Statement>,
    envelope_b64url: String,
}

impl Allow {
    fn envelope(&self) -> Value {
        decoded(&self.envelope_b64url)
    }

    fn duration(&self) -> Duration {
        Duration::parse(self.envelope()["duration"].as_str().unwrap()).unwrap()
    }

    fn issued(&self) -> i64 {
        self.envelope()["issued_at_ms"].as_i64().unwrap()
    }

    fn fingerprint(&self) -> String {
        self.envelope()["device_fingerprint"]
            .as_str()
            .unwrap()
            .into()
    }
}

/// Every allow envelope the three files record, with the statements it
/// answers: each `secret.approve` call, each allow read from the Approvals
/// feed, and the phone's `version` approval of a flow's connection.
///
/// `wrong_computer` is left out: its envelope names a request id the vault
/// never filed, on purpose, and this app builds an envelope only from the
/// statements it was shown.
fn allows() -> Vec<Allow> {
    let mut allows = Vec::new();
    for case in json(APPROVE).as_array().unwrap() {
        let name = case["case"].as_str().unwrap();
        if name == "wrong_computer" {
            continue;
        }
        allows.push(Allow {
            case: format!("approve-envelopes {name}"),
            statements: case["statements_b64url"]
                .as_array()
                .unwrap()
                .iter()
                .map(|one| statement(one.as_str().unwrap()))
                .collect(),
            envelope_b64url: case["call"]["params"]["envelope_b64url"]
                .as_str()
                .unwrap()
                .into(),
        });
    }
    for case in json(ANSWERS).as_array().unwrap() {
        let Some(envelope) = case["answer"]["secret_use_envelope_b64url"].as_str() else {
            continue;
        };
        let card = &case["card"];
        let encoded = card["secret_use"]["items"][0]["statement_b64url"]
            .as_str()
            .or_else(|| card["grant"]["local_statement_b64url"].as_str())
            .unwrap();
        allows.push(Allow {
            case: format!("card-answers {}", case["case"].as_str().unwrap()),
            statements: vec![statement(encoded)],
            envelope_b64url: envelope.into(),
        });
    }
    let flows = json(FLOWS);
    let batch = flows
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["case"] == "mixed-flow-and-connection-batch")
        .unwrap();
    let calls = batch["calls"].as_array().unwrap();
    assert_eq!(calls[2]["method"], "secret.approve");
    allows.push(Allow {
        case: "flow-requests mixed-flow-and-connection-batch".into(),
        statements: vec![statement(
            calls[1]["reply"]["statement_b64url"].as_str().unwrap(),
        )],
        envelope_b64url: calls[2]["request"]["envelope_b64url"]
            .as_str()
            .unwrap()
            .into(),
    });
    allows
}

/// Holds back every recorded fleet allow (once, session, hour and version):
/// this app's envelope matches the recorded bytes only once the consent
/// key's 64-hex fingerprint is written in by hand in place of the
/// 32-hex id, because nothing here can name that key (see the
/// next test). With that one value replaced, the items, digests, duration
/// and expiry are byte for byte the vault's. `permanent` has no fleet
/// recording: fleet statements offer only `once` and `session`.
#[test]
fn fleet_allow_envelopes_are_desktops_bytes_but_for_the_consent_key() {
    let allows = allows();
    assert_eq!(allows.len(), 11 + 4 + 1, "every recorded allow");
    let mut durations = Vec::new();
    for allow in &allows {
        let envelope = allow.envelope();
        let (duration, issued) = (allow.duration(), allow.issued());
        // Each duration ends where the vault's contract puts it.
        let lifetime = match duration {
            Duration::Once => Some(600_000),
            Duration::Hour => Some(3_600_000),
            Duration::Session => Some(86_400_000),
            Duration::Permanent | Duration::Version => None,
        };
        assert_eq!(
            envelope["grant_expires_at_ms"].as_i64().unwrap(),
            lifetime.map_or(0, |span| issued + span),
            "{}: grant_expires_at_ms",
            allow.case
        );
        let fingerprint = allow.fingerprint();
        assert_eq!(fingerprint.len(), 64, "{}", allow.case);

        let confirm = Authority::Confirm(CONFIRMING.into());
        let ours = use_envelope(&allow.statements, duration, issued, &confirm)
            .unwrap_or_else(|why| panic!("{}: {why}", allow.case));
        assert_eq!(
            naming(&ours, &fingerprint),
            allow.envelope_b64url,
            "{}: envelope bytes once the consent key is written in",
            allow.case
        );
        if !durations.contains(&duration) {
            durations.push(duration);
        }
    }
    assert_eq!(
        durations,
        [
            Duration::Once,
            Duration::Session,
            Duration::Hour,
            Duration::Version
        ]
    );
}

/// Holds back the same allows: neither of this app's envelope builders
/// takes the 64-hex consent-key fingerprint a fleet envelope must name. The
/// paired builder accepts only a 32-hex device id, and the local one only
/// this computer's 32-hex id.
#[test]
fn neither_envelope_builder_takes_a_consent_key_fingerprint() {
    let allows = allows();
    let mut seen = Vec::new();
    for allow in &allows {
        let fingerprint = allow.fingerprint();
        let (duration, issued) = (allow.duration(), allow.issued());
        assert_eq!(
            paired::prepare(
                paired::Form::SecretUse {
                    statements: &allow.statements,
                    duration,
                },
                &facts(&fingerprint),
                issued,
            )
            .err(),
            Some(PrepareError::InvalidDeviceFingerprint),
            "{}",
            allow.case
        );
        let authority = Authority::Confirm(fingerprint.clone());
        assert!(
            use_envelope(&allow.statements, duration, issued, &authority).is_err(),
            "{}",
            allow.case
        );
        if !seen.contains(&fingerprint) {
            seen.push(fingerprint.clone());
        }
        // This desktop holds an approval key with a 64-hex fingerprint of
        // its own, registered with Connected Devices beside its 32-hex
        // device id. A paired envelope names the device id, never the key.
        let mut registered = facts(DEVICE);
        registered.approval_key_fingerprint = fingerprint.clone();
        let ours = paired::prepare(
            paired::Form::SecretUse {
                statements: &allow.statements,
                duration,
            },
            &registered,
            issued,
        )
        .unwrap();
        let named = decoded(&ours.base64url())["device_fingerprint"].clone();
        assert_eq!(named, DEVICE, "{}", allow.case);
        assert_ne!(ours.base64url(), allow.envelope_b64url, "{}", allow.case);
    }
    // The approving device's key, the unknown key, the device counted
    // after filing, and the flow vault's approving device.
    assert_eq!(seen.len(), 4, "{seen:?}");
}

/// Every recorded delete on the two vaults that hold the secret: the
/// phone's envelope is the paired builder's bytes for the phone's 32-hex
/// device id, and this desktop's unsigned commit is the request this app
/// sends but for the fingerprint, which the recording has as 32 zeros
/// ([`naming`]), with `grant_expires_at_ms` copied from the statement's own
/// expiry.
#[test]
fn recorded_deletes_are_desktops_envelopes_and_its_unsigned_commit() {
    let removals = json(REMOVALS);
    let mut checked = 0;
    for vault in removals.as_array().unwrap() {
        let name = vault["vault"].as_str().unwrap();
        for call in vault["calls"].as_array().unwrap() {
            let who = call["call"].as_str().unwrap();
            if !matches!(who, "phone-delete" | "desktop-delete") {
                continue;
            }
            let steps = call["steps"].as_array().unwrap();
            let preview = &steps[0]["reply"];
            if name == "forwarded-not-home" {
                // A vault that isn't the secret's home refuses the preview,
                // so nothing is approved there.
                assert_eq!(steps.len(), 1);
                assert_eq!(preview["error"]["code"], "secret_home_elsewhere");
                continue;
            }
            assert_eq!(preview["status"], "approval_required");
            let one = statement(preview["statement_b64url"].as_str().unwrap());
            assert_eq!(one.request_id, preview["request_id"].as_str().unwrap());
            let statements = [one];
            let params = &steps[1]["params"];
            let recorded = params["envelope_b64url"].as_str().unwrap();
            let envelope = decoded(recorded);
            let issued = envelope["issued_at_ms"].as_i64().unwrap();
            let expiry = preview["expires_at_ms"].as_i64().unwrap();
            assert_eq!(
                decoded(&statements[0].statement_b64url)["request_expires_at_ms"],
                expiry
            );
            assert_eq!(envelope["grant_expires_at_ms"], expiry, "{name} {who}");
            assert_eq!(delete_expires_at_ms(&statements), Some(expiry));
            if who == "desktop-delete" {
                let request = crate::wire::vault_cards::secret_delete_request(
                    &statements,
                    issued,
                    &Authority::Confirm(CONFIRMING.into()),
                )
                .unwrap();
                assert_eq!(request.op.name(), "secret.delete");
                let mut ours = request.params.clone();
                ours["envelope_b64url"] = naming(
                    ours["envelope_b64url"].as_str().unwrap(),
                    envelope["device_fingerprint"].as_str().unwrap(),
                )
                .into();
                assert_eq!(&ours, params, "{name} {who}");
                assert!(params.get("signature_b64url").is_none());
                let reply = serde_json::to_vec(&steps[1]["reply"]).unwrap();
                assert_eq!(
                    crate::wire::secrets::decode_delete(&request, &reply),
                    Ok(()),
                    "{name} {who}: the recorded reply"
                );
            } else {
                let fingerprint = envelope["device_fingerprint"].as_str().unwrap();
                assert_eq!(fingerprint, "00000000000000000000000000000009");
                let ours = paired::prepare(
                    paired::Form::SecretDelete(&statements),
                    &facts(fingerprint),
                    issued,
                )
                .unwrap();
                assert_eq!(ours.base64url(), recorded, "{name} {who}");
            }
            checked += 1;
        }
    }
    assert_eq!(
        checked, 4,
        "both deletes on the two vaults that hold the secret"
    );
}
