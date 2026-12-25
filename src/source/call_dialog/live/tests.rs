//! The shared live watches: which chats get one within the budget, what
//! each selection hears, and how a replaced link retires a watch and all it
//! said. The budget tests record the watches opened and closed; the link
//! tests open them over a recording computer, through the app's own
//! connection.

use std::time::{Duration, Instant};

use alfonso_core::wire::Link;
use serde_json::json;
use subc_client_rs::ConnectionState;

use super::*;
use crate::source::connection::{connection_changed, testing::LinkControl};
use crate::source::reach::fake::Recorder;
use crate::source::reach::tests::{WORKSHOP, WORKSHOP_BOX, elsewhere};

const CALL: &str = "ck_test";
const PIN: &str = "tp1:bash:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb:1";
const WATCH: &str = "session.tool_records_watch";

fn chat(name: &str) -> Key {
    ("broca".into(), name.into())
}

fn demand(selection: u64, chat: &Key) -> Demand {
    Demand {
        selection,
        chat: chat.clone(),
        call: CALL.into(),
        pin: PIN.into(),
    }
}

/// Data that records its live watches rather than opening them.
fn recording() -> Data {
    let mut data = Data::new(Link::Connecting);
    data.call_live.recorded = Some(Vec::new());
    data
}

/// The chats each watch opened or closed since the last look, in order.
fn changes(data: &mut Data) -> Vec<(&'static str, String)> {
    let recorded = std::mem::take(data.call_live.recorded.as_mut().unwrap());
    recorded
        .into_iter()
        .map(|change| match change {
            Recorded::Opened(chat, _) => ("open", chat.1),
            Recorded::Closed(chat, _) => ("close", chat.1),
        })
        .collect()
}

/// `count` chats about to be shown that no transcript holds yet: each
/// reserves the three watches its follow opens.
fn shown(count: usize) -> HashSet<Key> {
    (0..count).map(|at| chat(&format!("shown-{at}"))).collect()
}

fn opened(changes: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    changes
        .iter()
        .map(|(what, chat)| (*what, (*chat).to_owned()))
        .collect()
}

#[test]
fn transcripts_come_first_then_the_newest_selections_and_a_displaced_watch_closes_first() {
    let mut data = recording();
    let chats: Vec<Key> = (1..=6).map(|at| chat(&format!("c{at}"))).collect();
    let asked: Vec<Demand> = (0..5).map(|at| demand(at as u64 + 1, &chats[at])).collect();
    // Seven chats shown take 21 of the 24 watches: three are left.
    reconcile(None, &mut data, &asked, &shown(7));
    assert_eq!(
        changes(&mut data),
        opened(&[("open", "c5"), ("open", "c4"), ("open", "c3")])
    );
    // Asked again with nothing changed, nothing opens or closes.
    reconcile(None, &mut data, &asked, &shown(7));
    assert_eq!(changes(&mut data), []);

    // A newer selection displaces the oldest watch, which closes first.
    let mut asked = asked;
    asked.push(demand(6, &chats[5]));
    reconcile(None, &mut data, &asked, &shown(7));
    assert_eq!(
        changes(&mut data),
        opened(&[("close", "c3"), ("open", "c6")])
    );

    // One more chat shown leaves no room: every live watch closes, the
    // oldest selection first, and none is asked for again while full.
    reconcile(None, &mut data, &asked, &shown(8));
    assert_eq!(
        changes(&mut data),
        opened(&[("close", "c4"), ("close", "c5"), ("close", "c6")])
    );
    for _ in 0..3 {
        reconcile(None, &mut data, &asked, &shown(8));
    }
    assert_eq!(changes(&mut data), []);

    // Room again; then the newest selection leaves and the next one in
    // line takes its place.
    reconcile(None, &mut data, &asked, &shown(7));
    assert_eq!(
        changes(&mut data),
        opened(&[("open", "c6"), ("open", "c5"), ("open", "c4")])
    );
    asked.pop();
    reconcile(None, &mut data, &asked, &shown(7));
    assert_eq!(
        changes(&mut data),
        opened(&[("close", "c6"), ("open", "c3")])
    );
    reconcile(None, &mut data, &[], &shown(7));
    assert_eq!(
        changes(&mut data),
        opened(&[("close", "c3"), ("close", "c4"), ("close", "c5")])
    );
}

#[test]
fn two_selections_of_one_chat_share_its_watch_and_each_hears_it() {
    let mut data = recording();
    let head = chat("alfonso:head");
    let both = [demand(1, &head), demand(2, &head)];
    reconcile(None, &mut data, &both, &HashSet::new());
    assert_eq!(changes(&mut data), opened(&[("open", "alfonso:head")]));
    let number = data.call_live.number(&head).unwrap();
    data.call_live.heard(&head, number, br#"{"callKeys":[]}"#);
    let catch_up = vec![LiveFrame::Notice(Notice::Calls(vec![]))];
    assert_eq!(data.call_live.take(&head, 1), catch_up);
    assert_eq!(data.call_live.take(&head, 2), catch_up);
    assert_eq!(data.call_live.take(&head, 1), [], "taken once");

    // One window leaves: the watch stays for the other, and what it says
    // reaches only the selection still asking.
    reconcile(None, &mut data, &both[1..], &HashSet::new());
    assert_eq!(changes(&mut data), []);
    data.call_live
        .heard(&head, number, br#"{"callKeys":["ck_test"]}"#);
    assert_eq!(data.call_live.take(&head, 1), []);
    assert_eq!(
        data.call_live.take(&head, 2),
        [LiveFrame::Notice(Notice::Calls(vec![CALL.into()]))]
    );
    // The last one leaves: the watch closes.
    reconcile(None, &mut data, &[], &HashSet::new());
    assert_eq!(changes(&mut data), opened(&[("close", "alfonso:head")]));
    assert!(!data.call_live.watching(&head));
}

#[test]
fn a_catch_up_never_invents_a_named_change_or_hides_a_real_one() {
    let mut data = recording();
    let head = chat("alfonso:head");
    reconcile(None, &mut data, &[demand(1, &head)], &HashSet::new());
    let number = data.call_live.number(&head).unwrap();
    let catch_up = br#"{"callKeys":[]}"#;
    let named = br#"{"callKeys":["ck_test"]}"#;
    for (frames, expected) in [
        (vec![&catch_up[..]], Vec::new()),
        (vec![&catch_up[..], &named[..]], vec![CALL.to_owned()]),
        (vec![&named[..], &catch_up[..]], vec![CALL.to_owned()]),
    ] {
        for frame in frames {
            data.call_live.heard(&head, number, frame);
        }
        assert_eq!(
            data.call_live.take(&head, 1),
            [LiveFrame::Notice(Notice::Calls(expected))]
        );
    }
}

#[test]
fn a_selection_hears_only_what_names_its_call_reduced_to_the_reads_it_asks_for() {
    let mut data = recording();
    let head = chat("alfonso:head");
    reconcile(None, &mut data, &[demand(1, &head)], &HashSet::new());
    let number = data.call_live.number(&head).unwrap();
    for frame in [
        json!({"callKeys": ["ck_other"]}),
        json!({"pins": ["another-pin"]}),
        json!({"callKey": "ck_other", "liveSeq": 9}),
        // Malformed live notices are ignored, and the watch keeps
        // listening.
        json!({"callKey": CALL}),
        json!({"callKey": CALL, "liveSeq": -1}),
        json!({"callKey": CALL, "liveSeq": 4, "callKeys": [CALL]}),
        json!({"unknown": true}),
    ] {
        data.call_live
            .heard(&head, number, &serde_json::to_vec(&frame).unwrap());
    }
    data.call_live.heard(&head, number, b"not json");
    assert_eq!(data.call_live.take(&head, 1), []);
    for frame in [
        json!({"callKey": CALL, "liveSeq": 2}),
        json!({"callKey": CALL, "liveSeq": 5}),
        json!({"callKey": CALL, "liveSeq": 3}),
        json!({"callKeys": [CALL]}),
        json!({"callKeys": [CALL]}),
        json!({"pins": [PIN]}),
    ] {
        data.call_live
            .heard(&head, number, &serde_json::to_vec(&frame).unwrap());
    }
    assert_eq!(
        data.call_live.take(&head, 1),
        [
            LiveFrame::Notice(Notice::Calls(vec![CALL.into()])),
            LiveFrame::Notice(Notice::Pins(vec![PIN.into()])),
            LiveFrame::Live {
                call: CALL.into(),
                seq: 5
            },
        ]
    );
}

#[test]
fn a_replaced_link_or_an_unreadable_chat_retires_the_watch_and_all_it_said() {
    let mut data = recording();
    let head = chat("alfonso:head");
    let asked = [demand(1, &head)];
    reconcile(None, &mut data, &asked, &HashSet::new());
    let old = data.call_live.number(&head).unwrap();
    data.call_live.heard(&head, old, br#"{"callKeys":[]}"#);
    connection_changed(&mut data, ConnectionState::Dropped);
    connection_changed(&mut data, ConnectionState::Restored { epoch: 2 });
    reconcile(None, &mut data, &asked, &HashSet::new());
    assert_eq!(
        changes(&mut data),
        opened(&[
            ("open", "alfonso:head"),
            ("close", "alfonso:head"),
            ("open", "alfonso:head")
        ])
    );
    let new = data.call_live.number(&head).unwrap();
    assert_ne!(old, new);
    // What the old watch said before the link went, and anything it
    // still sends, reaches no one.
    assert_eq!(data.call_live.take(&head, 1), []);
    data.call_live.heard(&head, old, br#"{"callKeys":[]}"#);
    assert_eq!(data.call_live.take(&head, 1), []);
    data.call_live.heard(&head, new, br#"{"callKeys":[]}"#);
    assert_eq!(data.call_live.take(&head, 1).len(), 1);

    // A chat that can no longer be read closes its watch at once.
    data.call_live.heard(&head, new, br#"{"callKeys":[]}"#);
    data.call_live.forget(&head);
    assert_eq!(changes(&mut data), opened(&[("close", "alfonso:head")]));
    data.call_live.heard(&head, new, br#"{"callKeys":[]}"#);
    assert_eq!(data.call_live.take(&head, 1), []);
}

/// Waits until `ready` holds, for at most five seconds: the watches run on
/// the connection's own threads.
#[track_caller]
fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        assert!(Instant::now() < deadline, "never saw {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn watches_asked(computer: &Recorder) -> usize {
    computer
        .asked()
        .iter()
        .filter(|asked| asked.watch && asked.method == WATCH)
        .count()
}

/// A simulated daemon connection. Each test supplies its own chat service.
fn connected() -> (Live, LinkControl) {
    let (live, link) = LinkControl::start();
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    (live, link)
}

#[test]
fn a_reconnect_to_the_same_local_address_opens_a_new_watch_and_the_old_one_lands_nothing() {
    let (live, link) = connected();
    let here = Recorder::new();
    let frames = here.live_events(WATCH);
    live.stand_in_here(here.conn("this-computer"));
    let mut data = Data::new(Link::Connecting);
    let mut files = Shown::<crate::chat::files::Files>::default();
    let head = chat("alfonso:head");
    let asked = [demand(1, &head)];
    reconcile(Some(&live), &mut data, &asked, &HashSet::new());
    until("the watch open", || here.watching() == 1);
    assert_eq!(watches_asked(&here), 1);
    let params = &here.asked()[0].params;
    assert_eq!(
        *params,
        json!({"session": "alfonso:head", "acceptLive": true})
    );
    link.drain_wakes();
    frames.send(br#"{"callKeys":[]}"#.to_vec()).unwrap();
    let mut heard = Vec::new();
    until("the watch's opening frame", || {
        live.take(&mut data, &mut files);
        heard.extend(data.call_live.take(&head, 1));
        !heard.is_empty()
    });
    assert_eq!(heard.len(), 1);

    // A frame on its way to the window when the link drops.
    link.drain_wakes();
    frames
        .send(br#"{"callKeys":["ck_test"]}"#.to_vec())
        .unwrap();
    link.wait_for_wake();
    connection_changed(&mut data, ConnectionState::Dropped);
    connection_changed(&mut data, ConnectionState::Restored { epoch: 2 });
    reconcile(Some(&live), &mut data, &asked, &HashSet::new());
    until("the old watch let go and a new one open", || {
        watches_asked(&here) == 2 && here.watching() == 1
    });
    live.take(&mut data, &mut files);
    assert_eq!(
        data.call_live.take(&head, 1),
        [],
        "the old watch's frame landed"
    );
    assert!(
        frames.send(b"{}".to_vec()).is_err(),
        "the old stream is still read"
    );
    // Nothing more is asked for while the new watch stays open.
    reconcile(Some(&live), &mut data, &asked, &HashSet::new());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(watches_asked(&here), 2);
    // The window leaving closes it.
    reconcile(Some(&live), &mut data, &[], &HashSet::new());
    until("the watch let go", || here.watching() == 0);
}

#[test]
fn a_reconnect_to_the_same_paired_computer_opens_a_new_watch_there() {
    let (mut live, _link) = connected();
    live.stand_in_here(Recorder::new().conn("this-computer"));
    let workshop = Recorder::new();
    let frames = workshop.live_events(WATCH);
    let mut data = Data::new(Link::Connecting);
    let row: alfonso_core::wire::residence::Residence = serde_json::from_value(json!({
        "agentId": "planner", "activity": "idle",
        "residence": {"harness": "broca", "session": "ses_planner", "state": "active"},
    }))
    .unwrap();
    data.residences.rows.insert("planner".into(), row);
    data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX)],
        [(WORKSHOP.into(), Some(workshop.link()))],
    );
    data.places.by_agent.insert(
        "planner".into(),
        elsewhere("planner", WORKSHOP_BOX, "Workshop"),
    );
    live.rebind(&mut data);
    let home = chat("ses_planner");
    assert_eq!(data.chat_agent(&home), Some("planner"));
    let asked = [demand(1, &home)];
    reconcile(Some(&live), &mut data, &asked, &HashSet::new());
    until("the watch open on the workshop", || {
        workshop.watching() == 1
    });
    let old = data.call_live.number(&home).unwrap();

    // The workshop's link drops, then comes back: the same computer, by
    // the same fingerprint, under a new binding.
    data.links
        .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.into(), None)]);
    live.rebind(&mut data);
    reconcile(Some(&live), &mut data, &asked, &HashSet::new());
    until("the old watch let go", || workshop.watching() == 0);
    assert!(!data.call_live.watching(&home), "no link to watch over");
    assert!(frames.send(b"{}".to_vec()).is_err());
    data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX)],
        [(WORKSHOP.into(), Some(workshop.link()))],
    );
    live.rebind(&mut data);
    reconcile(Some(&live), &mut data, &asked, &HashSet::new());
    until("a new watch open on the workshop", || {
        watches_asked(&workshop) == 2 && workshop.watching() == 1
    });
    let new = data.call_live.number(&home).unwrap();
    assert_ne!(old, new);
    data.call_live.heard(&home, old, br#"{"callKeys":[]}"#);
    assert_eq!(data.call_live.take(&home, 1), [], "the old watch's word");
}
