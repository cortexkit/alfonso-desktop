use serde_json::json;

use super::*;

fn recording() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../fixtures/computer-add-ops-v1/cases.json"
    ))
    .unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

const OPS: [Op; 6] = [
    Op::CallosumComputerAddOpen,
    Op::CallosumComputerAddConfirm,
    Op::CallosumComputerAddDecline,
    Op::CallosumComputerAddRead,
    Op::CallosumComputerAddWatch,
    Op::CallosumComputerAddTakeBack,
];

#[test]
fn computer_add_recording_pins_all_six_local_calls_and_their_bare_answers() {
    let record = recording();
    let calls = record["operations"].as_array().unwrap();
    let request = calls[0]["response"]["request"].as_str().unwrap();
    let asking = row(&bytes(&calls[0]["response"])).unwrap();
    let writes = [
        Some(Write::Open(Code::new(Zeroizing::new(
            calls[0]["params"]["code"].as_str().unwrap().to_owned(),
        )))),
        Some(Write::Confirm(asking.confirmation())),
        Some(Write::Decline(request.into())),
        None,
        None,
        Some(Write::TakeBack(request.into())),
    ];
    let steps = [
        Step::Asking,
        Step::Deciding,
        Step::InProgress,
        Step::Added,
        Step::Added,
        Step::TakingBack,
    ];
    assert_eq!(calls.len(), OPS.len());
    for (index, ((op, write), step)) in OPS.into_iter().zip(writes).zip(steps).enumerate() {
        let call = &calls[index];
        assert_eq!(call["method"], op.name());
        assert_eq!(op.reach(), super::super::Reach::ThisComputer);
        assert_eq!(op.module(), "callosum");
        let response = bytes(&call["response"]);
        if let Some(write) = write {
            assert_eq!(write.op(), op);
            let body = write.body();
            let sent: Value = serde_json::from_slice(&body).unwrap();
            // A failing assertion must not print even the recording's pretend code.
            assert!(sent == json!({"method": op.name(), "params": call["params"]}));
            match write.answer(Ok(response)).unwrap() {
                Reply::Row(row) => {
                    assert_eq!(row.step, step);
                    assert_eq!(row.request, request);
                }
                Reply::Declined => assert_eq!(op, Op::CallosumComputerAddDecline),
            }
        } else {
            let (_, _, body) = super::super::request(op, &json!({}));
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap()["params"],
                call["params"]
            );
            let snapshot = adds(&response).unwrap();
            assert!(snapshot.offered);
            assert_eq!(snapshot.adds[0].step, step);
            assert_eq!(snapshot.adds[0].request, request);
        }
    }
    assert!(write_options(OPS[0]).timeout.as_secs() > 40);
    assert!(write_options(OPS[1]).timeout.as_secs() >= 290);
    assert!(write_options(OPS[5]).timeout.as_secs() < 40);
}

#[test]
fn computer_add_every_recorded_step_and_refusal_reads() {
    let record = recording();
    let recorded_steps = record["steps"].as_array().unwrap();
    let expected = [
        Step::Asking,
        Step::Deciding,
        Step::Approving,
        Step::Added,
        Step::TakingBack,
        Step::TakenBack,
        Step::Failed,
    ];
    assert_eq!(recorded_steps.len(), expected.len());
    for (recorded, step) in recorded_steps.iter().zip(expected) {
        let row = row(&bytes(recorded)).unwrap();
        assert_eq!(row.step, step);
        if step == Step::Failed {
            assert_eq!(row.reason.as_deref(), Some("interrupted"));
        }
    }
    let refusals = record["refusals"].as_array().unwrap();
    assert!(!refusals.is_empty());
    for refused in refusals {
        let error = CallError::Module(
            serde_json::from_value(refused["response"]["error"].clone()).unwrap(),
        );
        let reason = refused["reason"].as_str();
        let received = Refusal::of(&error);
        assert_eq!(received.kind, RefusalKind::Add);
        assert_eq!(received.reason.as_deref(), reason);
        assert_eq!(
            received.retry_after_s,
            refused["response"]["error"]["detail"]["retry_after_s"].as_u64()
        );
        assert_eq!(received.add.is_some(), reason == Some("changed"));
        if let Some(changed) = received.add {
            assert_eq!(changed.step, Step::Asking);
        }
    }
}

#[test]
fn computer_add_full_rows_keep_unknown_steps_members_and_reasons() {
    // Unknown future steps and members aren't in the service's recordings.
    let example = json!({
        "request": "01J00000000000000000000002", "name": "Test Mac", "platform": "macos",
        "step": "a_step_from_a_newer_service", "in_account": "not_yet_known",
        "approved_by": {"name": "mac-studio", "this_computer": true},
        "network": {"kind": "other", "city": "Frankfurt am Main", "country": "DE"},
        "ends_at_ms": 1798740799000_i64, "works_at_ms": 1798741399000_i64,
        "can_take_back": true, "waiting_there": true,
        "computers": [{"fingerprint": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "name": "server",
            "connected": true, "introduction": "accepted", "link": "refused", "reason": "new_link_reason"}],
        "replaces": {"fingerprint": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "name": "Test Mac"},
        "reason": "new_row_reason", "message": "It’s still being added.", "new_field": [0]
    });
    let snapshot = adds(&bytes(
        &json!({"result": {"offered": true, "adds": [example]}}),
    ))
    .unwrap();
    let addition = &snapshot.adds[0];
    assert_eq!(addition.step, Step::InProgress);
    assert!(!addition.in_account);
    assert_eq!(addition.reason.as_deref(), Some("new_row_reason"));
    assert_eq!(addition.message.as_deref(), Some("It’s still being added."));
    assert_eq!(
        addition.computers[0].reason.as_deref(),
        Some("new_link_reason")
    );
    assert_eq!(
        serde_json::to_value(addition.confirmation()).unwrap(),
        json!({
            "request": "01J00000000000000000000002", "network": "other",
            "computers": ["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"], "replaces": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
        })
    );
}

#[test]
fn computer_add_reads_the_recorded_question_links_and_phone_approval() {
    let rows: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/computer-add-ops-v1/rows.json"
    ))
    .unwrap();
    let rows = &rows["rows"];
    let question = row(&bytes(
        &rows["asking_with_three_computers_and_a_replacement"],
    ))
    .unwrap();
    assert_eq!(
        question.fingerprint.as_deref(),
        Some("de1349c105ffe29ab10b68492986aa6c")
    );
    assert_eq!(question.computers.len(), 3);
    assert!(!question.computers[2].connected);
    assert_eq!(
        question.computers[1].introduction.as_deref(),
        Some("asks_there")
    );
    assert_eq!(
        question.replaces.as_ref().map(|one| one.name.as_str()),
        Some("Old North Studio")
    );
    assert_eq!(
        question
            .network
            .as_ref()
            .and_then(|network| network.city.as_deref()),
        Some("Pine Lake")
    );
    let added = row(&bytes(&rows["added_with_every_link"])).unwrap();
    assert!(added.waiting_there);
    assert!(!added.can_take_back);
    assert_eq!(
        added
            .computers
            .iter()
            .filter_map(|one| one.link.as_deref())
            .collect::<Vec<_>>(),
        [
            "waiting",
            "connected",
            "asks_there",
            "refused",
            "needs_update"
        ]
    );
    let elsewhere = row(&bytes(&rows["added_by_another_device"])).unwrap();
    assert_eq!(elsewhere.approved_at_ms, Some(1798740799000));
    assert!(!elsewhere.approved_by.unwrap().this_computer);
}

#[test]
fn computer_add_code_does_not_escape_in_debug_or_an_echoed_refusal() {
    let digits = "6820-1475-9613";
    let write = Write::Open(Code::new(Zeroizing::new(digits.into())));
    assert!(!format!("{write:?}").contains(digits));
    let error = CallError::Module(ErrorBody::new(
        "fed_computer_add_refused",
        "That code, 6820 1475 9613, did not match.",
    ));
    let refused = write.answer(Err(error)).unwrap_err();
    assert_eq!(refused.kind, RefusalKind::Add);
    assert!(refused.message.is_none());
    assert!(!format!("{refused:?}").contains("6820"));
}
