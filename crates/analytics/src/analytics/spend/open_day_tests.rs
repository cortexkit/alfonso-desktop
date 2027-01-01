//! The figures while the day is still going on. A plan's fee is spread over a
//! day's calls only once that day has ended, so for anybody who used a plan
//! today, every span that ends today is short of a fee. The recorded samples
//! are of 1970, where no day is open.

use super::*;
use crate::wire::analytics::ScopedHistory;
use crate::wire::analytics::report::{report as wire_report, report_scoped};
use chrono::FixedOffset;

const HOUR: i64 = 60 * 60 * 1000;
const DAY: i64 = 24 * HOUR;

/// The calls of one model in one bucket: what they would have cost at list
/// price and what they did cost, in cents. The cost is None while the plan's
/// fee is still to come.
#[derive(Clone, Copy)]
struct Work {
    model: &'static str,
    start: i64,
    length: i64,
    list: i64,
    cost: Option<i64>,
}

fn work(model: &'static str, start: i64, list: i64, cost: Option<i64>) -> Work {
    Work {
        model,
        start,
        length: DAY,
        list,
        cost,
    }
}

fn ms(text: &str) -> i64 {
    DateTime::parse_from_rfc3339(text)
        .unwrap()
        .timestamp_millis()
}

fn december(day: i64) -> i64 {
    ms("2026-12-01T00:00:00Z") + (day - 1) * DAY
}

/// Christmas Day, a few minutes past two.
fn now() -> DateTime<Zone> {
    Zone::Utc.at(december(25) + 14 * HOUR + 5 * 60_000).unwrap()
}

/// `work` as Astrocyte serves it: a row each, and their total.
fn served(work: &[Work]) -> Report {
    let mut report = wire_report(fixture_bytes!("analytics-reads-v7/plan.json")).unwrap();
    let sample = report.rows[0].clone();
    let nanos = |cents: i64| cents * 10_000_000;
    report.rows = work
        .iter()
        .map(|work| {
            let mut row = sample.clone();
            row.bucket_start_ms = work.start;
            row.bucket_end_ms = work.start + work.length;
            row.groups
                .insert(Grouping::Model, Some(work.model.to_owned()));
            row.groups
                .insert(Grouping::Harness, Some("broca".to_owned()));
            row.amounts.list_value.as_mut().unwrap().nanos = nanos(work.list);
            let deduced = row.amounts.deduced.as_mut().unwrap();
            deduced.nanos = nanos(work.cost.unwrap_or(0));
            deduced.pending_days = u64::from(work.cost.is_none());
            row
        })
        .collect();
    let count = work.len() as u64;
    let total = &mut report.totals[0];
    total.events_total = 2 * count;
    total.tokens.input = Some(200 * count);
    total.tokens.output = Some(100 * count);
    total.list_value.as_mut().unwrap().nanos = nanos(work.iter().map(|work| work.list).sum());
    let deduced = total.deduced.as_mut().unwrap();
    deduced.nanos = nanos(work.iter().filter_map(|work| work.cost).sum());
    deduced.pending_days = u64::from(work.iter().any(|work| work.cost.is_none()));
    report
}

fn hold(held: &mut Analytics, key: ReportKey, report: Report, by_day: Option<ByDay>) {
    held.reports.by.entry(key).or_default().answer = Some(Arc::new(Answer {
        bytes: 0,
        result: Ok(report),
        coverage: None,
        by_day,
        alone: false,
    }));
}

/// The Overview by model over `span`, comparing with the period before.
fn compared_with(span: Span, work: &[Work], before: &[Work], by_day: Option<ByDay>) -> Analytics {
    let mut held = Analytics {
        span,
        compare: true,
        ..Analytics::this_computer()
    };
    let model = vec![Grouping::Model];
    let main = held.key(model.clone(), false, RowUse::Buckets);
    let line = held.key(Vec::new(), true, RowUse::Buckets);
    let split = held.key(model, true, RowUse::Buckets);
    hold(&mut held, main, served(work), by_day);
    hold(&mut held, line, served(before), by_day);
    hold(&mut held, split, served(before), by_day);
    held
}

fn shown(held: &Analytics) -> Overview<'_> {
    match overview(held, &Names::default(), &Default::default(), false, now()) {
        Ok(view) => view,
        Err(notice) => panic!("{}", notice.words()),
    }
}

fn comparison(card: &MetricCard) -> Option<&str> {
    card.comparison.as_ref().map(|(words, _)| words.as_str())
}

/// A plan of $6.45 a day used evenly: six days that have ended and today,
/// against the same seven days a week earlier until the same time of day.
fn an_even_plan() -> (Vec<Work>, Vec<Work>) {
    let mut week: Vec<Work> = (19..25)
        .map(|day| work("opus", december(day), 1000, Some(645)))
        .collect();
    let mut before: Vec<Work> = (12..18)
        .map(|day| work("opus", december(day), 1000, Some(645)))
        .collect();
    week.push(work("opus", december(25), 300, None));
    before.push(work("opus", december(18), 600, Some(387)));
    (week, before)
}

#[test]
fn a_fee_still_to_come_never_reads_as_a_drop() {
    let (week, before) = an_even_plan();
    let held = compared_with(Span::Week, &week, &before, None);
    let view = shown(&held);
    // The card says what the whole span is known to have cost, and the
    // percentage compares the six days that are over with the six before.
    assert_eq!(view.cards[0].label, "Deduced cost: at least about $38.70");
    assert_eq!(comparison(&view.cards[0]), Some("+0% vs before"));
    assert_eq!(comparison(&view.cards[4]), Some("+0% vs before"));

    // Yesterday's fee can be missing too, where the UTC day ends late in the
    // local one. Then no day-by-day comparison of the cost is fair.
    let mut late = week.clone();
    late[5].cost = None;
    let held = compared_with(Span::Week, &late, &before, None);
    let view = shown(&held);
    assert_eq!(comparison(&view.cards[0]), None);
    assert_eq!(comparison(&view.cards[4]), Some("+0% vs before"));

    // Today by the hour: the hours are over, their fee isn't in.
    let hour = |start, cost| Work {
        length: HOUR,
        ..work("opus", start, 100, cost)
    };
    let held = compared_with(
        Span::Today,
        &[hour(december(25) + 9 * HOUR, None)],
        &[hour(december(24) + 9 * HOUR, Some(645))],
        None,
    );
    let view = shown(&held);
    assert_eq!(view.cards[0].label, "Deduced cost: Not yet valued");
    assert_eq!(comparison(&view.cards[0]), None);
    assert_eq!(comparison(&view.cards[4]), Some("+0% vs before"));
}

#[test]
fn comparing_a_long_span_leaves_its_cards_as_they_were() {
    let quarter = [
        work("opus", ms("2026-10-01T00:00:00Z"), 0, Some(178_000)),
        work("opus", december(25), 0, Some(6_000)),
    ];
    let before = [work("opus", ms("2026-08-01T00:00:00Z"), 0, Some(89_000))];
    let mut held = compared_with(Span::Quarter, &quarter, &before, None);
    let labels = |held: &Analytics| shown(held).cards.map(|card| card.label);
    let compared = labels(&held);
    assert_eq!(compared[0], "Deduced cost: about $1,840");
    // Today is only left out of the percentage: $1,780 against $890.
    assert_eq!(comparison(&shown(&held).cards[0]), Some("+100% vs before"));
    held.compare = false;
    assert_eq!(labels(&held), compared);
}

#[test]
fn a_saving_is_shown_until_the_last_day_whose_fee_is_in() {
    let (week, before) = an_even_plan();
    let held = compared_with(Span::Week, &week, &before, None);
    let view = shown(&held);
    let saved = &view.cards[3];
    assert!(saved.valued);
    assert_eq!(
        saved.label, "Saved by plans: about $21.30, until 24 Dec",
        "six days of $10.00 at list price for $6.45"
    );
    assert_eq!(saved.until.as_deref(), Some("until 24 Dec"));
    assert_eq!(comparison(saved), Some("+0% vs before"));
    assert!(view.cards[0].until.is_none(), "the cost says at least");
    let note = "A plan’s fee for today is added when the day has ended, at 00:00.";
    assert_eq!(view.valuation_notes, [note]);

    // Today alone has no day whose fee is in.
    let held = compared_with(Span::Today, &week[6..], &before[6..], None);
    let view = shown(&held);
    assert_eq!(view.cards[3].label, "Saved by plans: Not yet valued");
    assert!(view.cards[3].until.is_none());
    assert_eq!(view.valuation_notes, [note]);

    // Nothing is missing from days that are over.
    let ended = Span::Custom {
        first: NaiveDate::from_ymd_opt(2026, 12, 19).unwrap(),
        last: NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(),
    };
    let held = compared_with(ended, &week[..6], &before[..6], None);
    let view = shown(&held);
    assert_eq!(view.cards[3].label, "Saved by plans: about $21.30");
    assert!(view.valuation_notes.is_empty());
}

/// Astrocyte's days are UTC's, and the computer's are its own.
#[test]
fn the_days_still_short_of_a_fee_follow_the_computers_time_zone() {
    let berlin = DateTime::parse_from_rfc3339("2026-12-25T14:00:00+01:00").unwrap();
    let today = served(&[work("opus", ms("2026-12-25T00:00:00+01:00"), 300, None)]);
    assert_eq!(
        fee_note(&today, &berlin).as_deref(),
        Some("A plan’s fee for today is added when the day has ended, at 01:00.")
    );
    // At ten in the morning in California, the UTC day began yesterday at
    // four in the afternoon and ends today at four.
    let california: DateTime<FixedOffset> =
        DateTime::parse_from_rfc3339("2026-12-24T10:00:00-08:00").unwrap();
    let days = served(&[
        work("opus", ms("2026-12-22T00:00:00-08:00"), 1000, Some(645)),
        work("opus", ms("2026-12-23T00:00:00-08:00"), 1000, None),
        work("opus", ms("2026-12-24T00:00:00-08:00"), 1000, None),
    ]);
    let (part, last) = settled_part(&days, Span::Week, &california).unwrap();
    assert_eq!(part.amount(Metric::Saved, "USD"), Some(3.55));
    assert_eq!(last, NaiveDate::from_ymd_opt(2026, 12, 22).unwrap());
    assert_eq!(
        fee_note(&days, &california).as_deref(),
        Some("A plan’s fee for today is added when the day has ended, at 16:00.")
    );
}

/// Explore's table of models by program over `work`, and the Overview's cards
/// over the same.
fn explored(metric: Metric, work: &[Work]) -> (ExploreTable, [MetricCard; 6]) {
    let mut held = compared_with(Span::Week, work, &[], None);
    let cards = shown(&held).cards;
    held.metric = metric;
    held.explore = Some((Grouping::Model, Grouping::Harness));
    let key = held.explore_key();
    hold(&mut held, key, served(work), None);
    match explore(&held, &Names::default(), &Default::default(), false).table {
        Ok(table) => (table, cards),
        Err(notice) => panic!("{}", notice.words()),
    }
}

#[test]
fn explore_never_says_that_unvalued_work_cost_nothing() {
    let today = work("opus", december(25), 300, None);
    let (table, _) = explored(Metric::Deduced, &[today]);
    let cell = &table.rows[0].cells[0];
    for figure in [&cell.value, &table.rows[0].total, &table.column_totals[0]] {
        assert_eq!(figure.words, "—");
        assert_eq!(figure.help, Some("Not yet valued"));
        assert_eq!(figure.spoken(), "Not yet valued");
    }
    assert!(cell.label.ends_with(": Not yet valued"), "{}", cell.label);
    assert_eq!(cell.weight, None);
    assert_eq!(table.total, "Not yet valued");
    assert_eq!(table.path.figure, "Not yet valued");

    // With one day's fee in, every sum says that it is only a part.
    let ended = work("opus", december(24), 1000, Some(645));
    let (table, _) = explored(Metric::Deduced, &[ended, today]);
    assert_eq!(table.rows[0].cells[0].value.words, "≥ $6.45");
    assert_eq!(table.rows[0].total.words, "≥ $6.45");
    assert_eq!(table.column_totals[0].words, "≥ $6.45");
    assert_eq!(table.total, "≥ $6.45");
    assert_eq!(table.path.label, "Total: at least $6.45");
}

#[test]
fn a_plan_that_cost_more_than_it_saved_counts_in_explores_totals() {
    let (table, cards) = explored(
        Metric::Saved,
        &[
            work("opus", december(23), 100_000, Some(10_000)),
            work("gemini", december(23), 2_000, Some(20_000)),
        ],
    );
    assert_eq!(cards[3].label, "Saved by plans: about $720.00");
    assert_eq!(table.total, "≈ $720.00", "the card's figure");
    assert_eq!(table.column_totals[0].words, "≈ $720.00");
    let gemini = &table.rows[1];
    assert_eq!(gemini.heading.name, "gemini");
    assert_eq!(gemini.cells[0].value.words, "≈ −$180.00");
    assert_eq!(gemini.total.words, "≈ −$180.00");
    assert_eq!(gemini.cells[0].weight, None, "a loss isn't shaded");
}

#[test]
fn the_chart_says_which_days_are_not_valued_yet() {
    let ended = work("opus", december(24), 1000, Some(645));
    let today = work("opus", december(25), 300, None);
    let by_key = work("haiku", december(25), 40, Some(40));
    let tooltip = |days: &[Work], day: usize| {
        let mut held = compared_with(Span::Week, days, &[], None);
        held.compare = false;
        let view = shown(&held);
        view.chart.slots[day].bar.as_ref().unwrap().tooltip.clone()
    };
    assert_eq!(
        tooltip(&[ended, today], 5),
        "24 Dec: ≈ $6.45\nopus: ≈ $6.45"
    );
    assert_eq!(tooltip(&[ended, today], 6), "25 Dec: Not yet valued");
    assert_eq!(
        tooltip(&[ended, today, by_key], 6),
        "25 Dec: at least ≈ $0.40\nopus: Not yet valued\nhaiku: ≈ $0.40"
    );
}

#[test]
fn the_biggest_changes_count_losses_and_leave_out_what_is_not_valued() {
    // A plan that cost $50 more than it saved now costs $100 more.
    let mut held = compared_with(
        Span::Week,
        &[work("opus", december(24), 0, Some(10_000))],
        &[work("opus", december(17), 0, Some(5_000))],
        None,
    );
    held.metric = Metric::Saved;
    let view = shown(&held);
    let rows = view.changes.body.as_ref().expect("a saving that fell");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].from_to, "≈ −$50.00 → ≈ −$100.00");
    assert_eq!(rows[0].value, "≈ −$50.00");
    assert!(matches!(rows[0].tone, Tone::Warning));

    let held = compared_with(
        Span::Week,
        &[work("opus", december(24), 1000, None)],
        &[work("opus", december(17), 1000, Some(645))],
        None,
    );
    let view = shown(&held);
    assert!(
        matches!(view.changes.body, Err(Notice::Empty("Not yet valued"))),
        "a missing fee is neither a drop nor nothing moving"
    );
}

/// India, Adelaide and Newfoundland are half an hour off the whole hours that
/// Astrocyte counts.
#[test]
fn a_time_zone_with_a_half_hour_reads_single_days_by_the_day() {
    let at = DateTime::parse_from_rfc3339("2026-12-25T14:05:00+05:30").unwrap();
    let clock = Instant::now();
    let key = ReportKey {
        computers: Computers::This,
        span: Span::Today,
        previous: false,
        groups: vec![Grouping::Model],
        origin: Some(Origin::CortexKit),
        filters: vec![],
        row_use: RowUse::Buckets,
        worker_folders: false,
    };
    let zone = "Asia/Kolkata";
    let mut reports = Reports::default();
    let hourly = reports.begin_at(&key, at, zone, clock).unwrap();
    assert_eq!(hourly.request.grain(), Grain::Hour);
    let refusal = wire_report(fixture_bytes!(
        "analytics-reads-v7/hour-timezone-unsupported.json"
    ))
    .unwrap_err();
    reports.apply_with_day_fallback(&hourly, Err(refusal));
    assert!(reports.get(&key).is_none(), "the refusal isn't shown");
    let daily = reports.begin_at(&key, at, zone, clock).unwrap();
    assert_eq!(daily.request, hourly.request.by_day());
    let today = served(&[work("opus", ms("2026-12-25T00:00:00+05:30"), 300, Some(20))]);
    reports.apply_with_day_fallback(&daily, Ok(today));
    assert!(matches!(reports.get(&key), Some(Ok(_))));
    assert_eq!(reports.by_day(&key), Some(ByDay::Zone));
    let again = reports.begin_at(&key, at, zone, clock + REREAD).unwrap();
    assert_eq!(
        again.request.grain(),
        Grain::Day,
        "hours aren't tried again"
    );
}

#[test]
fn only_the_day_in_progress_cannot_be_compared_by_the_day() {
    let days = [
        work("opus", december(23), 1000, Some(500)),
        work("opus", december(24), 1000, Some(645)),
        work("opus", december(25), 300, Some(20)),
    ];
    let zone = Some(ByDay::Zone);
    let held = compared_with(Span::Today, &days[2..], &days[1..2], zone);
    let view = shown(&held);
    assert_eq!(view.cards[0].label, "Deduced cost: about $0.20");
    assert!(view.cards.iter().all(|card| card.comparison.is_none()));
    let why = "Compare needs figures by the hour, which this computer’s time zone doesn’t allow.";
    assert_eq!(view.chart.compare.why_not, Some(why));
    assert!(view.chart.previous.is_empty() && view.chart.previous_legend.is_none());
    assert_eq!(
        view.grain_note,
        Some("Shown by the day: this computer’s time zone can’t be counted by the hour.")
    );
    assert!(matches!(view.changes.body, Err(Notice::Empty(said)) if said == why));

    // Yesterday is a whole day, and so is the one before it.
    let held = compared_with(Span::Yesterday, &days[1..2], &days[..1], zone);
    let view = shown(&held);
    assert_eq!(comparison(&view.cards[0]), Some("+29% vs before"));
    assert_eq!(view.chart.compare.why_not, None);
    let rows = view.changes.body.as_ref().expect("two whole days");
    assert_eq!(rows[0].value, "≈ +$1.45");
}

fn unlisted() -> Failure {
    Failure::Refused {
        code: "fleet_unavailable".into(),
        message: "no roster".into(),
        detail: None,
    }
}

fn fleet_reply(name: &str) -> Vec<u8> {
    let cases: serde_json::Value =
        serde_json::from_slice(fixture_bytes!("analytics-fleet-v1/cases.json")).unwrap();
    let case = cases["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == name)
        .unwrap();
    serde_json::to_vec(&case["exchanges"][0]["reply"]).unwrap()
}

/// All computers are what the place opens on, so a list of them that can't
/// be read must not cost the person their own computer's figures.
#[test]
fn this_computers_figures_stand_in_while_the_others_cannot_be_listed() {
    let at = Zone::Utc.at(december(25)).unwrap();
    let clock = Instant::now();
    let mut held = Analytics {
        tab: Tab::Explore,
        ..Analytics::default()
    };
    let begin = |held: &mut Analytics, clock| {
        let mut reads = held.begin_reads_on(at, "UTC", clock, 8).reports;
        assert_eq!(reads.len(), 1);
        reads.remove(0)
    };
    let says = |held: &Analytics| {
        let view = explore(held, &Names::default(), &Default::default(), false);
        assert!(view.table.is_ok());
        view.computers.map(|line| line.words)
    };
    let all = begin(&mut held, clock);
    assert_eq!(all.request.scope(), Computers::All);
    assert!(!held.apply_report_at(&all, Err(unlisted()), 8, at, "UTC"));
    let alone = begin(&mut held, clock);
    assert_eq!(
        alone.request,
        all.request.clone().computers(Computers::This),
        "the same figures of this computer, at once"
    );
    let local = || {
        report_scoped(
            fixture_bytes!("analytics-reads-v4/attribution-alfonso-model.json"),
            Computers::This,
        )
    };
    assert!(held.apply_report_at(&alone, local(), 8, at, "UTC"));
    let words = "Only this computer: the list of your computers couldn’t be read.";
    assert_eq!(says(&held).as_deref(), Some(words));

    // The next read asks for all again, and an answer takes the line away.
    let again = begin(&mut held, clock + REREAD);
    assert_eq!(again.request.scope(), Computers::All);
    let everyone = report_scoped(&fleet_reply("peer-offline"), Computers::All);
    assert!(held.apply_report_at(&again, everyone, 8, at, "UTC"));
    let partial = "Not included: Desktop is offline.";
    assert_eq!(says(&held).as_deref(), Some(partial));

    // Figures of every computer aren't given up for this one's.
    let later = begin(&mut held, clock + 2 * REREAD);
    assert!(held.apply_report_at(&later, Err(unlisted()), 8, at, "UTC"));
    let view = explore(&held, &Names::default(), &Default::default(), false);
    assert!(view.table.is_ok());
    assert!(
        view.stale
            .unwrap()
            .starts_with("Showing the last read. The latest failed: ")
    );
    assert_eq!(view.computers.unwrap().words, partial);
}

#[test]
fn quota_readings_of_this_computer_stand_in_too() {
    let at = Zone::Utc.at(december(25)).unwrap();
    let clock = Instant::now();
    let mut held = Analytics {
        tab: Tab::Plans,
        ..Analytics::default()
    };
    let all = held
        .begin_reads_on(at, "UTC", clock, 8)
        .quota_scoped
        .unwrap();
    assert_eq!(all.computers, Computers::All);
    assert!(!held.apply_quota_at(all, Err(unlisted()), 8, at, "UTC"));
    let alone = held
        .begin_reads_on(at, "UTC", clock, 8)
        .quota_scoped
        .unwrap();
    assert_eq!(alone.computers, Computers::This);
    let local: ScopedHistory = crate::wire::analytics::history_scoped(
        fixture_bytes!("analytics-quota-history-v2/history-hour.json"),
        Computers::This,
    )
    .unwrap();
    assert!(held.apply_quota_at(alone, Ok(local), 8, at, "UTC"));
    assert_eq!(
        crate::analytics::quota_computers(&held, &Default::default()).map(|line| line.words),
        Some("Only this computer: the list of your computers couldn’t be read.".into())
    );
    let next = held
        .begin_reads_on(at, "UTC", clock + REREAD, 8)
        .quota_scoped
        .unwrap();
    assert_eq!(next.computers, Computers::All);
}

/// A finished project has figures and no Fonso, so only the list of projects
/// has its name. A name the fleet has stays.
#[test]
fn projects_no_fonso_works_in_are_named_from_the_list_of_projects() {
    let listing: crate::wire::projects::Listing = serde_json::from_value(serde_json::json!({
        "projects": [
            {"projectId": "pj-done", "name": "Bakery"},
            {"projectId": "pj-open", "name": "An older name"},
        ],
        "workspaces": [{"workspaceId": "ws-done", "name": "Autumn"}],
    }))
    .unwrap();
    let mut names = Names::default();
    names.projects.insert("pj-open".into(), "Website".into());
    let names = names.with_listed(Some(&listing));
    let said = |grouping, id: &str| display(grouping, &Key::Named(id.into()), &names);
    assert_eq!(said(Grouping::ProjectId, "pj-done"), "Bakery");
    assert_eq!(said(Grouping::ProjectId, "pj-open"), "Website");
    assert_eq!(said(Grouping::Workspace, "ws-done"), "Autumn");
    assert_eq!(said(Grouping::ProjectId, "pj-gone"), "pj-gone");
}
