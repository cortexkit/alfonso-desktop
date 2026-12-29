use serde_json::Value;
use subc_client_rs::CallError;
use tokio::sync::mpsc;

use super::samples::*;
use super::*;

fn refused_code(case: &Value) -> String {
    let body: Value = serde_json::from_str(case["reply_bytes"].as_str().unwrap()).unwrap();
    body["code"].as_str().unwrap().to_owned()
}

#[test]
fn agent_move_paired_requests_and_replies_match_the_recording() {
    const AGENT: &str = "agent_0000000000000042";
    const CUT: &str = "22222222222222222222222222222222";
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("paired-app-actions-v1/move.json")).unwrap();
    assert_eq!(rows.len(), 9);
    let mut refusals = Vec::new();
    for row in rows {
        let expected = &row["request"];
        let recorded_reply = &row["reply"];
        let answer = || {
            if recorded_reply.get("code").is_some() {
                Err(CallError::Module(
                    serde_json::from_value(recorded_reply.clone()).unwrap(),
                ))
            } else {
                Ok(serde_json::to_vec(recorded_reply).unwrap())
            }
        };
        let key = || expected["request_key"].as_str().unwrap();
        let request = match row["op"].as_str().unwrap() {
            // The move recording also includes a refused restore. The test
            // `archive_restore_is_refused_to_the_paired_caller` checks it.
            "agent.restore" => continue,
            "agent.move" => {
                match start_reply(answer()) {
                    Ok(started) => {
                        assert_eq!(started.cut_id, CUT);
                        assert_eq!(started.step, "preparing");
                    }
                    Err(failure) => {
                        if failure.code() == Some("operator_presence_unavailable") {
                            assert_eq!(failure.detail_text("reason"), Some("timeout"));
                        }
                        refusals.push(failure.code().unwrap().to_owned());
                    }
                }
                start(AGENT, expected["to"].as_str().unwrap(), key())
            }
            "agent.move_status" => {
                let record = status_reply(answer()).unwrap();
                assert_eq!(
                    (record.cut_id.as_str(), record.side.as_str()),
                    (CUT, SOURCE)
                );
                status(AGENT, CUT)
            }
            "agent.moves" => {
                let records = moves_reply(answer()).unwrap();
                assert_eq!(records.len(), 1);
                assert_eq!(leaving(&records, AGENT).unwrap().cut_id, CUT);
                moves(AGENT)
            }
            "agent.move_abort" => {
                match abort_reply(answer()) {
                    Ok(record) => {
                        assert_eq!(record.cut_id, CUT);
                        assert_eq!(
                            record.abort_requested.unwrap().reason.as_deref(),
                            Some("operator")
                        );
                    }
                    Err(failure) => refusals.push(failure.code().unwrap().to_owned()),
                }
                abort(AGENT, CUT, key())
            }
            method => panic!("unaccounted paired move operation: {method}"),
        };
        assert_eq!(request.op().name(), row["op"]);
        assert_eq!(request.params(), expected);
    }
    assert_eq!(
        refusals,
        [
            "not_holder",
            "operator_declined",
            "operator_presence_unavailable",
            "operator_declined"
        ]
    );
}

#[test]
fn every_agent_move_sample_reads_through_the_app_reader_for_its_operation() {
    let cases = cases();
    assert_eq!(cases.len(), 82, "the recorded cases");
    let mut read = 0;
    for case in &cases {
        let name = case["case"].as_str().unwrap();
        let request = request(case);
        let params = &request["params"];
        let refused = case["outcome"] == "error";
        match request["method"].as_str().unwrap() {
            "agent.move" => match start_reply(answer(case)) {
                Ok(started) => {
                    assert!(!refused, "{name}");
                    assert_eq!(started.step, "preparing", "{name}");
                    assert_eq!(started.cut_id.len(), 32, "{name}");
                }
                Err(Failure::Refused { code, .. }) => {
                    assert!(refused, "{name}");
                    assert_eq!(code, refused_code(case), "{name}");
                }
                Err(Failure::Unanswered) => panic!("{name}: unread"),
            },
            "agent.move_status" => {
                let record = status_reply(answer(case)).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                assert_eq!(record.cut_id, params["cut_id"], "{name}");
                assert_eq!(record.agent_id, "agent_0000000000000042", "{name}");
            }
            "agent.move_abort" => match abort_reply(answer(case)) {
                Ok(record) => {
                    assert!(!refused, "{name}");
                    assert_eq!(record.cut_id, params["cut_id"], "{name}");
                }
                Err(failure) => {
                    assert!(refused, "{name}");
                    assert_eq!(failure.code(), Some(refused_code(case).as_str()), "{name}");
                }
            },
            "agent.moves" => {
                let body: Value =
                    serde_json::from_str(case["reply_bytes"].as_str().unwrap()).unwrap();
                let listed = moves_reply(answer(case)).unwrap();
                assert_eq!(
                    listed.len(),
                    body["result"]["moves"].as_array().unwrap().len(),
                    "{name}: every move reads"
                );
                assert!(!listed.is_empty(), "{name}");
            }
            "agent.where" => {
                // The app reads each Alfonso's place from `agent.where_many`,
                // whose rows are `agent.where`'s reply with the Alfonso's id.
                let mut row = serde_json::from_str::<Value>(case["reply_bytes"].as_str().unwrap())
                    .unwrap()["result"]
                    .clone();
                row["agent_id"] = params["agent_id"].clone();
                let places = super::super::places::rows(vec![row.clone()]);
                assert_eq!(places.len(), 1, "{name}");
                assert_eq!(
                    places[0].moving.as_ref().map(|moving| moving.side.as_str()),
                    row["moving"]["side"].as_str(),
                    "{name}"
                );
            }
            "agent.where_many" => {
                let bytes = answer(case).unwrap();
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                let agents = body["result"]["agents"].as_array().unwrap().clone();
                let places = super::super::places::rows(agents);
                assert_eq!(places.len(), 1, "{name}");
                let moving = places[0].moving.as_ref().unwrap();
                assert_eq!(moving.side, SOURCE);
                assert_eq!(moving.peer_name.as_deref(), Some("Computer B"));
            }
            "agent.where_watch" => {
                // Each notice leads the places reader to read again, and the
                // dialog following a move to read the move again.
                let (tx, mut rx) = mpsc::unbounded_channel();
                let mut unreadable = None;
                let frames = case["frames"].as_array().unwrap();
                assert_eq!(frames.len(), 9, "{name}");
                for frame in frames {
                    let body = frame["reply_bytes"].as_str().unwrap().as_bytes();
                    super::super::places::signal_change(body, &tx, &mut unreadable).unwrap();
                    assert_eq!(rx.try_recv(), Ok(()), "{name}");
                    assert!(unreadable.is_none(), "{name}: a notice the app reads");
                }
            }
            other => panic!("{name}: an operation the samples shouldn't hold: {other}"),
        }
        read += 1;
    }
    assert_eq!(read, cases.len());
}

#[test]
fn a_full_disk_on_the_receiver_holds_the_move_only_until_the_receiver_retries() {
    for name in ["moves-receiver-held", "status-receiver-held"] {
        let hold = record(name).hold.unwrap();
        assert_eq!(hold.code, "receiver_disk_full");
        assert_eq!(hold.module_id.as_deref(), Some("entorhinal"));
    }
    assert!(record("moves-receiver-cleared").hold.is_none());
}

#[test]
fn the_app_builds_the_requests_entorhinal_recorded() {
    let agent = "agent_0000000000000042";
    let to = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let cut = "00000000000000000000000000000001";
    for (case, built) in [
        ("move-accepted", start(agent, to, "move-accepted")),
        ("status-preparing", status(agent, cut)),
        (
            "abort-after-boundary",
            abort(agent, cut, "abort-after-boundary"),
        ),
        ("moves-preparing", moves(agent)),
    ] {
        let recorded = request(&self::case(case));
        assert_eq!(built.op().name(), recorded["method"], "{case}");
        assert_eq!(built.params(), &recorded["params"], "{case}");
    }
}

#[test]
fn the_move_list_and_status_distinguish_a_final_refusal_from_a_wait_or_a_stop() {
    let waiting = record("status-lease-acquiring");
    assert!(waiting.open());
    assert_eq!(waiting.hold.as_ref().unwrap().code, "unavailable");
    assert!(waiting.refusal().is_none());

    let refused = record("status-participant-refused");
    assert_eq!(refused.cut_id, waiting.cut_id);
    assert_eq!(refused, record("moves-participant-refused"));
    assert!(!refused.open());
    let refusal = refused.refusal().unwrap();
    assert_eq!(refusal.module, Some("prefrontal"));
    assert_eq!(refusal.code, Some("not_exportable"));
    assert_eq!(
        refusal.message,
        Some("Agent agent_0000000000000042 can't move: no_runner_head_binding.")
    );

    let stopped = record("status-operator-aborted");
    assert_eq!(stopped.cut_id, record("operator-abort").cut_id);
    assert_ne!(stopped.cut_id, refused.cut_id);
    assert!(!stopped.open());
    assert!(stopped.refusal().is_none());
    let both = moves_reply(answer(&case("moves-operator-aborted"))).unwrap();
    assert_eq!(both, [stopped, refused]);
}

#[test]
fn only_a_final_service_refusal_discloses_its_message() {
    let mut row = record("status-aborted");
    let message = "  Could not move it.\nSecond line.  ";
    row.detail = Some(Box::new(
        json!({"message":message, "module_id":"prefrontal", "code":"not_exportable"}),
    ));
    for reason in ["operator", "expired", "unknown"] {
        row.reason = Some(reason.into());
        assert!(row.refusal().is_none());
    }
    for reason in ["door_refused", "participant_refused"] {
        row.reason = Some(reason.into());
        row.step = "preparing".into();
        assert!(row.refusal().is_none());
        row.step = "aborted".into();
        let refusal = row.refusal().unwrap();
        assert_eq!(refusal.module, Some("prefrontal"));
        assert_eq!(refusal.code, Some("not_exportable"));
        assert_eq!(refusal.message, Some(message));
    }
    for other in [
        json!(null),
        json!([]),
        json!({"message":3}),
        json!({"message":"  "}),
    ] {
        row.detail = Some(Box::new(other));
        assert_eq!(row.refusal().unwrap().message, None);
    }
}

#[test]
fn a_move_reads_its_holds_warnings_and_losses() {
    let held = record("status-preparing-held");
    assert_eq!(
        held.hold.as_ref().map(|hold| hold.code.as_str()),
        Some("unavailable")
    );
    assert_eq!(
        held.hold
            .as_ref()
            .and_then(|hold| hold.module_id.as_deref()),
        Some("runner")
    );
    assert_eq!(held.held(), None, "a hold the move retries by itself");

    let stuck = record("status-abort-stuck");
    assert_eq!(stuck.held(), Some(ABORT_STUCK));
    assert!(stuck.open());
    assert_eq!(record("status-held-as-fork").held(), Some(HELD_AS_FORK));
    assert_eq!(
        record("status-contract-violation").held(),
        Some(CONTRACT_VIOLATION)
    );

    let unenforced = record("status-released-unenforced");
    assert!(!unenforced.open());
    assert_eq!(unenforced.warnings[0].code, RELEASE_NOT_ENFORCED);
    assert_eq!(unenforced.warnings[0].module_id.as_deref(), Some("runner"));

    let lossy = record("status-released-with-losses");
    assert_eq!(lossy.losses.len(), 1);
    assert_eq!(lossy.losses[0].participant, "optional");
    assert_eq!(lossy.losses[0].reason, OPTIONAL_ABSENT);
    assert_eq!(lossy.losses[0].count, 1);

    let aborted = record("status-aborted");
    assert!(!aborted.open());
    assert_eq!(aborted.reason.as_deref(), Some("operator"));
    assert!(record("abort-accepted").abort_requested.is_some());
}

#[test]
fn the_move_list_names_the_move_leaving_this_computer() {
    let listed = moves_reply(answer(&case("moves-preparing"))).unwrap();
    let open = leaving(&listed, "agent_0000000000000042").expect("the open move");
    assert_eq!(open.cut_id, "00000000000000000000000000000001");
    assert!(leaving(&listed, "agent_other").is_none());
    // A receiver's move, or a finished one, is not one leaving here.
    let finished = moves_reply(answer(&case("moves-released-unenforced"))).unwrap();
    assert!(leaving(&finished, "agent_0000000000000042").is_none());
    let received = moves_reply(answer(&case("moves-held-as-fork"))).unwrap();
    assert!(leaving(&received, "agent_0000000000000042").is_none());
}

#[test]
fn a_busy_refusal_names_what_keeps_it_busy() {
    for (name, code) in [
        ("session-active", "session_active"),
        ("liveness-unknown", "liveness_unknown"),
        ("participant-run-active", "run_active"),
        ("participant-custom-busy", "delegated_work_open"),
    ] {
        let failure = start_reply(answer(&case(name))).unwrap_err();
        let busy = failure.busy().unwrap_or_else(|| panic!("{name}"));
        assert_eq!(busy.reason_code.as_deref(), Some(code), "{name}");
    }
    let not_busy = start_reply(answer(&case("move-cap"))).unwrap_err();
    assert_eq!(not_busy.busy(), None);
}

#[test]
fn a_lost_start_is_known_only_by_its_own_key_agent_and_computer() {
    let listing = moves_listing(answer(&case("moves-preparing"))).unwrap();
    let record = listing.moves[0].clone();
    let key = record
        .request_key
        .clone()
        .expect("the source's record keeps its start's key");
    let to = record.peer.clone().expect("the computer it goes to");
    let agent = record.agent_id.clone();
    assert_eq!(
        started_by(&listing, &agent, &key, &to).map(|found| found.cut_id.as_str()),
        Some(record.cut_id.as_str())
    );
    assert!(started_by(&listing, &agent, "another-key", &to).is_none());
    assert!(started_by(&listing, &agent, &key, &"f".repeat(32)).is_none());
    assert!(started_by(&listing, "agent_another", &key, &to).is_none());
    // A row that couldn't be read might be it; two that match can't both be.
    let unread = Listing {
        unreadable: 1,
        ..listing.clone()
    };
    assert!(started_by(&unread, &agent, &key, &to).is_none());
    let twice = Listing {
        moves: vec![record.clone(), record],
        unreadable: 0,
    };
    assert!(started_by(&twice, &agent, &key, &to).is_none());
}
