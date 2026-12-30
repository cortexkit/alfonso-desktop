use super::*;
use crate::panes::setup::{part_line, standing};
use crate::setup::decode_line;
use serde_json::{Value, json};

const RECORDING: &str = include_str!("../../../../../../fixtures/drain-wait-v1/upgrade-wait.jsonl");
const ID: &str = "20261222T160000Z-4f9a";

fn apply(run: &mut Run, seq: u64, now: u64, mut event: Value) -> bool {
    event["seq"] = seq.into();
    event["schema"] = "ck.setup.event/v1".into();
    run.apply_at(decode_line(event.to_string().as_bytes()), now)
}

fn planned() -> Run {
    let mut run = Run::followed(ID, None);
    let part = json!({"component":"example-runner", "name":"Model Runner", "module_id":"example-runner",
        "action":"update", "version":"2", "from_version":"1", "planned":"would update",
        "download_bytes":0, "limit":null});
    assert!(apply(
        &mut run,
        1,
        0,
        json!({"type":"plan", "parts":[part], "total_download_bytes":0})
    ));
    assert!(apply(
        &mut run,
        2,
        0,
        json!({"type":"phase", "phase":"install", "text":"Installing."})
    ));
    assert!(apply(&mut run, 3, 0, part_event("working")));
    run
}

fn part_event(state: &str) -> Value {
    json!({"type":"part", "component":"example-runner", "state":state, "text":"restarting",
        "done_bytes":null, "total_bytes":null})
}

fn report(rows: Option<Vec<Work>>, more: Option<u64>, now: u64) -> Wait {
    Wait::new(
        4,
        Waiting {
            part: "example-runner".into(),
            module_id: "example-runner".into(),
            ends_in_ms: 420_000,
            waiting: rows,
            more,
        },
        now,
    )
}

fn work(kind: &str, phase: &str, since_ms: u64) -> Work {
    Work {
        kind: kind.into(),
        phase: Some(phase.into()),
        since_ms,
    }
}

#[test]
fn update_drain_wait_words_use_the_report_and_its_clock() {
    for rows in [None, Some(vec![])] {
        let wait = report(rows, None, 1000);
        assert_eq!(
            wait.line(1000),
            "Waiting for running work to finish its current step"
        );
        let words = wait.words(1000);
        assert!(
            words
                .lead
                .starts_with("Running work is in the middle of a step.")
        );
        assert!(words.rows.is_empty());
        assert_eq!(words.more, None);
        assert_eq!(wait.words_at(1000), Some(61_000));
    }
    let one = report(
        Some(vec![work("consultation", "answer", 360_000)]),
        None,
        1000,
    );
    assert_eq!(
        one.line(1000),
        "Waiting for 1 run to finish its current step"
    );
    assert!(one.words(1000).lead.starts_with("1 run is in the middle of a step. What it has written in it gets lost, and it does that step again"));
    assert_eq!(one.words(1000).rows[0].kind, "Review");
    let wait = report(
        Some(vec![
            work("chat", "answer", 360_000),
            work("worker", "tool", 40_000),
            work("later", "later", 59_000),
        ]),
        Some(2),
        1000,
    );
    assert_eq!(
        wait.line(1000),
        "Waiting for 5 runs to finish their current steps"
    );
    let words = wait.words(1000);
    assert_eq!(
        words.rows,
        [
            Row {
                kind: "Chat",
                phase: "writing a reply",
                age: "for 6 minutes".into()
            },
            Row {
                kind: "Worker",
                phase: "running a tool",
                age: "for 40 seconds".into()
            },
            Row {
                kind: "Other work",
                phase: "",
                age: "for 59 seconds".into()
            },
        ]
    );
    assert_eq!(words.more.as_deref(), Some("and 2 more"));
    assert_eq!(
        words.limit,
        "If you wait, the restart begins by itself in 7 minutes at the latest."
    );
    assert_eq!(wait.words_at(1000), Some(2000));
    assert_eq!(wait.words(2000).rows[2].age, "for 1 minute");
    assert_eq!(
        wait.words(362_000).limit,
        "If you wait, the restart begins by itself in less than a minute at the latest."
    );
    assert!(wait.can_press(31_000));
    assert!(!wait.can_press(31_001));
    assert_eq!(
        wait.line(31_001),
        "Waiting for running work to finish its current step"
    );
}

#[test]
fn update_drain_replay_folds_to_the_latest_wait_or_its_end() {
    let mut run = planned();
    let mut lines = RECORDING.lines();
    let first = lines.next().unwrap();
    assert!(run.apply_at(decode_line(first.as_bytes()), 1000));
    let get = |run: &Run| run.drain_for(&run.state.parts[0]).unwrap().key(ID);
    let key = get(&run);
    assert_eq!(
        run.outside_line_at(1000).as_deref(),
        Some("Model Runner waits for 1 run to finish its current step")
    );
    let setup_line = part_line(&run.state.parts[0], standing(&run.state));
    assert!(!setup_line.contains("current step"));
    assert!(run.apply_at(decode_line(lines.next().unwrap().as_bytes()), 11_000));
    assert!(
        !run.apply_at(decode_line(first.as_bytes()), 12_000),
        "an older report can't refresh the wait"
    );
    assert_eq!(get(&run), key, "a heartbeat does not start a new wait");
    assert!(run.apply_at(decode_line(lines.next().unwrap().as_bytes()), 12_000));
    assert!(run.drain(&key).is_none());
    assert!(run.apply_at(decode_line(lines.next().unwrap().as_bytes()), 12_000));
    assert!(run.drain_for(&run.state.parts[0]).is_none());
}

#[test]
fn update_drain_press_is_bound_to_the_run_part_wait_and_attempt() {
    let mut run = planned();
    let line = RECORDING.lines().next().unwrap();
    run.apply_at(decode_line(line.as_bytes()), 1000);
    let key = run.drain_for(&run.state.parts[0]).unwrap().key(ID);
    let wrong = Key {
        module_id: "wrong".into(),
        ..key.clone()
    };
    assert!(!run.press_drain(&wrong, 0, 1000));
    assert!(run.press_drain(&key, 0, 1000));
    assert!(!run.press_drain(&key, 0, 1000));
    assert!(run.drain_failed(&key, 0));
    assert!(
        !run.press_drain(&key, 0, 1000),
        "the old control cannot retry a failure"
    );
    assert!(run.press_drain(&key, 1, 1000));
    assert!(
        !run.drain_failed(&key, 0),
        "a late reply cannot change another attempt"
    );
    assert!(apply(&mut run, 12, 1000, part_event("done")));
    assert!(run.drain(&key).is_none());
    assert!(!run.drain_failed(&key, 1));
    assert!(!run.press_drain(&key, 2, 1000));
}
