use super::{fixtures::*, *};
use serde_json::json;

const OLD: &str = "9f72ea0cf49536e3c66c787f705186df";

fn earlier_box() -> OldDevice {
    OldDevice {
        name: "Earlier box".into(),
        fingerprint: OLD.into(),
    }
}

#[test]
fn pairing_watch_applies_offer_only_changes_and_reports_what_ended() {
    let mut pairing = Pairing::default();
    let generation = pairing.begin("new", "Build box");
    let events = v17_case("watch_replacement")["events"].as_array().unwrap();
    let code = |peer_confirmed: bool, offered: bool| Step::Code {
        code: "082 917".into(),
        confirm_by: if peer_confirmed {
            4_000_000_165_000
        } else {
            4_000_000_120_000
        },
        peer_confirmed,
        takes_place_of: offered.then(earlier_box),
    };
    let expected = [
        Step::Waiting {
            peer_still_paired: false,
        },
        code(false, true),
        code(false, false),
        code(false, true),
        code(true, true),
        Step::Paired {
            name: "Build box".into(),
            typed: false,
            took_place_of: Some(earlier_box()),
        },
    ];
    assert_eq!(events.len(), expected.len());
    for (event, expected) in events.iter().zip(expected) {
        let body = serde_json::to_vec(&json!({"result": event})).unwrap();
        let notice = notice(&body).unwrap().unwrap();
        assert_eq!(notice.step, expected);
        assert!(pairing.apply_notice(generation, Ok(notice.clone())));
        assert!(!pairing.apply_notice(generation, Ok(notice)));
        assert_eq!(pairing.session.as_ref().unwrap().step, expected);
    }
}

#[test]
fn pairing_watch_without_consent_still_ends_as_already_paired() {
    let events = v17_case("watch_without_replacement")["events"]
        .as_array()
        .unwrap();
    let steps: Vec<_> = events
        .iter()
        .map(|event| step(&serde_json::to_vec(event).unwrap()).unwrap().unwrap())
        .collect();
    assert_eq!(
        steps,
        [
            Step::Waiting {
                peer_still_paired: false
            },
            Step::Code {
                code: "082 917".into(),
                confirm_by: 4_000_000_120_000,
                peer_confirmed: false,
                takes_place_of: Some(earlier_box()),
            },
            Step::Failed {
                reason: ALREADY_PAIRED.into(),
                old_device: Some(earlier_box())
            },
        ]
    );
}

#[test]
fn pairing_watch_ignores_incomplete_replacement_entries() {
    for (id, index, field) in [
        ("watch_replacement", 1, "takes_place_of"),
        ("watch_replacement", 4, "takes_place_of"),
        ("watch_replacement", 5, "took_place_of"),
    ] {
        let mut event = v17_case(id)["events"][index].clone();
        let read = |event: &Value| step(&serde_json::to_vec(event).unwrap()).unwrap();
        event.as_object_mut().unwrap().remove(field);
        let absent = read(&event);
        for value in [
            json!("old"),
            json!({}),
            json!({"name": "Earlier box"}),
            json!({"fingerprint": OLD}),
            json!({"name": " ", "fingerprint": OLD}),
            json!({"name": "Earlier box", "fingerprint": " "}),
            json!({"name": 42, "fingerprint": OLD}),
        ] {
            event[field] = value;
            assert_eq!(read(&event), absent, "{event}");
        }
    }
}

#[tokio::test]
async fn pairing_confirmation_sends_recorded_bytes_and_distinguishes_the_refusal() {
    for (id, replace, refusal) in [
        ("computer_confirm_without_replacement", false, None),
        ("computer_confirm_replacement", true, None),
        (
            "computer_confirm_replacement_connected",
            true,
            Some("Something changed in the meantime. Look at it again, then answer."),
        ),
        (
            "computer_confirm_not_pending",
            false,
            Some("The code is no longer waiting for an answer."),
        ),
    ] {
        let case = v17_case(id);
        let recorded = &case["request"];
        let window = recorded["params"]["window_id"].as_u64().unwrap();
        let allows = Allows {
            take_place_of: replace.then(|| OLD.into()),
            ..Allows::default()
        };
        let result = send_confirm_using(window, true, &allows, async |op, params, _| {
            assert_eq!(
                request(op, &params).2,
                serde_json::to_vec(recorded).unwrap(),
                "{id}"
            );
            answer(case)
        })
        .await;
        match refusal {
            None => assert_eq!(result, Ok(()), "{id}"),
            Some(words) => assert_eq!(
                result,
                Err(Unconfirmed {
                    code: Some("fed_pairing_not_pending".into()),
                    words: words.into(),
                }),
                "{id}"
            ),
        }
    }

    let allows = Allows {
        take_place_of: Some(OLD.into()),
        ..Allows::default()
    };
    send_confirm_using(7, false, &allows, async |op, params, _| {
        assert_eq!(request(op, &params).2, br#"{"method":"callosum.pairing_computer_confirm","params":{"match":false,"window_id":7}}"#);
        Ok(b"{}".to_vec())
    }).await.unwrap();
}
