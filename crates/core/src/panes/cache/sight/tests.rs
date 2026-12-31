use std::collections::HashSet;

use super::*;
use crate::panes::cache::tests::step;

/// `turns` turns of ten steps each, numbered from 1, with `edge` before them.
fn ledger(turns: u64, edge: Edge) -> Ledger {
    let steps = (0..turns * 10)
        .map(|n| step(n + 1, Some(&format!("run-{}", n / 10)), 100, 90))
        .collect();
    Ledger::live(None, Default::default(), steps, Some(edge))
}

struct Page {
    ledger: Ledger,
    rows: Rows,
    sight: Sight,
}

impl Page {
    /// A page whose table shows six rows and whose chart has room for
    /// thirty bars.
    fn open(ledger: Ledger, opened: &[u64]) -> Self {
        let rows = Rows::new(&ledger, &opened.iter().copied().collect::<HashSet<_>>());
        let mut page = Self {
            ledger,
            rows,
            sight: Sight::default(),
        };
        page.chart();
        page.scroll_to(0);
        page
    }

    fn chart(&mut self) -> Range<usize> {
        self.sight.chart_of(&self.ledger, 30)
    }

    fn scroll_to(&mut self, top: usize) -> bool {
        self.sight.saw(&self.ledger, &self.rows, top..top + 6)
    }

    fn wants(&self) -> bool {
        self.sight.wants_older(&self.ledger, &self.rows)
    }
}

#[test]
fn the_chart_ends_at_the_topmost_turn_in_sight() {
    let mut page = Page::open(ledger(100, Edge::More), &[]);
    assert_eq!(page.chart(), 970..1000);
    assert!(!page.sight.moved_back());
    assert!(page.scroll_to(3));
    assert_eq!(page.chart(), 940..970, "turn 3's newest step at its right");
    assert!(page.sight.moved_back());
    assert!(!page.scroll_to(3), "the same rows change nothing");
    // The table's last rows leave the chart full: it stops at its first bar.
    page.scroll_to(99);
    assert_eq!(page.chart(), 0..30);
    page.scroll_to(0);
    assert_eq!(page.chart(), 970..1000);
    assert!(!page.sight.moved_back());
}

#[test]
fn a_row_of_an_open_turn_ends_the_chart_at_that_step() {
    // Turn 1 is open, with its steps in rows 2 to 11.
    let mut page = Page::open(ledger(100, Edge::More), &[985]);
    page.scroll_to(1);
    assert_eq!(page.chart().end, 990);
    page.scroll_to(4);
    assert_eq!(page.chart().end, 988);
    page.scroll_to(12);
    assert_eq!(page.chart().end, 980);
}

/// Steps that come while the page is moved back change nothing in sight.
#[test]
fn new_steps_move_only_a_page_at_its_newest_end() {
    let mut page = Page::open(ledger(100, Edge::More), &[]);
    page.scroll_to(3);
    assert_eq!(page.chart(), 940..970);
    page.ledger = ledger(102, Edge::More);
    page.rows = Rows::new(&page.ledger, &HashSet::new());
    assert_eq!(page.chart(), 940..970);
    // The table holds its rows, which are now two further down.
    page.scroll_to(5);
    assert_eq!(page.chart(), 940..970);
    page.scroll_to(0);
    page.ledger = ledger(103, Edge::More);
    assert_eq!(page.chart(), 1000..1030);
}

#[test]
fn moving_the_chart_sideways_takes_the_table_along() {
    let mut page = Page::open(ledger(100, Edge::More), &[]);
    let pan = |page: &mut Page, points| {
        let moved = page.sight.sideways(&page.ledger, &page.rows, points, 5.);
        (moved, page.chart())
    };
    // Four bars of the newest turn: its row stays at the top.
    assert_eq!(pan(&mut page, 20.), ((None, true), 966..996));
    // Less than a bar is gathered until it makes one.
    assert_eq!(pan(&mut page, 3.), ((None, false), 966..996));
    assert_eq!(pan(&mut page, 3.), ((None, true), 965..995));
    assert_eq!(pan(&mut page, 39.), ((Some(1), true), 957..987));
    // The table then scrolls that row to its top, which moves nothing more.
    page.scroll_to(1);
    assert_eq!(page.chart(), 957..987);
    // Its next turn by hand takes the chart to a whole row again.
    page.scroll_to(2);
    assert_eq!(page.chart(), 950..980);
    assert_eq!(pan(&mut page, -9_000.), ((Some(0), true), 970..1000));
    page.scroll_to(0);
    assert!(!page.sight.moved_back());
    let ((row, moved), chart) = pan(&mut page, 90_000.);
    assert_eq!((row, moved, chart), (Some(97), true, 0..30));
}

/// A pick far away moves the chart only until it is in it, and the table's
/// scroll to it then leaves the chart alone. One in the chart moves nothing.
#[test]
fn a_picked_step_is_brought_into_the_chart_and_stays_there() {
    let mut page = Page::open(ledger(100, Edge::More), &[]);
    page.sight.show(&page.ledger, &page.rows, 975);
    assert_eq!(page.chart(), 970..1000);
    page.sight.show(&page.ledger, &page.rows, 500);
    assert_eq!(page.chart(), 500..530);
    page.scroll_to(44);
    assert_eq!(page.chart(), 500..530);
    // Scrolling by hand ties the two again, and the pick may leave the chart.
    page.sight.by_hand(true);
    page.scroll_to(60);
    assert_eq!(page.chart(), 370..400);
    // On its way to the newest the table takes the chart along.
    page.sight.to_newest();
    assert_eq!(page.chart(), 370..400);
    page.scroll_to(2);
    assert_eq!(page.chart(), 950..980);
    page.scroll_to(0);
    assert_eq!(page.chart(), 970..1000);
    page.sight.show(&page.ledger, &page.rows, 960);
    assert_eq!(page.chart(), 960..990);
    page.sight.to_newest();
    assert_eq!(page.chart(), 970..1000, "a table at its top doesn't scroll");
}

/// At the oldest steps held the chart ends further on than the topmost turn.
/// Older steps read then change nothing it shows.
#[test]
fn a_chart_at_its_first_bar_stays_as_older_steps_come() {
    let numbers = |page: &mut Page| {
        let chart = page.chart();
        (chart.map(|at| page.ledger.number(at))).collect::<Vec<_>>()
    };
    // Forty steps can be read before these.
    let mut recent = ledger(100, Edge::More).recent().to_vec();
    recent.iter_mut().for_each(|step| step.at_ms += 100_000);
    let newest = Ledger::live(None, Default::default(), recent.clone(), Some(Edge::More));
    let mut page = Page::open(newest, &[]);
    page.scroll_to(99);
    let before = numbers(&mut page);
    assert_eq!(before, (1..=30).collect::<Vec<_>>());
    let older = crate::panes::cache::tests_older(1..41, |_| None);
    page.ledger = Ledger::live(None, older, recent, Some(Edge::First));
    page.rows = Rows::new(&page.ledger, &HashSet::new());
    assert_eq!(numbers(&mut page), before);
    // Scrolled on by hand it goes with the table again.
    page.scroll_to(104);
    assert_eq!(page.chart(), 6..36);
}

/// A chart that has room for more bars than are held reads on by itself until
/// it is full or nothing older is stored.
#[test]
fn a_chart_with_room_left_wants_older_steps_as_it_opens() {
    let mut page = Page::open(ledger(5, Edge::More), &[]);
    page.sight.room = 90;
    assert!(page.wants(), "fifty steps leave room for forty");
    page.ledger = ledger(9, Edge::More);
    assert!(!page.wants(), "the chart is full");
    page.ledger = ledger(5, Edge::First);
    assert!(!page.wants(), "nothing older is stored");
}

#[test]
fn older_steps_are_wanted_only_near_the_oldest_end_of_a_moved_page() {
    let mut page = Page::open(ledger(100, Edge::More), &[]);
    page.scroll_to(3);
    page.chart();
    assert!(!page.wants(), "a long way to the end");
    page.scroll_to(75);
    assert!(page.wants(), "twenty rows before the end");
    page.scroll_to(0);
    page.sight.by_hand(false);
    page.chart();
    assert!(!page.wants());

    // A page whose few rows are all in sight reads nothing until the person
    // tries to go on.
    let mut short = Page::open(ledger(4, Edge::More), &[]);
    assert!(!short.wants());
    assert_eq!(short.sight.edge_line(&short.ledger, &short.rows), None);
    short.sight.by_hand(true);
    assert!(short.wants());
    let line = |page: &Page| page.sight.edge_line(&page.ledger, &page.rows);
    assert_eq!(line(&short), Some(EdgeLine::Reading));
    for (edge, says) in [
        (Edge::Reading, Some(EdgeLine::Reading)),
        (Edge::Failed, Some(EdgeLine::Failed)),
        (Edge::First, Some(EdgeLine::First)),
        (Edge::Unsupported, None),
    ] {
        short.ledger.edge = Some(edge);
        assert!(!short.wants(), "{edge:?}");
        assert_eq!(line(&short), says);
    }
    assert_eq!(
        EdgeLine::First.words(),
        "This chat’s first recorded request"
    );
}
