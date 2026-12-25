use super::*;
use crate::wire::usage_speed::{failure, reply};

const STEP: Duration = Duration::from_secs(1);

fn mini() -> Place {
    Place::Paired("mini".into())
}

fn computer(place: Place, link: Link) -> Computer {
    Computer {
        place,
        name: None,
        link,
    }
}

/// Made up: no recorded reply is pinned.
fn good() -> Reply {
    reply(br#"{"result": {"as_of_ms": 1, "live": false}}"#).unwrap()
}

fn failed(not_offered: bool, cause: &str) -> Failure {
    Failure {
        not_offered,
        cause: cause.into(),
        words: None,
    }
}

struct Clock {
    now: Instant,
    reads: Reads,
}

impl Clock {
    fn new(computers: Vec<Computer>) -> Self {
        let mut reads = Reads::default();
        reads.follow(computers);
        Self {
            now: Instant::now(),
            reads,
        }
    }

    /// Runs the clock second by second and answers each call as `answer`
    /// says. Returns how many calls went to this computer and to others.
    fn run(
        &mut self,
        seconds: u32,
        every: impl Fn(&Place) -> Option<Duration>,
        answer: impl Fn(&Place) -> Result<Reply, Failure>,
    ) -> [usize; 2] {
        let mut calls = [0; 2];
        for _ in 0..seconds {
            for ask in self.reads.begin(self.now, &every) {
                calls[usize::from(ask.place != Place::Here)] += 1;
                assert!(self.reads.finish(&ask, answer(&ask.place), self.now));
            }
            self.now += STEP;
        }
        calls
    }
}

fn shown(_: &Place) -> Option<Duration> {
    Some(EVERY)
}

fn hidden(_: &Place) -> Option<Duration> {
    None
}

fn both() -> Vec<Computer> {
    vec![
        computer(Place::Here, Link::Up(1)),
        computer(mini(), Link::Up(1)),
    ]
}

#[test]
fn each_computer_is_asked_every_five_seconds_while_the_pane_is_in_sight() {
    let mut clock = Clock::new(both());
    assert_eq!(clock.run(60, hidden, |_| Ok(good())), [0, 0]);
    assert_eq!(clock.run(60, shown, |_| Ok(good())), [12, 12]);
    assert_eq!(clock.run(60, hidden, |_| Ok(good())), [0, 0]);
    assert_eq!(
        clock.reads.wait(clock.now, hidden),
        None,
        "nothing to wake for"
    );
    // Back in sight, both are asked at once.
    assert_eq!(clock.run(1, shown, |_| Ok(good())), [1, 1]);
    assert_eq!(
        clock.reads.wait(clock.now, shown),
        Some(EVERY - STEP),
        "the next wake is the next question"
    );
    assert_eq!(clock.run(3, shown, |_| Ok(good())), [0, 0]);
}

#[test]
fn a_computer_that_fails_is_asked_every_thirty_seconds_and_holds_up_no_other() {
    let mut clock = Clock::new(both());
    let calls = clock.run(60, shown, |place| match place {
        Place::Here => Ok(good()),
        Place::Paired(_) => Err(failed(false, "timed out")),
    });
    assert_eq!(calls, [12, 2]);
}

#[test]
fn one_that_does_not_know_the_read_is_asked_again_only_over_another_connection() {
    let mut clock = Clock::new(both());
    let old = |place: &Place| match place {
        Place::Here => Ok(good()),
        Place::Paired(_) => Err(failed(true, "refused: unknown_op")),
    };
    assert_eq!(clock.run(600, shown, old), [120, 1]);
    clock.reads.follow(vec![
        computer(Place::Here, Link::Up(1)),
        computer(mini(), Link::Down),
    ]);
    assert_eq!(clock.run(60, shown, |_| Ok(good())), [12, 0], "no link");
    clock.reads.follow(vec![
        computer(Place::Here, Link::Up(1)),
        computer(mini(), Link::Up(2)),
    ]);
    assert_eq!(clock.run(60, shown, |_| Ok(good())), [12, 12]);
}

#[test]
fn a_call_that_is_out_keeps_the_next_from_going() {
    let mut clock = Clock::new(vec![computer(Place::Here, Link::Up(1))]);
    let [ask] = clock.reads.begin(clock.now, shown).try_into().unwrap();
    for _ in 0..20 {
        clock.now += STEP;
        assert_eq!(clock.reads.begin(clock.now, shown), []);
        assert_eq!(clock.reads.wait(clock.now, shown), None);
    }
    assert!(clock.reads.finish(&ask, Ok(good()), clock.now));
    assert_eq!(clock.reads.begin(clock.now, shown).len(), 1);
}

#[test]
fn an_answer_over_a_replaced_connection_is_dropped() {
    let mut clock = Clock::new(vec![computer(Place::Here, Link::Up(1))]);
    let [old] = clock.reads.begin(clock.now, shown).try_into().unwrap();
    assert!(clock.reads.follow(vec![computer(Place::Here, Link::Up(2))]));
    let [new] = clock.reads.begin(clock.now, shown).try_into().unwrap();
    assert!(!clock.reads.finish(&old, Ok(good()), clock.now));
    assert!(clock.reads.waiting());
    assert!(clock.reads.finish(&new, Ok(good()), clock.now));
    assert!(!clock.reads.follow(vec![computer(Place::Here, Link::Up(2))]));
    // A lost connection takes what was read over it along.
    clock.reads.follow(vec![computer(Place::Here, Link::Down)]);
    assert_eq!(clock.reads.computers().next().unwrap().1, &Answer::Away);
}

#[test]
fn one_cause_is_logged_once() {
    let before = LOGGED.get();
    let mut clock = Clock::new(both());
    let gone = failure(&crate::wire::no_link(), false);
    clock.run(600, shown, |_| Err(gone.clone()));
    assert_eq!(LOGGED.get() - before, 2, "one line for each computer");
    clock.run(60, shown, |_| Err(failed(false, "another cause")));
    assert_eq!(LOGGED.get() - before, 4);
}
