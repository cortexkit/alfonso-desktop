use super::report_ticket_tests::{scoped_case, scoped_case_reply};
use super::*;
use alfonso_core::analytics::Shortcut;
use chrono::{NaiveDate, Utc};
use ledger::computers::Computers;
use ledger::report::{Grouping, ScopedReport};
use serde_json::{Value, json};

const EPOCH: u64 = 12;
const ZONE: &str = "UTC";
const LOCAL: &str = "this-is-the-local-reply";
const FLEET: &str = "shared-vault-different-start-times";
const PARTIAL: &str = "peer-offline";
const EARLIEST: i64 = -86_400_000;

fn at() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(1970, 1, 4, 12, 0, 0).unwrap()
}

fn first_day() -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(1969, 12, 31)
}

fn with_member(name: &str, scope: Computers, member: Value) -> ScopedReport {
    let mut reply = scoped_case_reply(name);
    // The member is not in the recording; add it to the live reply shape.
    reply["result"]["first_recorded_ms"] = member;
    ledger::report::report_scoped(&serde_json::to_vec(&reply).unwrap(), scope).unwrap()
}

fn pick(held: &mut Shown<Analytics>, clock: Instant, epoch: u64) -> Reads {
    held.request_first_recorded();
    Demand {
        picker_open: true,
        ..Demand::shown()
    }
    .poll_on(held, at(), ZONE, clock, epoch)
    .0
}

fn explore(scope: Computers) -> Shown<Analytics> {
    let mut held = Shown::<Analytics>::default();
    held.apply_shortcut(Shortcut::Tab(Tab::Explore));
    held.set_computers(scope);
    held
}

fn start(held: &mut Shown<Analytics>, clock: Instant, epoch: u64) -> spend::ReportAsk {
    Demand::shown()
        .poll_on(held, at(), ZONE, clock, epoch)
        .0
        .reports
        .pop()
        .unwrap()
}

#[test]
fn a_filtered_report_supplies_the_picker_floor_without_an_undated_read() {
    let clock = Instant::now();
    let mut held = explore(Computers::This);
    assert!(held.drill(Grouping::Project, &spend::Key::Named("one project".into())));
    let ask = start(&mut held, clock, EPOCH);
    assert!(!ask.key.filters.is_empty() && !ask.key.groups.is_empty());
    let result = with_member(LOCAL, Computers::This, json!(EARLIEST));
    assert_ne!(result.report().rows[0].bucket_start_ms, EARLIEST);
    take_report(&mut held, &ask, Ok(result), EPOCH, at(), ZONE);

    assert_eq!(
        held.first_recorded_day(&Utc),
        first_day(),
        "the member describes the ledger, not the filtered rows"
    );
    assert!(pick(&mut held, clock, EPOCH).first_recorded.is_none());

    held.set_computers(Computers::All);
    assert_eq!(held.first_recorded_day(&Utc), None);
    assert!(pick(&mut held, clock, EPOCH).first_recorded.is_some());
    held.set_computers(Computers::This);
    assert_eq!(held.first_recorded_day(&Utc), first_day());
    assert!(pick(&mut held, clock, EPOCH).first_recorded.is_none());
}

#[test]
fn without_a_readable_member_the_picker_still_asks_and_prefers_the_undated_member() {
    let clock = Instant::now();
    for report in [
        scoped_case(LOCAL, Computers::This),
        with_member(LOCAL, Computers::This, Value::Null),
        with_member(LOCAL, Computers::This, json!("-86400000")),
        with_member(LOCAL, Computers::This, json!(123.5)),
        with_member(LOCAL, Computers::This, json!(i64::MAX)),
    ] {
        assert_eq!(report.report().first_recorded_ms, None);
        let mut held = explore(Computers::This);
        let ask = start(&mut held, clock, EPOCH);
        take_report(&mut held, &ask, Ok(report), EPOCH, at(), ZONE);
        assert!(held.reports.get(&ask.key).unwrap().is_ok());
        assert_eq!(held.first_recorded_day(&Utc), None);
        let undated = pick(&mut held, clock, EPOCH)
            .first_recorded
            .expect("old Trackers still need the undated read");
        assert!(undated.request.params().get("range").is_none());
        take_first_recorded(
            &mut held,
            &undated,
            Ok(with_member(LOCAL, Computers::This, json!(EARLIEST))),
            EPOCH,
            ZONE,
        );
        assert_eq!(held.first_recorded_day(&Utc), first_day());
        assert!(pick(&mut held, clock, EPOCH).first_recorded.is_none());
    }
}

#[test]
fn partial_dated_coverage_holds_the_picker_only_until_complete_coverage() {
    let clock = Instant::now();
    let mut held = explore(Computers::All);
    let first = start(&mut held, clock, EPOCH);
    let partial = with_member(PARTIAL, Computers::All, json!(EARLIEST));
    assert!(partial.coverage().unwrap().partial());
    take_report(&mut held, &first, Ok(partial.clone()), EPOCH, at(), ZONE);
    assert_eq!(held.first_recorded_day(&Utc), None);
    assert!(
        pick(&mut held, clock, EPOCH).first_recorded.is_none(),
        "an undated read cannot fill in a missing peer"
    );

    let retry = clock + analytics::REREAD;
    let next = start(&mut held, retry, EPOCH);
    take_report(
        &mut held,
        &next,
        Ok(scoped_case(FLEET, Computers::All)),
        EPOCH,
        at(),
        ZONE,
    );
    let undated = pick(&mut held, retry, EPOCH)
        .first_recorded
        .expect("complete coverage allows a legacy lookup");
    take_first_recorded(
        &mut held,
        &undated,
        Ok(with_member(FLEET, Computers::All, json!(EARLIEST))),
        EPOCH,
        ZONE,
    );

    let later = retry + analytics::REREAD;
    let third = start(&mut held, later, EPOCH);
    take_report(&mut held, &third, Ok(partial), EPOCH, at(), ZONE);
    assert_eq!(
        held.first_recorded_day(&Utc),
        first_day(),
        "partial coverage cannot undo a day learned from a complete report"
    );
    assert!(pick(&mut held, later, EPOCH).first_recorded.is_none());
}

#[test]
fn a_dated_member_does_not_cross_a_reattachment() {
    let clock = Instant::now();
    let mut held = explore(Computers::This);
    let old = start(&mut held, clock, EPOCH);
    let result = with_member(LOCAL, Computers::This, json!(EARLIEST));
    take_report(&mut held, &old, Ok(result.clone()), EPOCH + 1, at(), ZONE);
    assert_eq!(
        held.first_recorded_day(&Utc),
        None,
        "a late report must not seed the picker"
    );
    let reads = pick(&mut held, clock, EPOCH + 1);
    assert!(reads.first_recorded.is_some());
    take_report(
        &mut held,
        &reads.reports[0],
        Ok(result),
        EPOCH + 1,
        at(),
        ZONE,
    );
    assert_eq!(held.first_recorded_day(&Utc), first_day());
    assert!(pick(&mut held, clock, EPOCH + 1).first_recorded.is_none());

    let reattached = pick(&mut held, clock, EPOCH + 2);
    assert!(reattached.first_recorded_cleared);
    assert!(reattached.first_recorded.is_some());
    assert_eq!(held.first_recorded_day(&Utc), None);
}

#[test]
fn late_dated_members_from_another_zone_or_scope_do_not_seed_the_picker() {
    let clock = Instant::now();
    let local = || with_member(LOCAL, Computers::This, json!(EARLIEST));
    let mut held = explore(Computers::This);
    let old = start(&mut held, clock, EPOCH);
    take_report(&mut held, &old, Ok(local()), EPOCH, at(), "Europe/Paris");
    assert_eq!(held.first_recorded_day(&Utc), None);
    let new = start(&mut held, clock, EPOCH);
    held.set_computers(Computers::All);
    take_report(&mut held, &new, Ok(local()), EPOCH, at(), ZONE);
    assert_eq!(held.first_recorded_day(&Utc), None);
    assert!(pick(&mut held, clock, EPOCH).first_recorded.is_some());
}
