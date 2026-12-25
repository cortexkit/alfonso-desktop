//! What is read of a flow while its row stands for an attempt to install it
//! alone, and which overview the Flows panes go by while reads, notices and
//! connections cross. Every request goes to a stand-in that holds it until
//! the test answers it, and every answer is one of Basal's recordings, or
//! one with the change its test names.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use alfonso_core::panes::flows as rules;
use alfonso_core::views::{Extent::Fr, Node, row};
use alfonso_core::wire::flows::{self, Overview, Scope};
use alfonso_core::wire::{Op, SnapshotEvent};
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use super::made_of_tests::{Reads, Reply, Request, list, templates};
use super::{Demand, Live};
use crate::screen_tests::pane_cells::builds_of;
use crate::screen_tests::{settle, top_of};
use crate::source::connection::connection_changed;
use crate::state::App;
use crate::views::Component;

const AGENT: &str = "agent_0123456789abcdef";
const FLOW: &str = "example--flow-watch_fa0c99df808d3088";
/// Before the recorded keys can no longer be added.
const EARLIER: i64 = 100_000;
/// The Flows place's scope: every Alfonso's flows.
const ALL: Scope = None;
const WATCH: Op = Op::BasalFlowOverviewWatch;

/// The reply recorded in `fixtures/{name}.json`.
fn recorded(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join(format!("{name}.json"));
    let value: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    value["response"]["result"].clone()
}

fn waits(name: &str) -> Value {
    recorded(&format!("flows-phone-v1-key-wait/{name}"))
}

fn asks(name: &str) -> Value {
    recorded(&format!("flows-phone-v1-connect-needed/{name}"))
}

/// `reply` as Basal's route answers a read with it.
fn answer(reply: &Value) -> Reply {
    Ok(serde_json::to_vec(&json!({ "result": reply })).unwrap())
}

/// `reply` as the overview's watch sends it whole.
fn snapshot(reply: &Value, digest: &str) -> Reply {
    let frame = json!({"frame": "snapshot", "digest": digest, "body": reply});
    Ok(serde_json::to_vec(&frame).unwrap())
}

fn watch_all() -> Request {
    (WATCH, json!({ "changes": true }))
}

fn read_all() -> Request {
    (Op::BasalFlowOverview, json!({}))
}

fn read_flow() -> Request {
    (Op::BasalFlowDetails, json!({ "flow_id": FLOW }))
}

/// The Flows place with the recorded flow picked.
fn flow_picked(s: &mut App) {
    s.show_view_keyed("Flows");
    rules::pick(&mut s.data.flows, FLOW.into());
}

/// A window showing what `shown` does, whose first overview is `reply`.
fn opened(shown: impl FnOnce(&mut App), reply: &Value) -> Reads {
    let mut reads = Reads::new();
    open_with(&mut reads, shown, reply);
    reads
}

fn open_with(reads: &mut Reads, shown: impl FnOnce(&mut App), reply: &Value) {
    reads.rt.update(|s, _| {
        s.test_clock = Some(Rc::new(Cell::new(EARLIER)));
        shown(s);
    });
    reads.until_held(&[watch_all()]);
    reads.release(watch_all(), snapshot(reply, "first"));
    reads.until("the first overview", |reads| {
        reads.rt.state.data.flows.lists.contains_key(&ALL)
    });
    settle(&mut reads.rt, 2);
}

/// Sends `event` on the open watch of `scope`'s overview.
fn send(reads: &Reads, scope: &Scope, event: SnapshotEvent<Overview>) {
    let queue = reads.rt.state.data.flows.watches[scope].sender();
    queue.send(event).expect("the watch's queue is open");
}

fn notice(reads: &Reads, scope: &Scope, reply: &Value, digest: &str) {
    let event = flows::overview_notice(&snapshot(reply, digest).unwrap()).unwrap();
    send(reads, scope, event);
}

fn hint(reads: &Reads, digest: &str) {
    send(reads, &ALL, SnapshotEvent::Hint(WATCH, digest.into()));
}

/// Whether the place's overview is `reply`.
fn holds(reads: &Reads, reply: &Value) -> bool {
    let shown = reads.rt.state.data.flows.lists[&ALL].as_ref();
    shown.is_ok_and(|overview| *overview == flows::overview(reply).unwrap().0)
}

/// Whether the window shows `words`.
fn shows(reads: &mut Reads, words: &str) -> bool {
    settle(&mut reads.rt, 2);
    top_of(&reads.rt, words).is_some()
}

/// Only a row Basal marks as an attempt, or marks unreadably, is never read
/// in full, whether it is picked or a details pane on its own opens on it.
/// Nor is its persona's list read, which only a switch would need.
#[test]
fn a_row_that_stands_for_an_attempt_alone_is_never_read_in_full() {
    let marked = |projected: Option<Value>| {
        let mut reply = asks("overview-first-waiting");
        let row = reply["flows"][0].as_object_mut().unwrap();
        row.remove("projected");
        row.extend(projected.map(|value| ("projected".to_owned(), value)));
        let persona = json!({"id": "sample-sage", "package": "sample-calendar",
            "off": false, "source_kind": "package"});
        row.insert("persona".into(), persona);
        reply
    };
    let alone: fn(&mut App) = |s| crate::pane_alone(s, Component::FlowDetails);
    for (place, shown) in [("picked", flow_picked as fn(&mut App)), ("alone", alone)] {
        for (mark, times) in [
            (Some(true.into()), 0),
            (Some("yes".into()), 0),
            (Some(false.into()), 1),
            (None, 1),
        ] {
            let what = format!("{place}, projected {mark:?}");
            let mut reads = opened(shown, &marked(mark));
            if times == 1 {
                reads.until_held(&[read_flow(), list(AGENT)]);
            }
            reads.idle();
            assert_eq!(reads.count(&watch_all()), 1, "{what}");
            assert_eq!(reads.count(&read_flow()), times, "{what}");
            assert_eq!(reads.count(&list(AGENT)), times, "{what}");
            assert_eq!(shows(&mut reads, "Reading…"), times == 1, "{what}");
        }
    }
}

/// A stored flow's full read is on its way when an attempt takes its place.
/// Its answer shows nothing, whether it lands while the row stands for the
/// attempt or once a flow is stored under the id again, which is then read
/// for itself.
#[test]
fn a_late_answer_about_an_earlier_copy_restores_nothing() {
    let stored = waits("overview-update-ended");
    let attempt = asks("overview-first-waiting");
    let full = waits("details-update-ended");
    for stored_again in [false, true] {
        let mut reads = opened(flow_picked, &stored);
        reads.until_held(&[read_flow()]);
        notice(&reads, &ALL, &attempt, "attempt");
        reads.until("the attempt", |reads| holds(reads, &attempt));
        if stored_again {
            notice(&reads, &ALL, &stored, "again");
            reads.until("the flow again", |reads| holds(reads, &stored));
        }
        reads.idle();
        assert_eq!(reads.count(&read_flow()), 1, "{stored_again}");

        reads.release(read_flow(), answer(&full));
        reads.idle();
        assert!(reads.rt.state.data.flows.details.is_empty());
        assert!(!shows(&mut reads, "WHAT IT DOES"), "{stored_again}");
        if !stored_again {
            assert!(!shows(&mut reads, "Reading…"));
            assert_eq!(reads.count(&read_flow()), 1, "nothing more to read");
            notice(&reads, &ALL, &stored, "again");
        }
        reads.until_held(&[read_flow()]);
        assert_eq!(reads.count(&read_flow()), 2, "{stored_again}");
        reads.release(read_flow(), answer(&full));
        reads.until("this copy's details", |reads| {
            !reads.rt.state.data.flows.details.is_empty()
        });
        assert!(shows(&mut reads, "WHAT IT DOES"), "{stored_again}");
    }
}

/// The watch says how the attempt stands now, changing nothing else, and
/// both panes say so with nothing more read. The same overview again builds
/// neither pane.
#[test]
fn a_changed_reason_shows_in_both_panes_and_a_renewal_builds_neither() {
    let mut reads = opened(flow_picked, &waits("overview-first-waiting"));
    assert!(shows(&mut reads, "Waiting for key access"));
    let asked = reads.replay.asked().len();
    for (name, words) in [
        (
            "overview-first-ended",
            "Not installed. Access to a required key ended or was refused.",
        ),
        (
            "overview-first-deadline",
            "Not installed. The time to get key access ran out.",
        ),
        ("overview-first-waiting", "Waiting for key access"),
    ] {
        let mut reply = waits(name);
        reply["as_of_ms"] = 20_000.into();
        notice(&reads, &ALL, &reply, name);
        reads.until(name, |reads| holds(reads, &reply));
        assert!(shows(&mut reads, words), "{name}");
        let line = if words.starts_with("Not installed") {
            "Not installed"
        } else {
            words
        };
        let row = reads
            .rt
            .elements()
            .into_iter()
            .filter_map(|e| e.label)
            .find(|label| label.contains(" · Reaches "))
            .expect("the row is spoken");
        assert!(row.contains(&format!("{line} · Reaches ")), "{row}");

        let panes: Vec<u64> = reads
            .rt
            .state
            .shown_panes(crate::state::FIRST)
            .into_iter()
            .map(|(pane, _)| pane)
            .collect();
        let built = |panes: &[u64]| panes.iter().map(|&id| builds_of(id)).collect::<Vec<_>>();
        settle(&mut reads.rt, 4);
        let before = built(&panes);
        notice(&reads, &ALL, &reply, &format!("{name} again"));
        reads.idle();
        settle(&mut reads.rt, 2);
        assert_eq!(built(&panes), before, "{name}: a renewal");
    }
    assert_eq!(reads.replay.asked().len(), asked, "nothing more is read");
}

/// While the read a notice asks for is on its way, and after it failed, the
/// last overview stays as it is, key and all. An answer that a newer
/// overview overtook changes nothing.
#[test]
fn a_notice_changes_nothing_until_its_read_answers_and_a_late_answer_never_does() {
    let first = asks("overview-first-waiting");
    let newer = asks("overview-update-waiting");
    let mut reads = opened(flow_picked, &first);
    assert!(shows(&mut reads, "Key needed"));
    hint(&reads, "newer");
    reads.until_held(&[read_all()]);
    reads.idle();
    assert!(holds(&reads, &first) && shows(&mut reads, "Key needed"));
    reads.release(read_all(), Err("Automations didn’t answer in time.".into()));
    // The change is still unread, so it is asked for once more.
    reads.until("the next read", |reads| reads.count(&read_all()) == 2);
    assert!(holds(&reads, &first) && shows(&mut reads, "Key needed"));

    notice(&reads, &ALL, &newer, "newest");
    reads.until("the newer overview", |reads| holds(reads, &newer));
    reads.release(read_all(), answer(&first));
    reads.idle();
    assert!(holds(&reads, &newer), "the late answer replaced it");
    assert!(shows(&mut reads, "Version 2 is waiting for key access."));
    assert_eq!(reads.count(&read_all()), 2);
}

/// What came over a connection that was lost or replaced: the overview
/// goes on showing but lists no key to add, a read begun on it changes
/// nothing, nor does an overview its watch gave that lands late. A read
/// over the new connection lists the key again.
#[test]
fn an_earlier_connections_overviews_list_no_key_and_land_nowhere() {
    let first = asks("overview-first-waiting");
    let other = asks("overview-update-waiting");
    let wakes = Arc::new(AtomicUsize::new(0));
    let mut reads = Reads::new();
    let woken = wakes.clone();
    reads.live = Live::for_avatar_benchmark(Arc::new(move || {
        woken.fetch_add(1, Ordering::Relaxed);
    }));
    reads.live.flow_reads.replay = Some(reads.replay.clone());
    open_with(&mut reads, flow_picked, &first);
    assert!(shows(&mut reads, "Key needed"));
    hint(&reads, "other");
    reads.until_held(&[read_all()]);

    let link = |reads: &mut Reads, state| {
        reads
            .rt
            .update(|s, _| connection_changed(&mut s.data, state));
    };
    link(&mut reads, ConnectionState::Dropped);
    reads.idle();
    assert!(holds(&reads, &first), "the last overview still shows");
    assert!(shows(&mut reads, "Waiting for key access"));
    assert!(!shows(&mut reads, "Key needed"));
    assert_eq!(reads.count(&read_all()), 1, "nothing is asked meanwhile");

    let epoch = reads.replay.connect_again();
    link(&mut reads, ConnectionState::Restored { epoch });
    reads.until("a read over this connection", |reads| {
        reads.count(&read_all()) == 2
    });
    reads.release(read_all(), answer(&other));
    reads.idle();
    assert!(holds(&reads, &first), "the lost connection's read landed");
    assert!(!shows(&mut reads, "Key needed"));
    reads.release(read_all(), answer(&first));
    reads.idle();
    assert!(shows(&mut reads, "Key needed"));
    assert_eq!(reads.count(&read_all()), 2);

    // The watch's overview reached the app, and the connection was made
    // again before the window took it.
    let before = wakes.load(Ordering::Relaxed);
    notice(&reads, &ALL, &other, "from before");
    let deadline = Instant::now() + Duration::from_secs(10);
    while wakes.load(Ordering::Relaxed) == before {
        assert!(Instant::now() < deadline, "the notice never arrived");
        std::thread::sleep(Duration::from_millis(1));
    }
    let epoch = reads.replay.connect_again();
    link(&mut reads, ConnectionState::Restored { epoch });
    reads.until("a read over the newest connection", |reads| {
        reads.count(&read_all()) == 3
    });
    assert!(holds(&reads, &first), "the earlier connection's overview");
    assert!(!shows(&mut reads, "Key needed"));
    reads.release(read_all(), answer(&first));
    reads.idle();
    assert!(shows(&mut reads, "Key needed"));
}

/// Two windows, each with an overview of its own: every Alfonso's in the
/// Flows place, and one Alfonso's in its group's Flows pane. Each shows what
/// its own says of the same flow, and only the place's row, once a flow is
/// stored for it, is read in full.
#[test]
fn two_windows_on_different_scopes_each_go_by_their_own_overview() {
    const B: &str = "b";
    let mut reads = Reads::new();
    let agent = reads.agent(0);
    let (one, group) = (Some(agent.clone()), agent.clone());
    reads.rt.update(|s, _| {
        let pane = Box::new(Node::pane(4, Component::Flows));
        let group = Node::Group {
            id: 3,
            agent: group,
            root: pane,
        };
        s.show_view_keyed("Focus");
        s.set_shown_root(row(vec![(group, Fr(1.))]));
        s.open_test_window(B);
    });
    let its_own = (WATCH, json!({ "agent_id": agent, "changes": true }));
    let place = asks("overview-first-waiting");
    open_with(&mut reads, flow_picked, &place);
    reads.until_held(std::slice::from_ref(&its_own));
    reads.release(
        its_own.clone(),
        snapshot(&asks("overview-update-waiting"), "one"),
    );
    reads.until("the group's overview", |reads| {
        reads.rt.state.data.flows.lists.contains_key(&one)
    });
    let shown = |reads: &mut Reads, window: Option<&str>, words: &str| {
        reads.rt.set_window_key(window);
        let shown = shows(reads, words);
        reads.rt.set_window_key(None);
        shown
    };
    assert!(shown(&mut reads, None, "Key needed"));
    assert!(!shown(&mut reads, None, "Update waiting for key access"));
    assert!(shown(&mut reads, Some(B), "Update waiting for key access"));
    reads.idle();
    assert_eq!(reads.count(&read_flow()), 0);

    notice(&reads, &one, &asks("overview-deadline"), "refused");
    reads.until("the refusal", |reads| {
        let held = reads.rt.state.data.flows.lists[&one].as_ref().unwrap();
        held.as_of == 120_000
    });
    assert!(shown(&mut reads, Some(B), "Update not installed"));
    assert!(shown(&mut reads, None, "Key needed"));
    assert!(holds(&reads, &place));
    reads.idle();
    assert_eq!(reads.count(&read_flow()), 0);

    notice(&reads, &ALL, &asks("overview-update-waiting"), "stored");
    reads.until_held(&[read_flow()]);
    reads.idle();
    assert_eq!(reads.count(&read_flow()), 1);
    assert_eq!(reads.count(&watch_all()), 1);
    assert_eq!(reads.count(&its_own), 1);
    assert_eq!(reads.count(&templates()), 1);
    assert!(Demand::in_sight(&reads.rt.state).detail.is_some());
}
