use super::*;
use crate::wire::Request;
use crate::wire::recovery::{self, FileMade};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use sha2::{Digest, Sha256};

macro_rules! pin {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../../../../fixtures/recovery-file-choice-v1.2/",
            $name
        ))
    };
}

const FILE: &[u8] = pin!("kept-password-vector.ckrec");
const PINS: &[(&str, &[u8])] = &[
    ("create-passkey.json", pin!("create-passkey.json")),
    ("create-password.json", pin!("create-password.json")),
    ("file_limit_reached.json", pin!("file_limit_reached.json")),
    ("kept-passkey.json", pin!("kept-passkey.json")),
    ("kept-password-vector.ckrec", FILE),
    ("kept-password.json", pin!("kept-password.json")),
    ("operator_declined.json", pin!("operator_declined.json")),
    ("password_rejected.json", pin!("password_rejected.json")),
    ("recovery_busy.json", pin!("recovery_busy.json")),
    ("request_unknown.json", pin!("request_unknown.json")),
];

fn exchanges(bytes: &[u8]) -> Vec<Value> {
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn every_file_choice_exchange_round_trips() {
    let sums = std::str::from_utf8(pin!("SHA256SUMS")).unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(sums)),
        "892d6eef08b3809156101da5f5783bb67570c5604ead38fde94313cb5d125790",
        "the manifest from the vault’s recovery-file-choice-v1.2 tag"
    );
    let actual = PINS
        .iter()
        .map(|(name, body)| format!("{:x}  {name}\n", Sha256::digest(body)))
        .collect::<String>();
    assert_eq!(actual, sums);

    for (name, pin) in PINS.iter().filter(|(name, _)| name.ends_with(".json")) {
        for exchange in exchanges(pin) {
            let request = &exchange["request"];
            let params = &request["params"];
            let text = |field: &str| params[field].as_str().unwrap();
            let create_id = params["create_request_id"].as_str();
            let response = &exchange["response"];
            let result = &response["result"];
            let bytes = || serde_json::to_vec(response).unwrap();
            let (target, rebuilt) = match request["method"].as_str().unwrap() {
                "recovery.key_create_prepare" => {
                    // This sample uses a placeholder instead of fresh words.
                    // A production reply with that placeholder is not a key.
                    assert_eq!(
                        recovery::decode_prepare(Ok(bytes())).unwrap_err(),
                        Failure::Unreadable
                    );
                    plain(recovery::prepare_request(
                        params["replace"].as_bool().unwrap(),
                    ))
                }
                "recovery.key_create_confirm" => {
                    assert_eq!(
                        recovery::decode_confirm(Ok(&bytes())).unwrap(),
                        result["recovery_key_id"]
                    );
                    plain(recovery::confirm_request(
                        text("request_id"),
                        text("recovery_key_id"),
                    ))
                }
                "recovery.status" => {
                    let status = recovery::decode_status(Ok(&bytes())).unwrap();
                    assert_eq!(
                        status.password_file_made_at_ms,
                        result["password_file_made_at_ms"]
                            .as_i64()
                            .map_or(FileMade::None, FileMade::At)
                    );
                    plain(recovery::status_request())
                }
                "recovery.passkey_prepare" => {
                    let prepared = passkey::decode_prepare(Ok(&bytes())).unwrap();
                    assert_eq!(prepared.request_id, result["request_id"]);
                    plain(create_id.map_or_else(
                        passkey::prepare_request,
                        passkey::prepare_for_create_request,
                    ))
                }
                "recovery.passkey_seal" => {
                    assert_eq!(
                        passkey::decode_seal(Ok(&bytes())).unwrap_err(),
                        Failure::Unreadable
                    );
                    let credential = URL_SAFE_NO_PAD
                        .decode(text("credential_id_b64url"))
                        .unwrap();
                    let prf = passkey::PrfOutput::new(
                        URL_SAFE_NO_PAD.decode(text("prf_output_b64url")).unwrap(),
                    )
                    .unwrap();
                    secret(passkey::seal_request(text("request_id"), &credential, &prf))
                }
                "recovery.password_file_create" => {
                    let answer = decode_file(Ok(bytes()));
                    if let Some(error) = result.get("error") {
                        assert_eq!(
                            answer.unwrap_err(),
                            Failure::Refused {
                                code: error["code"].as_str().unwrap().into(),
                                transient: error["class"] == "transient",
                                reason: error["reason"].as_str().map(str::to_owned),
                                retry_after_ms: error["retry_after_ms"].as_u64(),
                            }
                        );
                    } else {
                        assert_eq!(answer.unwrap_err(), Failure::Unreadable);
                        let mut stand_in = response.clone();
                        stand_in["result"]["file_b64url"] = URL_SAFE_NO_PAD.encode(FILE).into();
                        let sealed =
                            decode_file(Ok(serde_json::to_vec(&stand_in).unwrap())).unwrap();
                        assert_eq!(sealed.file, FILE);
                        assert_eq!(sealed.file_name, result["file_name"]);
                        assert_eq!(sealed.recovery_key_id, result["recovery_key_id"]);
                    }
                    secret(file_request(text("password"), create_id))
                }
                _ => panic!("unknown request in {name}"),
            };
            assert_eq!(target, recovery::VAULT);
            assert!(
                rebuilt.as_slice() == serde_json::to_vec(request).unwrap(),
                "request bytes in {name}"
            );
        }
    }
}

fn plain((target, _, body): Request) -> (String, Vec<u8>) {
    (crate::wire::target_module(&target).to_owned(), body)
}

fn secret((target, _, body): KeyRequest) -> (String, Vec<u8>) {
    (
        crate::wire::target_module(&target).to_owned(),
        body.as_ref().to_vec(),
    )
}

pub(in crate::wire::recovery) fn redaction_inputs() -> (String, String, String) {
    let mut exchange = exchanges(pin!("kept-password.json")).remove(0);
    let password = exchange["request"]["params"]["password"].as_str().unwrap();
    let (_, _, body) = file_request(password, None);
    let encoded = URL_SAFE_NO_PAD.encode(FILE);
    exchange["response"]["result"]["file_b64url"] = encoded.clone().into();
    let sealed = decode_file(Ok(serde_json::to_vec(&exchange["response"]).unwrap())).unwrap();
    let password = exchange["request"]["params"]["password"].as_str().unwrap();
    let displayed = format!("{body:?} {sealed:?}");
    assert!(!displayed.contains(&format!("{:?}", FILE)));
    (displayed, password.into(), encoded)
}
