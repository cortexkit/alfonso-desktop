//! Reads the Analytics tab that is in sight and applies its answers.

use std::time::{Duration, Instant};

use alfonso_core::analytics::{
    self, Analytics, FirstRecordedAsk, QuotaAsk, Reads, SpanAsk, Tab, spend,
};
use alfonso_core::clock::Zone;
use alfonso_core::model::Source;
use alfonso_core::wire::{self, Op, analytics as ledger, score_report};
use chrono::{DateTime, TimeZone};
use rune::Tx;
use subc_client_rs::SubcConsumer;

use super::{Data, Live};
use crate::state::Which;
use crate::{shown::Shown, state::App, views::Component};

/// Whether Analytics is visible in a live view.
#[derive(Clone, Copy, Default)]
pub(crate) struct Demand {
    visible: bool,
    score_date: Option<DateTime<Zone>>,
    picker_open: bool,
}

impl Demand {
    /// Whether Analytics is visible in any open window. Its tab and date
    /// are the person's own, shared by every window.
    pub(crate) fn in_sight(s: &App) -> Self {
        let mut visible = Self::default();
        for window in s.windows.ids() {
            let demand = Self::visible(s, window);
            if demand.picker_open {
                return demand;
            }
            if demand.visible {
                visible = demand;
            }
        }
        visible
    }

    pub(crate) fn visible(s: &App, which: impl Which) -> Self {
        if s.model.source != Source::Live {
            return Self::default();
        }
        let panes = s.panes_in_sight(which);
        let visible = panes
            .iter()
            .any(|(_, component)| *component == Component::Analytics);
        let picker_open = crate::panes::analytics::range::open_pane(s, which)
            .is_some_and(|pane| panes.contains(&(pane, Component::Analytics)));
        let score_date = (visible && s.data.analytics.tab == Tab::Scores)
            .then(|| crate::panes::analytics::at(s));
        Self {
            visible,
            score_date,
            picker_open,
        }
    }

    #[cfg(test)]
    fn shown() -> Self {
        Self {
            visible: true,
            ..Self::default()
        }
    }

    #[cfg(test)]
    fn begin<Tz: TimeZone>(
        self,
        held: &mut Analytics,
        at: DateTime<Tz>,
        zone: &str,
        clock: Instant,
    ) -> Reads {
        if let Some(at) = self.score_date {
            held.begin_reads(at, zone, clock)
        } else if self.visible {
            held.begin_reads(at, zone, clock)
        } else {
            held.hide_reads();
            Reads::default()
        }
    }

    fn poll_on<Tz: TimeZone>(
        self,
        held: &mut Shown<Analytics>,
        at: DateTime<Tz>,
        zone: &str,
        clock: Instant,
        epoch: u64,
    ) -> (Reads, Option<Duration>) {
        if !self.visible {
            Shown::quiet(held).hide_reads();
            return (Reads::default(), None);
        }
        let mut reads = Reads::default();
        Shown::apply(held, |held| {
            reads = if let Some(at) = self.score_date {
                held.begin_reads_with_picker(at, zone, clock, epoch, self.picker_open)
            } else {
                held.begin_reads_with_picker(at.clone(), zone, clock, epoch, self.picker_open)
            };
            // Publish a cleared answer to every window drawing it
            // before the replacement read has finished.
            reads.reports_cleared || reads.quota_cleared || reads.first_recorded_cleared
        });
        let wait = Shown::peek(held).read_wait_at(clock, at);
        (reads, wait)
    }
}

impl Live {
    pub(crate) fn read_analytics(&self, data: &mut Data, shown: Demand, tx: &mut Tx) {
        if !shown.visible {
            Shown::quiet(&mut data.analytics).hide_reads();
            return;
        }
        let Some(consumer) = self.consumer.get() else {
            return;
        };
        let clock = Instant::now();
        let at = analytics::now();
        let epoch = consumer.current_epoch();
        let zone = spend::zone();
        let (mut reads, wait) = shown.poll_on(&mut data.analytics, at, &zone, clock, epoch);
        let reading = data.analytics.waiting() == analytics::Waiting::Reading;
        Shown::apply(&mut data.analytics, |held| {
            if let Some(date) = shown.score_date {
                held.advance_display(date, clock)
            } else {
                held.advance_display(at, clock)
            }
        });
        let held = Shown::peek(&data.analytics);
        if reading && held.waiting() == analytics::Waiting::Ready {
            let today = at.date_naive();
            tx.announce(
                format!("Showing {}", held.span.button_words(today)),
                rune::LiveRegion::Polite,
            );
        }
        let display_wake = held.display_wake(clock);
        let (prefetch, prefetch_wake) =
            Shown::quiet(&mut data.analytics).read_neighbour(at, &zone, clock, epoch);
        reads.reports.extend(prefetch);
        let wait = wait
            .into_iter()
            .chain(display_wake)
            .chain(prefetch_wake)
            .min();
        for ask in reads.reports {
            let (out, consumer) = (self.out.clone(), consumer.clone());
            self.runtime.spawn(async move {
                let result = ledger::report::read_scoped(&consumer, &ask.request).await;
                out.change_at(move |data, received| {
                    if let Some(at) = Zone::Local.at(received) {
                        take_report_received(
                            &mut data.analytics,
                            &ask,
                            result,
                            consumer.current_epoch(),
                            (at, Instant::now()),
                            &spend::zone(),
                        );
                    }
                });
            });
        }
        if let Some(ask) = reads.quota_scoped {
            let (out, consumer) = (self.out.clone(), consumer.clone());
            self.runtime.spawn(async move {
                let result = ledger::read_scoped(
                    &consumer,
                    ask.bounds.from_ms,
                    ask.bounds.to_ms,
                    ask.bounds.grain,
                    None,
                    ask.computers,
                )
                .await;
                out.change_at(move |data, received| {
                    if let Some(at) = Zone::Local.at(received) {
                        take_quota(
                            &mut data.analytics,
                            ask,
                            result,
                            consumer.current_epoch(),
                            at,
                            &spend::zone(),
                        );
                    }
                });
            });
        }
        if let Some(ask) = reads.plans {
            let (out, consumer) = (self.out.clone(), consumer.clone());
            self.runtime.spawn(async move {
                let result = ledger::multiplier::read_table(&consumer, plan_request(ask)).await;
                out.change(move |data| {
                    if consumer.current_epoch() == epoch {
                        data.analytics.apply_plan_response(ask, result);
                    }
                });
            });
        }
        if let Some(ask) = reads.scores {
            let (out, consumer) = (self.out.clone(), consumer.clone());
            self.runtime.spawn(async move {
                let result = score_report::read(&consumer, ask.request).await;
                out.change(move |data| {
                    if consumer.current_epoch() == epoch {
                        Shown::apply(&mut data.analytics, |held| held.scores.apply(ask, result));
                    }
                });
            });
        }
        if let Some(ask) = reads.first_recorded {
            let (out, consumer) = (self.out.clone(), consumer.clone());
            self.runtime.spawn(async move {
                let result = read(
                    &consumer,
                    Op::SpendFirstRecorded,
                    ask.request.params(),
                    |bytes| ask.request.decode(bytes),
                )
                .await;
                out.change(move |data| {
                    take_first_recorded(
                        &mut data.analytics,
                        &ask,
                        result,
                        consumer.current_epoch(),
                        &spend::zone(),
                    );
                });
            });
        }
        // Poll at the next read deadline or local midnight, whichever is first.
        if let Some(wait) = wait {
            tx.wake_after(wait);
        }
    }
}

fn take_first_recorded(
    held: &mut Shown<Analytics>,
    ask: &FirstRecordedAsk,
    result: Result<ledger::first_recorded::Date, ledger::Failure>,
    epoch: u64,
    zone: &str,
) {
    Shown::apply(held, |held| {
        held.apply_first_recorded_on(ask, result, epoch, zone)
    });
}

fn take_quota<Tz: TimeZone>(
    held: &mut Shown<Analytics>,
    ask: QuotaAsk,
    result: Result<ledger::ScopedHistory, ledger::Failure>,
    epoch: u64,
    at: DateTime<Tz>,
    zone: &str,
) {
    Shown::apply(held, |held| {
        held.apply_quota_at(ask, result, epoch, at, zone)
    });
}

fn plan_request(ask: SpanAsk) -> ledger::multiplier::Request {
    ledger::multiplier::Request::new(ask.from_ms, ask.to_ms)
}

#[cfg(test)]
fn take_report<Tz: TimeZone>(
    held: &mut Shown<Analytics>,
    ask: &spend::ReportAsk,
    result: Result<ledger::report::ScopedReport, ledger::Failure>,
    epoch: u64,
    at: DateTime<Tz>,
    zone: &str,
) {
    take_report_received(held, ask, result, epoch, (at, Instant::now()), zone);
}

fn take_report_received<Tz: TimeZone>(
    held: &mut Shown<Analytics>,
    ask: &spend::ReportAsk,
    result: Result<ledger::report::ScopedReport, ledger::Failure>,
    epoch: u64,
    (at, clock): (DateTime<Tz>, Instant),
    zone: &str,
) {
    Shown::apply(held, |held| {
        held.apply_report_received(ask, result, epoch, at, zone, clock)
    });
}

/// Reads one Analytics reply. A failed call keeps the code Astrocyte refused
/// it with, so the pane can tell a reply that was too large, which the same
/// request will never get, from a read that may succeed the next time.
async fn read<T>(
    consumer: &SubcConsumer,
    op: Op,
    params: serde_json::Value,
    decode: impl FnOnce(&[u8]) -> Result<T, ledger::Failure>,
) -> Result<T, ledger::Failure> {
    let (target, identity, body) = wire::request(op, &params);
    let bytes = wire::call(consumer, target, identity, body, wire::full_read_options())
        .await
        .map_err(|error| analytics::call_failure(&error))?;
    decode(&bytes)
}

#[cfg(test)]
tests_in! { source: mod scores_tests; }
#[cfg(test)]
tests_in! { source: mod tests; }

#[cfg(test)]
tests_in! { source: mod long_reports; }

#[cfg(test)]
tests_in! { source: mod retained_reports; }

#[cfg(test)]
tests_in! { source: mod picker_report_floors; }

#[cfg(test)]
mod quota_ticket_tests {
    use super::*;
    use alfonso_core::analytics::{REREAD, RETRY_AFTER, Span};
    use chrono::{TimeDelta, Utc};
    use ledger::computers::Computers;
    use serde_json::{Value, json};
    use subc_protocol::RouteTarget;

    const ZONE: &str = "UTC";
    const EPOCH: u64 = 12;
    const SCOPES: [Computers; 2] = [Computers::This, Computers::All];

    fn at() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(1970, 1, 1, 1, 0, 0).unwrap()
    }

    fn held(computers: Computers, span: Span) -> Shown<Analytics> {
        let mut held = Shown::new(Analytics::default());
        held.tab = Tab::Plans;
        held.set_span(span);
        held.set_computers(computers);
        held
    }

    fn plan(held: &mut Shown<Analytics>, at: DateTime<Utc>, clock: Instant, epoch: u64) -> Reads {
        Demand::shown().poll_on(held, at, ZONE, clock, epoch).0
    }

    fn recorded_exchange() -> Value {
        let fixture: Value =
            serde_json::from_str(include_str!("../../fixtures/analytics-fleet-v1/cases.json"))
                .unwrap();
        fixture["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == "quota-freshest-computer-per-series")
            .unwrap()["exchanges"][0]
            .clone()
    }

    fn decode(body: &Value, scope: Computers) -> Result<ledger::ScopedHistory, ledger::Failure> {
        ledger::history_scoped(&serde_json::to_vec(body).unwrap(), scope)
    }

    fn served(scope: Computers) -> ledger::ScopedHistory {
        match scope {
            Computers::All => decode(&recorded_exchange()["reply"], scope).unwrap(),
            Computers::This => ledger::history_scoped(
                include_bytes!("../../fixtures/analytics-quota-history-v2/history-hour.json"),
                scope,
            )
            .unwrap(),
        }
    }

    fn refusal(code: &str) -> ledger::Failure {
        let detail = (code == "reply_too_large")
            .then(|| json!({"reply_bytes": 2000, "limit_bytes": 1000, "rows": 42}));
        ledger::Failure::Refused {
            code: code.into(),
            message: "Quota refused".into(),
            detail,
        }
    }

    fn history(held: &Analytics) -> Option<&ledger::ScopedHistory> {
        held.quota.result.as_ref()?.as_ref().ok()?.scoped_history()
    }

    #[test]
    fn quota_and_multiplier_route_to_the_same_reader_as_before_with_only_quota_scoped() {
        let clock = Instant::now();
        let exchange = recorded_exchange();
        for scope in SCOPES {
            let mut held = held(scope, Span::Today);
            let (hidden, wait) = Demand::default().poll_on(&mut held, at(), ZONE, clock, EPOCH);
            assert!(hidden.quota_scoped.is_none() && hidden.plans.is_none());
            assert_eq!(wait, None);

            let reads = plan(&mut held, at(), clock, EPOCH);
            assert!(reads.reports.is_empty() && reads.quota.is_none());
            let ask = reads.quota_scoped.unwrap();
            assert_eq!(ask.computers, scope);
            let followup = plan(&mut held, at(), clock, EPOCH);
            assert!(followup.quota_scoped.is_none() && followup.plans.is_none());

            let (target, _, body) = wire::request(
                Op::SpendQuotaHistory,
                &ledger::params_scoped(
                    ask.bounds.from_ms,
                    ask.bounds.to_ms,
                    ask.bounds.grain,
                    None,
                    ask.computers,
                ),
            );
            let mut expected = exchange["request"].clone();
            let params = expected["params"].as_object_mut().unwrap();
            params.remove("quota_providers");
            if scope == Computers::This {
                params.remove("computers");
            }
            let local_target = RouteTarget::ManagementSurface {
                module_id: "astrocyte".into(),
            };
            assert_eq!(target, local_target);
            assert_eq!(serde_json::from_slice::<Value>(&body).unwrap(), expected);

            let plans = reads.plans.unwrap();
            let (target, _, body) = wire::request(
                Op::SpendMultiplierReport,
                &plan_request(plans).table_params(),
            );
            assert_eq!(target, local_target);
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap()["params"],
                json!({"from_ms": 0, "to_ms": 3_600_000, "view": "table"})
            );

            take_quota(&mut held, ask, Ok(served(scope)), EPOCH, at(), ZONE);
            let answer = history(&held).unwrap();
            assert_eq!(answer.computers(), scope);
            if scope == Computers::This {
                assert!(answer.coverage().is_none());
                assert_eq!(answer.windows().len(), 3);
                assert_eq!(answer.windows()[0].computer, None);
                assert_eq!(
                    answer.windows()[0].window.buckets[0]
                        .used_percent_max
                        .to_bits(),
                    142.0_f64.to_bits()
                );
            } else {
                assert_eq!(answer.windows().len(), 2);
                assert_eq!(answer.earliest_sample_ms(), Some(10));
            }
        }
    }

    #[test]
    fn fleet_quota_preserves_the_owner_of_each_otherwise_identical_limit() {
        let mut held = held(Computers::All, Span::Today);
        let ask = plan(&mut held, at(), Instant::now(), EPOCH)
            .quota_scoped
            .unwrap();
        let mut reply = recorded_exchange()["reply"].clone();
        let windows = reply["result"]["windows"].as_array_mut().unwrap();
        let peer = windows[1]["computer"].clone();
        windows[1] = windows[0].clone();
        windows[1]["computer"] = peer;

        take_quota(
            &mut held,
            ask,
            decode(&reply, Computers::All),
            EPOCH,
            at(),
            ZONE,
        );
        let answer = history(&held).unwrap();
        let [first, second] = answer.windows() else {
            panic!("expected both computers' limits")
        };
        assert_eq!(first.window, second.window);
        let coverage = answer.coverage().unwrap();
        assert_eq!(
            first.computer.as_deref(),
            Some(coverage.entries()[0].computer.as_str())
        );
        assert_eq!(
            second.computer.as_deref(),
            Some(coverage.entries()[1].computer.as_str())
        );
        assert_ne!(first.computer, second.computer);
        let charts = analytics::quota_plots(
            &held,
            false,
            &Default::default(),
            &Default::default(),
            Zone::Utc,
        )
        .expect("the two computers supplied readings");
        assert_eq!(charts.plots.len(), 1);
        let lines = &charts.plots[0].lines;
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].account, "This computer · local-login");
        assert_eq!(lines[1].account, "Desktop · local-login");
        let note = analytics::quota_computers(&held, &Default::default()).unwrap();
        assert_eq!(note.words, "Includes This computer and Desktop.");
        assert!(!note.warning);
    }

    #[test]
    fn an_empty_quota_history_does_not_hide_an_offline_computer() {
        let mut held = held(Computers::All, Span::Today);
        let ask = plan(&mut held, at(), Instant::now(), EPOCH)
            .quota_scoped
            .unwrap();
        let mut reply = recorded_exchange()["reply"].clone();
        reply["result"]["windows"] = json!([]);
        reply["result"]["computers"][1] = json!({
            "computer":"b".repeat(32), "name":"Desktop", "included":false, "reason":"offline"
        });
        take_quota(
            &mut held,
            ask,
            decode(&reply, Computers::All),
            EPOCH,
            at(),
            ZONE,
        );
        let line = analytics::quota_computers(&held, &Default::default())
            .expect("missing computer must be named");
        assert_eq!(line.words, "Not included: Desktop is offline.");
        assert!(line.warning);
        assert!(matches!(
            analytics::quota_plots(
                &held,
                false,
                &Default::default(),
                &Default::default(),
                Zone::Utc
            ),
            Err(analytics::Notice::Empty(_))
        ));
        held.set_computers(Computers::This);
        assert!(analytics::quota_computers(&held, &Default::default()).is_none());
    }

    #[test]
    fn narrowing_the_live_multiplier_never_narrows_or_rescopes_quota() {
        let clock = Instant::now();
        let at = Utc.with_ymd_and_hms(2026, 11, 28, 11, 30, 0).unwrap();
        for (scope, other) in [
            (Computers::This, Computers::All),
            (Computers::All, Computers::This),
        ] {
            let mut held = held(scope, Span::Quarter);
            let first = plan(&mut held, at, clock, EPOCH);
            let full = first.quota_scoped.unwrap();
            let plan_ask = first.plans.unwrap();
            assert_eq!(
                plan_request(plan_ask).table_params(),
                json!({"from_ms": full.bounds.from_ms, "to_ms": full.bounds.to_ms, "view": "table"})
            );
            take_quota(&mut held, full, Ok(served(scope)), EPOCH, at, ZONE);
            held.apply_plan_response(plan_ask, Err(refusal("reply_too_large")));
            held.show_newest(at.date_naive());

            let due = clock + REREAD;
            let narrowed = plan(&mut held, at, due, EPOCH);
            let newest = narrowed.plans.unwrap();
            assert!(newest.newest);
            let start = Utc
                .with_ymd_and_hms(2026, 10, 30, 0, 0, 0)
                .unwrap()
                .timestamp_millis();
            assert_eq!(
                plan_request(newest).table_params(),
                json!({"from_ms": start, "to_ms": at.timestamp_millis(), "view": "table"})
            );
            assert_eq!(narrowed.quota_scoped.unwrap().bounds, full.bounds);
            let recorded = ledger::multiplier::full_table(include_bytes!(
                "../../fixtures/spend-multiplier-report-v3/pool-heads.json"
            ))
            .unwrap();
            held.apply_plan_response(newest, Ok(recorded));

            held.set_computers(other);
            let switched = plan(&mut held, at, due, EPOCH);
            assert!(
                switched.plans.is_none(),
                "quota scope change restarted the local multiplier"
            );
            let quota = switched.quota_scoped.unwrap();
            assert_eq!(quota.bounds, full.bounds);
            assert_eq!(quota.computers, other);
            held.show_whole();
            assert!(plan(&mut held, at, due, EPOCH).plans.is_none());
        }
    }

    #[test]
    fn late_quota_success_refusal_and_oversize_cannot_fill_another_span_or_change_demand() {
        let clock = Instant::now();
        for scope in SCOPES {
            for result in [
                Ok(served(scope)),
                Err(refusal("denied")),
                Err(refusal("reply_too_large")),
            ] {
                let mut held = held(scope, Span::Week);
                let original = plan(&mut held, at(), clock, EPOCH).quota_scoped.unwrap();
                take_quota(&mut held, original, Ok(served(scope)), EPOCH, at(), ZONE);
                let due = clock + REREAD;
                let old = plan(&mut held, at(), due, EPOCH).quota_scoped.unwrap();
                held.set_span(Span::Month);
                assert!(held.quota.result.is_none());
                let version = Shown::version(&held);
                take_quota(&mut held, old, result.clone(), EPOCH, at(), ZONE);
                assert_eq!(
                    Shown::version(&held),
                    version,
                    "old span published before replanning: {scope:?}"
                );
                assert!(held.quota.result.is_none() && held.quota_latest_error().is_none());
                assert_eq!(held.read_wait(due), Some(Duration::ZERO));

                let current = plan(&mut held, at(), due, EPOCH).quota_scoped.unwrap();
                assert_eq!(current.bounds.span, Span::Month);
                take_quota(&mut held, old, result, EPOCH, at(), ZONE);
                assert_eq!(Shown::version(&held), version);
                assert!(held.quota.result.is_none() && held.quota_latest_error().is_none());
                assert!(
                    plan(&mut held, at(), due, EPOCH).quota_scoped.is_none(),
                    "late reply cleared pending demand"
                );

                let error = refusal("denied");
                take_quota(&mut held, current, Err(error.clone()), EPOCH, at(), ZONE);
                assert!(matches!(held.quota.result, Some(Err(_))));
                assert_eq!(held.quota_latest_error(), Some(&error));
            }
        }
    }

    #[test]
    fn switching_away_and_back_retires_quota_even_before_polling_the_new_visit() {
        let clock = Instant::now();
        for (scope, other) in [
            (Computers::This, Computers::All),
            (Computers::All, Computers::This),
        ] {
            let mut held = held(scope, Span::Today);
            let first = plan(&mut held, at(), clock, EPOCH).quota_scoped.unwrap();
            take_quota(&mut held, first, Ok(served(scope)), EPOCH, at(), ZONE);
            let due = clock + REREAD;
            let old = plan(&mut held, at(), due, EPOCH).quota_scoped.unwrap();
            let prior = Shown::version(&held);
            Shown::apply(&mut held, |held| held.set_computers(other));
            Shown::apply(&mut held, |held| held.set_computers(scope));
            let cleared = Shown::version(&held);
            assert_ne!(cleared, prior);
            assert!(held.quota.result.is_none());
            take_quota(&mut held, old, Ok(served(scope)), EPOCH, at(), ZONE);
            assert_eq!(Shown::version(&held), cleared);
            let current = plan(&mut held, at(), due, EPOCH).quota_scoped.unwrap();
            let error = refusal("denied");
            take_quota(&mut held, current, Err(error.clone()), EPOCH, at(), ZONE);
            assert!(history(&held).is_none());
            assert_eq!(held.quota_latest_error(), Some(&error));
        }
    }

    #[test]
    fn quota_refresh_retains_coverage_and_retries_current_failures_from_dispatch() {
        let clock = Instant::now();
        for scope in SCOPES {
            let mut held = held(scope, Span::Today);
            let first = plan(&mut held, at(), clock, EPOCH).quota_scoped.unwrap();
            let good = if scope == Computers::All {
                let mut reply = recorded_exchange()["reply"].clone();
                reply["result"]["windows"].as_array_mut().unwrap().pop();
                let peer = &mut reply["result"]["computers"][1];
                *peer = json!({
                    "computer": peer["computer"], "name": peer["name"],
                    "included": false, "reason": "offline"
                });
                let partial = decode(&reply, scope).unwrap();
                assert!(partial.coverage().unwrap().partial());
                partial
            } else {
                served(scope)
            };
            take_quota(&mut held, first, Ok(good.clone()), EPOCH, at(), ZONE);
            assert_eq!(held.read_wait(clock), Some(REREAD));

            let rolling = at() + TimeDelta::minutes(5);
            let due = clock + REREAD;
            let tick = Duration::from_millis(1);
            assert!(
                plan(&mut held, rolling, due - tick, EPOCH)
                    .quota_scoped
                    .is_none()
            );
            let refresh = plan(&mut held, rolling, due, EPOCH).quota_scoped.unwrap();
            assert_eq!(refresh.bounds.from_ms, first.bounds.from_ms);
            assert!(refresh.bounds.to_ms > first.bounds.to_ms);
            let error = refusal("reply_too_large");
            take_quota(&mut held, refresh, Err(error.clone()), EPOCH, rolling, ZONE);
            assert_eq!(history(&held), Some(&good));
            assert_eq!(held.quota_latest_error(), Some(&error));
            assert_eq!(
                held.read_wait(due + Duration::from_secs(8)),
                Some(Duration::from_secs(22))
            );
            let retry = due + RETRY_AFTER;
            assert!(
                plan(&mut held, rolling, retry - tick, EPOCH)
                    .quota_scoped
                    .is_none()
            );
            let next = plan(&mut held, rolling, retry, EPOCH).quota_scoped.unwrap();
            assert_eq!(
                next.bounds.grain, refresh.bounds.grain,
                "quota has no fallback"
            );
            assert!(
                plan(&mut held, rolling, retry, EPOCH)
                    .quota_scoped
                    .is_none()
            );
            take_quota(&mut held, next, Ok(good), EPOCH, rolling, ZONE);
            assert!(held.quota_latest_error().is_none());
            assert!(held.quota.failed.is_none());
        }
    }

    #[test]
    fn an_unreadable_roster_is_not_the_local_empty_history() {
        let clock = Instant::now();
        let reply = json!({"result": {"windows": [], "computers": []}});
        let mut held = held(Computers::All, Span::Today);
        let ask = plan(&mut held, at(), clock, EPOCH).quota_scoped.unwrap();
        take_quota(
            &mut held,
            ask,
            decode(&reply, Computers::All),
            EPOCH,
            at(),
            ZONE,
        );
        assert!(history(&held).is_none());
        assert!(matches!(
            held.quota_latest_error(),
            Some(ledger::Failure::Unreadable(_))
        ));
        assert_eq!(held.read_wait(clock), Some(RETRY_AFTER));

        held.set_computers(Computers::This);
        let ask = plan(&mut held, at(), clock, EPOCH).quota_scoped.unwrap();
        let reply = json!({"result": {"windows": []}});
        take_quota(
            &mut held,
            ask,
            decode(&reply, Computers::This),
            EPOCH,
            at(),
            ZONE,
        );
        assert!(history(&held).unwrap().windows().is_empty());
        assert!(history(&held).unwrap().coverage().is_none());
        assert!(held.quota_latest_error().is_none());
        assert_eq!(held.read_wait(clock), Some(REREAD));
    }

    #[test]
    fn a_quota_reply_discarded_while_hidden_releases_only_its_own_read() {
        for computers in SCOPES {
            for result in [
                Ok(served(computers)),
                Err(refusal("denied")),
                Err(refusal("reply_too_large")),
            ] {
                let clock = Instant::now();
                let mut held = held(computers, Span::Today);
                let old = plan(&mut held, at(), clock, EPOCH).quota_scoped.unwrap();
                let version = Shown::version(&held);
                let wait = held.read_wait(clock);
                take_quota(&mut held, old, result.clone(), EPOCH, at(), "Europe/Paris");
                assert_eq!(Shown::version(&held), version);
                assert_eq!(held.read_wait(clock), wait);
                assert!(history(&held).is_none());
                assert!(held.quota_latest_error().is_none());
                take_quota(&mut held, old, result.clone(), EPOCH, at(), ZONE);
                assert_eq!(
                    Shown::version(&held),
                    version,
                    "the discarded issue already finished"
                );

                let reads = plan(&mut held, at(), clock, EPOCH);
                let next = reads
                    .quota_scoped
                    .expect("the quota read has no reply left");
                assert_eq!(next.bounds, old.bounds);
                assert!(reads.plans.is_none(), "the multiplier must stay in flight");
                take_quota(&mut held, old, result, EPOCH, at(), "Europe/Paris");
                assert_eq!(Shown::version(&held), version);
                assert!(plan(&mut held, at(), clock, EPOCH).quota_scoped.is_none());
                take_quota(&mut held, next, Ok(served(computers)), EPOCH, at(), ZONE);
                assert!(history(&held).is_some());
            }
        }
    }

    #[test]
    fn quota_rollover_wakes_at_local_midnight_and_rejects_the_queued_answer_first() {
        let clock = Instant::now();
        let midnight = Utc.with_ymd_and_hms(1970, 1, 2, 0, 0, 0).unwrap();
        let before = midnight - TimeDelta::seconds(1);
        for scope in SCOPES {
            let mut held = held(scope, Span::Today);
            let good = served(scope);
            let first = plan(&mut held, before - TimeDelta::minutes(5), clock, EPOCH)
                .quota_scoped
                .unwrap();
            take_quota(&mut held, first, Ok(good.clone()), EPOCH, before, ZONE);
            let due = clock + REREAD;
            let (reads, wait) = Demand::shown().poll_on(&mut held, before, ZONE, due, EPOCH);
            let old = reads.quota_scoped.unwrap();
            assert_eq!(wait, Some(Duration::from_secs(1)));

            let version = Shown::version(&held);
            take_quota(
                &mut held,
                old,
                Err(refusal("reply_too_large")),
                EPOCH,
                midnight,
                ZONE,
            );
            assert_eq!(
                Shown::version(&held),
                version,
                "pre-midnight quota refusal published after rollover"
            );
            assert_eq!(history(&held), Some(&good));
            assert!(held.quota_latest_error().is_none());

            let reads = plan(&mut held, midnight, due + Duration::from_secs(1), EPOCH);
            assert!(reads.quota_cleared);
            assert_ne!(
                Shown::version(&held),
                version,
                "the cleared quota must be published before its replacement"
            );
            assert!(held.quota.result.is_none());
            let next = reads.quota_scoped.unwrap();
            assert_eq!(next.bounds.from_ms, midnight.timestamp_millis());
        }
    }

    #[test]
    fn reattaching_retires_quota_before_poll_without_dropping_the_last_read() {
        let clock = Instant::now();
        for scope in SCOPES {
            let mut held = held(scope, Span::Today);
            let good = served(scope);
            let first = plan(&mut held, at(), clock, EPOCH).quota_scoped.unwrap();
            take_quota(&mut held, first, Ok(good.clone()), EPOCH, at(), ZONE);
            let due = clock + REREAD;
            let in_flight = plan(&mut held, at(), due, EPOCH).quota_scoped.unwrap();
            let version = Shown::version(&held);
            take_quota(
                &mut held,
                in_flight,
                Err(refusal("denied")),
                EPOCH + 1,
                at(),
                ZONE,
            );
            assert_eq!(
                Shown::version(&held),
                version,
                "previous epoch published a quota error"
            );
            assert_eq!(history(&held), Some(&good));
            assert!(held.quota_latest_error().is_none());

            let current = plan(&mut held, at(), due, EPOCH + 1).quota_scoped.unwrap();
            assert_ne!(current, in_flight);
            assert_eq!(current.bounds, in_flight.bounds);
            assert_eq!(Shown::version(&held), version);
            assert_eq!(history(&held), Some(&good));
            assert!(plan(&mut held, at(), due, EPOCH + 1).quota_scoped.is_none());
        }
    }
}

#[cfg(test)]
mod picker_tests {
    use super::report_ticket_tests::refusal;
    use super::*;
    use alfonso_core::analytics::{FirstRecorded, Shortcut};
    use chrono::{NaiveDate, Utc};
    use ledger::computers::Computers;
    use ledger::first_recorded::{Date, Origin, Request};
    use serde_json::json;

    const ZONE: &str = "UTC";
    const EPOCH: u64 = 12;
    const SCOPES: [Computers; 2] = [Computers::This, Computers::All];

    fn at() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(1970, 1, 4, 12, 0, 0).unwrap()
    }

    fn first_day() -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(1970, 1, 1)
    }

    fn held(tab: Tab, computers: Computers) -> Shown<Analytics> {
        let mut held = Shown::<Analytics>::default();
        held.apply_shortcut(Shortcut::Tab(tab));
        held.set_computers(computers);
        held
    }

    fn poll(
        held: &mut Shown<Analytics>,
        clock: Instant,
        epoch: u64,
        zone: &str,
        picker_open: bool,
    ) -> Reads {
        Demand {
            picker_open,
            ..Demand::shown()
        }
        .poll_on(held, at(), zone, clock, epoch)
        .0
    }

    fn initial_read(held: &mut Shown<Analytics>, clock: Instant) -> FirstRecordedAsk {
        held.request_first_recorded();
        poll(held, clock, EPOCH, ZONE, true).first_recorded.unwrap()
    }

    pub(super) fn complete(computers: Computers) -> Date {
        let mut reply = json!({"result":{"first_recorded_ms":0}});
        if computers == Computers::All {
            reply["result"]["computers"] = json!([
                {"computer":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","name":null,"included":true},
                {"computer":"00000000000000000000000000000001","name":null,"included":true}
            ]);
        }
        Request {
            computers,
            origin: Origin::CortexKit,
        }
        .decode(&serde_json::to_vec(&reply).unwrap())
        .unwrap()
    }

    fn other(computers: Computers) -> Computers {
        match computers {
            Computers::This => Computers::All,
            Computers::All => Computers::This,
        }
    }

    #[test]
    fn picker_is_idle_until_open_and_uses_the_active_scope_on_every_dated_tab() {
        let clock = Instant::now();
        let zone = "Europe/Paris";
        let mut score_body = None;
        for computers in SCOPES {
            for tab in [
                Tab::Overview,
                Tab::Explore,
                Tab::Runs,
                Tab::Plans,
                Tab::Scores,
            ] {
                let mut held = held(tab, computers);
                let idle = poll(&mut held, clock, EPOCH, zone, false);
                assert!(
                    idle.first_recorded.is_none(),
                    "idle picker on {tab:?} / {computers:?}"
                );
                if tab == Tab::Scores {
                    let body = idle.scores.unwrap().request.body();
                    assert_eq!(score_body.get_or_insert_with(|| body.clone()), &body);
                }
                held.request_first_recorded();
                let reads = poll(&mut held, clock, EPOCH, zone, true);
                let mut expected = json!({});
                if computers == Computers::All && tab != Tab::Scores {
                    expected["computers"] = json!("fleet");
                }
                assert_eq!(
                    reads.first_recorded.unwrap().request.params(),
                    expected,
                    "{tab:?} / {computers:?}"
                );
                assert!(reads.scores.is_none());
                assert_eq!(held.computers(), computers);
                assert!(
                    poll(&mut held, clock, EPOCH, zone, true)
                        .first_recorded
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn picker_waits_when_hidden_or_on_budgets_even_after_an_open_action() {
        let clock = Instant::now();
        let mut held = held(Tab::Budgets, Computers::All);
        held.request_first_recorded();
        assert!(
            poll(&mut held, clock, EPOCH, ZONE, true)
                .first_recorded
                .is_none()
        );
        held.apply_shortcut(Shortcut::Tab(Tab::Runs));
        let (reads, wait) = Demand::default().poll_on(&mut held, at(), ZONE, clock, EPOCH);
        assert!(reads.first_recorded.is_none() && wait.is_none());
        assert!(matches!(held.first_recorded, FirstRecorded::Requested));
        assert!(
            poll(&mut held, clock, EPOCH, ZONE, true)
                .first_recorded
                .is_some()
        );
    }

    #[test]
    fn scores_uses_the_compatible_local_floor_but_never_the_combined_floor() {
        let clock = Instant::now();
        for computers in SCOPES {
            let mut held = held(Tab::Runs, computers);
            let ask = initial_read(&mut held, clock);
            take_first_recorded(&mut held, &ask, Ok(complete(computers)), EPOCH, ZONE);
            assert_eq!(held.first_recorded_day(&Utc), first_day());
            held.apply_shortcut(Shortcut::Tab(Tab::Scores));
            if computers == Computers::This {
                assert_eq!(held.first_recorded_day(&Utc), first_day());
                assert!(
                    poll(&mut held, clock, EPOCH, ZONE, true)
                        .first_recorded
                        .is_none()
                );
            } else {
                assert_eq!(
                    held.first_recorded_day(&Utc),
                    None,
                    "Scores saw the All floor before polling"
                );
                let reads = poll(&mut held, clock, EPOCH, ZONE, true);
                assert!(reads.first_recorded_cleared);
                let ask = reads.first_recorded.unwrap();
                assert_eq!(ask.request.params().get("computers"), None);
                take_first_recorded(&mut held, &ask, Ok(complete(Computers::This)), EPOCH, ZONE);
                assert_eq!(held.first_recorded_day(&Utc), first_day());
                held.apply_shortcut(Shortcut::Tab(Tab::Runs));
                assert_eq!(
                    held.first_recorded_day(&Utc),
                    None,
                    "All saw the Scores floor before polling"
                );
            }
            assert_eq!(held.computers(), computers);
        }
    }

    #[test]
    fn late_picker_success_refusal_and_oversize_cannot_cross_a_reattachment() {
        let clock = Instant::now();
        for computers in SCOPES {
            for result in [
                Ok(complete(computers)),
                Err(refusal("dimension_unavailable")),
                Err(refusal("reply_too_large")),
            ] {
                let mut held = held(Tab::Runs, computers);
                let old = initial_read(&mut held, clock);
                let before = Shown::version(&held);
                take_first_recorded(&mut held, &old, result.clone(), EPOCH + 1, ZONE);
                assert_eq!(
                    Shown::version(&held),
                    before,
                    "retired picker reply published before planning for {computers:?}"
                );
                assert_eq!(held.first_recorded_day(&Utc), None);
                let reads = poll(&mut held, clock, EPOCH + 1, ZONE, false);
                let new = reads
                    .first_recorded
                    .expect("reattached pending picker must be reissued");
                assert_eq!(new.request, old.request);
                let before = Shown::version(&held);
                take_first_recorded(&mut held, &old, result, EPOCH + 1, ZONE);
                assert_eq!(
                    Shown::version(&held),
                    before,
                    "retired reply changed the new picker request"
                );
                assert!(matches!(held.first_recorded, FirstRecorded::Reading));
                assert!(
                    poll(&mut held, clock, EPOCH + 1, ZONE, true)
                        .first_recorded
                        .is_none()
                );
                take_first_recorded(&mut held, &new, Ok(complete(computers)), EPOCH + 1, ZONE);
                assert_eq!(held.first_recorded_day(&Utc), first_day());
            }
        }
    }

    #[test]
    fn pending_picker_is_reissued_after_a_scope_round_trip_or_zone_change() {
        let clock = Instant::now();
        for computers in SCOPES {
            for new_zone in [ZONE, "Europe/Paris"] {
                let mut held = held(Tab::Runs, computers);
                let old = initial_read(&mut held, clock);
                if new_zone == ZONE {
                    held.set_computers(other(computers));
                    held.set_computers(computers);
                    assert!(matches!(held.first_recorded, FirstRecorded::Requested));
                }
                let before = Shown::version(&held);
                take_first_recorded(&mut held, &old, Ok(complete(computers)), EPOCH, new_zone);
                assert_eq!(Shown::version(&held), before);
                let new = poll(&mut held, clock, EPOCH, new_zone, false)
                    .first_recorded
                    .unwrap();
                assert_ne!(new, old);
                assert_eq!(new.request, old.request, "the date request has no timezone");
                take_first_recorded(&mut held, &new, Ok(complete(computers)), EPOCH, new_zone);
                assert_eq!(held.first_recorded_day(&Utc), first_day());
            }
        }
    }

    #[test]
    fn a_replaced_floor_is_published_before_the_next_answer_and_closed_pickers_wait() {
        let clock = Instant::now();
        for (next_zone, picker_open) in [
            (ZONE, false),
            (ZONE, true),
            ("Europe/Paris", false),
            ("Europe/Paris", true),
        ] {
            let mut held = held(Tab::Runs, Computers::All);
            let old = initial_read(&mut held, clock);
            take_first_recorded(&mut held, &old, Ok(complete(Computers::All)), EPOCH, ZONE);
            assert_eq!(held.first_recorded_day(&Utc), first_day());
            if next_zone == ZONE {
                held.set_computers(Computers::This);
                held.set_computers(Computers::All);
                assert_eq!(held.first_recorded_day(&Utc), None);
            }
            let before = Shown::version(&held);
            let changed = poll(&mut held, clock, EPOCH, next_zone, picker_open);
            assert!(changed.first_recorded_cleared);
            assert_ne!(
                Shown::version(&held),
                before,
                "clearing a visible bound must redraw"
            );
            assert_eq!(held.first_recorded_day(&Utc), None);
            assert_eq!(changed.first_recorded.is_some(), picker_open);
            if !picker_open {
                assert!(
                    poll(&mut held, clock, EPOCH, next_zone, false)
                        .first_recorded
                        .is_none()
                );
                held.request_first_recorded();
                assert!(
                    poll(&mut held, clock, EPOCH, next_zone, true)
                        .first_recorded
                        .is_some()
                );
            }
        }
    }

    #[test]
    fn only_a_visible_window_showing_the_exact_picker_can_request_a_replacement() {
        use crate::screen_tests::window_draws::{in_window, two_windows};
        use crate::screen_tests::{click, rect_of, settle};
        use crate::views::Node;

        let (mut rt, b) = two_windows();
        rt.update(|s, tx| {
            s.model.source = Source::Live;
            *s.data.analytics = Analytics::this_computer();
            s.data.analytics.apply_shortcut(Shortcut::Tab(Tab::Runs));
            s.open_view_keyed("Analytics", tx);
            crate::panes::analytics::range::scene(s, "open");
            s.open_view_keyed("Rooms", tx);
            s.set_shown_root(Node::pane(123, Component::Analytics));
        });
        in_window(&mut rt, &b, |s, tx| s.open_view_keyed("Analytics", tx));
        let clock = Instant::now();
        let poll_app = |s: &mut App| {
            Demand::in_sight(s)
                .poll_on(&mut s.data.analytics, at(), ZONE, clock, EPOCH)
                .0
        };
        let first = Demand::visible(&rt.state, crate::state::FIRST);
        assert!(first.visible && !first.picker_open);
        // The first window opened its calendar on this page, too, and that one
        // is no picker of the second window's.
        let none = Demand::in_sight(&rt.state);
        assert!(none.visible && !none.picker_open);
        let pages = rt.state.view_of(Some(b.as_str())).root.panes();
        let (pane, _) = (pages.into_iter())
            .find(|(_, component)| *component == Component::Analytics)
            .expect("the page's Analytics pane");
        rt.with_window(&b, |window| {
            settle(window, 3);
            let button = rect_of(window, &format!("analytics-{pane}-range"));
            click(window, button.expect("the date button"));
            settle(window, 2);
        })
        .expect("the second window is open");
        let open = Demand::in_sight(&rt.state);
        assert!(
            open.visible && open.picker_open,
            "look past the first Analytics pane"
        );
        rt.state.data.analytics.request_first_recorded();
        let ask = poll_app(&mut rt.state).first_recorded.unwrap();
        take_first_recorded(
            &mut rt.state.data.analytics,
            &ask,
            Ok(complete(Computers::This)),
            EPOCH,
            ZONE,
        );

        in_window(&mut rt, &b, |s, tx| s.open_view_keyed("Rooms", tx));
        rt.state.data.analytics.set_computers(Computers::All);
        let hidden = poll_app(&mut rt.state);
        assert!(hidden.first_recorded_cleared);
        assert!(
            hidden.first_recorded.is_none(),
            "the other pane cannot start this lookup"
        );
        in_window(&mut rt, &b, |s, tx| s.open_view_keyed("Analytics", tx));
        let ask = poll_app(&mut rt.state)
            .first_recorded
            .expect("the open picker is visible again");
        assert_eq!(ask.request.params()["computers"], "fleet");
    }

    #[test]
    fn switching_between_scores_and_spending_replaces_the_actual_calendar_limit() {
        // A later first record here makes a reused fleet answer visible.
        let mut local = complete(Computers::This);
        local.at_ms = Some(86_400_000);
        let clock = Instant::now();
        let mut held = held(Tab::Scores, Computers::All);
        let scores = initial_read(&mut held, clock);
        take_first_recorded(&mut held, &scores, Ok(local.clone()), EPOCH, ZONE);
        let later = NaiveDate::from_ymd_opt(1970, 1, 2);
        assert_eq!(held.first_recorded_day(&Utc), later);
        held.apply_shortcut(Shortcut::Tab(Tab::Runs));
        let all = poll(&mut held, clock, EPOCH, ZONE, true)
            .first_recorded
            .unwrap();
        assert_eq!(all.request.params()["computers"], "fleet");
        take_first_recorded(&mut held, &all, Ok(local.clone()), EPOCH, ZONE);
        assert_eq!(held.first_recorded_day(&Utc), None);
        take_first_recorded(&mut held, &all, Ok(complete(Computers::All)), EPOCH, ZONE);
        assert_eq!(held.first_recorded_day(&Utc), first_day());
        held.apply_shortcut(Shortcut::Tab(Tab::Scores));
        let current = poll(&mut held, clock, EPOCH, ZONE, true)
            .first_recorded
            .unwrap();
        take_first_recorded(&mut held, &scores, Ok(local.clone()), EPOCH, ZONE);
        assert_eq!(held.first_recorded_day(&Utc), None);
        take_first_recorded(&mut held, &current, Ok(local), EPOCH, ZONE);
        assert_eq!(held.first_recorded_day(&Utc), later);
    }

    #[test]
    fn a_picker_reply_discarded_while_hidden_does_not_leave_the_picker_reading_forever() {
        for computers in SCOPES {
            for result in [
                Ok(complete(computers)),
                Err(refusal("dimension_unavailable")),
                Err(refusal("reply_too_large")),
            ] {
                let clock = Instant::now();
                let mut held = held(Tab::Runs, computers);
                let old = initial_read(&mut held, clock);
                // While another page is in sight, the system's zone changes and
                // changes back. No Analytics poll saw the intermediate zone.
                let version = Shown::version(&held);
                take_first_recorded(&mut held, &old, result.clone(), EPOCH, "Europe/Paris");
                assert_eq!(Shown::version(&held), version);
                assert_eq!(held.first_recorded_day(&Utc), None);
                assert!(matches!(held.first_recorded, FirstRecorded::Requested));
                assert_eq!(held.read_wait(clock), None);
                take_first_recorded(&mut held, &old, result.clone(), EPOCH, ZONE);
                assert_eq!(
                    Shown::version(&held),
                    version,
                    "the discarded issue already finished"
                );
                assert!(
                    Demand::default()
                        .poll_on(&mut held, at(), ZONE, clock, EPOCH)
                        .0
                        .first_recorded
                        .is_none()
                );
                let next = poll(&mut held, clock, EPOCH, ZONE, true)
                    .first_recorded
                    .expect("the discarded answer was the last one for this read");
                assert_ne!(old, next);
                take_first_recorded(&mut held, &old, result, EPOCH, "Europe/Paris");
                assert_eq!(Shown::version(&held), version);
                assert!(
                    poll(&mut held, clock, EPOCH, ZONE, true)
                        .first_recorded
                        .is_none()
                );
                take_first_recorded(&mut held, &next, Ok(complete(computers)), EPOCH, ZONE);
                assert_eq!(held.first_recorded_day(&Utc), first_day());
            }
        }
    }

    #[test]
    fn partial_refused_and_oversized_picker_replies_leave_earlier_days_available_until_reopen() {
        let clock = Instant::now();
        let cases: serde_json::Value =
            serde_json::from_str(include_str!("../../fixtures/first-recorded-v1/cases.json"))
                .unwrap();
        let partial = Request {
            computers: Computers::All,
            origin: Origin::CortexKit,
        }
        .decode(&serde_json::to_vec(&cases["fleet_negative"]["reply"]).unwrap())
        .unwrap();
        assert!(partial.coverage.as_ref().unwrap().partial() && partial.at_ms.is_some());
        let rejected = || {
            [
                Err(refusal("dimension_unavailable")),
                Err(refusal("reply_too_large")),
            ]
        };
        for (computers, results) in [
            (Computers::This, Vec::from(rejected())),
            (
                Computers::All,
                Vec::from(rejected())
                    .into_iter()
                    .chain([Ok(partial)])
                    .collect(),
            ),
        ] {
            for result in results {
                let mut held = held(Tab::Runs, computers);
                let ask = initial_read(&mut held, clock);
                take_first_recorded(&mut held, &ask, result, EPOCH, ZONE);
                let version = Shown::version(&held);
                // A late duplicate arriving in another zone cannot turn an
                // accepted answer into a read that is due on the next poll.
                take_first_recorded(
                    &mut held,
                    &ask,
                    Ok(complete(computers)),
                    EPOCH,
                    "Europe/Paris",
                );
                assert_eq!(Shown::version(&held), version);
                assert!(matches!(held.first_recorded, FirstRecorded::Unknown));
                assert_eq!(held.first_recorded_day(&Utc), None);
                assert_eq!(held.read_wait(clock), None);
                assert!(
                    poll(
                        &mut held,
                        clock + Duration::from_secs(600),
                        EPOCH,
                        ZONE,
                        true
                    )
                    .first_recorded
                    .is_none()
                );
                let next = initial_read(&mut held, clock + Duration::from_secs(600));
                assert_eq!(next.request, ask.request);
                take_first_recorded(&mut held, &next, Ok(complete(computers)), EPOCH, ZONE);
                assert_eq!(held.first_recorded_day(&Utc), first_day());
            }
        }
    }
}

#[cfg(test)]
mod report_ticket_tests {
    use super::*;
    use alfonso_core::analytics::Span;
    use chrono::{TimeDelta, Utc};
    use ledger::computers::Computers;
    use ledger::report::{Grain, Grouping, ScopedReport};
    use serde_json::{Value, json};
    use subc_protocol::RouteTarget;

    const ZONE: &str = "UTC";
    const EPOCH: u64 = 12;

    fn noon() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(1970, 1, 4, 12, 0, 0).unwrap()
    }

    fn report_state(computers: Computers) -> Shown<Analytics> {
        let mut held = Shown::<Analytics>::default();
        held.set_span(Span::Today);
        held.set_computers(computers);
        held
    }

    fn plan(held: &mut Shown<Analytics>, at: DateTime<Utc>, clock: Instant, epoch: u64) -> Reads {
        Demand::shown().poll_on(held, at, ZONE, clock, epoch).0
    }

    fn chart(reads: &Reads) -> &spend::ReportAsk {
        reads
            .reports
            .iter()
            .find(|ask| !ask.key.previous && ask.key.row_use == spend::RowUse::Buckets)
            .unwrap()
    }

    fn served(computers: Computers) -> ScopedReport {
        let name = match computers {
            Computers::This => "this-is-the-local-reply",
            Computers::All => "peer-offline",
        };
        scoped_case(name, computers)
    }

    pub(super) fn scoped_case(name: &str, computers: Computers) -> ScopedReport {
        let body = serde_json::to_vec(&scoped_case_reply(name)).unwrap();
        ledger::report::report_scoped(&body, computers).unwrap()
    }

    pub(super) fn scoped_case_reply(name: &str) -> Value {
        let cases: Value =
            serde_json::from_str(include_str!("../../fixtures/analytics-fleet-v1/cases.json"))
                .unwrap();
        cases["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["name"] == name)
            .unwrap()["exchanges"][0]["reply"]
            .clone()
    }

    pub(super) fn refusal(code: &str) -> ledger::Failure {
        ledger::Failure::Refused {
            code: code.into(),
            message: "Report refused".into(),
            detail: None,
        }
    }

    #[test]
    fn shared_credit_capability_replaces_every_current_usage_report() {
        use alfonso_core::wire::health::ModuleNames;

        let names = |module_id: &str, supported: bool| {
            let provides = if supported {
                vec!["shared-credit-history/v1"]
            } else {
                vec![]
            };
            ModuleNames::from_catalog(&serde_json::from_value(json!({
                "generation": 1,
                "modules": [{
                    "module_id": module_id, "nonce_verified": true, "ready": true,
                    "roles": [], "control_ops": [],
                    "capabilities": {"provides": provides, "requires": [], "must_never_reach": []}
                }]
            })).unwrap())
        };
        let at = noon();
        let clock = Instant::now();
        let tracker = Op::SpendReport.module();
        for tab in [Tab::Overview, Tab::Explore] {
            let mut data = Data::new(wire::Link::Connecting);
            data.analytics.tab = tab;
            data.analytics.set_computers(Computers::All);
            data.restored_catalog(EPOCH, names("another-module", true), false);
            let legacy = plan(&mut data.analytics, at, clock, EPOCH);
            assert!(!legacy.reports.is_empty());
            assert!(
                legacy.reports.iter().all(|ask| ask
                    .request
                    .params()
                    .get("credit_history")
                    .is_none())
            );

            data.restored_catalog(EPOCH, names(tracker, true), false);
            let shared = plan(&mut data.analytics, at, clock, EPOCH);
            assert_eq!(shared.reports.len(), legacy.reports.len());
            for ask in &shared.reports {
                assert_eq!(ask.request.params()["credit_history"], "shared");
            }
            assert!(!data.analytics.apply_report_at(
                &legacy.reports[0],
                Ok(served(Computers::All)),
                EPOCH,
                at,
                ZONE
            ));

            data.restored_catalog(EPOCH, names(tracker, false), false);
            let restored = plan(&mut data.analytics, at, clock, EPOCH);
            assert_eq!(restored.reports.len(), legacy.reports.len());
            assert!(
                restored.reports.iter().all(|ask| ask
                    .request
                    .params()
                    .get("credit_history")
                    .is_none())
            );

            data.analytics.set_computers(Computers::This);
            data.restored_catalog(EPOCH, names(tracker, true), false);
            let local = plan(&mut data.analytics, at, clock, EPOCH);
            assert!(!local.reports.is_empty());
            assert!(
                local.reports.iter().all(|ask| ask
                    .request
                    .params()
                    .get("credit_history")
                    .is_none())
            );
        }
    }

    #[test]
    fn overview_refreshes_once_when_the_local_tracker_returns() {
        use alfonso_core::wire::health::ModuleNames;

        let names = |spawn: u64, ready: bool, separates: bool| {
            let provides = if separates {
                vec!["analytics-origin/v1", "shared-credit-history/v1"]
            } else {
                vec![]
            };
            let catalog = serde_json::from_value(json!({
                "generation":spawn, "modules":[{
                    "module_id":Op::SpendReport.module(), "spawn":spawn, "incarnation":"daemon",
                    "nonce_verified":true, "state":"running", "ready":ready, "roles":[], "control_ops":[],
                    "capabilities":{"provides":provides, "requires":[], "must_never_reach":[]}
                }]
            })).unwrap();
            ModuleNames::from_catalog(&catalog)
        };
        let at = noon();
        let clock = Instant::now();
        // A restart may keep the same report format, upgrade it or undo the
        // upgrade. The watch can also skip the stopped process entirely.
        for (stopped, spawn, before, separates) in [
            (true, 1, false, false),
            (false, 2, false, false),
            (true, 2, false, true),
            (false, 2, true, false),
            (false, 2, true, true),
            // Its entry says nothing while it restarts: the figures stay.
            (true, 2, true, true),
        ] {
            let mut data = Data::new(wire::Link::Connecting);
            data.analytics.set_computers(Computers::All);
            data.analytics.set_span(Span::Week);
            data.restored_catalog(EPOCH, names(1, true, before), false);
            let first = plan(&mut data.analytics, at, clock, EPOCH);
            let old = chart(&first);
            assert_eq!(old.key.origin.is_some(), before);
            take_report_received(
                &mut data.analytics,
                old,
                Ok(scoped_case("peer-older-build", Computers::All)),
                EPOCH,
                (at, clock),
                ZONE,
            );
            assert!(data.analytics.reports.coverage(&old.key).unwrap().partial());
            let next = clock + Duration::from_secs(63);
            let later = at + TimeDelta::seconds(63);
            data.restored_catalog(EPOCH + 1, names(2, true, !before), false);
            Shown::apply(&mut data.module_names, ModuleNames::forget_providers);
            assert!(
                plan(&mut data.analytics, later, next, EPOCH)
                    .reports
                    .is_empty()
            );
            data.restored_catalog(EPOCH, names(1, true, before), false);
            if stopped {
                data.restored_catalog(EPOCH, names(1, false, false), false);
            }
            assert!(
                plan(&mut data.analytics, later, next, EPOCH)
                    .reports
                    .is_empty()
            );
            data.restored_catalog(EPOCH, names(spawn, true, separates), false);
            let fresh = plan(&mut data.analytics, later, next, EPOCH);
            assert_eq!(
                fresh.reports.len(),
                first.reports.len(),
                "the previous report is still on its five-minute timer"
            );
            let current = chart(&fresh);
            assert_eq!(current.request.scope(), Computers::All);
            assert_eq!(
                current.request.params()["where"]["origin"],
                if separates {
                    json!(["cortexkit"])
                } else {
                    Value::Null
                }
            );
            assert_eq!(
                data.analytics.reports.coverage(&old.key).is_some(),
                before == separates
            );
            let late = first.reports.iter().find(|ask| ask.key.previous).unwrap();
            take_report(
                &mut data.analytics,
                late,
                Ok(served(Computers::All)),
                EPOCH,
                later,
                ZONE,
            );
            assert!(data.analytics.reports.get(&late.key).is_none());
            take_report(
                &mut data.analytics,
                current,
                Ok(scoped_case(
                    "shared-vault-different-start-times",
                    Computers::All,
                )),
                EPOCH,
                later,
                ZONE,
            );
            assert!(
                !data
                    .analytics
                    .reports
                    .coverage(&current.key)
                    .unwrap()
                    .partial()
            );
            data.restored_catalog(EPOCH, names(spawn, true, separates), false);
            assert!(
                plan(&mut data.analytics, later, next, EPOCH)
                    .reports
                    .is_empty()
            );
        }
    }

    #[test]
    fn the_right_ticket_cannot_publish_the_other_computer_choices_figures() {
        let at = noon();
        let clock = Instant::now();
        for (choice, other) in [
            (Computers::All, Computers::This),
            (Computers::This, Computers::All),
        ] {
            let mut held = report_state(choice);
            let reads = plan(&mut held, at, clock, EPOCH);
            let current = chart(&reads);
            let stamp = Shown::version(&held);
            take_report(&mut held, current, Ok(served(other)), EPOCH, at, ZONE);
            assert_eq!(
                Shown::version(&held),
                stamp,
                "published a report from the wrong computers for {choice:?}"
            );
            assert!(held.reports.get(&current.key).is_none());
            assert!(held.reports.coverage(&current.key).is_none());
            assert!(plan(&mut held, at, clock, EPOCH).reports.is_empty());
            take_report(&mut held, current, Ok(served(choice)), EPOCH, at, ZONE);
            assert_ne!(Shown::version(&held), stamp);
            assert!(matches!(held.reports.get(&current.key), Some(Ok(_))));
            assert_eq!(
                held.reports.coverage(&current.key).is_some(),
                choice == Computers::All
            );
        }
    }

    #[test]
    fn late_success_refusal_and_oversize_stay_under_the_span_that_asked() {
        let at = noon();
        let clock = Instant::now();
        for computers in [Computers::This, Computers::All] {
            for result in [
                Ok(served(computers)),
                Err(refusal("dimension_unavailable")),
                Err(refusal("reply_too_large")),
            ] {
                let mut held = report_state(computers);
                held.tab = Tab::Explore;
                let first = plan(&mut held, at, clock, EPOCH);
                let old = &first.reports[0];
                held.set_span(Span::Week);
                let stamp = Shown::version(&held);
                take_report(&mut held, old, result, EPOCH, at, ZONE);
                assert_eq!(
                    Shown::version(&held),
                    stamp,
                    "off-view {computers:?} reply published"
                );
                assert!(held.reports.get(&old.key).is_some());
                assert!(held.reports.get(&held.wanted()[0]).is_none());
                assert_eq!(held.read_wait(clock), Some(std::time::Duration::ZERO));
                let current = plan(&mut held, at, clock, EPOCH);
                assert_eq!(current.reports.len(), first.reports.len());
                assert_eq!(current.reports[0].key.span, Span::Week);
            }
        }
    }

    #[test]
    fn late_success_after_reattachment_is_not_published_before_planning() {
        let at = noon();
        let clock = Instant::now();
        for computers in [Computers::This, Computers::All] {
            let mut held = report_state(computers);
            let first = plan(&mut held, at, clock, EPOCH);
            let old = chart(&first);
            let stamp = Shown::version(&held);
            take_report(&mut held, old, Ok(served(computers)), EPOCH + 1, at, ZONE);
            assert_eq!(
                Shown::version(&held),
                stamp,
                "pre-reattachment reply published"
            );
            assert!(held.reports.get(&old.key).is_none());
            assert_eq!(held.read_wait(clock), None);

            let next = plan(&mut held, at, clock, EPOCH + 1);
            let new = chart(&next);
            assert_eq!(next.reports.len(), first.reports.len());
            assert_eq!(old.request, new.request);
            take_report(
                &mut held,
                old,
                Err(refusal("reply_too_large")),
                EPOCH + 1,
                at,
                ZONE,
            );
            assert_eq!(Shown::version(&held), stamp);
            assert!(plan(&mut held, at, clock, EPOCH + 1).reports.is_empty());
            take_report(&mut held, new, Ok(served(computers)), EPOCH + 1, at, ZONE);
            assert_ne!(Shown::version(&held), stamp);
            let report = held.reports.get(&new.key).unwrap().as_ref().unwrap();
            assert_eq!(
                report.totals[0].deduced.as_ref().unwrap().nanos,
                750_000_000
            );
            if computers == Computers::All {
                assert!(held.reports.coverage(&new.key).unwrap().partial());
            } else {
                assert!(held.reports.coverage(&new.key).is_none());
            }
        }
    }

    #[test]
    fn choice_round_trip_keeps_each_reply_under_its_own_scope_and_issue() {
        let at = noon();
        let clock = Instant::now();
        let mut held = report_state(Computers::This);
        held.tab = Tab::Explore;
        let mut kept = held.choices();
        let starting_visit = held.scope_visit();
        Shown::apply(&mut held, |held| held.set_computers(Computers::All));
        let first = plan(&mut held, at, clock, EPOCH);
        let old = &first.reports[0];
        let stamp = Shown::version(&held);
        Shown::apply(&mut held, |held| held.set_computers(Computers::All));
        assert_eq!(Shown::version(&held), stamp, "the choice did not change");
        Shown::apply(&mut held, |held| held.set_computers(Computers::This));
        let local = plan(&mut held, at, clock, EPOCH);
        let local = &local.reports[0];
        assert_ne!(local.key, old.key);
        let stamp = Shown::version(&held);
        let fleet_reply = served(Computers::All);
        take_report(&mut held, old, Ok(fleet_reply.clone()), EPOCH, at, ZONE);
        assert_eq!(Shown::version(&held), stamp);
        assert!(held.reports.get(&local.key).is_none());
        let local_reply = served(Computers::This);
        take_report(&mut held, local, Ok(local_reply.clone()), EPOCH, at, ZONE);
        assert_eq!(
            held.reports.get(&local.key).unwrap().as_ref().ok(),
            Some(local_reply.report())
        );
        assert!(held.reports.coverage(&local.key).is_none());

        Shown::apply(&mut held, |held| held.set_computers(Computers::All));
        assert_eq!(held.scope_visit(), starting_visit + 3);
        kept.computers = Computers::All;
        assert_eq!(held.choices(), kept, "only the choice itself is kept");
        assert_eq!(held.wanted(), std::slice::from_ref(&old.key));
        assert_eq!(held.reports.coverage(&old.key), fleet_reply.coverage());
        assert!(plan(&mut held, at, clock, EPOCH).reports.is_empty());

        let next = plan(&mut held, at, clock + analytics::REREAD, EPOCH);
        let newer = &next.reports[0];
        assert_eq!(newer.request, old.request);
        let new_reply = scoped_case("shared-vault-different-start-times", Computers::All);
        take_report(&mut held, newer, Ok(new_reply.clone()), EPOCH, at, ZONE);
        let stamp = Shown::version(&held);
        take_report(&mut held, old, Ok(fleet_reply), EPOCH, at, ZONE);
        assert_eq!(Shown::version(&held), stamp);
        assert_eq!(held.reports.coverage(&old.key), new_reply.coverage());
        Shown::apply(&mut held, |held| held.set_computers(Computers::This));
        assert_eq!(held.wanted(), std::slice::from_ref(&local.key));
        assert_eq!(
            held.reports.get(&local.key).unwrap().as_ref().ok(),
            Some(local_reply.report())
        );
    }

    #[test]
    fn a_new_issue_keeps_its_demand_when_an_older_identical_issue_answers() {
        let at = noon();
        let clock = Instant::now();
        let due = clock + analytics::REREAD;
        for computers in [Computers::This, Computers::All] {
            let mut held = report_state(computers);
            let first = plan(&mut held, at, clock, EPOCH);
            let old = chart(&first);
            take_report(&mut held, old, Ok(served(computers)), EPOCH, at, ZONE);
            assert!(
                plan(
                    &mut held,
                    at,
                    due - std::time::Duration::from_secs(1),
                    EPOCH
                )
                .reports
                .is_empty()
            );
            let next = plan(&mut held, at, due, EPOCH);
            let current = chart(&next);
            assert_eq!(next.reports.len(), 1);
            assert_eq!(current.request, old.request);
            let stamp = Shown::version(&held);
            take_report(
                &mut held,
                old,
                Err(refusal("reply_too_large")),
                EPOCH,
                at,
                ZONE,
            );
            assert_eq!(Shown::version(&held), stamp);
            assert_eq!(held.read_wait(due), None);
            assert!(plan(&mut held, at, due, EPOCH).reports.is_empty());
            take_report(
                &mut held,
                current,
                Err(refusal("dimension_unavailable")),
                EPOCH,
                at,
                ZONE,
            );
            assert_ne!(Shown::version(&held), stamp);
            assert!(held.reports.failed(&current.key).is_some());
            assert_eq!(held.read_wait(due), Some(analytics::RETRY_AFTER));
        }
    }

    #[test]
    fn a_report_reply_discarded_while_hidden_releases_only_its_own_read() {
        for computers in [Computers::This, Computers::All] {
            for result in [
                Ok(served(computers)),
                Err(refusal("dimension_unavailable")),
                Err(refusal("reply_too_large")),
            ] {
                let clock = Instant::now();
                let mut held = report_state(computers);
                let reads = plan(&mut held, noon(), clock, EPOCH);
                let old = chart(&reads);
                assert!(
                    reads.reports.len() > 1,
                    "there must be unrelated reads in flight"
                );
                let version = Shown::version(&held);
                take_report(
                    &mut held,
                    old,
                    result.clone(),
                    EPOCH,
                    noon(),
                    "Europe/Paris",
                );
                assert_eq!(Shown::version(&held), version);
                assert_eq!(held.read_wait(clock), None);
                assert!(held.reports.get(&old.key).is_none());
                assert!(held.reports.latest_error(&old.key).is_none());
                take_report(&mut held, old, result.clone(), EPOCH, noon(), ZONE);
                assert_eq!(
                    Shown::version(&held),
                    version,
                    "the discarded issue already finished"
                );

                let next = plan(&mut held, noon(), clock, EPOCH);
                assert_eq!(
                    next.reports.len(),
                    1,
                    "only the discarded chart is due again"
                );
                let new = chart(&next);
                assert_eq!(
                    new.request, old.request,
                    "no daily fallback or changed deadline"
                );
                take_report(&mut held, old, result, EPOCH, noon(), "Europe/Paris");
                assert_eq!(Shown::version(&held), version);
                assert!(plan(&mut held, noon(), clock, EPOCH).reports.is_empty());
                take_report(&mut held, new, Ok(served(computers)), EPOCH, noon(), ZONE);
                assert!(held.reports.get(&new.key).is_some());
            }
        }
    }

    #[test]
    fn a_report_finished_on_another_day_leaves_the_prior_figures_coverage_and_error() {
        let at = noon();
        let clock = Instant::now();
        for computers in [Computers::This, Computers::All] {
            let mut held = report_state(computers);
            let good = served(computers);
            let initial = plan(&mut held, at, clock, EPOCH);
            let chart_key = &chart(&initial).key;
            take_report(
                &mut held,
                chart(&initial),
                Ok(good.clone()),
                EPOCH,
                at,
                ZONE,
            );
            let due = clock + analytics::REREAD;
            let refresh = plan(&mut held, at, due, EPOCH);
            let prior_error = refusal("dimension_unavailable");
            take_report(
                &mut held,
                chart(&refresh),
                Err(prior_error.clone()),
                EPOCH,
                at,
                ZONE,
            );

            let retry = due + analytics::RETRY_AFTER;
            let attempted = plan(&mut held, at, retry, EPOCH);
            let version = Shown::version(&held);
            take_report(
                &mut held,
                chart(&attempted),
                Err(refusal("reply_too_large")),
                EPOCH,
                at + TimeDelta::days(1),
                ZONE,
            );
            assert_eq!(Shown::version(&held), version);
            assert_eq!(
                held.reports.get(chart_key).unwrap().as_ref().ok(),
                Some(good.report())
            );
            assert_eq!(held.reports.coverage(chart_key), good.coverage());
            assert_eq!(held.reports.latest_error(chart_key), Some(&prior_error));
            assert_eq!(held.read_wait(retry), None);
            let next = plan(&mut held, at, retry, EPOCH);
            assert_eq!(next.reports.len(), 1);
            assert_eq!(chart(&next).request, chart(&attempted).request);
            assert_eq!(Shown::version(&held), version);
        }
    }

    #[test]
    fn a_pre_midnight_oversize_cannot_schedule_a_daily_read_at_midnight() {
        let at = noon() + TimeDelta::hours(12);
        let clock = Instant::now();
        for computers in [Computers::This, Computers::All] {
            let mut held = report_state(computers);
            let first = plan(&mut held, at - TimeDelta::milliseconds(1), clock, EPOCH);
            let old = chart(&first);
            let stamp = Shown::version(&held);
            take_report(
                &mut held,
                old,
                Err(refusal("reply_too_large")),
                EPOCH,
                at,
                ZONE,
            );
            assert_eq!(Shown::version(&held), stamp);
            assert_eq!(held.read_wait(clock), None, "no daily retry was queued");
            let next = plan(&mut held, at, clock, EPOCH);
            let current = chart(&next);
            let params = current.request.params();
            assert_eq!(params["grain"], "hour");
            assert_eq!(params["from_ms"], at.timestamp_millis());
            assert_ne!(params["from_ms"], old.request.params()["from_ms"]);
        }
    }

    #[test]
    fn scoped_report_keeps_the_local_route_and_falls_back_only_once() {
        let at = noon();
        let clock = Instant::now();
        for computers in [Computers::This, Computers::All] {
            let mut held = report_state(computers);
            held.set_separates_usage(true);
            assert!(held.drill(Grouping::Provider, &spend::Key::Unknown));
            let first = plan(&mut held, at, clock, EPOCH);
            let hourly = chart(&first);
            let (target, _, bytes) = wire::request(Op::SpendReport, &hourly.request.params());
            let mut expected = json!({
                "from_ms": 259_200_000, "to_ms": 302_400_000, "timezone": "UTC",
                "grouping": ["model"], "grain": "hour", "where": {"provider": [null], "origin": ["cortexkit"]}
            });
            if computers == Computers::All {
                expected["computers"] = json!("fleet");
            }
            assert_eq!(
                target,
                RouteTarget::ManagementSurface {
                    module_id: "astrocyte".into()
                }
            );
            assert_eq!(
                serde_json::from_slice::<Value>(&bytes).unwrap(),
                json!({"method": "spend.report", "params": expected})
            );

            take_report(
                &mut held,
                hourly,
                Err(refusal("reply_too_large")),
                EPOCH,
                at,
                ZONE,
            );
            let fallback = plan(&mut held, at + TimeDelta::minutes(1), clock, EPOCH);
            let daily = chart(&fallback);
            expected["grain"] = json!("day");
            assert_eq!(fallback.reports.len(), 1);
            assert_eq!(daily.request.params(), expected);
            take_report(
                &mut held,
                daily,
                Err(refusal("reply_too_large")),
                EPOCH,
                at,
                ZONE,
            );
            assert!(matches!(held.reports.get(&daily.key), Some(Err(_))));
            assert!(
                plan(&mut held, at, clock + analytics::REREAD, EPOCH)
                    .reports
                    .is_empty()
            );
        }
    }

    #[test]
    fn rolling_refresh_retains_its_report_coverage_and_typed_failure() {
        let at = noon();
        let clock = Instant::now();
        let due = clock + analytics::REREAD;
        let mut held = report_state(Computers::All);
        held.compare = true;
        let first = plan(&mut held, at, clock, EPOCH);
        let current = &chart(&first).key;
        let previous = &first
            .reports
            .iter()
            .find(|ask| ask.key.previous && ask.key.groups.is_empty())
            .unwrap()
            .key;
        let ranking = &first
            .reports
            .iter()
            .find(|ask| !ask.key.previous && ask.key.row_use == spend::RowUse::Totals)
            .unwrap()
            .key;
        let offline = served(Computers::All);
        let older = scoped_case("peer-older-build", Computers::All);
        let complete = scoped_case("shared-vault-different-start-times", Computers::All);
        for ask in &first.reports {
            let reply = if &ask.key == previous {
                &older
            } else if &ask.key == ranking {
                &complete
            } else {
                &offline
            };
            take_report(&mut held, ask, Ok(reply.clone()), EPOCH, at, ZONE);
        }
        assert_eq!(held.reports.coverage(current), offline.coverage());
        assert_eq!(held.reports.coverage(previous), older.coverage());
        assert_ne!(
            held.reports.coverage(current),
            held.reports.coverage(previous)
        );
        assert_eq!(held.reports.coverage(ranking), complete.coverage());
        assert_eq!(held.read_wait(clock), Some(analytics::REREAD));
        let rolling = at + TimeDelta::minutes(5);
        assert!(
            plan(&mut held, rolling, due - Duration::from_millis(1), EPOCH)
                .reports
                .is_empty()
        );

        let next = plan(&mut held, rolling, due, EPOCH);
        let refresh = chart(&next);
        assert_eq!(next.reports.len(), first.reports.len());
        assert_ne!(
            refresh.request.params()["to_ms"],
            chart(&first).request.params()["to_ms"]
        );
        let failure = refusal("fleet_unavailable");
        take_report(
            &mut held,
            refresh,
            Err(failure.clone()),
            EPOCH,
            rolling,
            ZONE,
        );
        assert_eq!(held.reports.latest_error(current), Some(&failure));
        assert_eq!(held.reports.coverage(current), offline.coverage());
        assert_eq!(held.reports.coverage(previous), older.coverage());
        let report = held.reports.get(current).unwrap().as_ref().unwrap();
        assert_eq!(
            report.totals[0].deduced.as_ref().unwrap().nanos,
            750_000_000
        );
        let retry = due + analytics::RETRY_AFTER;
        assert!(
            plan(&mut held, rolling, retry - Duration::from_millis(1), EPOCH)
                .reports
                .is_empty()
        );
        assert_eq!(plan(&mut held, rolling, retry, EPOCH).reports.len(), 1);
    }

    #[test]
    fn reopening_a_filter_cannot_accept_a_forgotten_issue_with_the_same_key() {
        let at = noon();
        let clock = Instant::now();
        for computers in [Computers::This, Computers::All] {
            for result in [Ok(served(computers)), Err(refusal("reply_too_large"))] {
                let mut held = report_state(computers);
                let ask = chart(&plan(&mut held, at, clock, EPOCH)).clone();
                take_report(&mut held, &ask, Ok(served(computers)), EPOCH, at, ZONE);
                let due = clock + analytics::REREAD;
                let old = chart(&plan(&mut held, at, due, EPOCH)).clone();
                Shown::apply(&mut held, |held| {
                    held.drill(Grouping::Provider, &spend::Key::Unknown)
                });
                // A restarted service's late reply cannot replace the read made after the restart.
                Shown::quiet(&mut held).reports.tracker_restarted();
                Shown::apply(&mut held, Analytics::back);
                let stamp = Shown::version(&held);
                assert!(matches!(held.reports.get(&old.key), Some(Ok(_))));
                take_report(&mut held, &old, result.clone(), EPOCH, at, ZONE);
                assert_eq!(Shown::version(&held), stamp);

                let next = plan(&mut held, at, due, EPOCH);
                let new = chart(&next);
                assert_eq!(new.request, old.request);
                take_report(&mut held, &old, result, EPOCH, at, ZONE);
                assert_eq!(Shown::version(&held), stamp);
                assert!(matches!(held.reports.get(&new.key), Some(Ok(_))));
                assert!(plan(&mut held, at, due, EPOCH).reports.is_empty());
                take_report(&mut held, new, Ok(served(computers)), EPOCH, at, ZONE);
                assert!(matches!(held.reports.get(&new.key), Some(Ok(_))));
            }
        }
    }

    #[test]
    fn terminal_daily_report_wakes_at_midnight_and_clears_before_replacement() {
        let midnight = noon() + TimeDelta::hours(12);
        let at = midnight - TimeDelta::minutes(6);
        let clock = Instant::now();
        let demand = Demand::shown();
        for computers in [Computers::This, Computers::All] {
            let mut held = report_state(computers);
            let first = plan(&mut held, at, clock, EPOCH);
            let hourly = chart(&first);
            let oversize = refusal("reply_too_large");
            take_report(&mut held, hourly, Err(oversize.clone()), EPOCH, at, ZONE);
            let day = plan(&mut held, at + TimeDelta::seconds(1), clock, EPOCH);
            let daily = chart(&day);
            assert_eq!(day.reports.len(), 1);
            let mut expected = hourly.request.params();
            expected["grain"] = json!("day");
            assert_eq!(daily.request.params(), expected);
            take_report(&mut held, daily, Ok(served(computers)), EPOCH, at, ZONE);

            let terminal_at = midnight - TimeDelta::minutes(1);
            let terminal_clock = clock + analytics::REREAD;
            let refresh = plan(&mut held, terminal_at, terminal_clock, EPOCH);
            let daily = chart(&refresh);
            assert_eq!(daily.request.grain(), Grain::Day);
            take_report(
                &mut held,
                daily,
                Err(oversize.clone()),
                EPOCH,
                terminal_at,
                ZONE,
            );
            assert!(matches!(held.reports.get(&daily.key), Some(Ok(_))));
            assert_eq!(held.reports.latest_error(&daily.key), Some(&oversize));
            let (reads, wait) = demand.poll_on(&mut held, terminal_at, ZONE, terminal_clock, EPOCH);
            assert!(reads.reports.is_empty(), "the terminal query must not loop");
            assert_eq!(wait, Some(Duration::from_secs(60)));

            let stamp = Shown::version(&held);
            let next = plan(
                &mut held,
                midnight,
                terminal_clock + Duration::from_secs(60),
                EPOCH,
            );
            let fresh = chart(&next);
            assert_eq!(fresh.request.grain(), Grain::Hour);
            assert_eq!(
                fresh.request.params()["from_ms"],
                midnight.timestamp_millis()
            );
            assert!(
                held.reports.get(&fresh.key).is_none(),
                "the previous day's result survived midnight"
            );
            assert!(held.reports.coverage(&fresh.key).is_none());
            assert!(held.reports.latest_error(&fresh.key).is_none());
            assert_ne!(
                Shown::version(&held),
                stamp,
                "the cleared report must be published before its replacement"
            );
        }
    }

    #[test]
    fn reattaching_reopens_a_terminal_query_without_losing_the_last_read() {
        let at = noon();
        let clock = Instant::now();
        for computers in [Computers::This, Computers::All] {
            let mut held = report_state(computers);
            let first = plan(&mut held, at, clock, EPOCH);
            let hourly = chart(&first);
            let served = served(computers);
            take_report(&mut held, hourly, Ok(served.clone()), EPOCH, at, ZONE);

            let due = clock + analytics::REREAD;
            let refresh = plan(&mut held, at, due, EPOCH);
            let hourly = chart(&refresh);
            let oversize = refusal("reply_too_large");
            take_report(&mut held, hourly, Err(oversize.clone()), EPOCH, at, ZONE);
            let fallback = plan(&mut held, at, due, EPOCH);
            let daily = chart(&fallback);
            assert_eq!(
                held.reports.get(&daily.key).unwrap().as_ref().ok(),
                Some(served.report())
            );
            take_report(&mut held, daily, Err(oversize.clone()), EPOCH, at, ZONE);
            assert_eq!(held.reports.latest_error(&daily.key), Some(&oversize));
            assert_eq!(held.reports.coverage(&daily.key), served.coverage());

            let stamp = Shown::version(&held);
            let reattached = plan(&mut held, at, due, EPOCH + 1);
            let new = chart(&reattached);
            assert_eq!(new.request, hourly.request);
            assert_eq!(Shown::version(&held), stamp);
            take_report(&mut held, daily, Ok(served.clone()), EPOCH + 1, at, ZONE);
            assert_eq!(Shown::version(&held), stamp);
            assert_eq!(held.reports.latest_error(&new.key), Some(&oversize));
            take_report(&mut held, new, Ok(served), EPOCH + 1, at, ZONE);
            assert!(held.reports.latest_error(&new.key).is_none());
        }
    }

    #[test]
    fn a_fall_back_day_does_not_change_the_query_until_local_midnight() {
        use chrono::{FixedOffset, LocalResult, NaiveDate, NaiveDateTime};

        #[derive(Clone)]
        struct FallBack;

        fn transition(hour: u32) -> NaiveDateTime {
            NaiveDate::from_ymd_opt(2026, 11, 1)
                .unwrap()
                .and_hms_opt(hour, 0, 0)
                .unwrap()
        }
        impl TimeZone for FallBack {
            type Offset = FixedOffset;

            fn from_offset(_: &Self::Offset) -> Self {
                Self
            }
            fn offset_from_local_date(&self, date: &NaiveDate) -> LocalResult<Self::Offset> {
                self.offset_from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
            }
            fn offset_from_local_datetime(&self, at: &NaiveDateTime) -> LocalResult<Self::Offset> {
                let earlier = FixedOffset::west_opt(4 * 3600).unwrap();
                let later = FixedOffset::west_opt(5 * 3600).unwrap();
                if *at < transition(1) {
                    LocalResult::Single(earlier)
                } else if *at < transition(2) {
                    LocalResult::Ambiguous(earlier, later)
                } else {
                    LocalResult::Single(later)
                }
            }
            fn offset_from_utc_date(&self, date: &NaiveDate) -> Self::Offset {
                self.offset_from_utc_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
            }
            fn offset_from_utc_datetime(&self, at: &NaiveDateTime) -> Self::Offset {
                FixedOffset::west_opt(if *at < transition(6) { 4 } else { 5 } * 3600).unwrap()
            }
        }

        let demand = Demand::shown();
        let zone = "America/New_York";
        let at = FallBack.from_local_datetime(&transition(0)).unwrap();
        let clock = Instant::now();
        let mut held = report_state(Computers::This);
        let (first, wait) = demand.poll_on(&mut held, at, zone, clock, EPOCH);
        assert_eq!(wait, Some(Duration::from_secs(25 * 3600)));
        let (same, wait) = demand.poll_on(
            &mut held,
            at + TimeDelta::hours(24),
            zone,
            clock + Duration::from_secs(24 * 3600),
            EPOCH,
        );
        assert!(
            same.reports.is_empty(),
            "the long day still has an hour left"
        );
        assert_eq!(wait, Some(Duration::from_secs(3600)));
        let next = demand
            .poll_on(
                &mut held,
                at + TimeDelta::hours(25),
                zone,
                clock + Duration::from_secs(25 * 3600),
                EPOCH,
            )
            .0;
        assert_eq!(next.reports.len(), first.reports.len());
        assert_eq!(
            chart(&next).request.params()["from_ms"].as_i64().unwrap()
                - chart(&first).request.params()["from_ms"].as_i64().unwrap(),
            25 * 3600 * 1000,
        );
    }

    #[test]
    fn two_windows_share_one_report_and_both_see_it_clear_at_midnight() {
        use crate::screen_tests::{
            settle,
            window_draws::{in_window, two_windows},
        };

        fn has_cards(rt: &rune::Runtime<App>) -> bool {
            rt.elements().iter().any(|el| {
                !el.exiting
                    && el
                        .key
                        .as_deref()
                        .is_some_and(|key| key.contains("-metric-"))
            })
        }

        let (mut rt, b) = two_windows();
        rt.update(|s, tx| {
            s.model.source = Source::Live;
            s.data
                .analytics
                .apply_shortcut(analytics::Shortcut::Tab(Tab::Overview));
            s.data.analytics.set_span(Span::Today);
            s.data.analytics.set_computers(Computers::All);
            s.open_view_keyed("Analytics", tx);
        });
        in_window(&mut rt, &b, |s, tx| s.open_view_keyed("Analytics", tx));
        let midnight = noon() + TimeDelta::hours(12);
        let at = midnight - TimeDelta::seconds(1);
        let clock = Instant::now();
        let poll = |s: &mut App, at, clock| {
            Demand::in_sight(s).poll_on(&mut s.data.analytics, at, ZONE, clock, EPOCH)
        };
        let (reads, wait) = poll(&mut rt.state, at, clock);
        assert_eq!(
            reads.reports.len(),
            5,
            "both windows share the same requests"
        );
        assert_eq!(wait, Some(Duration::from_secs(1)));
        for ask in &reads.reports {
            take_report(
                &mut rt.state.data.analytics,
                ask,
                Ok(served(Computers::All)),
                EPOCH,
                at,
                ZONE,
            );
        }
        settle(&mut rt, 3);
        assert!(has_cards(&rt));
        assert!(
            rt.with_window(&b, |w| {
                settle(w, 3);
                has_cards(w)
            })
            .unwrap()
        );
        let stamp = Shown::version(&rt.state.data.analytics);
        for _ in 0..3 {
            rt.frame(0.);
            rt.with_window(&b, |w| w.frame(0.)).unwrap();
            let (reads, wait) = poll(&mut rt.state, at, clock);
            assert!(reads.reports.is_empty());
            assert_eq!(
                wait,
                Some(Duration::from_secs(1)),
                "the idle poll must wake at midnight"
            );
        }

        in_window(&mut rt, &b, |s, tx| s.open_view_keyed("Rooms", tx));
        let (reads, wait) = Demand::visible(&rt.state, Some(b.as_str())).poll_on(
            &mut rt.state.data.analytics,
            at,
            ZONE,
            clock,
            EPOCH,
        );
        assert!(reads.reports.is_empty() && wait.is_none());
        assert!(Demand::visible(&rt.state, crate::state::FIRST).visible);
        assert_eq!(Shown::version(&rt.state.data.analytics), stamp);
        settle(&mut rt, 2);
        assert!(
            has_cards(&rt),
            "changing one window must not clear the other"
        );

        in_window(&mut rt, &b, |s, tx| s.open_view_keyed("Analytics", tx));
        let (next, _) = poll(&mut rt.state, midnight, clock + Duration::from_secs(1));
        assert_eq!(next.reports.len(), 5);
        assert_ne!(Shown::version(&rt.state.data.analytics), stamp);
        settle(&mut rt, 3);
        assert!(
            !has_cards(&rt),
            "the first window still shows its earlier figures"
        );
        assert!(
            !rt.with_window(&b, |w| {
                settle(w, 3);
                has_cards(w)
            })
            .unwrap(),
            "the second window still shows its earlier figures"
        );
    }
}
