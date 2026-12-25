use super::*;
use crate::panes::cache::{tests::step, tests_older};

/// Two older turns of two steps, `a` and `b`, then the newest steps, whose
/// first goes on with `b`.
fn ledger(edge: Edge) -> Ledger {
    let recent = [(5, "b"), (6, "c"), (7, "c")]
        .map(|(n, run)| step(n, Some(run), 100, 90))
        .to_vec();
    Ledger::live(
        None,
        tests_older(1..5, |n| Some(["a", "b"][n / 2])),
        recent,
        Some(edge),
    )
}

fn turns(ledger: &Ledger) -> Vec<Range<usize>> {
    (0..ledger.turns()).map(|turn| ledger.turn(turn)).collect()
}

#[test]
fn older_steps_come_before_the_newest_and_a_turn_goes_on_across_them() {
    let ledger = ledger(Edge::First);
    assert_eq!(ledger.len(), 7);
    assert_eq!(turns(&ledger), [5..7, 2..5, 0..2]);
    assert_eq!(
        (0..7).map(|at| ledger.turn_of(at)).collect::<Vec<_>>(),
        [2, 2, 1, 1, 1, 0, 0]
    );
    for at in 0..7 {
        assert_eq!(ledger.at(ledger.number(at)), Some(at));
        assert_eq!(ledger.step(at).number, ledger.number(at));
        assert_eq!(ledger.step(at).at_ms, ledger.time(at));
    }
    assert_eq!(ledger.at(99), None);
}

#[test]
fn steps_are_counted_only_from_the_first_recorded() {
    let place = |edge| ledger(edge).step(4).place;
    assert_eq!(place(Edge::First), Some(5));
    for edge in [Edge::More, Edge::Reading, Edge::Failed, Edge::Unsupported] {
        assert_eq!(place(edge), None, "{edge:?}");
    }
    let sample = Ledger::sample(vec![step(812, None, 100, 90)]);
    assert_eq!(sample.step(0).place, Some(812));
}

/// Older steps the model already has, as those a busy day of the feed
/// reaches back over, aren't shown twice.
#[test]
fn older_steps_among_the_newest_are_the_models() {
    let older = tests_older(1..5, |_| None);
    let recent = (3..8).map(|n| step(n, None, 100, 90)).collect();
    let ledger = Ledger::live(None, older, recent, Some(Edge::More));
    let times: Vec<_> = (0..ledger.len()).map(|at| ledger.time(at)).collect();
    assert_eq!(times, (1..8).map(|n| n * 1000).collect::<Vec<_>>());
    assert_eq!(ledger.turns(), 7);
}

#[test]
fn rows_open_turns_newest_step_first() {
    let ledger = ledger(Edge::First);
    let rows = Rows::new(&ledger, &HashSet::from([ledger.number(3), 99]));
    let listed: Vec<_> = (0..rows.len()).map(|row| rows.get(row)).collect();
    let folded = |turn| Row::Turn {
        turn,
        opened: false,
    };
    assert_eq!(
        listed,
        [
            folded(0),
            Row::Turn {
                turn: 1,
                opened: true
            },
            Row::Step(4),
            Row::Step(3),
            Row::Step(2),
            folded(2),
        ]
    );
    assert_eq!((rows.of_turn(1), rows.of_turn(2)), (1, 5));
    let of_step = |at| rows.of_step(&ledger, at);
    assert_eq!([6, 4, 3, 2, 1, 0].map(of_step), [0, 2, 3, 4, 5, 5]);
}

/// A turn is opened by one of its steps, so it stays open, and the keyboard
/// stays on it, whatever is read before it or comes after.
#[test]
fn an_open_turn_stays_open_while_steps_come_at_either_end() {
    let recent = |last: u64| -> Vec<_> { (5..last).map(|n| step(n, Some("b"), 100, 90)).collect() };
    let alone = Ledger::live(None, Arc::default(), recent(6), Some(Edge::More));
    let mut folds = Folds::default();
    folds.toggle(&alone);
    assert!(Rows::new(&alone, &folds.opened).is_open(0));
    let older = tests_older(1..5, |n| Some(["a", "b"][n / 2]));
    let joined = Ledger::live(Some(&alone), older, recent(8), Some(Edge::First));
    assert_eq!(turns(&joined), [2..7, 0..2]);
    let rows = Rows::new(&joined, &folds.opened);
    assert!(rows.is_open(0) && !rows.is_open(1));
    assert_eq!(folds.cursor_turn(&joined), Some(0));
    folds.toggle(&joined);
    assert!(folds.opened.is_empty());
}

#[test]
fn a_pick_opens_its_turn_once_and_the_keys_move_between_turns() {
    let ledger = Ledger::sample(vec![
        step(1, Some("a"), 100, 90),
        step(2, Some("a"), 100, 0),
        step(3, None, 100, 90),
    ]);
    let mut folds = Folds::default();
    assert_eq!(folds.step(&ledger, -1), Some(0));
    assert_eq!(folds.step(&ledger, 1), Some(1));
    assert_eq!(folds.step(&ledger, 1), Some(1), "the oldest");
    assert_eq!(folds.step(&ledger, -1), Some(0));
    assert_eq!(folds.follow_pick(&ledger, Some(2)), Some(1));
    assert_eq!(folds.cursor_turn(&ledger), Some(1));
    assert!(Rows::new(&ledger, &folds.opened).is_open(1));
    folds.toggle(&ledger);
    assert!(folds.opened.is_empty());
    assert_eq!(folds.follow_pick(&ledger, Some(2)), None);
    assert!(folds.opened.is_empty(), "drawn again, it stays closed");
    assert_eq!(folds.open_step(&ledger, 88), None);
    let empty = Ledger::sample(Vec::new());
    assert_eq!(folds.step(&empty, 1), None);
    folds.toggle(&empty);
}

/// What a row's height is told from agrees with the line it is drawn with.
#[test]
fn a_row_is_noted_where_it_says_something() {
    let steps = [
        step(1, Some("a"), 60_000, 100),
        // The helper's second step lost its prefix.
        step(2, Some("a"), 61_000, 0),
        step(3, Some("b"), 62_000, 100),
        step(4, Some("c"), 40_000, 100),
        Step {
            prompt_estimated: true,
            ..step(5, Some("d"), 100, 90)
        },
        step(6, Some("e"), 10, 9),
    ];
    let ledger = Ledger::sample(steps.to_vec());
    let rows = Rows::new(&ledger, &HashSet::from([1]));
    let noted: Vec<_> = (0..rows.len())
        .map(|row| ledger.row_noted(rows.get(row)))
        .collect();
    assert_eq!(
        noted,
        [false, false, true, false, true, true, false],
        "turns e to a, then a's two steps"
    );
    let drawn = crate::panes::cache::tests::tests_rows(&ledger, &[1], Default::default());
    let lines: Vec<_> = drawn.iter().map(|row| row.reason.is_some()).collect();
    assert_eq!(noted, lines);
}
