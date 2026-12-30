use super::report_ticket_tests::{refusal, scoped_case};
use super::*;
use alfonso_core::analytics::{Shortcut, Span, spend::Key};
use chrono::{TimeDelta, Utc};
use ledger::computers::Computers;
use ledger::report::Grouping;
use ledger::report::Grouping::{Model, Provider, Workload};

const EPOCH: u64 = 12;
const ZONE: &str = "UTC";

fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 11, 20, 12, 0, 0).unwrap()
}

fn explore() -> Shown<Analytics> {
    let mut held = Shown::<Analytics>::default();
    held.set_computers(Computers::All);
    held.set_span(Span::ThisMonth);
    held.apply_shortcut(Shortcut::Tab(Tab::Explore));
    held.set_dimension(false, Workload);
    held
}

fn plan(held: &mut Shown<Analytics>, clock: Instant) -> Vec<spend::ReportAsk> {
    Demand::shown()
        .poll_on(held, noon(), ZONE, clock, EPOCH)
        .0
        .reports
}

fn answer(held: &mut Shown<Analytics>, ask: &spend::ReportAsk, clock: Instant) {
    take_report_received(
        held,
        ask,
        Ok(scoped_case("peer-offline", Computers::All)),
        EPOCH,
        (noon(), clock),
        ZONE,
    );
}

#[test]
fn analytics_explore_return_keeps_the_answer_while_due_refresh_runs() {
    let mut held = explore();
    let clock = Instant::now();
    let first = plan(&mut held, clock).pop().unwrap();
    answer(&mut held, &first, clock);
    let report = held.reports.get(&first.key).unwrap().clone();
    let coverage = held.reports.coverage(&first.key).unwrap().clone();

    held.set_dimension(true, Provider);
    let other = plan(&mut held, clock).pop().unwrap();
    answer(&mut held, &other, clock);
    held.set_dimension(true, Model);
    assert_eq!(held.reports.get(&held.wanted()[0]), Some(&report));
    assert_eq!(held.reports.coverage(&held.wanted()[0]), Some(&coverage));
    assert!(
        plan(
            &mut held,
            clock + analytics::REREAD - Duration::from_secs(1)
        )
        .is_empty()
    );

    let due = plan(&mut held, clock + analytics::REREAD);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].key, first.key);
    assert_eq!(held.reports.get(&first.key), Some(&report));
    assert_eq!(held.reports.coverage(&first.key), Some(&coverage));
}

#[test]
fn analytics_thirteenth_answer_evicts_the_least_recently_viewed_one() {
    let mut held = explore();
    let clock = Instant::now();
    let mut keys = Vec::new();
    let dimensions = spend::SPLITS.into_iter().filter(|&group| group != Workload);
    for group in dimensions {
        held.set_dimension(true, group);
        let ask = plan(&mut held, clock).pop().unwrap();
        answer(&mut held, &ask, clock);
        keys.push(ask.key);
    }
    assert_eq!(keys.len(), 12);
    held.set_dimension(true, Model);
    assert!(plan(&mut held, clock).is_empty());
    held.set_dimension(true, Grouping::Producer);
    let ask = plan(&mut held, clock).pop().unwrap();
    answer(&mut held, &ask, clock);
    assert!(held.reports.get(&ask.key).is_some());
    assert!(held.reports.get(&keys[0]).is_some());
    assert!(held.reports.get(&keys[1]).is_none());
    assert!(keys[2..].iter().all(|key| held.reports.get(key).is_some()));
}

#[test]
fn analytics_at_most_two_reads_wait_outside_the_view() {
    let mut held = explore();
    let clock = Instant::now();
    let asks = [Model, Provider, Grouping::Alfonso, Grouping::Plan].map(|group| {
        held.set_dimension(true, group);
        plan(&mut held, clock).pop().unwrap()
    });
    let stamp = Shown::version(&held);
    for ask in &asks[..3] {
        answer(&mut held, ask, clock);
    }
    assert_eq!(Shown::version(&held), stamp);
    assert!(held.reports.get(&asks[0].key).is_none());
    assert!(held.reports.get(&asks[1].key).is_some());
    assert!(held.reports.get(&asks[2].key).is_some());
    assert!(
        plan(&mut held, clock).is_empty(),
        "the shown read is still in flight"
    );
    held.set_dimension(true, Provider);
    assert_eq!(held.wanted(), [asks[1].key.clone()]);
    assert!(plan(&mut held, clock).is_empty());
}

#[test]
fn analytics_an_off_view_answer_checks_day_zone_and_connection() {
    let clock = Instant::now();
    for (at, zone, epoch) in [
        (noon() + TimeDelta::days(1), ZONE, EPOCH),
        (noon(), "Europe/Paris", EPOCH),
        (noon(), ZONE, EPOCH + 1),
    ] {
        let mut held = explore();
        let ask = plan(&mut held, clock).pop().unwrap();
        held.set_dimension(true, Provider);
        let stamp = Shown::version(&held);
        take_report_received(
            &mut held,
            &ask,
            Ok(scoped_case("peer-offline", Computers::All)),
            epoch,
            (at, clock),
            zone,
        );
        assert!(held.reports.get(&ask.key).is_none());
        assert_eq!(Shown::version(&held), stamp);
    }
}

#[test]
fn analytics_filter_changes_use_exact_values_and_back_reuses_the_unfiltered_read() {
    let mut held = explore();
    let clock = Instant::now();
    let all = plan(&mut held, clock).pop().unwrap();
    answer(&mut held, &all, clock);
    let one = Key::Named("first-filter".into());
    let two = Key::Named("different-filter".into());

    assert!(held.drill(Grouping::Account, &one));
    assert!(held.reports.get(&held.wanted()[0]).is_none());
    let filtered = plan(&mut held, clock).pop().unwrap();
    assert_eq!(
        filtered.key.filters,
        [(Grouping::Account, Some("first-filter".into()))]
    );
    assert!(held.back());
    answer(&mut held, &filtered, clock);
    assert_eq!(held.wanted(), [all.key]);
    assert!(plan(&mut held, clock).is_empty());

    assert!(held.drill(Grouping::Account, &two));
    assert!(held.reports.get(&held.wanted()[0]).is_none());
    assert_eq!(plan(&mut held, clock).len(), 1);
    assert!(held.back());
    assert!(held.drill(Grouping::Account, &one));
    assert!(held.reports.get(&held.wanted()[0]).is_some());
    assert!(plan(&mut held, clock).is_empty());
}

#[test]
fn analytics_tracker_restart_refreshes_overview_and_revisits_two_held_tables() {
    let mut held = explore();
    let clock = Instant::now();
    let explore = [Model, Provider].map(|group| {
        held.set_dimension(true, group);
        let ask = plan(&mut held, clock).pop().unwrap();
        answer(&mut held, &ask, clock);
        ask.key
    });
    held.apply_shortcut(Shortcut::Tab(Tab::Overview));
    held.apply_shortcut(Shortcut::Compare);
    let overview = plan(&mut held, clock);
    assert!(overview.len() > 2);
    for ask in &overview {
        answer(&mut held, ask, clock);
    }
    assert!(plan(&mut held, clock).is_empty());

    Shown::quiet(&mut held).reports.tracker_restarted();
    let refresh = plan(&mut held, clock);
    assert_eq!(refresh.len(), overview.len());
    for ask in &refresh {
        assert!(held.reports.coverage(&ask.key).unwrap().partial());
        answer(&mut held, ask, clock);
    }
    assert!(plan(&mut held, clock).is_empty());
    held.apply_shortcut(Shortcut::Tab(Tab::Explore));
    for key in explore {
        held.set_dimension(true, key.groups[0]);
        assert_eq!(held.wanted(), std::slice::from_ref(&key));
        assert!(held.reports.coverage(&key).unwrap().partial());
        let refresh = plan(&mut held, clock);
        assert_eq!(refresh.len(), 1);
        assert_eq!(refresh[0].key, key);
        answer(&mut held, &refresh[0], clock);
        assert!(plan(&mut held, clock).is_empty());
    }
}

#[test]
fn analytics_restart_with_shared_credit_change_also_retires_off_view_local_requests() {
    use alfonso_core::wire::health::ModuleNames;
    use serde_json::json;

    let names = |spawn: u64, shared: bool| {
        ModuleNames::from_catalog(&serde_json::from_value(json!({
            "generation":spawn, "modules":[{
                "module_id":Op::SpendReport.module(), "spawn":spawn, "incarnation":"daemon",
                "nonce_verified":true, "state":"running", "ready":true, "roles":[], "control_ops":[],
                "capabilities":{"provides":if shared { vec!["shared-credit-history/v1"] } else { vec![] },
                    "requires":[], "must_never_reach":[]}
            }]
        })).unwrap())
    };
    let clock = Instant::now();
    let mut data = Data::new(wire::Link::Connecting);
    data.analytics = explore();
    data.analytics.set_computers(Computers::This);
    data.restored_catalog(EPOCH, names(1, false), false);
    let local = plan(&mut data.analytics, clock).pop().unwrap();
    let reply = scoped_case("this-is-the-local-reply", Computers::This);
    take_report_received(
        &mut data.analytics,
        &local,
        Ok(reply.clone()),
        EPOCH,
        (noon(), clock),
        ZONE,
    );
    let due = clock + analytics::REREAD;
    let old = plan(&mut data.analytics, due).pop().unwrap();
    data.analytics.set_computers(Computers::All);
    let fleet = plan(&mut data.analytics, due).pop().unwrap();

    data.restored_catalog(EPOCH, names(2, true), false);
    take_report_received(
        &mut data.analytics,
        &old,
        Err(refusal("reply_too_large")),
        EPOCH,
        (noon(), due),
        ZONE,
    );
    assert!(data.analytics.reports.latest_error(&old.key).is_none());
    let new_fleet = plan(&mut data.analytics, due).pop().unwrap();
    assert_eq!(new_fleet.key, fleet.key);
    assert_eq!(new_fleet.request.params()["credit_history"], "shared");

    data.analytics.set_computers(Computers::This);
    assert_eq!(
        data.analytics
            .reports
            .get(&local.key)
            .unwrap()
            .as_ref()
            .ok(),
        Some(reply.report())
    );
    assert_eq!(plan(&mut data.analytics, due).pop().unwrap().key, local.key);
}

#[test]
fn analytics_only_applied_slow_reports_log_the_requested_shape() {
    for (millis, expected) in [(1_999, false), (2_000, false), (8_400, true)] {
        let mut held = explore();
        held.drill(Grouping::Account, &Key::Named("must not be logged".into()));
        let clock = Instant::now();
        let ask = plan(&mut held, clock).pop().unwrap();
        held.set_dimension(true, Provider);
        let lines = alfonso_core::log::capture(|| {
            let received = clock + Duration::from_millis(millis);
            answer(&mut held, &ask, received);
            answer(&mut held, &ask, received);
        });
        assert_eq!(lines.len(), usize::from(expected), "{lines:?}");
        if expected {
            assert!(lines[0].ends_with("analytics: a report took 8.4 s (explore, model × workload, this month, all computers)\n"));
        }
    }
}
