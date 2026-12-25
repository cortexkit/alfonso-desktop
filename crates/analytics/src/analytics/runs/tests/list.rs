//! The words around the Runs table.

use chrono::NaiveDate;

use super::{amount, list, totals};
use crate::analytics::range::Dates;
use crate::analytics::runs::list::{count, running, title, totals_label, totals_words, work};

fn day(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, month, day).unwrap()
}

#[test]
fn the_popover_title_says_the_dates_shown() {
    let dates = |first, last| Dates { first, last };
    assert_eq!(
        title(dates(day(11, 22), day(11, 28))),
        "Usage from 22 to 28 November"
    );
    assert_eq!(
        title(dates(day(11, 30), day(12, 2))),
        "Usage from 30 November to 2 December"
    );
    assert_eq!(
        title(dates(day(11, 28), day(11, 28))),
        "Usage on 28 November"
    );
    let new_year = NaiveDate::from_ymd_opt(2027, 1, 2).unwrap();
    assert_eq!(
        title(dates(day(12, 30), new_year)),
        "Usage from 30 December 2026 to 2 January 2027"
    );
}

#[test]
fn the_totals_line_is_a_total_only_when_its_cost_is_whole() {
    assert_eq!((count(1), count(17)), ("1 run".into(), "17 runs".into()));
    let mut whole = totals();
    whole.executions = 2;
    whole.cost = vec![amount("USD", 40_000_000)];
    assert_eq!(totals_label(&whole, false), "Total");
    assert_eq!(totals_words(&whole), ["2 runs"]);
    assert_eq!(running(&whole), None);
    // A row this app couldn't read leaves the totals known only in part.
    assert_eq!(totals_label(&whole, true), "Known cost");
    // So do measurements still waiting for a price.
    let mut pending = whole.clone();
    pending.pending_measurements = 3;
    assert_eq!(totals_label(&pending, false), "Known cost");
    let mut busy = whole;
    busy.running = 2;
    assert_eq!(running(&busy).as_deref(), Some("2 running"));
    assert_eq!(totals_words(&busy), ["2 runs", "Running costs can change"]);
}

#[test]
fn the_work_cell_names_the_work_and_its_task_or_says_a_dash() {
    let page = list(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/usage-runs-v2/list-first-page.json"
    )));
    let mut row = page.rows[0].clone();
    row.attribution.workload = Some("sidekick".into());
    row.attribution.task = Some("prefrontal.sidekick.gather".into());
    assert_eq!(work(&row), ("Sidekick".into(), Some("Gather".into())));
    row.attribution.task = None;
    assert_eq!(work(&row), ("Sidekick".into(), None));
    row.attribution.workload = None;
    row.attribution.task = Some("orphan".into());
    assert_eq!(work(&row), ("\u{2014}".into(), None));
}
