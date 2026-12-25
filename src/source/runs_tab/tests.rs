//! The watch the windows' Runs share: started once, kept while any window
//! reads, and stopped when none does, whatever state it is in.

use alfonso_core::analytics::runs::live::Sight;
use alfonso_core::wire::runs::v2::{ListPage, Range, Read};
use tokio::sync::oneshot::{self, error::TryRecvError};

use super::{Event, Held};

const DAY: Range = Range {
    from_ms: 1_000_000_000_000,
    to_ms: 1_000_086_400_000,
};

/// Keeps the watch as `held` wants it, recording each one started.
fn keep(held: &mut Held<u8>, started: &mut Vec<oneshot::Receiver<()>>) {
    held.keep_watch(|_| {
        let (stop, stopped) = oneshot::channel();
        started.push(stopped);
        stop
    });
}

fn shown() -> Sight {
    Sight::Shown(Ok(DAY))
}

#[test]
fn one_watch_serves_every_window_until_the_last_stops_reading() {
    let mut held = Held::<u8>::default();
    let mut started = Vec::new();
    // Two windows with their own queries.
    held.live.window_mut(2).set_include_unmanaged(true);
    held.live.sync(vec![(1, shown()), (2, shown())], Some(1));
    keep(&mut held, &mut started);
    keep(&mut held, &mut started);
    assert_eq!(started.len(), 1, "one watch for both windows");
    held.watch_event(1, Event::Attached);
    assert_eq!(started[0].try_recv(), Err(TryRecvError::Empty));

    // One window hides: the watch goes on for the other.
    held.live
        .sync(vec![(1, Sight::Hidden), (2, shown())], Some(1));
    keep(&mut held, &mut started);
    assert_eq!(started.len(), 1);
    assert_eq!(started[0].try_recv(), Err(TryRecvError::Empty));

    // The last one hides: the watch stops, during its pause after a failure
    // as at any other time, since only the windows decide.
    held.live
        .sync(vec![(1, Sight::Hidden), (2, Sight::Hidden)], Some(1));
    keep(&mut held, &mut started);
    assert_eq!(started[0].try_recv(), Err(TryRecvError::Closed));

    // A window shows Runs again: a new watch, whose events alone count.
    held.live
        .sync(vec![(1, shown()), (2, Sight::Hidden)], Some(1));
    keep(&mut held, &mut started);
    assert_eq!(started.len(), 2);
    for (window, read) in held.live.reads() {
        let Read::Page(ticket, request) = read else {
            panic!("a first page")
        };
        let page = ListPage::decode(&empty_page(), &request.query);
        assert!(held.live.apply_page(&window, ticket, page));
    }
    assert!(held.live.reads().is_empty());
    held.watch_event(1, Event::Notice);
    assert!(
        held.live.reads().is_empty(),
        "the stopped watch's late notice reads nothing"
    );
    held.watch_event(2, Event::Notice);
    assert_eq!(
        held.live.reads().len(),
        1,
        "the current watch's notice does"
    );
}

fn empty_page() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({"result": {
        "v": 2, "revision": 1, "rows": [], "retired": [],
        "totals": {
            "executions": 0, "running": 0, "unknown": 0, "pending_measurements": 0,
            "unpriced_measurements": 0, "covered_by_plan_calls": 0, "cost": [],
            "deduced": null, "deduced_coverage": {"calls": 0, "valued_calls": 0}
        }
    }}))
    .unwrap()
}

#[test]
fn a_connection_replacement_while_runs_stays_visible_retires_the_first_watch() {
    let mut held = Held::<u8>::default();
    let mut started = Vec::new();
    held.live.sync(vec![(1, shown())], Some(1));
    keep(&mut held, &mut started);
    assert_eq!(started.len(), 1);
    held.live.sync(vec![(1, shown())], Some(2));
    keep(&mut held, &mut started);
    assert_eq!(started.len(), 2, "the second connection has no watch");
    assert_eq!(started[0].try_recv(), Err(TryRecvError::Closed));
    let reads = held.live.reads();
    assert_eq!(reads.len(), 1);
    for (window, read) in reads {
        let Read::Page(ticket, request) = read else {
            panic!("a new visit must open the first page");
        };
        assert!(held.live.apply_page(
            &window,
            ticket,
            ListPage::decode(&empty_page(), &request.query)
        ));
    }
    held.watch_event(1, Event::Notice);
    assert!(held.live.reads().is_empty());
    held.watch_event(2, Event::Notice);
    assert_eq!(held.live.reads().len(), 1);
}

#[test]
fn dates_too_long_or_no_daemon_start_no_watch() {
    let mut held = Held::<u8>::default();
    let mut started = Vec::new();
    held.live.sync(
        vec![(
            1,
            Sight::Shown(Err(
                alfonso_core::analytics::runs::live::RangeError::TooLong,
            )),
        )],
        Some(1),
    );
    keep(&mut held, &mut started);
    held.live.sync(vec![(2, shown())], None);
    keep(&mut held, &mut started);
    assert!(started.is_empty());
}
