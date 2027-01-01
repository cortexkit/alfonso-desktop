//! This computer's authorization for its own desktop app to join the account.

use serde::Serialize;
use std::time::Duration;
use subc_client_rs::CallError;
use zeroize::Zeroizing;

pub fn batch(computer: &str, device_key: &str, request_id: &str) -> serde_json::Value {
    serde_json::json!({
        "added": true,
        "computer": computer,
        "device_key": device_key,
        "request_id": request_id,
    })
}

pub fn confirm(
    computer: &str,
    device_key: &str,
    approval_key: &crate::approval_registration::ApprovalKey,
) -> serde_json::Value {
    serde_json::json!({
        "added": true,
        "computer": computer,
        "device_key": device_key,
        "approval_key": approval_key.base64(),
    })
}

pub fn peer_offline(error: &CallError) -> bool {
    matches!(error, CallError::Module(error) if error.code == "fed_peer_unreachable"
        && error.detail.as_ref().is_some_and(|detail| detail["retryable"] == true))
}

#[derive(Serialize)]
pub struct Keys<'a> {
    pub device_key: &'a str,
    pub ed25519_key: &'a str,
}

pub enum Answer {
    Authorized(Zeroizing<String>),
    WaitForContinue,
    OrdinarySignIn,
    AskAgain(Option<Duration>),
    Unknown,
}

fn refusal(code: &str, detail: Option<&serde_json::Value>) -> Answer {
    match code {
        "not_accepted" => Answer::WaitForContinue,
        "not_added_by_code" | "companion_not_allowed" | "fed_update_required" => {
            Answer::OrdinarySignIn
        }
        "fed_not_ready" | "fed_account_unreachable" => Answer::AskAgain(None),
        "fed_companion_refused" => match detail {
            None => Answer::AskAgain(None),
            Some(detail) => match detail["reason"].as_str() {
                Some("device_token_expired") => Answer::AskAgain(None),
                Some("rate_limited") => {
                    Answer::AskAgain(detail["retry_after_s"].as_u64().map(Duration::from_secs))
                }
                _ => Answer::OrdinarySignIn,
            },
        },
        _ => Answer::Unknown,
    }
}

pub enum Membership {
    Account(String),
    None,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Readiness {
    #[default]
    Unavailable,
    Continue,
    Ready,
}

impl Readiness {
    pub(super) fn read(this_computer: Option<&serde_json::Value>) -> Self {
        match this_computer
            .and_then(|this| this.get("own_app"))
            .and_then(serde_json::Value::as_str)
        {
            Some("ready") => Self::Ready,
            Some("continue") => Self::Continue,
            _ => Self::Unavailable,
        }
    }
}

/// Decide whether to ask before opening the key store for Alfonso's identity.
pub fn should_ask(readiness: Readiness) -> bool {
    readiness == Readiness::Ready
}

pub fn membership(reply: Result<Vec<u8>, CallError>) -> Membership {
    match reply {
        Ok(bytes) => super::result_or_bare(&bytes)
            .ok()
            .and_then(|value| {
                value["account_id"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned)
            })
            .map_or(Membership::Unknown, Membership::Account),
        Err(CallError::Module(error))
            if matches!(error.code.as_str(), "not_enrolled" | "account_deleted") =>
        {
            Membership::None
        }
        Err(_) => Membership::Unknown,
    }
}

/// No server-provided error text or raw reply leaves this reader: a reply can
/// contain the credential that enrolls the app.
pub fn answer(reply: Result<Vec<u8>, CallError>) -> Answer {
    let bytes = match reply {
        Ok(bytes) => Zeroizing::new(bytes),
        Err(CallError::Module(error)) => return refusal(&error.code, error.detail.as_ref()),
        Err(_) => return Answer::AskAgain(None),
    };
    let Ok(mut value) = super::result_or_bare(&bytes) else {
        return Answer::AskAgain(None);
    };
    let token = match value
        .get_mut("companion_authorization")
        .map(serde_json::Value::take)
    {
        Some(serde_json::Value::String(token)) => Zeroizing::new(token),
        _ => {
            return value
                .get("code")
                .and_then(serde_json::Value::as_str)
                .map_or(Answer::AskAgain(None), |code| {
                    refusal(code, value.get("detail"))
                });
        }
    };
    if token
        .strip_prefix("ck-companion-v1.")
        .is_some_and(|body| !body.is_empty())
        && value["expires_at_ms"]
            .as_str()
            .is_some_and(|ms| ms.parse::<u64>().is_ok())
    {
        Answer::Authorized(token)
    } else {
        Answer::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn companion_needs_ready_on_this_computers_inventory_before_opening_the_key_store() {
        use serde_json::json;
        let cases: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/own-app-state-v1/cases.json"
        ))
        .unwrap();
        let inventory = |this: serde_json::Value| {
            let reply = json!({"result":{"self": this, "devices":[{
                "device_class":"computer", "fingerprint":"peer", "tunnel":"established", "own_app":"ready"
            }]}});
            crate::wire::computers::inventory(&serde_json::to_vec(&reply).unwrap())
                .unwrap()
                .0
                .companion
        };
        let from_sample = |name: &str| inventory(cases[name]["self"].clone());
        assert_eq!(
            from_sample("not_added_by_code_or_no_app_allowed"),
            Readiness::Unavailable
        );
        assert_eq!(
            inventory(json!({"own_app":"future"})),
            Readiness::Unavailable
        );
        assert_eq!(inventory(json!({"own_app":true})), Readiness::Unavailable);
        let waiting = from_sample("added_and_continue_not_pressed");
        assert_eq!(waiting, Readiness::Continue);
        assert!(!should_ask(waiting));
        assert!(should_ask(from_sample("app_may_ask")));
        assert!(!should_ask(Readiness::Unavailable));
    }

    #[test]
    fn companion_retries_only_the_passing_service_refusals() {
        use serde_json::json;

        // Connected Devices 0.1.19 classifies the account service's replies
        // in crates/fed-runtime/src/runtime/companion.rs. These refusals aren't
        // in the producer recordings, which cover the normal add-by-code path.
        let answer_module = |code: &str, detail: Option<serde_json::Value>| {
            answer(Err(CallError::Module(subc_protocol::ErrorBody {
                code: code.into(),
                message: "not displayed".into(),
                detail,
            })))
        };
        for code in [
            "fed_not_ready",
            "fed_account_unreachable",
            "fed_companion_refused",
        ] {
            assert!(
                matches!(answer_module(code, None), Answer::AskAgain(None)),
                "{code}"
            );
        }
        assert!(matches!(
            answer(Err(crate::wire::no_link())),
            Answer::AskAgain(None)
        ));
        let refused = |detail| answer_module("fed_companion_refused", Some(detail));
        assert!(matches!(
            refused(json!({"reason":"device_token_expired"})),
            Answer::AskAgain(None)
        ));
        assert!(
            matches!(refused(json!({"reason":"rate_limited", "retry_after_s":101})), Answer::AskAgain(Some(after)) if after == Duration::from_secs(101))
        );
        assert!(matches!(
            refused(json!({"reason":"rate_limited"})),
            Answer::AskAgain(None)
        ));
        for reason in [
            "not_found",
            "bad_request",
            "invalid_request",
            "auth_failed",
            "revoked",
            "account_deleted",
            "account_not_active",
            "account_refused",
            "future_reason",
        ] {
            assert!(
                matches!(refused(json!({"reason":reason})), Answer::OrdinarySignIn),
                "{reason}"
            );
        }
        for code in [
            "fed_update_required",
            "not_added_by_code",
            "companion_not_allowed",
        ] {
            assert!(
                matches!(answer_module(code, None), Answer::OrdinarySignIn),
                "{code}"
            );
        }
        assert!(matches!(
            answer_module("not_accepted", None),
            Answer::WaitForContinue
        ));
        assert!(matches!(
            answer_module("future_code", None),
            Answer::Unknown
        ));
    }

    #[test]
    fn companion_decodes_the_recorded_bare_replies_and_wrapped_success() {
        let recording: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/own-alfonso-v1/companion.json"
        ))
        .unwrap();
        let cases = recording["cases"].as_array().unwrap();
        for (index, case) in cases.iter().enumerate() {
            let reply = &case["reply"];
            let keys = Keys {
                device_key: case["params"]["device_key"].as_str().unwrap(),
                ed25519_key: case["params"]["ed25519_key"].as_str().unwrap(),
            };
            assert_eq!(serde_json::to_value(keys).unwrap(), case["params"]);
            match (index, answer(Ok(serde_json::to_vec(reply).unwrap()))) {
                (0 | 2, Answer::OrdinarySignIn) | (1, Answer::WaitForContinue) => {}
                (3, Answer::Authorized(token)) => {
                    assert!(Some(token.as_str()) == reply["companion_authorization"].as_str());
                    assert!(matches!(
                        answer(Ok(serde_json::to_vec(
                            &serde_json::json!({"result": reply})
                        )
                        .unwrap())),
                        Answer::Authorized(_)
                    ));
                }
                _ => panic!("wrong outcome for recorded case {index}"),
            }
        }
        assert!(matches!(
            answer(Ok(br#"{"code":"future_code"}"#.to_vec())),
            Answer::Unknown
        ));
    }

    #[test]
    fn companion_reads_the_account_and_distinguishes_departure_from_lost_custody() {
        let recording: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/account-read-v1/cases.json"
        ))
        .unwrap();
        let cases = recording["cases"].as_array().unwrap();
        assert!(
            matches!(membership(Ok(serde_json::to_vec(&cases[0]["reply"]).unwrap())), Membership::Account(id) if id == "01ARZ3NDEKTSV4RRFFQ69G5FAV")
        );
        let refused = |case: usize| {
            membership(Err(CallError::Module(
                serde_json::from_value(cases[case]["error"].clone()).unwrap(),
            )))
        };
        assert!(matches!(refused(1), Membership::None));
        assert!(matches!(refused(3), Membership::Unknown));
    }

    #[test]
    fn companion_pairing_keeps_added_on_both_recorded_requests() {
        use crate::approval_registration::ApprovalKey;
        use crate::wire::paired_approval::registration::{
            ApprovalPublicKey, ConfirmReply, decode_confirm,
        };
        use base64::{Engine, engine::general_purpose::STANDARD};

        let recording: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/own-alfonso-v1/pairing.json"
        ))
        .unwrap();
        let cases = recording["cases"].as_array().unwrap();
        for case in &cases[..3] {
            let params = &case["params"];
            let field = |key| params[key].as_str().unwrap();
            assert_eq!(
                batch(field("computer"), field("device_key"), field("request_id")),
                *params
            );
            let reply = &case["reply"];
            if let Some(code) = reply["code"].as_str() {
                let error: subc_protocol::ErrorBody =
                    serde_json::from_value(reply.clone()).unwrap();
                assert_eq!(
                    peer_offline(&CallError::Module(error)),
                    code == "fed_peer_unreachable"
                );
            } else {
                let bytes = serde_json::to_vec(reply).unwrap();
                assert!(matches!(
                    crate::wire::remote_pairing_batch::open_reply(&bytes),
                    Some(crate::wire::remote_pairing_batch::Opened::Local { .. })
                ));
            }
        }
        let confirm_case = &cases[3];
        let params = &confirm_case["params"];
        let field = |key| params[key].as_str().unwrap();
        let key = STANDARD.decode(field("approval_key")).unwrap();
        let key =
            ApprovalKey::from_public(ApprovalPublicKey::P256(key.as_slice().try_into().unwrap()))
                .unwrap();
        assert_eq!(
            confirm(field("computer"), field("device_key"), &key),
            *params
        );
        assert!(matches!(
            decode_confirm(&serde_json::to_vec(&confirm_case["reply"]).unwrap()),
            Ok(ConfirmReply::Registered(_))
        ));
    }

    #[test]
    fn companion_one_app_is_opt_in_in_the_recorded_device_inventory() {
        let recording: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../fixtures/own-alfonso-v1/devices.json"
        ))
        .unwrap();
        for (index, case) in recording["cases"].as_array().unwrap().iter().enumerate() {
            let pairing: crate::wire::computers::RemotePairing =
                serde_json::from_value(case["remote_pairing"].clone()).unwrap();
            assert_eq!(pairing.one_app, index == 1);
        }
    }
}
