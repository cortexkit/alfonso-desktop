//! Which overview is in force when reads, notices, links and scopes cross,
//! and how long a key it lists can be relied on. Every reply is one of
//! basal's recordings, or one with the change its test names.

use serde_json::{Value, json};

use super::super::{Details, Op, SnapshotEvent, details, overview};
use super::*;

const AGENT: &str = "agent_0123456789abcdef";
const FLOW: &str = "example--flow-watch_fa0c99df808d3088";
/// Before the recorded keys can no longer be added, and the moment they
/// can't.
const EARLIER: i64 = 100_000;
const DEADLINE: i64 = 120_000;
const WATCH: Op = Op::BasalFlowOverviewWatch;

type Answer = Result<(Overview, Vec<String>), String>;

fn reply(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name);
    let mut value: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    value.pointer_mut("/response/result").unwrap().take()
}

fn connect(name: &str) -> Answer {
    overview(&reply(&format!(
        "flows-phone-v1-connect-needed/overview-{name}.json"
    )))
}

fn waits(name: &str) -> Answer {
    overview(&reply(&format!(
        "flows-phone-v1-key-wait/overview-{name}.json"
    )))
}

/// The first install that asks for one key, with `change` made to its row.
fn changed(change: impl FnOnce(&mut Value)) -> Answer {
    let mut reply = reply("flows-phone-v1-connect-needed/overview-first-waiting.json");
    change(&mut reply["flows"][0]);
    overview(&reply)
}

fn scope() -> Scope {
    Some(AGENT.to_owned())
}

/// The place at the recorded Fonso, with the first install that asks for a
/// key taken from its watch.
fn asking() -> Flows {
    let mut held = Flows::default();
    held.move_scope(scope());
    snapshot(&mut held, "asking", connect("first-waiting"));
    held
}

fn snapshot(held: &mut Flows, digest: &str, answer: Answer) {
    let (overview, unreadable) = answer.unwrap();
    let event = SnapshotEvent::Versioned(WATCH, overview, unreadable, digest.into());
    assert_eq!(held.apply_event(scope(), event), None);
}

fn hint(held: &mut Flows, digest: &str) -> Option<String> {
    held.apply_event(scope(), SnapshotEvent::Hint(WATCH, digest.into()))
}

fn hint_read(held: &mut Flows, digest: &str, answer: Answer) {
    let event = SnapshotEvent::HintRead(WATCH, digest.into(), answer.map_err(Into::into));
    assert_eq!(held.apply_event(scope(), event), None);
}

fn timed_read(held: &mut Flows, answer: Answer) {
    assert_eq!(
        held.apply_event(scope(), SnapshotEvent::Read(answer.map_err(Into::into))),
        None
    );
}

fn down(held: &mut Flows) {
    held.apply_event(scope(), SnapshotEvent::WatchDown(WATCH, None));
}

/// Makes the timed fallback due whatever went out lately.
fn due(held: &mut Flows) {
    held.asked.remove(&scope());
}

fn shown(held: &Flows) -> &Overview {
    held.lists[&scope()].as_ref().unwrap()
}

fn keys(held: &Flows) -> Vec<KeyNeeded> {
    held.keys_needed(&scope(), FLOW, EARLIER)
}

fn hold(held: &Flows) -> HeldKey {
    let [key] = &keys(held)[..] else {
        panic!("one key is asked for");
    };
    held.hold_key(key, EARLIER).unwrap()
}

/// A second answer stamped with the same time as the one in force.
fn same_time(held: &Flows, answer: Answer) -> Answer {
    let (mut overview, unreadable) = answer?;
    overview.as_of = shown(held).as_of;
    Ok((overview, unreadable))
}

#[test]
fn a_notice_makes_the_answer_to_an_earlier_read_worthless_whatever_its_time() {
    let mut held = asking();
    down(&mut held);
    due(&mut held);
    assert!(held.begin_list(&scope()));
    snapshot(&mut held, "waits", waits("first-waiting"));
    let now = shown(&held).clone();
    let late = same_time(&held, connect("first-waiting"));
    let event = SnapshotEvent::Read(late.map_err(Into::into));
    assert!(!held.snapshot_changes(&scope(), &event), "nothing to draw");
    held.apply_event(scope(), event);
    assert_eq!(shown(&held), &now);
    assert!(!held.list_reading(&scope()), "another may begin");

    // A hint, whose own read is still on its way, does the same.
    down(&mut held);
    due(&mut held);
    assert!(held.begin_list(&scope()));
    assert_eq!(hint(&mut held, "asking").as_deref(), Some("asking"));
    timed_read(&mut held, Err("too late to say why".into()));
    assert_eq!(shown(&held), &now);
    assert!(!held.list_due(&scope()), "the notice's own read brings it");
    hint_read(&mut held, "asking", connect("first-waiting"));
    assert_eq!(keys(&held).len(), 1);
}

#[test]
fn a_newer_read_makes_the_answer_to_an_earlier_one_worthless() {
    let mut held = asking();
    let now = shown(&held).clone();
    assert!(hint(&mut held, "next").is_some());
    // The watch goes down before its hint is read, and the timed fallback
    // begins a newer read.
    down(&mut held);
    due(&mut held);
    assert!(held.begin_list(&scope()));
    hint_read(&mut held, "next", connect("bound-unavailable"));
    assert_eq!(shown(&held), &now, "the hint's read began earlier");
    timed_read(&mut held, waits("first-ended"));
    assert_eq!(shown(&held).flows, waits("first-ended").unwrap().0.flows);
}

#[test]
fn a_notice_during_a_hints_read_drops_its_answer_and_is_read_at_once() {
    let mut held = asking();
    let now = shown(&held).clone();
    assert_eq!(hint(&mut held, "a").as_deref(), Some("a"));
    assert_eq!(hint(&mut held, "a"), None, "the same notice again");
    assert!(!held.list_due(&scope()), "its read still counts");
    assert_eq!(hint(&mut held, "b"), None, "one hint read at a time");
    assert!(held.list_due(&scope()), "so the list is owed one");
    assert!(held.begin_list(&scope()));
    assert_eq!(hint(&mut held, "b"), None, "which is on its way");
    hint_read(&mut held, "a", waits("first-waiting"));
    assert_eq!(shown(&held), &now, "read before the later notice");
    timed_read(&mut held, connect("two-connections-one-granted"));
    assert_eq!(keys(&held)[0].key.name.as_deref(), Some("openai-second"));
    assert_eq!(hint(&mut held, "b"), None, "it was read for this notice");
    assert_eq!(
        hint(&mut held, "c").as_deref(),
        Some("c"),
        "and hints go on"
    );
}

/// A notice that names the overview already held outdates a read begun for
/// another, and owes none.
#[test]
fn a_notice_back_to_the_overview_held_ends_the_read_for_the_one_between() {
    let mut held = asking();
    let now = shown(&held).clone();
    assert!(hint(&mut held, "between").is_some());
    assert_eq!(hint(&mut held, "asking"), None);
    hint_read(&mut held, "between", waits("first-waiting"));
    assert_eq!(shown(&held), &now);
    assert!(!held.list_due(&scope()));
    assert_eq!(hint(&mut held, "later").as_deref(), Some("later"));
}

#[test]
fn a_notice_whose_read_is_pending_or_failed_leaves_the_last_overview_in_force() {
    let mut held = asking();
    let now = shown(&held).clone();
    let key = hold(&held);
    assert!(hint(&mut held, "next").is_some());
    assert_eq!(shown(&held), &now);
    assert!(
        held.key_stands(&key, EARLIER),
        "while its read is on its way"
    );
    hint_read(&mut held, "next", Err("Automations didn’t answer.".into()));
    assert_eq!(shown(&held), &now);
    assert!(held.key_stands(&key, EARLIER), "after it failed");
    // An owed read that fails leaves the timed ones going.
    let mut held = asking();
    assert!(hint(&mut held, "a").is_some());
    assert!(hint(&mut held, "b").is_none());
    assert!(held.begin_list(&scope()));
    timed_read(&mut held, Err("Automations didn’t answer.".into()));
    assert!(!held.list_due(&scope()), "one went out just now");
    due(&mut held);
    assert!(held.list_due(&scope()));
    assert_eq!(keys(&held).len(), 1);
}

#[test]
fn an_equal_renewal_keeps_a_held_key_and_any_other_overview_withdraws_it() {
    let mut held = asking();
    let key = hold(&held);
    let mut later = connect("first-waiting").unwrap();
    later.0.as_of += 5_000;
    snapshot(&mut held, "renewed", Ok(later));
    assert!(held.key_stands(&key, EARLIER));
    assert_eq!(keys(&held), [key.key().clone()]);

    let item = |field: &'static str, value: Value| {
        changed(move |row| {
            *row["connect_needed"][0].pointer_mut(field).unwrap() = value;
        })
    };
    let both = |field: &'static str, own: Option<&'static str>, value: Value| {
        changed(move |row| {
            *row["connect_needed"][0].pointer_mut(field).unwrap() = value.clone();
            if let Some(own) = own {
                row[own] = value;
            }
        })
    };
    let mut moved = reply("flows-phone-v1-connect-needed/overview-update-waiting.json");
    moved["flows"][0]["update_pending"]["version"] = json!(1);
    moved["flows"][0]["update_pending"]["connect_needed"] = reply(
        "flows-phone-v1-connect-needed/overview-first-waiting.json",
    )["flows"][0]["connect_needed"]
        .take();
    let moved = overview(&moved);
    for (case, answer) in [
        ("gone", connect("bound-unavailable")),
        ("another attempt", connect("replacement-attempt")),
        ("no flows", overview(&json!({"flows": []}))),
        ("vault", item("/vault", json!("fed-computer:other"))),
        ("reference", item("/connect_ref", json!("other"))),
        ("provider", item("/provider", json!("anthropic"))),
        ("name", item("/name", json!("openai-second"))),
        ("no name", item("/name", Value::Null)),
        ("expiry", item("/expires_at_ms", json!(DEADLINE + 1))),
        (
            "flow",
            changed(|row| row["flow_id"] = json!("another-flow")),
        ),
        ("install", item("/install/flow_install_id", json!("other"))),
        (
            "version",
            both("/install/flow_version", Some("version"), json!(3)),
        ),
        ("code", item("/install/flow_code_hash", json!("other"))),
        ("moved to an update", moved),
    ] {
        let mut held = asking();
        let key = hold(&held);
        let asks = !matches!(case, "gone" | "no flows");
        snapshot(&mut held, "next", answer);
        assert!(!held.key_stands(&key, EARLIER), "{case}");
        let left: usize = shown(&held)
            .flows
            .iter()
            .map(|flow| held.keys_needed(&scope(), &flow.id, EARLIER).len())
            .sum();
        assert_eq!(left, usize::from(asks), "{case}");
        // The same key back is offered anew: what held it before is done.
        snapshot(&mut held, "asking", connect("first-waiting"));
        assert!(!held.key_stands(&key, EARLIER), "{case}");
        assert!(held.hold_key(key.key(), EARLIER).is_some(), "{case}");
    }
}

#[test]
fn a_new_link_or_source_drops_reads_on_their_way_and_withdraws_every_key() {
    let from = |link, source| ReadFrom { link, source };
    for moved in [from(2, 1), from(1, 2)] {
        let mut held = Flows::default();
        assert!(held.read_from(from(1, 1)));
        assert!(!held.read_from(from(1, 1)), "nothing changed");
        held.move_scope(scope());
        snapshot(&mut held, "asking", connect("first-waiting"));
        let now = shown(&held).clone();
        let key = hold(&held);
        down(&mut held);
        due(&mut held);
        assert!(held.begin_list(&scope()));
        assert!(held.read_from(moved));
        assert_eq!(shown(&held), &now, "what was read goes on showing");
        assert_eq!(keys(&held), [], "with no key to add");
        assert!(!held.key_stands(&key, EARLIER));
        assert_eq!(held.hold_key(key.key(), EARLIER), None);
        let late = same_time(&held, waits("first-ended"));
        timed_read(&mut held, late);
        assert_eq!(shown(&held), &now, "the earlier link's answer");
        assert!(held.list_due(&scope()), "asked again at once");

        // The same state noticed over the new link is read there, and the
        // key can be added again, but not by what was held before.
        assert_eq!(hint(&mut held, "asking").as_deref(), Some("asking"));
        let (same, unreadable) = connect("first-waiting").unwrap();
        let event = SnapshotEvent::HintRead(WATCH, "asking".into(), Ok((same, unreadable)));
        assert!(held.snapshot_changes(&scope(), &event), "the key is back");
        held.apply_event(scope(), event);
        assert_eq!(keys(&held), [key.key().clone()]);
        assert!(!held.key_stands(&key, EARLIER));
        assert!(held.hold_key(key.key(), EARLIER).is_some());
    }
}

/// The watch may give the new link's first notice before the app sees that
/// the link changed. The list is read once more then, or its keys would stay
/// away until something else changed.
#[test]
fn a_watched_list_is_read_again_over_a_new_link_unless_its_watch_brings_it() {
    let link = |link| ReadFrom { link, source: 0 };
    for watch_brings_it in [false, true] {
        let mut held = asking();
        assert!(held.watches.get_mut(&scope()).unwrap().start().is_some());
        assert!(!held.list_due(&scope()));
        assert!(held.read_from(link(1)));
        assert_eq!(keys(&held), []);
        assert!(held.list_due(&scope()));
        if watch_brings_it {
            snapshot(&mut held, "asking", connect("first-waiting"));
        } else {
            assert!(held.begin_list(&scope()));
            timed_read(&mut held, connect("first-waiting"));
        }
        assert!(!held.list_due(&scope()));
        assert_eq!(keys(&held).len(), 1);
    }
}

#[test]
fn leaving_a_scope_drops_its_reads_and_the_keys_held_there_even_on_return() {
    let mut held = asking();
    let now = shown(&held).clone();
    let key = hold(&held);
    assert!(hint(&mut held, "next").is_some());
    held.move_scope(scope());
    assert!(held.key_stands(&key, EARLIER), "the same scope is no move");
    held.move_scope(None);
    assert!(!held.key_stands(&key, EARLIER));
    held.move_scope(scope());
    assert!(!held.key_stands(&key, EARLIER));
    let late = same_time(&held, waits("first-ended"));
    hint_read(&mut held, "next", late);
    assert_eq!(shown(&held), &now, "read for the visit before");
    assert!(held.list_due(&scope()), "so it is asked again");
    assert!(held.begin_list(&scope()));
    timed_read(&mut held, waits("first-ended"));
    assert_eq!(keys(&held), []);

    // Nothing is owed to a list no pane shows.
    let mut held = asking();
    assert!(hint(&mut held, "next").is_some());
    held.move_scope(None);
    held.apply_event(scope(), SnapshotEvent::WatchStopped(WATCH));
    assert!(!held.list_due(&scope()));
}

#[test]
fn a_key_ends_at_its_deadline_and_the_wait_goes_on() {
    let mut held = asking();
    let key = hold(&held);
    let two = changed(|row| {
        let items = row["connect_needed"].as_array_mut().unwrap();
        let mut other = items[0].clone();
        other["connect_ref"] = json!("00000000000000000000000000000043");
        other["expires_at_ms"] = json!(DEADLINE + 10);
        items.push(other);
    });
    assert!(held.key_stands(&key, DEADLINE - 1));
    for clock in [DEADLINE, DEADLINE + 1] {
        assert!(!held.key_stands(&key, clock));
        assert_eq!(held.keys_needed(&scope(), FLOW, clock), []);
        assert_eq!(held.hold_key(key.key(), clock), None);
    }
    let next = |held: &Flows, clock| held.next_key_deadline(&scope(), FLOW, clock);
    assert_eq!(next(&held, EARLIER), Some(DEADLINE));
    assert_eq!(next(&held, DEADLINE), None);
    let flow = &shown(&held).flows[0];
    assert_eq!(
        flow.first_attempt(),
        Some(super::super::FirstAttempt::WaitingForKeys)
    );
    // Each key ends on its own.
    snapshot(&mut held, "two", two);
    assert_eq!(held.keys_needed(&scope(), FLOW, EARLIER).len(), 2);
    assert_eq!(next(&held, EARLIER), Some(DEADLINE));
    assert_eq!(held.keys_needed(&scope(), FLOW, DEADLINE).len(), 1);
    assert_eq!(next(&held, DEADLINE), Some(DEADLINE + 10));
    assert_eq!(next(&held, DEADLINE + 10), None);
    // The recordings hold one expiry each, and it is never rewritten: the
    // clock moves to it.
    assert_eq!(key.key().key.expires_at_ms, DEADLINE);
}

/// The recorded first install once it is stored: a full read exists for it.
fn stored_details() -> (Details, Vec<String>) {
    let mut full = reply("flows-phone-v1-connect-needed/details-update-waiting.json");
    full["title"] = json!("The earlier copy");
    details(&full).unwrap()
}

#[test]
fn an_attempt_alone_is_never_read_in_full_nor_given_an_earlier_copys_details() {
    let mut held = Flows::default();
    held.move_scope(scope());
    snapshot(&mut held, "stored", waits("update-ended"));
    assert!(held.details_due(FLOW), "a stored flow is read in full");
    assert!(held.begin_details(FLOW));
    held.apply_details(FLOW.into(), Ok(stored_details()));
    held.asked_details.clear();
    assert!(held.begin_details(FLOW));
    held.armed = Some((FLOW.into(), Instant::now()));
    held.failed = Some((FLOW.into(), "refused".into()));

    snapshot(&mut held, "attempt", connect("first-waiting"));
    assert!(held.details.is_empty(), "the stored copy's are let go");
    assert_eq!((&held.armed, &held.failed), (&None, &None));
    assert!(!held.details_due(FLOW));
    assert!(!held.begin_details(FLOW), "and none are read");

    // Stored again under the same id before the old read is answered.
    snapshot(&mut held, "again", waits("update-ended"));
    assert!(!held.begin_details(FLOW), "the old read is on its way");
    held.apply_details(FLOW.into(), Ok(stored_details()));
    assert!(held.details.is_empty(), "it was about the earlier copy");
    assert!(held.begin_details(FLOW), "this copy is read at once");
    held.apply_details(FLOW.into(), Ok(stored_details()));
    assert!(matches!(held.details.get(FLOW), Some(Ok(_))));

    // An answer that lands while the row stands for an attempt alone.
    held.asked_details.clear();
    assert!(held.begin_details(FLOW));
    snapshot(&mut held, "attempt", connect("first-waiting"));
    held.apply_details(FLOW.into(), Ok(stored_details()));
    assert!(held.details.is_empty());
}

#[test]
fn a_copy_stored_after_an_attempt_alone_is_another_copy_though_it_reads_the_same() {
    let mut held = Flows::default();
    held.move_scope(scope());
    snapshot(&mut held, "stored", waits("update-ended"));
    let stored = shown(&held).clone();
    let first = held.copy_number(FLOW);
    snapshot(&mut held, "renewed", waits("update-ended"));
    assert_eq!(held.copy_number(FLOW), first, "a renewal is the same copy");

    snapshot(&mut held, "attempt", connect("first-waiting"));
    snapshot(&mut held, "attempt renewed", connect("first-waiting"));
    snapshot(&mut held, "again", waits("update-ended"));
    assert_eq!(shown(&held).flows, stored.flows);
    assert_eq!(held.copy_number(FLOW), first + 1, "it was stored anew once");
    assert_eq!(held.copy_number("another flow"), 0);
}
