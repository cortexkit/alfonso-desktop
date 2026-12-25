use alfonso_core::wire::Link;

use super::*;

const HEALTHY: &str =
    include_str!("../../../fixtures/ck-doctor-stream-v1/check/healthy.stdout.jsonl");
fn test_run() -> Run {
    Run::classify(false, false, false, true, false)
}
fn record(exit: Option<i32>) -> (Recording, i64) {
    (
        Recording::Stream {
            stdout: HEALTHY,
            lines: usize::MAX,
            exit,
        },
        1234,
    )
}

#[test]
fn the_recording_delivers_stdout_in_order_then_the_actual_exit() {
    let mut data = Data::new(Link::Connecting);
    let mut driver = Driver::default();
    assert!(driver.start(&mut data, None, test_run(), Some(record(Some(0))), None));
    let inbox = driver.inbox.as_ref().unwrap();
    let mut direct = CheckState::default();
    for line in HEALTHY.lines() {
        direct.apply(decode_line(Mode::Check, line.as_bytes()));
        (inbox.changes.try_recv().expect("next recorded line").apply)(&mut data, 0);
        let read = data.doctor.as_ref().unwrap();
        assert_eq!(read.state, direct);
        assert!(
            read.running(),
            "even an end event precedes the process exit"
        );
    }
    assert_eq!(data.doctor.as_ref().unwrap().ended_at, Some(1234));
    (inbox
        .changes
        .try_recv()
        .expect("recorded exit follows stdout")
        .apply)(&mut data, 0);
    assert_eq!(
        data.doctor.as_ref().unwrap().terminal,
        Some(Stopped::Exit(Some(0)))
    );
    assert!(inbox.changes.try_recv().is_err());
}

#[test]
fn check_again_does_not_request_another_recording_until_the_first_ends() {
    let mut data = Data::new(Link::Connecting);
    let mut driver = Driver::default();
    assert!(driver.start(&mut data, None, test_run(), Some(record(Some(0))), None));
    assert!(!driver.start(&mut data, None, test_run(), Some(record(Some(0))), None));
    assert_eq!(driver.recording_requests, 1);
    assert!(driver.take(&mut data));
    assert!(driver.start(&mut data, None, test_run(), Some(record(None)), None));
    assert_eq!(driver.recording_requests, 2);
}

#[test]
fn closing_mid_recording_discards_queued_lines_before_a_new_start() {
    let mut data = Data::new(Link::Connecting);
    let mut driver = Driver::default();
    let manual = Some((Recording::Manual, 0));
    assert!(driver.start(&mut data, None, test_run(), manual, None));
    let mut lines = HEALTHY.lines();
    assert!(driver.recorded_line(lines.next().unwrap().as_bytes()));
    assert!(driver.take(&mut data));
    assert!(data.doctor.as_ref().unwrap().state.start.is_some());
    assert!(driver.recorded_line(lines.next().unwrap().as_bytes()));
    driver.close(&mut data);
    assert!(!driver.take(&mut data));
    assert!(data.doctor.is_none());
    assert!(!driver.recorded_line(b"late"));
    assert!(driver.start(&mut data, None, test_run(), manual, None));
    assert!(!driver.take(&mut data));
    assert_eq!(data.doctor.as_ref().unwrap().state, CheckState::default());
}

#[test]
fn doctor_never_reaches_the_live_starter_under_test() {
    let mut data = Data::new(Link::Connecting);
    let mut driver = Driver::default();
    assert!(!driver.start(&mut data, None, test_run(), None, None));
    assert_eq!(
        driver.live_attempts, 0,
        "a test reached the live process starter without the recording seam"
    );
    assert!(driver.start(&mut data, None, test_run(), Some(record(Some(0))), None));
    assert_eq!(driver.recording_requests, 1);
    assert_eq!(driver.live_attempts, 0);
}

#[test]
fn only_a_live_desktop_run_can_reach_the_process_starter() {
    for (sample, headless, scripted, testing) in [
        (true, false, false, false),
        (false, true, false, false),
        (false, false, true, false),
        (false, false, false, true),
    ] {
        assert_eq!(
            live_only(
                Run::classify(sample, headless, scripted, testing, false),
                || 1
            ),
            None
        );
    }
    assert_eq!(
        live_only(Run::classify(false, false, false, false, false), || 1),
        Some(1)
    );
}

#[test]
fn unreadable_and_unknown_lines_do_not_invalidate_the_check_drawing() {
    let mut data = Data::new(Link::Connecting);
    let mut driver = Driver::default();
    assert!(driver.start(
        &mut data,
        None,
        test_run(),
        Some((Recording::Manual, 0)),
        None
    ));
    assert!(driver.recorded_line(b"\xff"));
    assert!(
        driver.recorded_line(br#"{"schema":"ck.doctor.event/v1","seq":2,"type":"future_event"}"#)
    );
    assert!(!driver.take(&mut data));
    let health = &data.doctor.as_ref().unwrap().state.run.health;
    assert_eq!(health.lines, 2);
    assert_eq!(health.unreadable.len(), 1);
}
