//! Every sample in Callosum's `remote-pairing-batch-v1` that this computer's
//! side reads or sends goes through the readers and writers here. The
//! device's side of the same samples is read by the account library
//! (`crates/fed`), which runs it.

use super::*;
use serde_json::Value;

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/remote-pairing-batch-v1"
);

fn operations() -> Value {
    let text = std::fs::read_to_string(format!("{DIR}/operations.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The valid and the invalid payloads of one operation's list.
fn payloads(operation: &str, list: &str) -> (Vec<Value>, Vec<Value>) {
    let all = operations();
    let items = all[operation][list].as_array().unwrap().clone();
    let (invalid, valid): (Vec<_>, Vec<_>) = items
        .into_iter()
        .partition(|item| item.get("error_contains").is_some());
    let payload = |item: Value| item["payload"].clone();
    (
        valid.into_iter().map(payload).collect(),
        invalid.into_iter().map(payload).collect(),
    )
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The live reply may come bare or inside a success body; both read alike.
fn both_shapes(value: &Value) -> [Vec<u8>; 2] {
    [bytes(value), bytes(&json!({ "result": value }))]
}

#[test]
fn batch_requests_are_the_samples() {
    let (open, invalid_open) = payloads("callosum.remote_pairing_batch_open", "requests");
    let local = Write::OpenLocal {
        device_key: "80".repeat(32),
        request_id: "23".repeat(16),
        window_id: None,
    };
    let device = Write::OpenDevice {
        device: "bd75a82b9957d6d043076dea52262635".into(),
    };
    assert_eq!(local.params(), open[0]);
    assert_eq!(device.params(), open[1]);
    // The sample that redeems a typed confirmation token is never sent:
    // this app has no step that asks for one.
    assert!(open[2].get("confirm").is_some());
    assert!(device.params().get("confirm").is_none());
    for bad in invalid_open {
        assert_ne!(local.params(), bad);
        assert_ne!(device.params(), bad);
    }
    assert_eq!(local.op(), Op::CallosumRemotePairingBatchOpen);
    assert_eq!(device.op(), Op::CallosumRemotePairingBatchOpen);

    let (cancel, _) = payloads("callosum.remote_pairing_batch_cancel", "requests");
    let write = Write::Cancel {
        batch_id: "42".repeat(16),
    };
    assert_eq!(write.params(), cancel[0]);
    assert_eq!(write.op(), Op::CallosumRemotePairingBatchCancel);

    let (watch, _) = payloads("callosum.remote_pairing_batch_watch", "requests");
    assert_eq!(json!({ "batch_id": "42".repeat(16) }), watch[0]);
}

/// A batch on the person's yes to a pairing names that pairing's window, and
/// tells a computer that isn't connected yet from a yes that no longer counts.
#[tokio::test]
async fn an_open_on_a_pairings_yes_is_the_recorded_one() {
    use crate::wire::pairing::fixtures::{answer, case};
    for (id, refusal) in [
        (
            "batch_open_window_not_connected",
            Refusal::PeerUnreachable { retryable: true },
        ),
        ("batch_open_window_stale", Refusal::ConfirmationStale),
    ] {
        let recorded = &case(id)["request"];
        let params = &recorded["params"];
        let write = Write::OpenLocal {
            device_key: params["device_key"].as_str().unwrap().into(),
            request_id: params["request_id"].as_str().unwrap().into(),
            window_id: params["window_id"].as_u64(),
        };
        let reply = send_using(&write, async |op, sent, _| {
            assert_eq!(op.name(), recorded["method"], "{id}");
            assert_eq!(bytes(&sent), bytes(params), "{id}");
            answer(case(id))
        })
        .await;
        assert_eq!(reply, Err(Failure::Refused(refusal)), "{id}");
    }
}

#[test]
fn batch_open_replies_read_as_the_samples_say() {
    let (valid, invalid) = payloads("callosum.remote_pairing_batch_open", "replies");
    for shape in both_shapes(&valid[0]) {
        let Some(Opened::Local {
            batch_id,
            device,
            targets,
            request_id,
            reply,
        }) = open_reply(&shape)
        else {
            panic!("the local reply didn't read");
        };
        assert_eq!(batch_id, "42".repeat(16));
        assert_eq!(request_id, "23".repeat(16));
        assert_eq!(device.class, Class::App);
        assert_eq!(device.name, "Example desktop app");
        assert_eq!(
            targets,
            [Offered {
                target_key: "10".repeat(32),
                name: "Relay-only VM".into(),
                short_fp: "baa501b3".into(),
            }]
        );
        // The account library gets the bare reply, capability and all.
        assert_eq!(reply, valid[0]);
    }
    for shape in both_shapes(&valid[1]) {
        let Some(Opened::Device {
            batch_id,
            device,
            targets,
        }) = open_reply(&shape)
        else {
            panic!("the device reply didn't read");
        };
        assert_eq!(batch_id, "42".repeat(16));
        assert_eq!(device.class, Class::Phone);
        assert_eq!(device.fingerprint, "bd75a82b9957d6d043076dea52262635");
        assert_eq!(targets.len(), 1);
    }
    assert_eq!(invalid.len(), 2);
    for bad in invalid {
        assert!(open_reply(&bytes(&bad)).is_none(), "{bad}");
    }
}

#[test]
fn a_local_reply_is_only_a_desktop_apps() {
    let (valid, _) = payloads("callosum.remote_pairing_batch_open", "replies");
    let mut phone = valid[0].clone();
    phone["device"]["class"] = json!("phone");
    assert!(open_reply(&bytes(&phone)).is_none());
    let mut repeated = valid[1].clone();
    let target = repeated["targets"][0].clone();
    repeated["targets"] = json!([target.clone(), target]);
    assert!(open_reply(&bytes(&repeated)).is_none());
}

#[test]
fn batch_watch_replies_read_as_the_samples_say() {
    let (valid, invalid) = payloads("callosum.remote_pairing_batch_watch", "replies");
    for shape in both_shapes(&valid[0]) {
        let state = snapshot(&shape).unwrap();
        assert_eq!(state.state, State::Pairing);
        assert_eq!(state.device.name, "Example phone");
        assert_eq!(
            state.targets,
            [Target {
                fingerprint: "baa501b37267c06d8d20f316622f90a3".into(),
                name: "Relay-only VM".into(),
                target_key: "10".repeat(32),
                state: TargetState::Matched,
            }]
        );
    }
    assert_eq!(invalid.len(), 5);
    for bad in invalid {
        assert!(snapshot(&bytes(&bad)).is_none(), "{bad}");
    }
}

#[test]
fn a_cancel_is_answered_by_an_empty_object_only() {
    let (valid, invalid) = payloads("callosum.remote_pairing_batch_cancel", "replies");
    let write = Write::Cancel {
        batch_id: "42".repeat(16),
    };
    for shape in both_shapes(&valid[0]) {
        assert_eq!(write_reply(&write, &shape), Ok(Reply::Cancelled));
    }
    for bad in invalid {
        assert_eq!(
            write_reply(&write, &bytes(&bad)),
            Err(Failure::OutcomeUnknown)
        );
    }
    // An open whose answer doesn't read may still have opened a batch.
    let open = Write::OpenDevice {
        device: "bd".repeat(16),
    };
    assert_eq!(write_reply(&open, b"{}"), Err(Failure::OutcomeUnknown));
}

#[test]
fn every_refusal_this_computer_names_is_known() {
    let all = operations();
    for operation in [
        "callosum.remote_pairing_batch_open",
        "callosum.remote_pairing_batch_watch",
        "callosum.remote_pairing_batch_cancel",
    ] {
        for code in all[operation]["refusals"].as_array().unwrap() {
            let code = code.as_str().unwrap();
            assert!(
                !matches!(Refusal::decode(code), Refusal::Other(_)),
                "{operation}: {code}"
            );
        }
    }
    let typed = &all["callosum.remote_pairing_batch_open"]["typed_confirmation_required"];
    assert_eq!(
        Refusal::decode(typed["code"].as_str().unwrap()),
        Refusal::TypedConfirmationRequired
    );
}

/// Why the person's confirmation is missing keeps Callosum's own sentence,
/// whatever the code; an older Callosum's refusal reads as it did.
#[tokio::test]
async fn a_missing_confirmation_keeps_callosums_sentence() {
    use super::operator_confirmation::samples::{older, refusals};
    let open = Write::OpenDevice {
        device: "bd".repeat(16),
    };
    let opened = async |refusal| {
        send_using(&open, async |_, _, _| Err(CallError::Module(refusal)))
            .await
            .unwrap_err()
    };
    for refusal in refusals("Nothing was paired.") {
        assert_eq!(
            opened(refusal.clone()).await,
            Failure::Refused(Refusal::Unconfirmed(refusal.message.clone()))
        );
        assert_eq!(
            opened(older(&refusal)).await,
            Failure::Refused(Refusal::Other(refusal.code))
        );
    }
}

/// Each state sequence's view from this computer reads, and a declined
/// prompt ends the batch with every computer skipped as declined.
#[test]
fn every_sequence_reads_from_this_computers_side() {
    let mut read = 0;
    for entry in std::fs::read_dir(DIR).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".json") || name == "operations.json" {
            continue;
        }
        let sample: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let state = snapshot(&bytes(&sample["c_watch"]))
            .unwrap_or_else(|| panic!("{name}: this computer's state didn't read"));
        assert_eq!(state.batch_id, "42".repeat(16), "{name}");
        read += 1;
    }
    assert_eq!(read, 28);

    let declined: Value = serde_json::from_str(
        &std::fs::read_to_string(format!("{DIR}/prompt-02-declined.json")).unwrap(),
    )
    .unwrap();
    let state = snapshot(&bytes(&declined["c_watch"])).unwrap();
    assert_eq!(state.state, State::Ended(Outcome::Declined));
    assert!(
        state
            .targets
            .iter()
            .all(|t| t.state == TargetState::Skipped(Code::Declined))
    );
}

#[test]
fn a_target_carries_a_code_only_where_its_state_has_one() {
    let base = json!({
        "fingerprint": "baa501b37267c06d8d20f316622f90a3",
        "name": "VM",
        "target_key": "10".repeat(32),
    });
    let with = |state: &str, code: Option<&str>| {
        let mut value = base.clone();
        value["state"] = json!(state);
        if let Some(code) = code {
            value["code"] = json!(code);
        }
        target(&value).map(|t| t.state)
    };
    assert_eq!(
        with("skipped", Some("fed_not_allowed")),
        Some(TargetState::Skipped(Code::NotAllowed))
    );
    assert_eq!(with("skipped", None), None);
    assert_eq!(
        with("expired", Some("fed_pairing_expired")),
        Some(TargetState::Expired)
    );
    assert_eq!(with("expired", Some("fed_pairing_busy")), None);
    assert_eq!(with("expired", None), None);
    assert_eq!(with("granted", Some("fed_pairing_failed")), None);
    assert_eq!(with("granted", None), Some(TargetState::Granted));
}

/// A watch passes on only its own batch's states, and a batch that ends
/// closes it without an error.
#[tokio::test]
async fn a_watch_follows_its_batch_to_the_end() {
    let (valid, _) = payloads("callosum.remote_pairing_batch_watch", "replies");
    let mut other = valid[0].clone();
    other["batch_id"] = json!("ab".repeat(16));
    let mut ended = valid[0].clone();
    ended["state"] = json!("ended");
    ended["outcome"] = json!("completed");
    ended["targets"][0]["state"] = json!("granted");
    let mut notices =
        std::collections::VecDeque::from([bytes(&other), bytes(&valid[0]), bytes(&ended)]);
    let (tx, mut rx) = mpsc::unbounded_channel();
    let result = watch_using(
        &"42".repeat(16),
        tx,
        |op, params| {
            assert_eq!(op, Op::CallosumRemotePairingBatchWatch);
            assert_eq!(params, json!({ "batch_id": "42".repeat(16) }));
            std::future::ready(Ok::<_, CallError>(()))
        },
        async |_| notices.pop_front(),
        async |_| Ok(()),
    )
    .await;
    assert_eq!(result, Ok(()));
    let first = rx.recv().await.unwrap();
    assert_eq!(first.state, State::Pairing);
    let last = rx.recv().await.unwrap();
    assert_eq!(last.state, State::Ended(Outcome::Completed));
    assert!(rx.try_recv().is_err());
}
