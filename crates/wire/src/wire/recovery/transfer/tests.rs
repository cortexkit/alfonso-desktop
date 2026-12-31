use serde_json::Value;

use super::*;

#[test]
fn recovery_transfer_replays_all_46_desktop_requests_and_whole_replies() {
    let rows: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../../fixtures/recovery-transfer-v1/desktop-replies.json"
    ))
    .unwrap();
    assert_eq!(rows.len(), 46);
    let mut cases = std::collections::BTreeSet::new();
    for row in rows {
        let case = row["case"].as_str().unwrap();
        assert!(cases.insert(case.to_owned()), "duplicate case {case}");
        let expected = &row["request"];
        let params = &expected["params"];
        let mut reply = row["reply"].clone();
        let bytes = serde_json::to_vec(&reply).unwrap();
        let body = Ok(bytes.as_slice());
        let (request, read) = match expected["method"].as_str().unwrap() {
            "recovery.transfer_start" => (
                StartRequest {
                    from: params["from"].as_str().unwrap(),
                    expect_id: params["expect_id"].as_str().unwrap(),
                    replace: params["replace"].as_bool().unwrap(),
                    start_id: params["start_id"].as_str().unwrap(),
                }
                .request(),
                read_back(decode_start(body), case),
            ),
            "recovery.transfer_cancel" => (
                CancelRequest {
                    request_id: params["request_id"].as_str().unwrap(),
                }
                .request(),
                read_back(decode_cancel(body), case),
            ),
            "recovery.transfer_status" => {
                if let Some(id) = params["request_id"].as_str() {
                    (
                        StatusRequest::Attempt(id).request(),
                        read_back(decode_attempt(body), case),
                    )
                } else if let Some(id) = params["start_id"].as_str() {
                    (
                        StatusRequest::Question(id).request(),
                        read_back(decode_question(body), case),
                    )
                } else {
                    (
                        StatusRequest::Latest.request(),
                        read_back(decode_status(body), case),
                    )
                }
            }
            method => panic!("{case}: unfamiliar method {method}"),
        };
        let (target, identity, sent) = request;
        let (vault, operator, _) = super::super::status_request();
        assert_eq!(target, vault, "{case}");
        assert_eq!(identity, operator, "{case}");
        assert_eq!(
            &serde_json::from_slice::<Value>(&sent).unwrap(),
            expected,
            "{case}"
        );
        // The extra provider diagnostics in this one reply aren't part of the
        // public transfer fields. Decode the whole reply before ignoring them.
        if case == "start-local-refused-after-question" {
            reply["result"]["error"]
                .as_object_mut()
                .unwrap()
                .remove("detail")
                .unwrap();
        }
        assert_eq!(read, reply, "{case}");
    }
}

fn read_back<T: Serialize>(answer: Result<T, Failure>, case: &str) -> Value {
    match answer {
        Ok(answer) => json!({ "result": answer }),
        Err(Failure::Refused(error)) => json!({ "result": { "error": error } }),
        Err(error) => panic!("{case}: {error:?}"),
    }
}

#[test]
fn recovery_transfer_preserves_new_states_reasons_and_refusal_codes() {
    let parse = |text| serde_json::from_value::<State>(json!(text)).unwrap();
    assert_eq!(parse("approved"), State::Approved);
    assert_eq!(parse("authorising"), State::Unknown("authorising".into()));
    assert_eq!(
        serde_json::from_value::<OffersReason>(json!("warming_up")).unwrap(),
        OffersReason::Unknown("warming_up".into()),
    );
    assert_eq!(
        decode_start(Ok(
            br#"{"result":{"error":{"code":"new_code","class":"permanent","origin":"new_place"}}}"#
        )),
        Err(Failure::Refused(Box::new(Refusal {
            code: Code::Unknown("new_code".into()),
            class: Class::Permanent,
            origin: Some(Origin::Unknown("new_place".into())),
            prompt_shown: None,
            retry_at_ms: None,
            reason: None,
            retry_after_ms: None,
        }))),
    );
}
