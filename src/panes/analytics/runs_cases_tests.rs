//! The Runs tab's figures as a window draws them over the made-up cases in
//! [`super::runs_cases`]: each currency on its own line in the service's
//! order, amounts at the edges of a cent, every way a cost cell reads, and
//! no cache share worked out from a missing count.

use rune::Runtime;

use super::runs::run_key;
use super::runs_cases;
use crate::screen_tests::{rect_of, settle, window_of};
use crate::source::runs_tab;
use crate::state::{App, FIRST};
use crate::views::Component;

const SIZE: (f32, f32) = (1400., 1000.);

fn window(scene: fn(&mut App)) -> (Runtime<App>, u64) {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| scene(s));
    settle(&mut rt, 4);
    let pane = rt
        .state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .expect("Analytics is shown")
        .0;
    (rt, pane)
}

/// The words drawn in row `at` of the list, top to bottom and then left
/// to right, so a cell's lines read in their order.
fn row_words(rt: &Runtime<App>, pane: u64, at: usize) -> Vec<String> {
    let s = &rt.state;
    let listing = runs_tab::window(s, s.windows.first_id())
        .and_then(|runs| runs.listing())
        .expect("the list is read");
    assert!(listing.failure().is_none(), "the made-up page reads");
    let key = run_key(pane, &listing.rows().nth(at).expect("the row").key);
    let [x, y, w, h] = rect_of(rt, &key)
        .or_else(|| rect_of(rt, &format!("{key}-row")))
        .unwrap_or_else(|| panic!("row {at} is drawn"));
    let mut words: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.visible[2] > 0. && e.visible[3] > 0.)
        .filter_map(|e| {
            let [ex, ey, ew, eh] = e.rect;
            let inside = ex >= x - 0.5 && ey >= y - 0.5 && ex + ew <= x + w + 0.5;
            if !inside || ey + eh > y + h + 0.5 {
                return None;
            }
            Some((e.rect, e.text?))
        })
        .collect();
    words.sort_by(|(a, _), (b, _)| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])));
    words.into_iter().map(|(_, words)| words).collect()
}

/// Whether `first` is drawn above `second` within row `at`.
fn above(rt: &Runtime<App>, pane: u64, at: usize, first: &str, second: &str) -> bool {
    let words = row_words(rt, pane, at);
    let place = |w: &str| words.iter().position(|held| held == w);
    matches!((place(first), place(second)), (Some(a), Some(b)) if a < b)
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Whether some words drawn hold `words`: the note under the totals keeps
/// its parts apart, or together on one line, as the width allows.
fn said(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
}

#[test]
fn each_currency_keeps_its_own_line_in_the_services_order_without_conversion() {
    let (rt, pane) = window(runs_cases::amounts);
    // Less than a cent, and a single nano, are not rounded to nothing.
    assert!(row_words(&rt, pane, 0).contains(&"<$0.01".to_owned()));
    assert!(row_words(&rt, pane, 6).contains(&"<$0.01".to_owned()));
    // Thousands drop the cents, as Analytics formats them everywhere.
    assert!(row_words(&rt, pane, 1).contains(&"$12,346".to_owned()));
    // Two currencies, in the order each row gives them.
    assert!(above(&rt, pane, 2, "$0.25", "EUR 1.20"));
    assert!(above(&rt, pane, 3, "EUR 0.08", "$0.01"));
    let yen = row_words(&rt, pane, 4);
    assert!(yen.contains(&"JPY 1,234".to_owned()), "{yen:?}");
    assert!(
        !yen.iter().any(|words| words.starts_with('\u{2248}')),
        "no deduced cost: {yen:?}"
    );
    // A recorded zero is a zero, and a credit keeps its sign.
    assert!(row_words(&rt, pane, 5).contains(&"$0.00".to_owned()));
    let credit = row_words(&rt, pane, 7);
    assert!(credit.contains(&"\u{2212}$0.25".to_owned()), "{credit:?}");
    // The totals list each currency too, and the plan fee no call carried
    // keeps its line at zero.
    for words in ["EUR 1.28", "JPY 1,234", "Unallocated plan fees"] {
        assert!(shows(&rt, words), "{words}");
    }
    assert!(said(&rt, "Deduced cost covers 14 of 16 calls"));
}

#[test]
fn every_way_a_cost_reads_is_drawn_as_its_own_words() {
    let (rt, pane) = window(runs_cases::coverage);
    let has = |at: usize, words: &str| row_words(&rt, pane, at).iter().any(|held| held == words);
    assert!(has(0, "Partly covered"), "a plan covered some calls");
    assert!(has(1, "Plan"), "a plan covered every call");
    assert!(has(2, "Plan"), "every call covered, with a recorded zero");
    assert!(has(3, "$0.00"), "a recorded zero with no plan");
    assert!(
        above(&rt, pane, 4, "$0.30", "Known cost"),
        "a charge a whole plan contradicts is kept and qualified"
    );
    assert!(has(5, "No calls yet"));
    assert!(has(6, "No calls in range"));
    assert!(has(7, "\u{2014}"), "nothing to go on");
    assert!(has(8, "2 days pending"));
    assert!(has(9, "1 day pending"));
    for words in [
        "3 measurements awaiting prices",
        "1 unpriced measurement",
        "Deduced cost covers 15 of 21 calls",
    ] {
        assert!(said(&rt, words), "{words}");
    }
}

#[test]
fn a_missing_token_count_leaves_no_cache_share() {
    let (rt, pane) = window(runs_cases::cache);
    let share = |at: usize| {
        row_words(&rt, pane, at)
            .into_iter()
            .find(|words| words.ends_with('%') || words == "\u{2014}")
    };
    assert_eq!(share(0).as_deref(), Some("0%"), "nothing read from cache");
    assert_eq!(share(1).as_deref(), Some("100%"), "all read from cache");
    for (at, why) in [
        (2, "no tokens at all"),
        (3, "no input count"),
        (4, "no cache read count"),
        (5, "no cache write count"),
    ] {
        assert_eq!(share(at).as_deref(), Some("\u{2014}"), "{why}");
    }
    assert_eq!(share(6).as_deref(), Some("30%"));
    assert_eq!(
        share(7).as_deref(),
        Some("40%"),
        "writes kept for five minutes and an hour are not counted twice"
    );
    assert!(shows(
        &rt,
        alfonso_core::analytics::runs::cost::SOME_UNAVAILABLE
    ));
}
