use super::*;
use crate::source::doctor::line::{Line as Bounded, Lines};
use crate::source::doctor::{CHECK_KILL_ON_DROP, Driver as Doctor, Recording as Check};
use alfonso_core::doctor::fix::{ConfirmOutcome, Confirmation, FixState, FixStatus};
use alfonso_core::wire::Link;
use std::sync::OnceLock;
use tokio::io::BufReader;

const APPROVED: &str =
    include_str!("../../../../fixtures/ck-doctor-stream-v1/fix/approved.stdout.jsonl");
const CANCELLED: &str =
    include_str!("../../../../fixtures/ck-doctor-stream-v1/fix/cancelled.stdout.jsonl");
const CHECK: &str =
    include_str!("../../../../fixtures/ck-doctor-stream-v1/check/findings.stdout.jsonl");

fn setup() -> (Doctor, Data, Offer) {
    static MATCHING: OnceLock<String> = OnceLock::new();
    // The recordings use different keys than the standalone check sample.
    let check = MATCHING.get_or_init(|| {
        CHECK
            .replace("vault/index.stale", "vault/first")
            .replace("vault/cache.bad", "vault/second")
    });
    let test = instance::Run::classify(false, false, false, true, false);
    let mut data = Data::new(Link::Connecting);
    let mut driver = Doctor::default();
    assert!(driver.start(
        &mut data,
        None,
        test,
        Some((
            Check::Stream {
                stdout: check,
                lines: usize::MAX,
                exit: Some(1)
            },
            0
        )),
        None,
    ));
    driver.take(&mut data);
    let read = data.doctor.as_ref().unwrap();
    let selected = read.fix.session.offer(&read.state, "vault/first").unwrap();
    (driver, data, selected)
}

fn start(driver: &mut Doctor, data: &mut Data, selected: Offer, stdout: &'static str, code: i32) {
    assert!(driver.fix.start(
        data,
        None,
        instance::Run::classify(false, false, false, true, false),
        Start {
            selected,
            parent_window: None,
            recording: Some(Recording {
                stdout,
                code: Some(code),
                at: 1234
            }),
        }
    ));
}

fn active(data: &Data) -> &Run {
    data.doctor.as_ref().unwrap().fix.active.as_ref().unwrap()
}

#[test]
fn doctor_fix_recording_delivers_every_line_before_the_exit() {
    let (mut driver, mut data, selected) = setup();
    let mut direct = FixState::new(
        [selected.finding().key.as_str()],
        data.doctor
            .as_ref()
            .unwrap()
            .state
            .start
            .as_ref()
            .unwrap()
            .groups
            .clone(),
    );
    start(&mut driver, &mut data, selected, APPROVED, 1);
    for (i, line) in APPROVED.lines().enumerate() {
        driver.fix.advance(i + 1, false);
        let first = driver
            .fix
            .changes
            .as_ref()
            .unwrap()
            .try_recv()
            .expect("next stdout line");
        (first.apply)(&mut data, 0);
        assert!(driver.fix.changes.as_ref().unwrap().try_recv().is_err());
        direct.apply(decode_line(Mode::Fix, line.as_bytes()));
        assert_eq!(active(&data).state, direct);
        assert!(!active(&data).exited);
    }
    driver.fix.advance(usize::MAX, true);
    driver.take(&mut data);
    direct.process_ended(Some(1));
    assert_eq!(active(&data).state, direct);
    assert_eq!(active(&data).ended_at, Some(1234));
}

#[test]
fn doctor_fix_cancel_closes_stdin_once_but_reads_the_result() {
    let (mut driver, mut data, selected) = setup();
    start(&mut driver, &mut data, selected, CANCELLED, 2);
    driver.fix.advance(3, false);
    driver.take(&mut data);
    assert!(driver.fix.cancel(&mut data));
    assert!(!driver.fix.cancel(&mut data));
    assert_eq!(driver.fix.closed_stdin, 1);
    driver.fix.advance(usize::MAX, true);
    driver.take(&mut data);
    assert!(active(&data).exited);
    assert!(matches!(
        active(&data).state.progress.confirmation,
        Confirmation::Answered {
            outcome: ConfirmOutcome::Cancelled,
            ..
        }
    ));
}

#[test]
fn doctor_fix_closing_an_applying_fix_only_closes_stdin_and_detaches() {
    let (mut driver, mut data, selected) = setup();
    start(&mut driver, &mut data, selected, APPROVED, 1);
    driver.fix.advance(5, false);
    driver.take(&mut data);
    assert!(
        active(&data)
            .state
            .progress
            .rows
            .iter()
            .any(|row| matches!(row.status, FixStatus::Started { .. }))
    );
    driver.close(&mut data);
    assert_eq!(driver.fix.closed_stdin, 1);
    let (fix_kills, check_kills) = std::hint::black_box((FIX_KILL_ON_DROP, CHECK_KILL_ON_DROP));
    assert!(!fix_kills, "closing a fix must not kill its child");
    assert!(check_kills, "a read-only check can be killed on close");
    driver.fix.advance(usize::MAX, true);
    let replay = driver.fix.replay.as_ref().unwrap();
    assert_eq!(
        replay.sent,
        APPROVED.lines().count(),
        "the detached fix still reaches the end"
    );
    assert!(replay.ended);
    assert!(!driver.take(&mut data));
    assert!(data.doctor.is_none());
}

#[test]
fn doctor_fix_non_live_entry_points_never_reach_the_child_starter() {
    let (mut driver, mut data, selected) = setup();
    for (sample, headless, scripted, test) in [
        (true, false, false, false),
        (false, true, false, false),
        (false, false, true, false),
        (false, false, false, true),
    ] {
        assert!(!driver.fix.start(
            &mut data,
            None,
            instance::Run::classify(sample, headless, scripted, test, false),
            Start {
                selected: selected.clone(),
                parent_window: None,
                recording: None
            }
        ));
    }
    assert_eq!(driver.fix.live_attempts, 0);
    assert!(data.doctor.as_ref().unwrap().fix.active.is_none());
}

#[test]
fn doctor_fix_skips_a_long_line_and_decodes_the_following_result() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut stream = vec![b'x'; 4 * 1024 * 1024 + 1];
        stream.push(b'\n');
        stream.extend(APPROVED.lines().nth(5).unwrap().as_bytes());
        let mut reader = Lines::new(BufReader::new(stream.as_slice()));
        assert!(
            matches!(reader.next().await.unwrap(), Bounded::Oversize),
            "the oversized fix line must not be held whole"
        );
        let Bounded::Bytes(bytes) = reader.next().await.unwrap() else {
            panic!("the result line was dropped with the oversized line")
        };
        let line = decode_line(Mode::Fix, bytes).unwrap();
        assert_eq!(line.seq, 6);
        assert!(matches!(reader.next().await.unwrap(), Bounded::Eof));
    });
}

#[test]
fn doctor_fix_drops_unheld_results_and_warns_once() {
    let stdout = concat!(
        "{\"schema\":\"ck.doctor.event/v1\",\"seq\":1,\"type\":\"start\",\"mode\":\"fix\"}\n",
        "{\"schema\":\"ck.doctor.event/v1\",\"seq\":2,\"type\":\"fix_skipped\",\"key\":\"vault/unknown\",\"reason\":\"gone\",\"sentence\":\"No finding for this key.\"}\n",
        "{\"schema\":\"ck.doctor.event/v1\",\"seq\":3,\"type\":\"fix_result\",\"key\":\"vault/another\",\"outcome\":\"fixed\",\"sentence\":\"Nor for this one.\"}\n",
        "{\"schema\":\"ck.doctor.event/v1\",\"seq\":4,\"type\":\"end\",\"exit_code\":2}\n",
    );
    let (mut driver, mut data, offer) = setup();
    let mut keys = ResultKeys {
        held: [offer.finding().key.clone()].into(),
        warned: false,
    };
    let mut warnings = 0;
    for bytes in stdout.lines().skip(1).take(2) {
        let line = decode_line(Mode::Fix, bytes.as_bytes());
        assert!(line.is_ok());
        assert!(!keys.accepts(&line, || warnings += 1));
    }
    assert_eq!(
        warnings, 1,
        "an unheld result should be logged only once per run"
    );

    start(&mut driver, &mut data, offer, stdout, 2);
    driver.fix.advance(usize::MAX, true);
    driver.take(&mut data);
    let read = active(&data);
    assert_eq!(
        read.state.progress.rows.len(),
        1,
        "the window must not receive a result for an unheld finding"
    );
    assert_eq!(read.state.progress.rows[0].key, "vault/first");
}
