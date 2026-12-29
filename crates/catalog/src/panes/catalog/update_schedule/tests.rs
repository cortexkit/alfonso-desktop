use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::wire::projects::update_check;

const TEN_MINUTES: Duration = Duration::from_secs(600);
const MS: Duration = Duration::from_millis(1);
const FIRST: &str = "0123456789abcdef";
const SECOND: &str = "fedcba9876543210";
const FREE: Transport = Transport {
    inventory_busy: false,
    check_busy: false,
};
const CHECK_BUSY: Transport = Transport {
    check_busy: true,
    ..FREE
};
const INVENTORY_BUSY: Transport = Transport {
    inventory_busy: true,
    ..FREE
};
const CURRENT: ReadDisposition = ReadDisposition::Accepted {
    choices_current: true,
};
const DISPLAY_ONLY: ReadDisposition = ReadDisposition::Accepted {
    choices_current: false,
};

fn recording(case: &str) -> Value {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("catalog-installed-v1/update-check.json")).unwrap();
    rows.into_iter().find(|row| row["case"] == case).unwrap()["reply"].clone()
}

fn status(reply: Value) -> Status {
    update_check::installed_reply(&serde_json::to_vec(&reply).unwrap())
        .unwrap()
        .status
}

fn receipt(case: &str) -> CheckReply {
    update_check::answer(Ok(serde_json::to_vec(&recording(case)).unwrap()))
}

fn complete(checked_at_ms: u64) -> Status {
    Status::Reported {
        checked_at_ms,
        complete: true,
    }
}

fn read(schedule: &mut Schedule, at: Instant) -> Ticket {
    match schedule.poll(at, FREE) {
        Some(Action::Read(ticket)) => ticket,
        other => panic!("expected one inventory read, got {other:?}"),
    }
}

fn check(schedule: &mut Schedule, at: Instant) -> Ticket {
    match schedule.poll(at, FREE) {
        Some(Action::Check(ticket)) => ticket,
        other => panic!("expected one check, got {other:?}"),
    }
}

fn start(at: Instant, baseline: Status) -> (Schedule, Ticket) {
    let mut schedule = Schedule::default();
    assert!(schedule.set_epoch(Some(1)));
    assert!(schedule.watch_resync(FIRST));
    let ticket = read(&mut schedule, at);
    assert_eq!(
        schedule.inventory_answered(ticket, Some(baseline), at),
        CURRENT
    );
    assert_eq!(schedule.poll(at, FREE), None);
    schedule.request(at);
    let walk = check(&mut schedule, at);
    (schedule, walk)
}

fn noticed(schedule: &mut Schedule, at: Instant, observation: Status) -> ReadDisposition {
    assert!(!schedule.watch_resync(FIRST));
    let ticket = read(schedule, at);
    schedule.inventory_answered(ticket, Some(observation), at)
}

#[test]
fn first_cursor_required_and_pre_reply_completion_requires_verification() {
    let at = Instant::now();
    let mut schedule = Schedule::default();
    assert!(!schedule.set_epoch(Some(0)));
    assert!(!schedule.watch_resync(FIRST));
    assert!(schedule.set_epoch(Some(1)));
    schedule.request(at);
    assert_eq!(schedule.tag_inventory_read(at), None);
    assert_eq!(schedule.poll(at, FREE), None);
    assert_eq!(schedule.section(), Section::Unavailable);

    assert!(schedule.watch_resync(FIRST));
    assert_eq!(schedule.poll(at, INVENTORY_BUSY), None);
    let baseline = schedule.tag_inventory_read(at).unwrap();
    assert_eq!(schedule.poll(at, FREE), None);
    assert_eq!(
        schedule.inventory_answered(baseline, Some(status(recording("never-checked"))), at),
        CURRENT
    );
    assert_eq!(schedule.poll(at, FREE), None);
    schedule.request(at);
    assert_eq!(schedule.poll(at, CHECK_BUSY), None);
    let walk = check(&mut schedule, at);
    assert_eq!(schedule.poll(at, FREE), None);

    let result = status(recording("complete-with-offer"));
    assert!(!schedule.watch_resync(FIRST));
    let Some(Action::Read(first)) = schedule.poll(at + MS, CHECK_BUSY) else {
        panic!("a notice can drive an inventory read before the check reply");
    };
    assert_eq!(
        schedule.inventory_answered(first, Some(result), at + MS),
        CURRENT
    );
    assert_eq!(schedule.section(), Section::Checking);
    assert!(schedule.check_answered(walk, receipt("started"), at + MS));
    assert!(!schedule.choices_current());

    let verified = at + 2 * MS;
    let ticket = read(&mut schedule, verified);
    assert_eq!(
        schedule.inventory_answered(ticket, Some(result), verified),
        CURRENT
    );
    assert_eq!(schedule.section(), Section::Current { checked_at_ms: 700 });
    assert_eq!(schedule.wake_at(verified), None);
    assert_eq!(schedule.poll(verified, FREE), None);

    let later = at + 3 * MS;
    assert_eq!(
        noticed(
            &mut schedule,
            later,
            status(recording("root-added-after-check"))
        ),
        CURRENT
    );
    assert_eq!(
        schedule.section(),
        Section::Incomplete { checked_at_ms: 700 },
        "a fresh read that the verified check no longer covers is partial, not current"
    );
    assert_eq!(schedule.wake_at(later), None);
    assert_eq!(schedule.poll(verified + TEN_MINUTES - MS, FREE), None);
    assert_eq!(schedule.poll(verified + TEN_MINUTES, FREE), None);
}

#[test]
fn invalid_baseline_is_not_absent_and_failed_read_has_its_own_disposition() {
    let at = Instant::now();
    for (report, expected) in [
        (Some(json!(null)), DISPLAY_ONLY),
        (Some(json!({})), DISPLAY_ONLY),
        (None, ReadDisposition::Failed),
    ] {
        let mut schedule = Schedule::default();
        assert!(schedule.set_epoch(Some(1)));
        assert!(schedule.watch_resync(FIRST));
        let ticket = read(&mut schedule, at);
        schedule.request(at + MS);
        assert_eq!(schedule.poll(at + MS, FREE), None);
        let outcome = report.map(|report| {
            let mut reply = recording("never-checked");
            reply["result"]["updates"] = report;
            status(reply)
        });
        let failed = at + 2 * MS;
        assert_eq!(
            schedule.inventory_answered(ticket, outcome, failed),
            expected
        );
        assert_eq!(schedule.section(), Section::Unavailable);
        assert_eq!(schedule.wake_at(failed), Some(failed + TEN_MINUTES));
        assert_eq!(schedule.poll(failed + TEN_MINUTES - MS, FREE), None);
        let retry = read(&mut schedule, failed + TEN_MINUTES);
        assert_eq!(schedule.poll(failed + TEN_MINUTES, FREE), None);
        assert_eq!(
            schedule.inventory_answered(retry, Some(Status::NotReported), failed + TEN_MINUTES),
            if outcome.is_some() {
                DISPLAY_ONLY
            } else {
                CURRENT
            }
        );
        assert_eq!(schedule.poll(failed + TEN_MINUTES, FREE), None);
        schedule.request(failed + TEN_MINUTES);
        check(&mut schedule, failed + TEN_MINUTES);
    }
}

/// A check that verified only some packages: its read before the check
/// answered, then the read that verifies it.
fn verified_partial(at: Instant, partial: Status) -> Schedule {
    let (mut schedule, walk) = start(at, Status::NotReported);
    assert_eq!(noticed(&mut schedule, at, partial), CURRENT);
    assert_eq!(
        schedule.section(),
        Section::Checking,
        "a partial read from before the check answered proves nothing"
    );
    assert!(schedule.check_answered(walk, receipt("started"), at + MS));
    let verification = read(&mut schedule, at + MS);
    assert_eq!(
        schedule.inventory_answered(verification, Some(partial), at + MS),
        CURRENT
    );
    schedule
}

/// A verified check that the service says couldn't reach every package is
/// partial only while the read saying so is fresh and follows on from the
/// read that verified it. Whatever withdraws a complete check withdraws a
/// partial one too.
#[test]
fn a_verified_incomplete_check_is_partial_only_while_it_stays_verified_and_fresh() {
    let at = Instant::now();
    let partial = status(recording("incomplete-with-offer"));
    let shown = Section::Incomplete {
        checked_at_ms: 1_200_700,
    };
    let later = at + 2 * MS;

    let mut schedule = verified_partial(at, partial);
    assert_eq!(schedule.section(), shown);
    // A notice waits for a fresh read, which can confirm it again.
    schedule.invalidate_inventory();
    assert_eq!(schedule.section(), Section::Checking);
    let fresh = read(&mut schedule, later);
    assert_eq!(
        schedule.inventory_answered(fresh, Some(partial), later),
        CURRENT
    );
    assert_eq!(schedule.section(), shown);

    // A report that went back in time, or went missing, no longer follows
    // on from the verified check.
    for regressed in [
        Status::Reported {
            checked_at_ms: 600,
            complete: false,
        },
        Status::NotReported,
        Status::Invalid,
    ] {
        let mut schedule = verified_partial(at, partial);
        assert_eq!(noticed(&mut schedule, later, regressed), DISPLAY_ONLY);
        assert_eq!(schedule.section(), Section::Unavailable, "{regressed:?}");
    }

    // A watch that stopped, and a later check that failed or was refused.
    let mut schedule = verified_partial(at, partial);
    schedule.watch_interrupted();
    assert_eq!(schedule.section(), Section::Unavailable);
    let mut schedule = verified_partial(at, partial);
    schedule.watch_refused();
    assert_eq!(schedule.section(), Section::Unavailable);
    for failure in [CheckReply::Failed, CheckReply::Denied] {
        let mut schedule = verified_partial(at, partial);
        schedule.request(later);
        let manual = check(&mut schedule, later);
        assert!(schedule.check_answered(manual, failure, later));
        let refreshed = read(&mut schedule, later);
        assert_eq!(
            schedule.inventory_answered(refreshed, Some(partial), later),
            CURRENT
        );
        assert_eq!(schedule.section(), Section::Unavailable, "{failure:?}");
    }
}

#[test]
fn started_cannot_complete_by_returning_to_the_frozen_timestamp() {
    let at = Instant::now();
    let (mut schedule, walk) = start(at, complete(700));
    assert!(schedule.check_answered(walk, receipt("started"), at + MS));
    let verification = read(&mut schedule, at + MS);
    assert_eq!(
        schedule.inventory_answered(verification, Some(Status::Invalid), at + MS),
        DISPLAY_ONLY
    );
    assert_eq!(
        noticed(&mut schedule, at + 2 * MS, Status::NotReported),
        DISPLAY_ONLY
    );
    assert_eq!(noticed(&mut schedule, at + 3 * MS, complete(700)), CURRENT);
    assert_eq!(schedule.section(), Section::Checking);
    assert_eq!(schedule.wake_at(at + 3 * MS), Some(at + TEN_MINUTES));
    assert_eq!(noticed(&mut schedule, at + 4 * MS, complete(701)), CURRENT);
    assert_eq!(schedule.section(), Section::Current { checked_at_ms: 701 });
}

#[test]
fn running_reply_cannot_verify_by_recovering_only_to_the_frozen_timestamp() {
    let at = Instant::now();
    let (mut schedule, walk) = start(at, complete(700));
    assert!(schedule.check_answered(walk, receipt("running"), at + MS));
    let first = read(&mut schedule, at + MS);
    assert_eq!(
        schedule.inventory_answered(first, Some(complete(600)), at + MS),
        DISPLAY_ONLY
    );
    assert!(!schedule.choices_current());
    assert_eq!(schedule.section(), Section::Checking);
    assert_eq!(noticed(&mut schedule, at + 2 * MS, complete(700)), CURRENT);
    assert_eq!(
        schedule.section(),
        Section::Checking,
        "700 meets started_at_ms but is not newer than the frozen 700 baseline"
    );
    assert_eq!(noticed(&mut schedule, at + 3 * MS, complete(701)), CURRENT);
    assert_eq!(schedule.section(), Section::Current { checked_at_ms: 701 });
}

#[test]
fn running_and_recent_verify_at_equality_even_with_incomplete_coverage() {
    let at = Instant::now();
    for (baseline, reply) in [
        (complete(600), receipt("running")),
        (complete(700), receipt("recent")),
    ] {
        let (mut schedule, walk) = start(at, baseline);
        assert!(schedule.check_answered(walk, reply, at + MS));
        let first = read(&mut schedule, at + MS);
        assert!(matches!(
            schedule.inventory_answered(first, Some(complete(699)), at + MS),
            ReadDisposition::Accepted { .. }
        ));
        assert_eq!(schedule.section(), Section::Checking);
        let verified = at + 2 * MS;
        assert_eq!(
            noticed(
                &mut schedule,
                verified,
                status(recording("root-added-after-check"))
            ),
            CURRENT
        );
        assert_eq!(
            schedule.section(),
            Section::Incomplete { checked_at_ms: 700 }
        );
        assert_eq!(schedule.wake_at(verified), None);
    }
}

#[test]
fn retirements_notices_and_receipts_coalesce_while_an_inventory_read_drains() {
    let at = Instant::now();
    let (mut schedule, walk) = start(at, complete(600));
    assert!(!schedule.watch_resync(FIRST));
    let old = read(&mut schedule, at + MS);
    schedule.invalidate_inventory();
    assert!(!schedule.watch_resync(FIRST));
    assert!(schedule.check_answered(walk, receipt("running"), at + 2 * MS));
    assert_eq!(schedule.poll(at + 2 * MS, FREE), None);
    assert_eq!(
        schedule.inventory_answered(old, Some(complete(800)), at + 3 * MS),
        ReadDisposition::Discarded
    );
    assert!(!schedule.choices_current());
    assert_eq!(schedule.section(), Section::Checking);
    let fresh = read(&mut schedule, at + 3 * MS);
    assert_ne!(fresh, old);
    assert_eq!(schedule.poll(at + 3 * MS, FREE), None);
    assert_eq!(
        schedule.inventory_answered(fresh, Some(complete(700)), at + 4 * MS),
        CURRENT
    );
    assert_eq!(schedule.section(), Section::Current { checked_at_ms: 700 });
    assert_eq!(schedule.poll(at + 4 * MS, FREE), None);

    schedule.invalidate_inventory();
    assert!(!schedule.choices_current());
    let failed = read(&mut schedule, at + 5 * MS);
    assert_eq!(
        schedule.inventory_answered(failed, None, at + 5 * MS),
        ReadDisposition::Failed
    );
    assert!(!schedule.choices_current());
    assert_eq!(schedule.section(), Section::Unavailable);
    assert_eq!(
        schedule.wake_at(at + 5 * MS),
        Some(at + 5 * MS + TEN_MINUTES)
    );
}

#[test]
fn reply_retirement_and_expiry_wait_for_one_read_after_reopening_the_watch() {
    let at = Instant::now();
    let (mut schedule, walk) = start(at, complete(600));
    let hard = at + TEN_MINUTES;
    schedule.request(at + MS);
    assert_eq!(schedule.wake_at(at + MS), Some(hard));
    assert!(!schedule.watch_resync(FIRST));
    let old = read(&mut schedule, at + 2 * MS);
    schedule.watch_interrupted();
    schedule.invalidate_inventory();
    assert_eq!(
        schedule.inventory_answered(old, Some(complete(701)), at + 3 * MS),
        ReadDisposition::Discarded
    );
    assert!(schedule.check_answered(walk, receipt("started"), at + 4 * MS));
    assert_eq!(schedule.poll(hard - MS, FREE), None);
    assert_eq!(schedule.section(), Section::Checking);
    assert_eq!(schedule.wake_at(hard - MS), Some(hard));
    assert_eq!(schedule.poll(hard, FREE), None);
    assert_eq!(schedule.section(), Section::Unavailable);
    assert_eq!(schedule.wake_at(hard), None);
    schedule.request(hard + MS);
    assert_eq!(schedule.poll(hard + MS, FREE), None);

    assert!(!schedule.watch_resync(FIRST));
    let fresh = read(&mut schedule, hard + 2 * MS);
    assert_eq!(schedule.poll(hard + 2 * MS, FREE), None);
    assert_eq!(
        schedule.inventory_answered(fresh, Some(complete(700)), hard + 3 * MS),
        CURRENT
    );
    assert_eq!(schedule.poll(hard + 3 * MS, INVENTORY_BUSY), None);
    assert_eq!(schedule.poll(hard + 3 * MS, FREE), None);
    schedule.request(hard + 3 * MS);
    let next = check(&mut schedule, hard + 3 * MS);
    assert_ne!(next, walk);
    assert_eq!(schedule.poll(hard + 3 * MS, FREE), None);
}

#[test]
fn all_unverified_receipts_expire_at_ten_minutes_from_send() {
    let at = Instant::now();
    for reply in [receipt("started"), receipt("running"), receipt("recent")] {
        let (mut schedule, first) = start(at, complete(600));
        assert!(schedule.check_answered(first, reply, at + MS));
        let verify = read(&mut schedule, at + MS);
        assert_eq!(
            schedule.inventory_answered(verify, Some(complete(600)), at + 2 * MS),
            CURRENT
        );
        let hard = at + TEN_MINUTES;
        assert_eq!(schedule.wake_at(at + 2 * MS), Some(hard));
        assert_eq!(schedule.poll(hard - MS, FREE), None);
        let fresh = read(&mut schedule, hard);
        assert!(!schedule.choices_current());
        assert_eq!(schedule.poll(hard, FREE), None);
        assert_eq!(
            schedule.inventory_answered(fresh, Some(complete(700)), hard + MS),
            CURRENT
        );
        assert_eq!(schedule.poll(hard + MS, FREE), None);
        assert_eq!(schedule.poll(hard + MS, FREE), None);
    }
}

#[test]
fn expiry_serializes_transports_and_retires_the_old_check_ticket() {
    let at = Instant::now();
    let (mut schedule, old_check) = start(at, complete(600));
    let hard = at + TEN_MINUTES;
    assert!(!schedule.watch_resync(FIRST));
    let Some(Action::Read(old_read)) = schedule.poll(hard - MS, CHECK_BUSY) else {
        panic!("the notice can use the inventory slot while the check is outstanding");
    };
    let both_busy = Transport {
        inventory_busy: true,
        check_busy: true,
    };
    assert_eq!(schedule.poll(hard, both_busy), None);
    assert_eq!(schedule.wake_at(hard), None);

    let drained = hard + MS;
    assert_eq!(
        schedule.inventory_answered(old_read, Some(complete(700)), drained),
        ReadDisposition::Discarded,
        "a read issued before expiry cannot be the replacement baseline"
    );
    let Some(Action::Read(fresh)) = schedule.poll(drained, CHECK_BUSY) else {
        panic!("expiry needs exactly one replacement baseline after inventory drains");
    };
    assert_eq!(schedule.poll(drained, CHECK_BUSY), None);
    assert_eq!(
        schedule.inventory_answered(fresh, Some(complete(701)), drained),
        CURRENT
    );
    schedule.request(drained);
    assert_eq!(schedule.poll(drained, CHECK_BUSY), None);

    let check_drained = drained + MS;
    assert!(!schedule.check_answered(old_check, receipt("started"), check_drained));
    let next = check(&mut schedule, check_drained);
    assert_ne!(next, old_check);
    assert_eq!(schedule.poll(check_drained, FREE), None);
    assert!(!schedule.check_answered(old_check, receipt("recent"), check_drained));
    assert!(schedule.check_answered(next, receipt("recent"), check_drained));
}

#[test]
fn failed_replacement_baseline_backs_off_from_its_answer_not_the_expiry() {
    let at = Instant::now();
    let (mut schedule, walk) = start(at, complete(600));
    assert!(schedule.check_answered(walk, receipt("recent"), at + MS));
    let verification = read(&mut schedule, at + MS);
    assert_eq!(
        schedule.inventory_answered(verification, Some(complete(699)), at + 2 * MS),
        CURRENT
    );

    let hard = at + TEN_MINUTES;
    let replacement = read(&mut schedule, hard);
    let failed = hard + 2 * MS;
    assert_eq!(
        schedule.inventory_answered(replacement, None, failed),
        ReadDisposition::Failed
    );
    assert_eq!(schedule.poll(failed, FREE), None);
    let retry = failed + TEN_MINUTES;
    assert_eq!(schedule.wake_at(failed), Some(retry));
    assert_eq!(schedule.poll(retry - MS, FREE), None);
    let baseline = read(&mut schedule, retry);
    assert_eq!(schedule.poll(retry, FREE), None);
    assert_eq!(
        schedule.inventory_answered(baseline, Some(complete(700)), retry),
        CURRENT
    );
    assert_eq!(schedule.poll(retry, FREE), None);
    schedule.request(retry);
    check(&mut schedule, retry);
    assert_eq!(schedule.poll(retry, FREE), None);
}

#[test]
fn refusal_ends_discovery_without_reopening_or_accepting_outstanding_work() {
    let at = Instant::now();
    let (mut schedule, walk) = start(at, Status::NotReported);
    assert!(!schedule.watch_resync(FIRST));
    let old = read(&mut schedule, at);
    schedule.watch_refused();
    assert_eq!(schedule.section(), Section::Unavailable);
    assert_eq!(schedule.wake_at(at), None);
    assert!(!schedule.check_answered(walk, receipt("started"), at));
    assert_eq!(
        schedule.inventory_answered(old, Some(complete(700)), at),
        ReadDisposition::Discarded
    );
    schedule.invalidate_inventory();
    schedule.watch_interrupted();
    assert!(!schedule.watch_resync(FIRST));
    schedule.request(at + TEN_MINUTES);
    assert_eq!(schedule.tag_inventory_read(at + TEN_MINUTES), None);
    assert_eq!(schedule.poll(at + TEN_MINUTES, FREE), None);
}

#[test]
fn denial_and_missing_op_latch_across_a_reopen_but_manual_refresh_still_works() {
    let at = Instant::now();
    for denied in [CheckReply::Denied, CheckReply::NotOffered] {
        let (mut schedule, walk) = start(at, complete(600));
        assert!(schedule.check_answered(walk, denied, at + MS));
        assert_eq!(schedule.section(), Section::Unavailable);
        let refreshed = read(&mut schedule, at + MS);
        assert_eq!(
            schedule.inventory_answered(refreshed, Some(complete(600)), at + MS),
            CURRENT
        );
        schedule.watch_interrupted();
        let late = at + TEN_MINUTES + MS;
        schedule.request(late);
        assert!(!schedule.watch_resync(FIRST));
        let baseline = read(&mut schedule, late);
        assert_eq!(
            schedule.inventory_answered(baseline, Some(complete(700)), late),
            CURRENT
        );
        assert_eq!(schedule.poll(late, FREE), None);
        assert_eq!(schedule.wake_at(late), None);
        schedule.request(late);
        let manual = check(&mut schedule, late);
        assert_eq!(schedule.section(), Section::Unavailable);
        assert_eq!(schedule.poll(late, FREE), None);
        assert!(schedule.check_answered(manual, receipt("recent"), late));
        let verify = read(&mut schedule, late);
        assert_eq!(
            schedule.inventory_answered(verify, Some(complete(700)), late),
            CURRENT
        );
        assert_eq!(schedule.section(), Section::Current { checked_at_ms: 700 });
        assert_eq!(schedule.poll(late + TEN_MINUTES - MS, FREE), None);
        assert_eq!(schedule.poll(late + TEN_MINUTES, FREE), None);
    }
}

#[test]
fn a_timed_out_manual_retry_does_not_clear_the_denial_latch() {
    let at = Instant::now();
    let (mut schedule, first) = start(at, complete(600));
    assert!(schedule.check_answered(first, CheckReply::Denied, at + MS));
    let refreshed = read(&mut schedule, at + MS);
    assert_eq!(
        schedule.inventory_answered(refreshed, Some(complete(600)), at + MS),
        CURRENT
    );

    let pressed = at + 2 * TEN_MINUTES;
    schedule.request(pressed);
    let manual = check(&mut schedule, pressed);
    let hard = pressed + TEN_MINUTES;
    assert_eq!(schedule.wake_at(pressed), Some(hard));
    assert_eq!(schedule.poll(hard - MS, CHECK_BUSY), None);
    let Some(Action::Read(fresh)) = schedule.poll(hard, CHECK_BUSY) else {
        panic!("a manual walk still expires and requires a fresh read");
    };
    assert!(!schedule.check_answered(manual, receipt("started"), hard));
    assert_eq!(
        schedule.inventory_answered(fresh, Some(complete(700)), hard),
        CURRENT
    );
    assert_eq!(schedule.section(), Section::Unavailable);
    assert_eq!(schedule.poll(hard, FREE), None);
    assert_eq!(schedule.wake_at(hard), None);

    let later = hard + TEN_MINUTES;
    assert_eq!(schedule.poll(later, FREE), None);
    schedule.request(later);
    assert_ne!(check(&mut schedule, later), manual);
    assert_eq!(schedule.poll(later, FREE), None);
}

#[test]
fn new_incarnation_clears_the_denial_and_restart_needs_a_new_baseline() {
    let at = Instant::now();
    let (mut schedule, walk) = start(at, complete(600));
    assert!(schedule.check_answered(walk, CheckReply::Denied, at));
    let old = read(&mut schedule, at);
    assert!(schedule.watch_resync(SECOND));
    assert_eq!(
        schedule
            .generation()
            .map(|one| (one.epoch, one.incarnation.as_str())),
        Some((1, SECOND))
    );
    assert_eq!(
        schedule.inventory_answered(old, Some(complete(700)), at),
        ReadDisposition::Discarded
    );
    assert_eq!(schedule.poll(at, INVENTORY_BUSY), None);
    let first = read(&mut schedule, at);
    assert_ne!(first, old);
    assert_eq!(
        schedule.inventory_answered(first, Some(Status::NotReported), at),
        CURRENT
    );
    assert_eq!(schedule.poll(at, FREE), None);
    schedule.request(at);
    check(&mut schedule, at);
}

#[test]
fn reconnect_and_stop_retire_old_tickets_projections_and_deadlines() {
    let at = Instant::now();
    let (mut schedule, walk) = start(at, complete(600));
    assert!(!schedule.watch_resync(FIRST));
    let pending = read(&mut schedule, at);
    assert!(schedule.set_epoch(Some(2)));
    assert_eq!(schedule.generation(), None);
    assert_eq!(schedule.wake_at(at), None);
    assert!(!schedule.choices_current());
    assert_eq!(schedule.section(), Section::Unavailable);
    assert!(!schedule.check_answered(walk, receipt("started"), at));
    assert_eq!(
        schedule.inventory_answered(pending, Some(complete(700)), at),
        ReadDisposition::Discarded
    );
    assert_eq!(schedule.poll(at, FREE), None);
    assert!(schedule.watch_resync(FIRST));
    let baseline = read(&mut schedule, at);
    assert_eq!(
        schedule.inventory_answered(baseline, Some(Status::NotReported), at),
        CURRENT
    );
    assert_eq!(schedule.poll(at, FREE), None);
    schedule.request(at);
    let next = check(&mut schedule, at);
    assert_ne!(next, walk);
    assert!(schedule.set_epoch(None));
    assert!(!schedule.check_answered(next, receipt("started"), at));
    schedule.request(at);
    schedule.invalidate_inventory();
    assert!(!schedule.watch_resync(FIRST));
    assert_eq!(schedule.wake_at(at), None);
    assert_eq!(schedule.poll(at + TEN_MINUTES, FREE), None);
}

#[test]
fn failed_or_malformed_manual_check_withdraws_known_until_another_walk_verifies() {
    let at = Instant::now();
    for failure in [CheckReply::Failed, CheckReply::Malformed] {
        let (mut schedule, first) = start(at, Status::NotReported);
        assert!(schedule.check_answered(first, receipt("started"), at));
        let verified = read(&mut schedule, at);
        assert_eq!(
            schedule.inventory_answered(verified, Some(complete(700)), at),
            CURRENT
        );
        assert_eq!(schedule.section(), Section::Current { checked_at_ms: 700 });
        schedule.request(at + MS);
        let manual = check(&mut schedule, at + MS);
        let failed = at + 2 * MS;
        assert!(schedule.check_answered(manual, failure, failed));
        let refreshed = read(&mut schedule, failed);
        assert_eq!(
            schedule.inventory_answered(refreshed, Some(complete(700)), failed),
            CURRENT
        );
        assert_eq!(schedule.section(), Section::Unavailable);
        let next = failed + TEN_MINUTES;
        assert_eq!(schedule.wake_at(failed), None);
        assert_eq!(schedule.poll(next - MS, FREE), None);
        assert_eq!(schedule.poll(next, FREE), None);
        schedule.request(next);
        let walk = check(&mut schedule, next);
        assert!(schedule.check_answered(walk, receipt("recent"), next));
        let verified = read(&mut schedule, next);
        assert_eq!(
            schedule.inventory_answered(verified, Some(complete(700)), next),
            CURRENT
        );
        assert_eq!(schedule.section(), Section::Current { checked_at_ms: 700 });
    }
}

#[test]
fn failed_verification_retries_only_the_inventory_until_a_new_press() {
    let at = Instant::now();
    let (mut schedule, walk) = start(at, complete(600));
    assert!(schedule.check_answered(walk, receipt("running"), at + MS));
    let verification = read(&mut schedule, at + MS);
    let failed = at + 2 * MS;
    assert_eq!(
        schedule.inventory_answered(verification, None, failed),
        ReadDisposition::Failed
    );
    assert_eq!(schedule.section(), Section::Unavailable);
    assert!(!schedule.choices_current());
    assert_eq!(schedule.wake_at(failed), Some(failed + TEN_MINUTES));
    assert_eq!(schedule.poll(failed + TEN_MINUTES - MS, FREE), None);
    let baseline = read(&mut schedule, failed + TEN_MINUTES);
    assert_eq!(
        schedule.inventory_answered(baseline, Some(complete(700)), failed + TEN_MINUTES),
        CURRENT
    );
    assert_eq!(schedule.poll(failed + TEN_MINUTES, FREE), None);
    schedule.request(failed + TEN_MINUTES);
    check(&mut schedule, failed + TEN_MINUTES);
}

#[test]
fn a_manual_request_after_ten_minutes_sends_only_one_check() {
    let at = Instant::now();
    let (mut schedule, first) = start(at, complete(700));
    assert!(schedule.check_answered(first, receipt("recent"), at + MS));
    let verified = at + 2 * MS;
    let inventory = read(&mut schedule, verified);
    assert_eq!(
        schedule.inventory_answered(inventory, Some(complete(700)), verified),
        CURRENT
    );

    let due = verified + TEN_MINUTES;
    assert_eq!(schedule.poll(due - MS, FREE), None);
    schedule.request(due);
    let walk = check(&mut schedule, due);
    assert_eq!(schedule.poll(due, FREE), None);
    assert_eq!(schedule.wake_at(due), Some(due + TEN_MINUTES));

    let reply = due + MS;
    assert!(schedule.check_answered(walk, receipt("started"), reply));
    let verification = read(&mut schedule, reply);
    let completed = reply + MS;
    assert_eq!(
        schedule.inventory_answered(verification, Some(complete(701)), completed),
        CURRENT
    );
    assert_eq!(schedule.poll(completed, FREE), None);
    assert_eq!(schedule.wake_at(completed), None);
    assert_eq!(schedule.poll(completed + TEN_MINUTES - MS, FREE), None);
    assert_eq!(schedule.poll(completed + TEN_MINUTES, FREE), None);
}
