//! The same recorded table before, during and after a delayed date step.

use std::time::{Duration, Instant};

use alfonso_core::analytics::{Span, Tab, spend};
use alfonso_core::wire::analytics::report::{Grouping, Report, report};
use chrono::{NaiveDate, TimeZone};

use crate::state::App;

pub(crate) fn day(day: u32) -> Span {
    let date = NaiveDate::from_ymd_opt(2026, 12, day).expect("December date");
    Span::Custom {
        first: date,
        last: date,
    }
}

pub(crate) fn picture(s: &mut App, overview: bool, phase: u8) {
    super::analytics_explore_scene(s);
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    let at = s.zone().with_ymd_and_hms(2026, 12, 25, 12, 0, 0).unwrap();
    s.panes.analytics.replay_at = Some(at);
    let clock = Instant::now();
    let held = &mut s.data.analytics;
    if overview {
        held.tab = Tab::Overview;
    }
    held.metric = spend::Metric::Calls;
    held.set_span(day(24));
    for ask in held.begin_reads(at, "UTC", clock).reports {
        held.reports.apply(&ask, Ok(reply(&ask, false)));
    }
    held.advance_display(at, clock);
    if phase == 0 {
        return;
    }
    held.set_span(day(23));
    let reads = held.begin_reads(at, "UTC", clock).reports;
    held.advance_display(at, clock);
    if phase == 2 {
        for ask in reads {
            held.reports.apply(&ask, Ok(reply(&ask, true)));
        }
    }
    held.advance_display(at, clock + Duration::from_millis(150));
}

pub(crate) fn reply(ask: &spend::ReportAsk, earlier: bool) -> Report {
    let bytes = match ask.key.groups.as_slice() {
        [Grouping::Workload] => {
            include_bytes!("../../fixtures/analytics-reads-v4/attribution-workload.json").as_slice()
        }
        [Grouping::ProjectId] => {
            include_bytes!("../../fixtures/analytics-reads-v4/attribution-project-id.json")
                .as_slice()
        }
        [Grouping::Alfonso] => {
            include_bytes!("../../fixtures/analytics-reads-v4/attribution-alfonso.json").as_slice()
        }
        _ => include_bytes!("../../fixtures/analytics-reads-v4/attribution-alfonso-model.json")
            .as_slice(),
    };
    let mut report = report(bytes).expect("recorded report");
    let params = ask.request.params();
    let start = params["from_ms"].as_i64().expect("report start");
    for (i, row) in report.rows.iter_mut().enumerate() {
        // Put the recorded rows in different hours of the day the scene shows.
        row.bucket_start_ms = start + (i % 24) as i64 * 3_600_000;
        row.bucket_end_ms = row.bucket_start_ms + 3_600_000;
        if earlier {
            row.amounts.events_total *= 2;
        }
    }
    if earlier {
        for total in &mut report.totals {
            total.events_total *= 2;
        }
    }
    report.first_recorded_ms = None;
    report
}
