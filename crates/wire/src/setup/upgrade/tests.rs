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
