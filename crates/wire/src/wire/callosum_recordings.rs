use serde_json::Value;
use subc_client_rs::CallError;

use super::{computers, device_approvals as approvals, pairing, remote_pairing_batch};

const PAIRING_13: &str = fixture!("computer-pairing-ops-v13/cases.json");
const PAIRING_14: &str = fixture!("computer-pairing-ops-v14/cases.json");
const RETURNED: &str = fixture!("devices-computer-returned-v1/cases.json");
const APPROVALS_17: &str = fixture!("device-approval-ops-v1.7/cases.json");
const APPROVALS_18: &str = fixture!("device-approval-ops-v1.8/cases.json");
const APPROVALS_19: &str = fixture!("device-approval-ops-v1.9/cases.json");

fn cases(sample: &str) -> Vec<Value> {
    let mut sample: Value = serde_json::from_str(sample).unwrap();
    sample["cases"].take().as_array().unwrap().clone()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn result(case: &Value) -> Result<Vec<u8>, CallError> {
    pairing::fixtures::answer(case)
}

#[tokio::test]
async fn callosum_recordings_pairing_and_inventory() {
    let (older, newer) = (cases(PAIRING_13), cases(PAIRING_14));
    let latest = pairing::fixtures::v17_cases();
    assert_eq!((older.len(), newer.len(), latest.len()), (64, 65, 71));
    // The first 66 entries in the latest recording are exactly the v16 cases.
    let (v16, _) = latest.split_at(66);
    assert_eq!(v16.last().unwrap()["id"], "watch_peer_still_paired");
    for case in older.iter().chain(&newer).chain(v16) {
        let id = case["id"].as_str().unwrap();
        let method = case["request"]["method"].as_str().unwrap();
        let params = &case["request"]["params"];
        let window = || params["window_id"].as_u64().unwrap();
        let fingerprint = || params["fingerprint"].as_str().unwrap();
        let success = case.get("error").is_none();
        match method {
            "callosum.pairing_candidates_read" if success => {
                let (_, skipped) = computers::list_reply(&result(case).unwrap()).unwrap();
                assert!(skipped.is_empty(), "{id}: {skipped:?}");
            }
            "callosum.devices_watch" if success => {
                for notice in case["notices"].as_array().unwrap() {
                    let (_, skipped) = computers::inventory(&bytes(notice)).unwrap();
                    assert!(skipped.is_empty(), "{id}: {skipped:?}");
                }
            }
            "callosum.pairing_candidates_read" | "callosum.devices_watch" => {
                let CallError::Module(error) = result(case).unwrap_err() else {
                    panic!("{id}: expected a module error");
                };
                let (what, retries) = if method == "callosum.devices_watch" {
                    ("the paired computers", true)
                } else {
                    ("the computers", false)
                };
                assert!(
                    !super::read_refusal(
                        "callosum",
                        what,
                        &error.code,
                        &error.message,
                        retries,
                        None
                    )
                    .is_empty(),
                    "{id}"
                );
            }
            "callosum.pairing_computer_watch" if success => {
                for event in case["events"].as_array().unwrap() {
                    let notice = pairing::notice(&bytes(event)).unwrap().expect(id);
                    assert!(notice.step.takes_place_of().is_none(), "{id}");
                    assert!(
                        !matches!(
                            notice.step,
                            pairing::Step::Paired {
                                took_place_of: Some(_),
                                ..
                            }
                        ),
                        "{id}"
                    );
                    if id == "watch_failed_copy_of_this_computer" {
                        assert_eq!(notice.step, pairing::Step::CopyOfThisComputer);
                    }
                }
            }
            "callosum.pairing_computer_watch" => {
                assert!(
                    !pairing::refusal_for(&result(case).unwrap_err(), None).is_empty(),
                    "{id}"
                );
            }
            "callosum.pairing_computer_open" => {
                let got = pairing::open_using(fingerprint(), async |_, _| result(case)).await;
                assert_eq!(got.is_ok(), success, "{id}: {got:?}");
            }
            "callosum.pairing_computer_confirm" => {
                let allows = pairing::Allows {
                    app: params.get("app").map(|app| pairing::WithApp {
                        device_key: app["device_key"].as_str().unwrap_or_default().into(),
                        approval_key: app["approval_key"].as_str().map(str::to_owned),
                    }),
                    introductions: params["allow_introductions"] == true,
                    take_place_of: None,
                };
                let got = pairing::send_confirm_using(
                    window(),
                    params["match"].as_bool().unwrap(),
                    &allows,
                    async |_, sent, _| {
                        let mut expected = params.clone();
                        // The service used to test a switch this app never sent.
                        expected
                            .as_object_mut()
                            .unwrap()
                            .shift_remove("allow_remote_pairing");
                        assert_eq!(bytes(&sent), bytes(&expected), "{id}");
                        result(case)
                    },
                )
                .await;
                assert_eq!(got.is_ok(), success, "{id}: {got:?}");
            }
            "callosum.pairing_cancel" => {
                let got = pairing::send_cancel_using(window(), async |_, _| result(case)).await;
                assert_eq!(got.is_ok(), success, "{id}: {got:?}");
            }
            "callosum.unpair" => {
                let got =
                    computers::send_unpair_using(fingerprint(), async |_, _| result(case)).await;
                assert_eq!(got.is_ok(), success, "{id}: {got:?}");
            }
            "callosum.sharing_set" => {
                let got = computers::send_share_using(
                    fingerprint(),
                    params["module"].as_str().unwrap(),
                    params["share"].as_str().unwrap(),
                    params["enabled"].as_bool().unwrap(),
                    async |_, _| result(case),
                )
                .await;
                assert_eq!(got.is_ok(), success, "{id}: {got:?}");
            }
            "callosum.remote_pairing_batch_open" => {
                let write = remote_pairing_batch::Write::OpenLocal {
                    device_key: params["device_key"].as_str().unwrap().into(),
                    request_id: params["request_id"].as_str().unwrap().into(),
                    window_id: params["window_id"].as_u64(),
                };
                let got =
                    remote_pairing_batch::send_using(&write, async |_, _, _| result(case)).await;
                assert!(
                    matches!(got, Err(remote_pairing_batch::Failure::Refused(_))),
                    "{id}: {got:?}"
                );
            }
            "callosum.approval_key_confirm" => {
                use super::paired_approval::registration::ConfirmRefusal;
                let CallError::Module(error) = result(case).unwrap_err() else {
                    panic!("{id}: expected a module error");
                };
                assert!(ConfirmRefusal::from_error(&error).is_ok(), "{id}");
            }
            _ => panic!("{id}: no reader for {method}"),
        }
    }

    let returned = cases(RETURNED);
    assert_eq!(returned.len(), 1);
    let (inventory, skipped) = computers::inventory(&bytes(&returned[0]["reply"])).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(
        inventory
            .devices
            .iter()
            .any(|d| d.trust.as_deref() == Some("suspended"))
    );
}

/// Keeping a device asks the person since v1.9. Without their yes nothing goes
/// out, and the card can be answered again.
#[test]
fn callosum_recordings_keeping_a_device_asks_the_person() {
    use approvals::{Answer, Decision};

    let cases = cases(APPROVALS_19);
    let listing = serde_json::json!({"approvals": [cases[0]["reply"]["approval"]]});
    let (listing, _) = approvals::cards(&listing).unwrap();
    let answers: Vec<_> = cases
        .iter()
        .map(|case| approvals::answer_outcome(&listing.cards[0], Decision::Cancel, result(case)))
        .collect();
    assert_eq!(
        answers,
        [
            Answer::Taken(Decision::Cancel),
            Answer::Refused("You declined. Nothing was sent.".into()),
            Answer::Refused(
                "This computer couldn't ask whether it's you. Nothing was sent.".into()
            ),
        ]
    );
}

#[test]
fn callosum_recordings_device_approvals() {
    for (sample, count) in [(APPROVALS_17, 21), (APPROVALS_18, 24)] {
        let cases = cases(sample);
        assert_eq!(cases.len(), count);
        let (list, _) = approvals::read_outcome(result(&cases[0])).unwrap();
        for case in &cases {
            let id = case["id"].as_str().unwrap();
            let success = case.get("error").is_none();
            match case["request"]["method"].as_str().unwrap() {
                "callosum.device_approvals_read" => {
                    let got = approvals::read_outcome(result(case));
                    assert_eq!(got.is_ok(), success, "{id}: {got:?}");
                    if let Ok((read, skipped)) = got {
                        assert!(skipped.is_empty(), "{id}: {skipped:?}");
                        assert_eq!(
                            read.cards.len(),
                            case["reply"]["approvals"].as_array().unwrap().len(),
                            "{id}"
                        );
                        let unreadable = matches!(
                            id,
                            "read_counts_what_it_cannot_read"
                                | "pair_fingerprint_mismatch_is_only_counted"
                        )
                        .then_some(1);
                        assert_eq!(read.unreadable, unreadable, "{id}");
                    }
                }
                "callosum.device_approval_answer" => {
                    let decision = match case["request"]["params"]["decision"].as_str().unwrap() {
                        "approve" => approvals::Decision::Approve,
                        "cancel" => approvals::Decision::Cancel,
                        other => panic!("{id}: {other}"),
                    };
                    // The outcome reader uses the submitted card only for logging.
                    let card = list
                        .cards
                        .iter()
                        .find(|card| case["request"]["params"]["id"] == card.id)
                        .unwrap_or(&list.cards[0]);
                    let got = approvals::answer_outcome(card, decision, result(case));
                    assert_eq!(
                        got == approvals::Answer::Taken(decision),
                        success,
                        "{id}: {got:?}"
                    );
                    if id == "removal_approve_unconfirmed" {
                        assert_eq!(got, approvals::Answer::Unconfirmed);
                    } else if id == "answer_to_an_unreadable_request" {
                        assert_eq!(
                            got,
                            approvals::Answer::Refused(
                                "This request needs a newer Alfonso to be shown. Nothing was sent."
                                    .into()
                            )
                        );
                    }
                }
                method => panic!("{id}: no reader for {method}"),
            }
        }
    }
}
