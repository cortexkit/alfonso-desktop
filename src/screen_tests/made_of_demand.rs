//! The flow reads the details' Automations page asks for, shared with a Flows pane
//! and across windows, and kept to where the Alfonso is held. These tests
//! run inside the flow reads' own tests, whose stand-in for the connection
//! holds every request until a test answers it, so each count below is of
//! requests actually made. The flow reads' test module includes this file.

use super::*;
use alfonso_core::views::{Extent::Fr, Node, row};
use alfonso_core::wire::SnapshotEvent;

const B: &str = "b";
const C: &str = "c";

/// The ids of the copies the overview for `scope` holds now, none before
/// one has landed.
fn held_ids(reads: &Reads, scope: &Scope) -> Option<Vec<String>> {
    match reads.rt.state.data.flows.lists.get(scope)? {
        Ok(overview) => Some(overview.flows.iter().map(|flow| flow.id.clone()).collect()),
        Err(failure) => panic!("the overview for {scope:?} failed: {failure}"),
    }
}

/// The first window's page: one Flows pane, in the group of `agent`.
fn pane_in_group_of(reads: &mut Reads, agent: &str) {
    let agent = agent.to_owned();
    reads.rt.update(|s, _| {
        s.set_shown_root(row(vec![(
            Node::Group {
                id: 4,
                agent,
                root: Box::new(Node::pane(5, crate::views::Component::Flows)),
            },
            Fr(1.),
        )]));
    });
}

/// Covers the page in the window keyed `window` with the hire form's
/// preview, whose Flows tab reads nothing.
fn cover_in(reads: &mut Reads, window: Option<&str>) {
    reads.in_window(window, |s, tx| {
        let read = persona_config::scenes::sample("fresh");
        let page = persona_config::Opened::preview("Nova", None, read);
        persona_config::cover(s, page, "back", tx);
        persona_config::pick_tab(s, Tab::Flows, tx);
    });
}

/// One Alfonso's flows wanted three ways at once: by a Flows pane in its
/// group, on the page every window shows, and by Made of on Flows in two
/// more windows. Its overview watch, Basal's templates and its persona
/// list are each asked for once, and nothing else. Covering one page, then
/// closing the other, keeps the watch open for what still shows it, reads
/// nothing again, and a newer snapshot on that one watch still lands where
/// the rest read it. Only when the pane goes too is the watch let go.
#[test]
fn a_pane_and_two_windows_share_one_read_and_one_leaving_keeps_the_rest_current() {
    let mut reads = Reads::new();
    let agent = reads.agent(0);
    let scope = Some(agent.clone());
    reads.hold_here(&agent);
    pane_in_group_of(&mut reads, &agent);
    reads.rt.update(|s, _| {
        s.open_test_window(B);
        s.open_test_window(C);
    });
    reads.open(Some(B), &agent, Tab::Flows);
    reads.open(Some(C), &agent, Tab::Flows);

    for window in [Some(B), Some(C)] {
        let wanted = Demand::visible(&reads.rt.state, window);
        assert_eq!(
            wanted.overviews,
            BTreeSet::from([scope.clone()]),
            "{window:?}"
        );
        assert_eq!(
            wanted.personas,
            BTreeSet::from([agent.clone()]),
            "{window:?}"
        );
        assert!(wanted.templates, "{window:?}");
    }
    let pane = Demand::visible(&reads.rt.state, crate::state::FIRST);
    assert_eq!(pane.overviews, BTreeSet::from([scope.clone()]));
    assert!(
        pane.personas.is_empty(),
        "a pane picks no flow to read in full"
    );
    let all = reads.demand();
    assert_eq!(all.overviews, BTreeSet::from([scope.clone()]));
    assert_eq!(all.personas, BTreeSet::from([agent.clone()]));

    let expected = [watch(&agent), templates(), list(&agent)];
    reads.until_held(&expected);
    reads.release(watch(&agent), watch_reply());
    reads.release(templates(), templates_reply());
    reads.release(list(&agent), list_reply(&agent));
    reads.until("every read landed", |reads| {
        reads.list_of(&agent).is_some()
            && held_ids(reads, &scope).is_some()
            && matches!(reads.rt.state.data.flows.templates, Some(Ok(_)))
    });
    reads.idle();
    for request in &expected {
        assert_eq!(reads.count(request), 1, "{request:?} is made once");
    }
    assert_eq!(
        reads.replay.asked().len(),
        expected.len(),
        "nothing else is read: {:?}",
        reads.replay.asked()
    );
    assert!(reads.lease(&scope) > 0);

    // Another page covers the second window's: the third still shows the
    // tab, so nothing changes and nothing is read again. The covered page
    // wants no list; the second window still shows the pane.
    cover_in(&mut reads, Some(B));
    reads.idle();
    let covered = Demand::visible(&reads.rt.state, Some(B));
    assert!(covered.personas.is_empty(), "a covered page wants no list");
    assert_eq!(
        covered.overviews,
        BTreeSet::from([scope.clone()]),
        "the pane"
    );
    assert_eq!(reads.demand().personas, BTreeSet::from([agent.clone()]));
    assert!(reads.lease(&scope) > 0, "the watch stays wanted");
    assert_eq!(
        reads.replay.asked().len(),
        expected.len(),
        "nothing read again"
    );

    // The third window closes its page: only the pane wants the overview
    // now, still over the one watch.
    reads.close(Some(C));
    reads.idle();
    let left = reads.demand();
    assert_eq!(left.overviews, BTreeSet::from([scope.clone()]));
    assert!(left.personas.is_empty(), "no page shows the tab");
    assert!(reads.lease(&scope) > 0, "the pane keeps the watch");
    assert_eq!(
        reads.replay.asked().len(),
        expected.len(),
        "nothing read again"
    );

    // A newer snapshot comes on that watch: Basal's recorded overview of
    // the Alfonso's flows, which differs from the watch's first.
    let first = held_ids(&reads, &scope).unwrap();
    let newer = flows::overview_reply(&overview_reply().unwrap()).expect("the recorded overview");
    let ids: Vec<String> = newer.0.flows.iter().map(|flow| flow.id.clone()).collect();
    assert_ne!(ids, first, "the newer snapshot changes what is held");
    let sender = reads.rt.state.data.flows.watches[&scope].sender();
    sender
        .send(SnapshotEvent::Notice(newer.0, newer.1))
        .expect("the watch's queue is open");
    reads.until("the newer snapshot held", |reads| {
        held_ids(reads, &scope).as_ref() == Some(&ids)
    });
    reads.idle();
    assert_eq!(
        reads.replay.asked().len(),
        expected.len(),
        "nothing read again"
    );

    // The pane goes too, another in its place: nothing shows the Alfonso's
    // flows.
    reads.rt.update(|s, _| {
        s.set_shown_root(row(vec![(
            Node::pane(6, crate::views::Component::Catalog),
            Fr(1.),
        )]));
    });
    reads.idle();
    assert!(reads.demand() == Demand::default());
    assert_eq!(reads.lease(&scope), 0, "the watch is let go");
}

/// Two windows show Made of on Flows for one Alfonso while its first reads
/// are on their way, and it moves to another computer. Neither window
/// wants anything read here from then on and the watch is let go; the
/// answers that land late put no list here for it. When it comes back,
/// both windows share one new list read and one new templates read.
#[test]
fn an_alfonso_moving_during_its_reads_shows_nothing_late_in_either_window() {
    let mut reads = Reads::new();
    let agent = reads.agent(0);
    let scope = Some(agent.clone());
    reads.rt.update(|s, _| s.open_test_window(B));
    reads.open(None, &agent, Tab::Flows);
    reads.open(Some(B), &agent, Tab::Flows);

    // Held on a paired computer from the start: nothing is read here.
    reads.hold_elsewhere(&agent, true);
    reads.idle();
    assert!(reads.demand() == Demand::default(), "nothing wanted here");
    assert!(reads.replay.asked().is_empty(), "nothing read here");

    reads.hold_here(&agent);
    let expected = [watch(&agent), templates(), list(&agent)];
    reads.until_held(&expected);
    assert!(reads.lease(&scope) > 0);

    // It moves while all three are on their way.
    reads.hold_elsewhere(&agent, true);
    reads.idle();
    assert!(
        reads.demand() == Demand::default(),
        "neither window wants more"
    );
    assert_eq!(reads.lease(&scope), 0, "the watch is let go");
    reads.release(list(&agent), list_reply(&agent));
    reads.release(templates(), templates_reply());
    reads.release(watch(&agent), watch_reply());
    reads.idle();
    assert!(
        reads
            .rt
            .state
            .data
            .flows
            .persona_held(&agent)
            .list
            .is_none(),
        "the list read before the move shows nowhere"
    );
    assert_eq!(reads.replay.asked().len(), expected.len(), "nothing more");

    // Back here: one read of each for both windows.
    reads.hold_here(&agent);
    reads.until("a new list read", |reads| reads.count(&list(&agent)) == 2);
    reads.until_held(&[list(&agent)]);
    reads.release(list(&agent), list_reply(&agent));
    reads.until("the new list", |reads| reads.list_of(&agent).is_some());
    reads.idle();
    assert_eq!(reads.count(&list(&agent)), 2, "one read for both windows");
    assert_eq!(reads.count(&templates()), 2, "one templates read for both");
    assert!(reads.lease(&scope) > 0);
}
