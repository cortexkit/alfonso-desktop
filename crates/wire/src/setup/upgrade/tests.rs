use super::*;
use crate::setup::{Event, decode_line};

const PLAN: &str = fixture!("ck-upgrade-draft/draft-dry-run.json");
const RUN: &str = fixture!("ck-upgrade-draft/draft-run.jsonl");
const DIGEST: &str = "7d1f0c5e9a3b48c2be6f1a0d94e75c3862fb1d0ea7c94b53d8e2f60a1b7c9d34";

fn changed(change: impl FnOnce(&mut Value)) -> Planned {
    let mut answer: Value = serde_json::from_str(PLAN).unwrap();
    change(&mut answer);
    read_plan(answer.to_string().as_bytes())
}

#[test]
fn leftover_rows_keep_old_new_and_unrecognized_members() {
    let rows = serde_json::json!([
        {"code":"chrome_extension", "module_id":"cerebellum", "name":"Browser", "sentence":"Old"},
        {"code":"chrome_extension", "module_id":"cerebellum", "name":"Browser and Computer Use", "sentence":"The extension for your own Chrome isn’t up to date yet.", "fix":"upgrade", "future":{}},
        {"name":"Two", "sentence":"Old", "fix":"setup", "part":"cerebellum", "message":"New"},
        {"name":"Three", "sentence":"Old", "fix":"setup"},
        {"name":"Four", "sentence":"Old", "fix":"future", "part":7, "message":[]},
    ]);
    let rows = still_to_do(Some(&rows));
    let [old, upgrade, setup, missing, other] = &rows[..] else {
        panic!("optional members must not cost any row");
    };
    assert_eq!(old.code.as_deref(), Some("chrome_extension"));
    assert_eq!(old.module_id.as_deref(), Some("cerebellum"));
    assert_eq!(
        (old.fix, old.part.as_deref(), old.message.as_deref()),
        (None, None, None)
    );
    assert_eq!(upgrade.fix, Some(Fix::Upgrade));
    assert_eq!(
        upgrade.sentence,
        "The extension for your own Chrome isn’t up to date yet."
    );
    assert_eq!(upgrade.message, None);
    assert_eq!(setup.fix, Some(Fix::Setup));
    assert_eq!(setup.part.as_deref(), Some("cerebellum"));
    assert_eq!(setup.message.as_deref(), Some("New"));
    assert_eq!(missing.fix, Some(Fix::Setup));
    assert_eq!(missing.part, None);
    assert_eq!(other.fix, Some(Fix::Other));
    assert_eq!(
        (other.part.as_deref(), other.message.as_deref()),
        (None, None)
    );
    assert!(still_to_do(None).is_empty());
}

#[test]
fn stop_replies_confirm_the_named_run_or_give_a_refusal() {
    let id = "20261222T160000Z-4f9a";
    assert_eq!(stop_args(id).unwrap(), ["--json", "upgrade", "--stop", id]);
    for bad in ["", "--last", "x y", "a/b"] {
        assert_eq!(stop_args(bad), None);
    }
    assert_eq!(
        read_stop(br#"{"stopped":true,"run_id":"20261222T160000Z-4f9a"}"#, id),
        Some(StopReply::Stopped)
    );
    assert_eq!(
        read_stop(
            br#"{"stopped":false,"accepted":true,"run_id":"20261222T160000Z-4f9a"}"#,
            id
        ),
        Some(StopReply::Accepted)
    );
    for (recording, expected) in [
        (
            fixture!("ck-upgrade-run-v1/too_late.json"),
            StopReply::TooLate,
        ),
        (
            fixture!("ck-upgrade-run-v1/already_ended.json"),
            StopReply::AlreadyEnded,
        ),
    ] {
        assert_eq!(read_stop(recording.as_bytes(), id), Some(expected));
        assert_eq!(read_stop(recording.as_bytes(), "another"), None);
    }
    for (code, cause, text, reply) in [
        (
            "too_late",
            "applying",
            "The update is already installing.",
            StopReply::TooLate,
        ),
        (
            "already_ended",
            "ended",
            "The update already ended.",
            StopReply::AlreadyEnded,
        ),
        (
            "run_not_found",
            "missing",
            "There is no update with that ID.",
            StopReply::RunNotFound,
        ),
    ] {
        let refusal = serde_json::json!({"error":{"code":code,"cause":cause,"sentence":text}});
        assert_eq!(read_stop(refusal.to_string().as_bytes(), id), Some(reply));
    }
    for unknown in [
        "",
        "{}",
        r#"{"stopped":true,"run_id":"another"}"#,
        r#"{"stopped":false,"accepted":true,"run_id":"another"}"#,
        r#"{"stopped":false,"run_id":"20261222T160000Z-4f9a"}"#,
        r#"{"stopped":true}"#,
    ] {
        assert_eq!(read_stop(unknown.as_bytes(), id), None, "{unknown}");
    }
}

#[test]
fn stop_permission_is_optional_on_all_stream_lines_and_in_the_running_record() {
    use crate::setup::state::SetupState;
    let mut state = SetupState::default();
    for (line, expected) in [
        (RUN.lines().next().unwrap(), None),
        (
            r#"{"schema":"ck.setup.event/v1","seq":2,"type":"notice","text":"Downloading.","can_stop":true}"#,
            Some(true),
        ),
        (
            r#"{"schema":"ck.setup.event/v1","seq":3,"type":"progress","can_stop":false}"#,
            Some(false),
        ),
        (
            r#"{"schema":"ck.setup.event/v1","seq":4,"type":"phase","phase":"install","text":"Installing."}"#,
            Some(false),
        ),
    ] {
        assert!(state.apply(decode_line(line.as_bytes())));
        assert_eq!(state.can_stop, expected);
    }
    let last = fixture!("ck-upgrade-run-v1/last-running.json");
    assert!(read_last(last.as_bytes()).unwrap().can_stop);
    let mut older: Value = serde_json::from_str(last).unwrap();
    older["run"].as_object_mut().unwrap().remove("can_stop");
    assert!(!read_last(older.to_string().as_bytes()).unwrap().can_stop);
    let running = br#"{"schema":"ck.upgrade.last/v1","app_placement":null,"run":{"state":"running","run_id":"r-1","can_stop":true}}"#;
    assert!(read_last(running).unwrap().can_stop);
    let stopped = br#"{"schema":"ck.upgrade.last/v1","app_placement":null,"run":{"state":"failed","run_id":"r-1","can_stop":false,"result":"stopped","error":{"code":"stopped","sentence":"The update was stopped. Nothing was changed."}}}"#;
    let last = read_last(stopped).unwrap();
    assert!(!last.can_stop);
    assert_eq!(last.result, Some(Outcome::Stopped));
    assert_eq!(
        last.sentence.as_deref(),
        Some("The update was stopped. Nothing was changed.")
    );
    let recorded = read_last(fixture!("ck-upgrade-run-v1/last-stopped.json").as_bytes()).unwrap();
    assert!(!recorded.can_stop);
    assert_eq!(recorded.result, Some(Outcome::Stopped));
    assert_eq!(
        recorded.sentence.as_deref(),
        Some("The update was stopped. Nothing was changed.")
    );

    let end = br#"{"schema":"ck.setup.event/v1","seq":5,"type":"end","exit_code":0,"upgrade":{"result":"stopped","sentence":"The update was stopped. Nothing was changed."}}"#;
    assert!(state.apply(decode_line(end)));
    assert_eq!(
        state.outcome(),
        Some(crate::setup::state::Outcome::NothingChanged)
    );
    let end = state.upgrade.unwrap();
    assert_eq!(end.result, Outcome::Stopped);
    assert_eq!(
        end.sentence.as_deref(),
        Some("The update was stopped. Nothing was changed.")
    );
}

#[test]
fn the_drafted_plan_reads_whole() {
    let Planned::Ready(plan) = read_plan(PLAN.as_bytes()) else {
        panic!("the draft has a plan")
    };
    assert_eq!(plan.digest, DIGEST);
    assert_eq!(plan.parts.len(), 4);
    assert_eq!(plan.parts[0].finish, Some(Finish::ServiceRestart));
    assert_eq!(plan.parts[3].finish, Some(Finish::AppRestart));
    assert_eq!(plan.backup.bytes, Some(2_147_483_648));
    assert_eq!(
        plan.stays_off,
        [Named {
            module_id: "motor".into(),
            name: "Remote Builds".into()
        }]
    );
    assert!(plan.starts_again.is_empty());
}

/// The member that says whether the person is asked at all is newer than the
/// recorded plans. Being asked twice counts as being asked.
#[test]
fn a_plan_says_whether_the_person_is_asked_and_one_that_doesnt_promises_nothing() {
    for (asks, again, expected) in [
        (None, None, false),
        (None, Some(true), true),
        (Some(false), Some(false), false),
        (Some(true), Some(false), true),
    ] {
        let planned = changed(|answer| {
            for (name, value) in [("asks", asks), ("asks_again", again)] {
                let plan = answer["plan"].as_object_mut().unwrap();
                match value {
                    Some(value) => plan.insert(name.into(), value.into()),
                    None => plan.remove(name),
                };
            }
        });
        let Planned::Ready(plan) = planned else {
            panic!("{asks:?} {again:?}: no plan")
        };
        assert_eq!(plan.asks, expected, "{asks:?} {again:?}");
        assert_eq!(plan.asks_again, again == Some(true));
    }
}

#[test]
fn every_drafted_line_reads_and_an_unknown_word_changes_nothing() {
    for line in RUN.lines() {
        let decoded = decode_line(line.as_bytes()).unwrap();
        assert!(!matches!(decoded.event, Event::Unknown { .. }), "{line}");
    }
    let phase = decode_line(
        br#"{"schema":"ck.setup.event/v1","seq":1,"type":"phase","phase":"polish","text":"Polishing.","more":1}"#,
    );
    assert!(matches!(
        phase.unwrap().event,
        Event::Phase { phase: Phase::Other(word), .. } if word == "polish"
    ));
    let ended = |upgrade: Value| {
        let line = serde_json::json!({
            "schema": "ck.setup.event/v1", "seq": 1, "type": "end", "exit_code": 0,
            "upgrade": upgrade,
        });
        match decode_line(line.to_string().as_bytes()).unwrap().event {
            Event::End { upgrade, .. } => upgrade,
            other => panic!("{other:?}"),
        }
    };
    let polished = ended(serde_json::json!({"result": "polished", "app": 3, "undo": 4})).unwrap();
    assert_eq!(polished.result, Outcome::Other("polished".into()));
    assert_eq!(polished.app, None);
    assert_eq!(ended(serde_json::json!({"app": null})), None);
    assert_eq!(ended(Value::Null), None);
}

#[test]
fn a_plan_that_cant_be_read_whole_is_no_plan() {
    let part = |answer: &mut Value, member: &str| {
        answer["plan"]["parts"][1]
            .as_object_mut()
            .unwrap()
            .remove(member);
    };
    assert_eq!(changed(|a| part(a, "name")), Planned::Unreadable);
    assert_eq!(
        changed(|a| a["plan"]["digest"] = "--yes".into()),
        Planned::Unreadable
    );
    // Bare module ids in place of parts with names.
    assert_eq!(
        changed(|a| a["plan"]["stays_off"] = serde_json::json!(["motor"])),
        Planned::Unreadable
    );
    assert_eq!(read_plan(b""), Planned::Unreadable);
    assert!(matches!(
        changed(|a| a["plan"]["parts"][1]["later"] = 1.into()),
        Planned::Ready(_)
    ));
}

#[test]
fn no_plan_is_the_programs_sentence_or_an_older_program() {
    assert_eq!(
        changed(|a| {
            a["plan"] = Value::Null;
            a["error"] = serde_json::json!({"code": "offline", "sentence": "There is no network."});
        }),
        Planned::Refused("There is no network.".into())
    );
    assert_eq!(
        changed(|a| {
            a.as_object_mut().unwrap().remove("plan");
        }),
        Planned::TooOld
    );
}

#[test]
fn a_press_starts_exactly_its_plan_and_a_run_id_is_never_an_option() {
    assert_eq!(
        start_args(DIGEST, true, Some(7)).join(" "),
        format!("upgrade --stream --plan {DIGEST} --backup --parent-window 7")
    );
    assert_eq!(
        start_args(DIGEST, false, None).join(" "),
        format!("upgrade --stream --plan {DIGEST} --no-backup")
    );
    assert_eq!(
        follow_args("20261222T160000Z-4f9a").unwrap(),
        ["upgrade", "--follow", "20261222T160000Z-4f9a"]
    );
    for id in ["", "--undo", "-x", "../up", "a b"] {
        assert_eq!(follow_args(id), None, "{id:?}");
    }
}

#[test]
fn the_newest_run_reads_with_its_reason() {
    let last = read_last(
        br#"{"schema":"ck.upgrade.last/v1","run":{"run_id":"r-1","state":"failed","plan_digest":"d","started_at_ms":1,"finished_at_ms":2,"error":{"code":"x","message":"The disk is full."}},"app_placement":{"version":"0.2.0","state":"waiting","at_ms":3}}"#,
    )
    .unwrap();
    assert_eq!(last.state, RunState::Failed);
    assert_eq!(last.sentence.as_deref(), Some("The disk is full."));
    assert!(last.app.unwrap().waits());
    assert_eq!(
        read_last(br#"{"schema":"ck.upgrade.last/v1","run":null,"app_placement":null}"#),
        None
    );
}

#[test]
fn a_version_that_couldnt_be_moved_still_waits_for_a_restart() {
    for (state, code, waits) in [
        ("waiting", None, true),
        ("placed", None, false),
        ("failed", Some("place_failed"), true),
        ("failed", Some("withdrawn"), false),
        ("failed", Some("app_needs_newer_system"), false),
    ] {
        let error = code.map(|code| serde_json::json!({"code": code, "message": "why"}));
        let app: AppVersion = serde_json::from_value(serde_json::json!({
            "version": "1.2.3", "sha256": "e", "state": state, "at_ms": 1, "error": error,
        }))
        .unwrap();
        assert_eq!(app.waits(), waits, "{state} {code:?}");
    }
}

#[test]
fn recorded_last_answers_keep_result_and_reason_beside_state() {
    let read = |name: &'static str| match name {
        "last-not-approved.json" => fixture!("ck-upgrade-run-v1/last-not-approved.json"),
        "last-up-to-date.json" => fixture!("ck-upgrade-run-v1/last-up-to-date.json"),
        "last-updated.json" => fixture!("ck-upgrade-run-v1/last-updated.json"),
        "last-partly.json" => fixture!("ck-upgrade-run-v1/last-partly.json"),
        _ => unreachable!(),
    };
    let last = |name| read_last(read(name).as_bytes()).unwrap();

    let declined = last("last-not-approved.json");
    assert_eq!(declined.state, RunState::Failed);
    assert_eq!(declined.result, Some(Outcome::NothingChanged));
    assert_eq!(declined.reason, Some(NoChange::NotApproved));
    assert_eq!(declined.sentence, None);

    let current = last("last-up-to-date.json");
    assert_eq!(current.state, RunState::Succeeded);
    assert_eq!(current.result, Some(Outcome::NothingChanged));
    assert_eq!(current.reason, Some(NoChange::UpToDate));

    let updated = last("last-updated.json");
    assert_eq!(updated.result, Some(Outcome::Updated));
    assert_eq!(updated.reason, None);

    let partly = last("last-partly.json");
    assert_eq!(partly.state, RunState::Failed);
    assert_eq!(partly.result, Some(Outcome::Partly));
    assert!(
        partly
            .sentence
            .as_deref()
            .is_some_and(|s| s.contains("still have the old version"))
    );
}

/// Every recorded `.jsonl` stream of `ck-upgrade-run-v1` runs through the
/// app's line reader whole: every line a known event with its members read,
/// and an `end` at the close. Each failure names its file and line.
#[test]
fn upgrade_reads_every_line_of_the_tagged_samples() {
    use crate::doctor::Completion;
    use crate::setup::state::SetupState;

    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/ck-upgrade-run-v1"
    );
    let mut paths: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "jsonl"))
        .collect();
    paths.sort();
    assert_eq!(paths.len(), 42, "{folder}");
    for path in paths {
        let name = path.file_name().unwrap().to_str().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let mut state = SetupState::default();
        let mut exit = None;
        for (i, line) in text.lines().enumerate() {
            let decoded = decode_line(line.as_bytes())
                .unwrap_or_else(|error| panic!("{name} line {}: {error:?}", i + 1));
            assert!(
                !matches!(decoded.event, Event::Unknown { .. }),
                "{name} line {} has an event type the reader doesn't know",
                i + 1
            );
            assert!(
                decoded.unreadable_fields.is_empty(),
                "{name} line {} has unreadable fields {:?}",
                i + 1,
                decoded.unreadable_fields
            );
            if let Event::End { exit_code, .. } = &decoded.event {
                exit = Some(*exit_code);
            }
            state.apply(Ok(decoded));
        }
        state.process_ended(exit);
        assert!(state.run.health.unreadable.is_empty(), "{name}");
        assert!(
            matches!(state.run.completion, Completion::Ended { .. }),
            "{name} has no ended completion: {:?}",
            state.run.completion
        );
        // `second-start.jsonl` opens with a refusal line numbered `seq` 0
        // before the followed run's `seq` 1; every other stream runs 1..=N.
        let expected_mismatches = u64::from(name == "second-start.jsonl");
        assert_eq!(
            state.run.health.sequence_mismatches, expected_mismatches,
            "{name}"
        );
    }
}

/// Every `.json` document of `ck-upgrade-run-v1` reads through the reader
/// Alfonso uses for that kind of answer, and names its file on failure.
#[test]
fn every_tagged_upgrade_document_reads() {
    let folder = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/ck-upgrade-run-v1"
    );
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    assert_eq!(names.len(), 30);
    for name in names {
        let bytes = std::fs::read(format!("{folder}/{name}"))
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        if let Some(rest) = name.strip_prefix("last-") {
            assert_eq!(
                read_last(&bytes).is_some(),
                rest != "none.json",
                "{name}: read_last disagreed with run null-ness"
            );
        } else if name.starts_with("review") {
            let planned = read_plan(&bytes);
            assert!(
                !matches!(planned, Planned::Unreadable | Planned::TooOld),
                "{name}: read as {planned:?}"
            );
        } else if name == "check-recovery-needed.json" {
            let report: subc_control::UpgradeCheckReport =
                serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(
                report
                    .index
                    .reason
                    .as_ref()
                    .map(|reason| reason.code.as_str()),
                Some(RECOVERY_NEEDED),
                "{name}"
            );
        } else if name == "too_late.json" || name == "already_ended.json" {
            let expected = if name == "too_late.json" {
                StopReply::TooLate
            } else {
                StopReply::AlreadyEnded
            };
            assert_eq!(
                read_stop(&bytes, "20261222T160000Z-4f9a"),
                Some(expected),
                "{name}"
            );
        } else if name == "running.json" {
            // Bare `ck --json upgrade` has no `plan` member; Alfonso reads
            // plans from `--dry-run` and runs from `--stream`/`--follow`.
            let answer: Value =
                serde_json::from_slice(&bytes).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(
                answer["error"]["code"].as_str(),
                Some("upgrade_running"),
                "{name}"
            );
            assert_eq!(answer["error"]["can_stop"].as_bool(), Some(true));
        } else {
            panic!("unclassified upgrade document {name}");
        }
    }
}

#[test]
fn a_plan_says_when_the_service_hands_over_in_place() {
    let read = |bytes: &[u8]| match read_plan(bytes) {
        Planned::Ready(plan) => *plan,
        other => panic!("expected a ready plan, got {other:?}"),
    };
    assert!(read(fixture!("ck-upgrade-run-v1/review-in-place.json").as_bytes()).in_place);
    assert!(
        !read(fixture!("ck-upgrade-run-v1/review.json").as_bytes()).in_place,
        "absent in_place keeps a usual restart"
    );

    let mut answer: Value =
        serde_json::from_str(fixture!("ck-upgrade-run-v1/review-in-place.json")).unwrap();
    for member in [None, Some(Value::Bool(false))] {
        match member {
            Some(value) => answer["plan"]["in_place"] = value,
            None => {
                answer["plan"].as_object_mut().unwrap().remove("in_place");
            }
        }
        assert!(!read(answer.to_string().as_bytes()).in_place);
    }
}

#[test]
fn an_ended_update_reads_not_running_and_settings_protection() {
    use crate::setup::Protection;

    let end_upgrade = |stream: &str| {
        let line = stream.lines().last().unwrap();
        match decode_line(line.as_bytes()).unwrap().event {
            Event::End { upgrade, .. } => upgrade.unwrap(),
            other => panic!("expected end, got {other:?}"),
        }
    };

    let not_running = end_upgrade(fixture!("ck-upgrade-run-v1/updated-one-not-running.jsonl"));
    assert_eq!(not_running.result, Outcome::Updated);
    assert_eq!(not_running.not_running.len(), 1);
    assert_eq!(not_running.not_running[0].module_id, "magic-context");
    assert_eq!(
        not_running.not_running[0].name,
        "Context and Memory Manager"
    );
    assert_eq!(
        not_running.not_running[0].sentence,
        "Context and Memory Manager still isn't running, as before the update."
    );
    assert_eq!(not_running.settings_protection, None);

    let protection = end_upgrade(fixture!("ck-upgrade-run-v1/updated-protection-on.jsonl"));
    assert_eq!(protection.settings_protection, Some(Protection::On));
    assert!(protection.not_running.is_empty());

    let plain = end_upgrade(fixture!("ck-upgrade-run-v1/updated.jsonl"));
    assert!(plain.not_running.is_empty());
    assert_eq!(plain.settings_protection, None);

    // An optional member the reader doesn't know falls away alone and never
    // costs the run's result.
    let half = Ended::read(serde_json::json!({
        "result": "updated",
        "settings_protection": {"state": "half"},
        "not_running": "not a list",
    }))
    .unwrap();
    assert_eq!(half.result, Outcome::Updated);
    assert_eq!(half.settings_protection, None);
    assert!(half.not_running.is_empty());
}

#[test]
fn macos_too_old_reads_in_plan_and_stream_by_its_code() {
    use crate::setup::MACOS_TOO_OLD;

    const SENTENCE: &str = "CortexKit needs macOS 15 or newer. This Mac has macOS 14.7. Update macOS in System Settings, General, Software Update, then update CortexKit again.";
    assert_eq!(
        read_plan(fixture!("ck-upgrade-run-v1/review-macos-too-old.json").as_bytes()),
        Planned::MacosTooOld(SENTENCE.into())
    );

    let stream = fixture!("ck-upgrade-run-v1/refused-macos-too-old.jsonl");
    let lines: Vec<_> = stream
        .lines()
        .map(|line| decode_line(line.as_bytes()).unwrap().event)
        .collect();
    assert_eq!(lines.len(), 3);
    assert!(matches!(
        &lines[1],
        Event::Error(error)
            if error.code.as_deref() == Some(MACOS_TOO_OLD)
                && error.retry == Some(false)
                && error.sentence == SENTENCE
    ));
    assert!(matches!(
        &lines[2],
        Event::End {
            exit_code: 2,
            upgrade: None,
            ..
        }
    ));
}
