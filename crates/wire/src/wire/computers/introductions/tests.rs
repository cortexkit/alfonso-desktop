use std::future::ready;

use subc_protocol::ErrorBody;

use super::*;
use crate::wire::computers::inventory;

fn case(id: &str) -> Value {
    let suite: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/introduce-v1-pretag/operations.json"
    ))
    .unwrap();
    suite["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == id)
        .unwrap()
        .clone()
}

#[test]
fn the_devices_watch_and_read_share_the_reader_and_keep_absence_distinct() {
    let mut reply = case("missing_link_waiting_for_update")["reply"].clone();
    let wrapped = serde_json::to_vec(&json!({"result": reply})).unwrap();
    let bare = serde_json::to_vec(&reply).unwrap();
    let (read, notes) = inventory(&bare).unwrap();
    let DeviceEvent::Snapshot(watched) = device_notice(&wrapped).unwrap() else {
        panic!("a snapshot")
    };
    assert_eq!(read, watched);
    assert!(notes.is_empty());
    assert_eq!(
        read.missing_links.unwrap()[0].waiting_for,
        Some(WaitingFor::Update)
    );

    reply["missing_links"][0]["waiting_for"] = "future wait".into();
    reply["missing_links"]
        .as_array_mut()
        .unwrap()
        .push(json!({"left": "only one computer"}));
    let (read, notes) = inventory(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(notes, ["a missing pair this app cannot read (row 2)"]);
    assert!(read.introduction_rows_incomplete);
    let links = read.missing_links.unwrap();
    assert_eq!(links.len(), 1);
    assert_eq!(
        links[0].waiting_for,
        Some(WaitingFor::Other("future wait".into()))
    );

    reply["missing_links"] = json!([]);
    let (read, _) = inventory(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(read.missing_links, Some(Vec::new()));
    let (read, _) =
        inventory(&serde_json::to_vec(&case("no_missing_link")["reply"]).unwrap()).unwrap();
    assert_eq!(read.missing_links, None);
    assert!(read.devices.iter().all(|row| row.introduced_by.is_none()));
}

#[tokio::test]
async fn every_introduce_answer_uses_the_recorded_shape_and_only_a_read_can_follow() {
    let recorded = case("introduce");
    let requested = &recorded["request"]["params"];
    let pair = Pair::new(
        requested["left"].as_str().unwrap(),
        requested["right"].as_str().unwrap(),
    );
    let refreshed = serde_json::to_vec(&case("no_missing_link")["reply"]).unwrap();
    for (name, expected, reads) in [
        ("introduce", None, false),
        ("introduce_declined", Some(Failure::Declined), false),
        ("introduce_not_paired", Some(Failure::NotPaired), true),
        ("introduce_bad_request", Some(Failure::BadRequest), false),
        ("lost", Some(Failure::Unanswered), true),
        ("unreadable", Some(Failure::Unanswered), true),
    ] {
        let response = match name {
            "lost" => Err(CallError::OutcomeUnknown("lost reply".into())),
            "unreadable" => Ok(b"{}".to_vec()),
            _ => {
                let reply = case(name)["reply"].clone();
                if let Some(code) = reply["code"].as_str() {
                    // Changing the service's words doesn't change which refusal this is.
                    let mut error = ErrorBody::new(code, "different service wording");
                    error.detail = reply.get("detail").cloned();
                    Err(CallError::Module(error))
                } else {
                    Ok(serde_json::to_vec(&reply).unwrap())
                }
            }
        };
        let mut response = Some(response);
        let mut calls = Vec::new();
        let answer = send_using(&pair, |op, params, options| {
            calls.push(op);
            ready(if op == Op::CallosumIntroduce {
                assert_eq!(params, json!({"left": pair.left, "right": pair.right}));
                assert_eq!(options.timeout, crate::wire::pairing::CONFIRM_TIMEOUT);
                response.take().expect("only one write")
            } else {
                assert_eq!(op, Op::CallosumDevicesRead);
                assert_eq!(params, json!({}));
                Ok(refreshed.clone())
            })
        })
        .await;
        match expected {
            Some(failure) => assert_eq!(answer.result.err(), Some(failure), "{name}"),
            None => assert_eq!(
                answer.result.unwrap().introduction_id,
                recorded["reply"]["introduction_id"]
            ),
        }
        assert_eq!(answer.inventory.is_some(), reads, "{name}");
        if reads {
            assert_eq!(calls, [Op::CallosumIntroduce, Op::CallosumDevicesRead]);
        } else {
            assert_eq!(calls, [Op::CallosumIntroduce]);
        }
    }
}
