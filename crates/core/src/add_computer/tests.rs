use super::*;

const NOW: u64 = 1_798_740_000_000;
const OWNER: u64 = 7;

fn starts() -> Flow {
    let mut flow = Flow::new();
    assert_eq!(flow.take_next(false), Some(Next::Start(Program::Add)));
    flow
}

fn press(flow: &mut Flow, action: Action) {
    let op = flow.operation(action, OWNER).expect("available control");
    assert!(flow.press(action, OWNER, &op));
}

fn play(flow: &mut Flow, lines: &[serde_json::Value]) {
    for line in lines {
        flow.line(&serde_json::to_vec(line).unwrap(), NOW);
    }
}

fn account_runs() -> std::collections::BTreeMap<String, Vec<serde_json::Value>> {
    let mut runs = std::collections::BTreeMap::new();
    for (folder, prefix) in [
        ("login-pair-new-computer-v1", ""),
        ("login-pair-new-computer-v1.1-pretag", ""),
        ("login-pair-sign-in-json-v1", "sign_in_"),
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(folder);
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "jsonl") {
                continue;
            }
            let name = path
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()
                .replace('-', "_");
            // These are single replies from read-only commands, not login events.
            if matches!(name.as_str(), "methods" | "status_before_continue") {
                continue;
            }
            let content = std::fs::read_to_string(path).unwrap();
            runs.insert(
                format!("{prefix}{name}"),
                content
                    .lines()
                    .map(|line| serde_json::from_str(line).unwrap())
                    .collect(),
            );
        }
    }
    runs.insert(
        "undo".into(),
        vec![
            serde_json::json!({"event":"confirm"}),
            serde_json::json!({"event":"done","left":"01K00000000000000000000080"}),
        ],
    );
    runs.insert("undo_half_done".into(), vec![serde_json::json!({"event":"confirm"}), serde_json::json!({"event":"refused","code":"leave_incomplete","message":"This computer is out of your account, but its Connected Devices isn't yet. Try again to finish it."})]);
    runs
}

fn review() -> Flow {
    let mut flow = starts();
    play(&mut flow, &account_runs()["scan_same_network"]);
    assert!(matches!(flow.page(), Page::Review));
    flow
}

fn accepted() -> Flow {
    let mut flow = review();
    flow.ended(Some(0));
    press(&mut flow, Action::Continue);
    assert_eq!(flow.take_next(false), Some(Next::Start(Program::Accept)));
    play(&mut flow, &account_runs()["continue_pressed"]);
    flow.ended(Some(0));
    flow
}

#[test]
fn all_account_recordings_end_at_the_right_page() {
    for (name, lines) in account_runs() {
        let mut flow = match name.as_str() {
            name if name.starts_with("continue_pressed") => {
                let mut flow = review();
                press(&mut flow, Action::Continue);
                assert_eq!(
                    flow.take_next(true),
                    None,
                    "the first child still holds the slot"
                );
                flow.ended(Some(0));
                assert_eq!(flow.take_next(false), Some(Next::Start(Program::Accept)));
                flow
            }
            name if name.starts_with("sign_in_") => {
                let mut flow = starts();
                press(&mut flow, Action::SignIn);
                assert_eq!(flow.take_next(true), Some(Next::CloseInput));
                assert_eq!(flow.take_next(true), None);
                flow.ended(Some(4));
                assert_eq!(flow.take_next(false), Some(Next::Start(Program::SignIn)));
                flow
            }
            name if name.starts_with("undo") => {
                let mut flow = review();
                flow.ended(Some(0));
                press(&mut flow, Action::Undo);
                assert_eq!(flow.take_next(false), Some(Next::Start(Program::Leave)));
                flow
            }
            _ => starts(),
        };

        play(&mut flow, &lines);
        let last = lines.last().unwrap()["event"].as_str().unwrap();
        flow.ended(Some(if last == "done" { 0 } else { 4 }));
        let reached = match name.as_str() {
            "already_added" => matches!(flow.page(), Page::AlreadyAdded),
            "old_parts" => matches!(flow.page(), Page::UsePreviousPage),
            "sign_in_joined" | "sign_in_joined_without_a_name" => {
                matches!(flow.page(), Page::SignInDone)
            }
            "undo" => {
                matches!(flow.page(), Page::Preparing)
                    && flow.left()
                    && !flow.is_added()
                    && flow.take_next(false) == Some(Next::Start(Program::Add))
            }
            _ if last == "refused" => matches!(flow.page(), Page::Refused(_)),
            _ if name.starts_with("continue_pressed") => matches!(flow.page(), Page::Accepted),
            _ => matches!(flow.page(), Page::Review),
        };
        assert!(reached, "{name}: unexpectedly reached {:?}", flow.page());
    }
}

#[test]
fn all_hub_recordings_wait_for_the_callers_ready_signal() {
    for (sample, expected) in [
        (
            fixture!("setup-add-computer-v1-pretag/this-computer.jsonl"),
            Some(lines::HubState::ThisComputer),
        ),
        (
            fixture!("setup-add-computer-v1-pretag/shared.jsonl"),
            Some(lines::HubState::Shared),
        ),
        (
            fixture!("ck-setup-join-v1.1-pretag/same-name.jsonl"),
            Some(lines::HubState::Shared),
        ),
        (
            fixture!("setup-add-computer-v1-pretag/later.jsonl"),
            Some(lines::HubState::Later),
        ),
        (
            fixture!("setup-add-computer-v1-pretag/question.jsonl"),
            Some(lines::HubState::Question),
        ),
        (
            fixture!("setup-add-computer-v1-pretag/failed.jsonl"),
            Some(lines::HubState::Failed),
        ),
        (
            fixture!("setup-add-computer-v1-pretag/not-in-account.jsonl"),
            None,
        ),
        (
            fixture!("setup-add-computer-v1-pretag/setup-running.jsonl"),
            None,
        ),
        (
            fixture!("setup-add-computer-v1-pretag/old-account.jsonl"),
            None,
        ),
    ] {
        let mut flow = accepted();
        assert_eq!(flow.take_next(false), None);
        assert!(matches!(flow.page(), Page::Accepted));
        assert_eq!(flow.take_next(true), Some(Next::Start(Program::Join)));
        for line in sample.lines() {
            flow.line(line.as_bytes(), NOW);
        }
        if let Some(expected) = expected {
            assert!(
                matches!(flow.page(), Page::Done(done) if done.hub.state == expected && !done.work_stays_apart)
            );
            assert_eq!(
                flow.hub_choices().len(),
                usize::from(expected == lines::HubState::Question)
            );
        } else {
            assert!(matches!(flow.page(), Page::Refused(_)));
        }
        flow.ended(Some(0));
        assert_eq!(flow.take_next(true), None);
    }
}

#[test]
fn earlier_work_recordings_wait_then_preserve_the_account_result_through_setup_join() {
    for (recording, stays) in [
        (
            fixture!("login-pair-earlier-work-v1-pretag/it-comes-along.jsonl"),
            false,
        ),
        (
            fixture!("login-pair-earlier-work-v1-pretag/it-stays-apart.jsonl"),
            true,
        ),
    ] {
        let mut flow = review();
        flow.ended(Some(0));
        let op = flow.operation(Action::Continue, OWNER).unwrap();
        assert!(flow.press(Action::Continue, OWNER, &op));
        assert_eq!(flow.take_next(true), Some(Next::Start(Program::Accept)));
        let mut lines = recording.lines();
        assert!(flow.line(lines.next().unwrap().as_bytes(), NOW));
        assert_eq!(flow.page(), &Page::EarlierWork);
        assert_eq!(flow.deadline_ms(), None);
        assert!(!flow.expire(NOW + 3_600_000));
        assert!(!flow.line(lines.next().unwrap().as_bytes(), NOW + 3_600_000));
        assert_eq!(flow.page(), &Page::EarlierWork);
        assert_eq!(flow.take_next(true), None);
        assert!(!flow.press(Action::Continue, OWNER, &op));
        assert!(flow.operation(Action::Undo, OWNER).is_none());
        assert!(flow.line(lines.next().unwrap().as_bytes(), NOW + 3_600_000));
        assert_eq!(
            flow.take_next(true),
            None,
            "the process still owns its slot"
        );
        flow.ended(Some(0));
        assert_eq!(
            flow.take_next(false),
            None,
            "installation still owns its slot"
        );
        assert_eq!(flow.take_next(true), Some(Next::Start(Program::Join)));
        assert!(!flow.line(
            br#"{"schema":"ck.setup.join/v1","event":"accepted","asks":true}"#,
            NOW
        ));
        assert_eq!(
            flow.page(),
            &Page::Joining(None),
            "the forwarded question already finished"
        );
        let joined = fixture!("setup-add-computer-v1-pretag/shared.jsonl");
        for line in joined.lines() {
            flow.line(line.as_bytes(), NOW);
        }
        assert!(matches!(flow.page(), Page::Done(done) if done.work_stays_apart == stays));
        flow.ended(Some(0));
        assert_eq!(flow.take_next(true), None);
    }
}

#[test]
fn earlier_work_question_can_first_appear_in_setup_join() {
    let mut flow = accepted();
    assert_eq!(flow.take_next(true), Some(Next::Start(Program::Join)));
    assert!(flow.line(
        br#"{"schema":"ck.setup.join/v1","event":"accepted","asks":true}"#,
        NOW
    ));
    assert_eq!(flow.page(), &Page::EarlierWork);
    assert!(!flow.line(
        br#"{"schema":"ck.setup.join/v1","event":"confirm","for":"earlier_work"}"#,
        NOW
    ));
    assert!(!flow.line(
        br#"{"schema":"ck.setup.join/v1","event":"working","sentence":"Working"}"#,
        NOW
    ));
    assert_eq!(flow.page(), &Page::EarlierWork);
    assert!(flow.line(br#"{"schema":"ck.setup.join/v1","event":"done","account":"x","works_with":[],"hub":{"state":"this_computer"},"work_stays_apart":true}"#, NOW));
    assert!(matches!(flow.page(), Page::Done(done) if done.work_stays_apart));
}

#[test]
fn earlier_work_wait_can_close_or_end_without_accepting_again() {
    for close in [false, true] {
        let mut flow = review();
        flow.ended(Some(0));
        press(&mut flow, Action::Continue);
        assert_eq!(flow.take_next(true), Some(Next::Start(Program::Accept)));
        assert!(flow.line(br#"{"event":"accepted","asks":true}"#, NOW));
        if close {
            flow.close();
            assert_eq!(flow.take_next(true), Some(Next::CloseInput));
            assert!(!flow.line(
                br#"{"event":"done","accepted":true,"account":"x","works_with":[]}"#,
                NOW
            ));
        }
        flow.ended(Some(0));
        assert!(flow.operation(Action::Continue, OWNER).is_none());
        assert_eq!(flow.take_next(true), None);
        if close {
            assert_eq!(flow.page(), &Page::Closed);
        } else {
            assert!(matches!(flow.page(), Page::Refused(failure) if failure.no_result));
            press(&mut flow, Action::Retry);
            assert_eq!(flow.take_next(true), Some(Next::Start(Program::Join)));
        }
    }
}

#[test]
fn earlier_work_connection_unconfirmed_retries_only_the_join_step() {
    let mut flow = accepted();
    assert_eq!(flow.take_next(true), Some(Next::Start(Program::Join)));
    flow.line(br#"{"schema":"ck.setup.join/v1","event":"accepted"}"#, NOW);
    assert!(flow.line(br#"{"schema":"ck.setup.join/v1","event":"refused","code":"connection_unconfirmed","message":"This computer is added. CortexKit couldn't see yet whether it connects with your other computers. Try again."}"#, NOW));
    assert_eq!(flow.page(), &Page::ConnectionRefused {
        sentence: "This computer is added. CortexKit couldn’t see yet whether it connects with your other computers.".into(),
        retry: Program::Join,
    });
    assert!(flow.is_added());
    assert!(flow.operation(Action::Continue, OWNER).is_none());
    assert!(flow.operation(Action::Undo, OWNER).is_none());
    flow.ended(Some(0));
    assert_eq!(flow.take_next(true), None);
    press(&mut flow, Action::Retry);
    assert_eq!(flow.take_next(true), Some(Next::Start(Program::Join)));
    assert_eq!(flow.take_next(true), None);
}

#[test]
fn earlier_work_join_refused_keeps_the_saved_acceptance_and_retries_accept() {
    let mut flow = review();
    flow.ended(Some(0));
    press(&mut flow, Action::Continue);
    assert_eq!(flow.take_next(true), Some(Next::Start(Program::Accept)));
    flow.line(br#"{"event":"accepted","asks":true}"#, NOW);
    assert!(flow.line(br#"{"event":"refused","code":"join_refused","message":"This computer can't join as it is."}"#, NOW));
    assert_eq!(
        flow.page(),
        &Page::ConnectionRefused {
            sentence: "This computer can’t join as it is.".into(),
            retry: Program::Accept,
        }
    );
    assert!(flow.is_added());
    assert!(flow.operation(Action::Continue, OWNER).is_none());
    assert!(flow.operation(Action::Undo, OWNER).is_none());
    flow.ended(Some(4));
    assert_eq!(flow.take_next(true), None);
    press(&mut flow, Action::Retry);
    assert_eq!(flow.take_next(true), Some(Next::Start(Program::Accept)));
    assert_eq!(flow.take_next(true), None);
}

#[test]
fn earlier_work_resumed_acceptance_uses_the_latest_connections_and_waits_for_a_press() {
    for (connected, page) in [(false, Page::ConnectionPending), (true, Page::Connected)] {
        let recording = format!(
            concat!(
                "{{\"event\":\"resumed\"}}\n",
                "{{\"event\":\"added\",\"account\":\"acct\",\"by\":\"Phone\",\"accepted\":true,\"works_with\":[{{\"name\":\"Studio\",\"connected\":false}}]}}\n",
                "{{\"event\":\"done\",\"account\":\"acct\",\"by\":\"Phone\",\"accepted\":true,\"works_with\":[{{\"name\":\"Studio\",\"connected\":{}}}]}}"
            ),
            connected
        );
        let mut flow = Flow::resumed(Some(0), recording.as_bytes()).expect("resumed acceptance");
        assert_eq!(flow.page(), &page);
        assert_eq!(
            flow.added().unwrap().membership.works_with[0].connected,
            connected
        );
        assert!(flow.operation(Action::Continue, OWNER).is_none());
        assert!(flow.operation(Action::Undo, OWNER).is_none());
        assert_eq!(flow.take_next(true), None);
        if connected {
            assert!(flow.operation(Action::Retry, OWNER).is_none());
        } else {
            let operation = flow.operation(Action::Retry, OWNER).unwrap();
            assert_eq!(operation.choice, "Try now");
            assert!(flow.press(Action::Retry, OWNER, &operation));
            assert!(!flow.press(Action::Retry, OWNER, &operation));
            assert_eq!(flow.take_next(true), Some(Next::Start(Program::Join)));
        }
    }
}

#[test]
fn a_new_code_replaces_the_old_one_and_expires_without_a_countdown() {
    let mut flow = starts();
    let runs = account_runs();
    let lines = &runs["codes_run_out_and_one_wrong_guess"];
    play(&mut flow, &lines[..1]);
    assert!(matches!(flow.page(), Page::Code(code) if code.digits.expose().starts_with("4711")));
    play(&mut flow, &lines[1..2]);
    assert!(matches!(flow.page(), Page::Code(code) if code.digits.expose().starts_with("9022")));
    let expires = flow.deadline_ms().unwrap();
    assert!(!flow.expire(expires - 1));
    assert!(flow.expire(expires));
    assert!(matches!(flow.page(), Page::Renewing));
    assert_eq!(flow.deadline_ms(), None);
    assert!(!flow.expire(expires + 1));
    play(&mut flow, &lines[2..4]);
    assert!(matches!(flow.page(), Page::Taken));
    assert_eq!(flow.deadline_ms(), None);
}

#[test]
fn resumed_reviews_never_count_as_a_press_and_cannot_replay_one() {
    let mut flow = starts();
    play(
        &mut flow,
        &account_runs()["setup_closed_before_continue_then_called_again"],
    );
    flow.ended(Some(0));
    assert!(!flow.added().unwrap().accepted);
    assert_eq!(flow.take_next(true), None);
    let op = flow.operation(Action::Continue, OWNER).unwrap();
    assert!(op.target.contains("iPhone"));
    assert!(
        op.target
            .contains(&flow.added().unwrap().membership.account.account)
    );
    assert!(!flow.press(Action::Continue, OWNER + 1, &op));
    assert!(flow.press(Action::Continue, OWNER, &op));
    assert!(!flow.press(Action::Continue, OWNER, &op));
    assert_eq!(flow.take_next(true), Some(Next::Start(Program::Accept)));
    assert_eq!(flow.take_next(true), None);
}

#[test]
fn a_resumed_review_only_accepts_the_existing_approval() {
    let existing =
        fixture!("login-pair-new-computer-v1/setup-closed-before-continue-then-called-again.jsonl");
    let mut flow = Flow::resumed(Some(0), existing.as_bytes()).expect("resumed review");
    assert_eq!(flow.page(), &Page::Review);
    assert_eq!(flow.take_next(true), None);
    assert!(Flow::resumed(Some(4), existing.as_bytes()).is_none());
    let new = fixture!("login-pair-new-computer-v1/scan-same-network.jsonl");
    assert!(Flow::resumed(Some(0), new.as_bytes()).is_none());

    press(&mut flow, Action::Undo);
    assert_eq!(flow.take_next(true), Some(Next::Start(Program::Leave)));
    assert!(flow.line(br#"{"event":"done","left":"the-account"}"#, NOW));
    flow.ended(Some(0));
    assert_eq!(flow.page(), &Page::Closed);
    assert_eq!(flow.take_next(true), None);
}

#[test]
fn ending_without_a_terminal_line_wipes_the_code_and_needs_a_retry() {
    let mut flow = starts();
    play(&mut flow, &account_runs()["scan_same_network"][..1]);
    assert!(flow.ended(Some(0)));
    assert!(matches!(
        flow.page(),
        Page::Refused(Failure {
            no_result: true,
            ..
        })
    ));
    assert_eq!(flow.deadline_ms(), None);
    assert_eq!(flow.take_next(true), None);
    press(&mut flow, Action::Retry);
    assert_eq!(flow.take_next(true), Some(Next::Start(Program::Add)));
    assert!(flow.ended(Some(2)));
    assert!(matches!(flow.page(), Page::UsePreviousPage));
}

#[test]
fn a_refusal_is_words_not_a_machine_code_and_never_retries_itself() {
    let mut flow = starts();
    play(&mut flow, &account_runs()["too_many_codes"]);
    assert!(
        matches!(flow.page(), Page::Refused(fail) if fail.sentence.contains("40 minutes") && !fail.sentence.contains("too_many_codes"))
    );
    flow.ended(Some(4));
    assert!(flow.operation(Action::Retry, OWNER).is_none());
    assert!(flow.expire(NOW + 2_400_000));
    assert_eq!(flow.take_next(true), None);
    press(&mut flow, Action::Retry);
    assert_eq!(flow.take_next(true), Some(Next::Start(Program::Add)));
}

#[test]
fn closing_discards_both_the_code_and_a_pending_sign_in() {
    let mut flow = starts();
    play(&mut flow, &account_runs()["scan_same_network"][..1]);
    press(&mut flow, Action::SignIn);
    flow.close();
    assert_eq!(flow.take_next(true), Some(Next::CloseInput));
    assert!(!flow.line(br#"{"event":"taken"}"#, NOW));
    flow.ended(None);
    assert_eq!(flow.take_next(true), None);
    assert!(matches!(flow.page(), Page::Closed));
}
