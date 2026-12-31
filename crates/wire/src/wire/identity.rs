//! Read the Connected Devices identity of this computer, never a paired one.

use serde::Deserialize;
use serde_json::json;
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, request, result_or_bare, waiting_helps_a_read};

#[derive(Debug, Deserialize, PartialEq, Eq)]
pub struct Identity {
    pub x25519_pubkey_hex: String,
    pub ed25519_pubkey_hex: String,
    pub fingerprint_hex: String,
    pub account_name: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    NotReady,
    Unreachable,
    Refused,
    InvalidReply,
}

impl Failure {
    fn call(error: &CallError) -> Self {
        match error {
            CallError::Module(refusal) if refusal.code == "fed_not_ready" => Self::NotReady,
            _ if waiting_helps_a_read("callosum", error) => Self::Unreachable,
            _ => Self::Refused,
        }
    }
}

fn decode(bytes: &[u8]) -> Result<Identity, Failure> {
    let reply = result_or_bare(bytes).map_err(|_| Failure::InvalidReply)?;
    if reply.get("error").and_then(serde_json::Value::as_str) == Some("fed_not_ready") {
        return Err(Failure::NotReady);
    }
    let identity: Identity = serde_json::from_value(reply).map_err(|_| Failure::InvalidReply)?;
    let key = &identity.x25519_pubkey_hex;
    if key.len() != 64 || !key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(Failure::InvalidReply);
    }
    Ok(identity)
}

pub async fn read(consumer: &SubcConsumer) -> Result<Identity, Failure> {
    let (target, identity, body) = request(Op::CallosumIdentityRead, &json!({}));
    let sent = consumer.call(target.clone(), identity, body, call_options());
    let bytes = super::copy_refused::seen_reply(consumer, target, sent)
        .await
        .map_err(|error| Failure::call(&error))?;
    decode(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_request_and_replies_match_callosum_recordings() {
        let vectors: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/identity-read-v1/cases.json"
        ))
        .unwrap();
        let op = Op::CallosumIdentityRead;
        let (target, _, body) = request(op, &json!({}));
        assert_eq!(
            target,
            super::super::RouteTarget::ManagementSurface {
                module_id: "callosum".into(),
            }
        );
        assert!(matches!(op.reach(), super::super::Reach::ThisComputer));
        assert_eq!(op.far_module(), None);

        for case in vectors["cases"].as_array().unwrap() {
            assert_eq!(body, serde_json::to_vec(&case["request"]).unwrap());
            let reply = &case["reply"];
            let expected = Identity {
                x25519_pubkey_hex: reply["x25519_pubkey_hex"].as_str().unwrap().into(),
                ed25519_pubkey_hex: reply["ed25519_pubkey_hex"].as_str().unwrap().into(),
                fingerprint_hex: reply["fingerprint_hex"].as_str().unwrap().into(),
                account_name: reply["account_name"].as_str().map(str::to_owned),
            };
            assert_eq!(decode(&serde_json::to_vec(reply).unwrap()), Ok(expected));
            let wrapped = serde_json::to_vec(&json!({"result": reply})).unwrap();
            assert_eq!(
                decode(&wrapped),
                decode(&serde_json::to_vec(reply).unwrap())
            );
        }
    }

    #[test]
    fn identity_read_distinguishes_not_ready_from_invalid() {
        assert_eq!(
            decode(br#"{"error":"fed_not_ready"}"#),
            Err(Failure::NotReady)
        );
        assert_eq!(
            decode(br#"{"x25519_pubkey_hex":"123","ed25519_pubkey_hex":"123","fingerprint_hex":"123"}"#),
            Err(Failure::InvalidReply)
        );
    }
}
