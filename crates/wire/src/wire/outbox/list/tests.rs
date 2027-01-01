use std::sync::Arc;

use alfonso_chat::list::shared::{Answer, Entry, Taken};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::super::moving::MoveReaders;
use super::super::{NeedsProgram, SavedMessage};
use super::*;
use crate::attachments::Staged;

mod model_retry;
mod orders;
mod pool_reset;
mod repeated_reset;
mod required_check;
mod restore_unknown;
mod selected_turn;

const HARNESS: &str = "opencode";
const SESSION: &str = "ses_a";
/// When a message is sent in these tests, in Unix milliseconds.
const T0: i64 = 1_797_940_800_000;

/// The recorded entry of a message that waits because the runner is away.
const WAITING: &str = fixture!("chat-list-draft-6/waiting.json");

/// The recorded `queuedSends` of a reply, bare or wrapped.
fn queued_sends(bytes: &[u8]) -> Vec<Value> {
    let mut reply: Value = serde_json::from_slice(bytes).unwrap();
    if let Some(result) = reply.get_mut("result") {
        reply = result.take();
    }
    let rows = reply["queuedSends"].as_array();
    rows.expect("a reply with queued sends").clone()
}

fn answer(value: Value) -> Answer {
    serde_json::from_value(value).unwrap()
}

/// A list that reaches the chat's end and is up to date, with these entries.
fn whole(entries: Vec<Value>) -> Held {
    let mut held = Held::new();
    let first = json!({"log": "a", "asOf": 9, "stretches": [{}], "entries": entries});
    assert_eq!(held.opened(&answer(first)), Taken::Done);
    held
}

fn person(id: &str, rev: u64, state: &str, content: Value) -> Value {
    json!({
        "id": id, "rev": rev, "kind": "person", "state": state, "simple": true,
        "place": "~001797940800000", "content": content,
    })
}

/// A message that the Fonso has read.
fn read(id: &str, rev: u64, message: &str) -> Value {
    json!({
        "id": id, "rev": rev, "kind": "person", "simple": true, "message": message,
        "place": "0000000004.00000", "content": {"text": "Ship it"},
    })
}

fn withdrawn(id: &str, rev: u64) -> Value {
    json!({"id": id, "rev": rev, "kind": "other", "state": "withdrawn"})
}

fn held_until(until: i64) -> Value {
    json!({"held": {"sinceMs": T0, "untilMs": until}, "state": "queued"})
}

/// An outbox with one message, `c-1`, in this state.
fn outbox(state: SendState) -> Outbox {
    with(vec![message("c-1", state)])
}

fn with(sent: Vec<Sent>) -> Outbox {
    Outbox {
        sent,
        editing: Vec::new(),
    }
}

fn message(id: &str, state: SendState) -> Sent {
    let mut sent = Sent::for_test("Ship it", state);
    (sent.id, sent.at) = (id.into(), T0);
    sent
}

fn lost() -> SendState {
    SendState::Unknown("no answer came back".into())
}

fn settle(outbox: &mut Outbox, held: &Held) -> Settled {
    let settled = outbox.settle_from_at(SESSION, HARNESS, held, T0);
    let before = outbox.sent.clone();
    let again = outbox.settle_from_at(SESSION, HARNESS, held, T0);
    assert!(
        !again.changed && again.wait.is_none(),
        "the same list changed the outbox twice"
    );
    assert_eq!(outbox.sent, before);
    settled
}

fn asks(outbox: &Outbox, held: &Held) -> Vec<String> {
    outbox.asks_for(SESSION, HARNESS, held)
}

fn ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| id.to_string()).collect()
}

fn state(outbox: &Outbox) -> SendState {
    outbox.sent[0].state.clone()
}

/// The messages that go out now, in order.
fn go(outbox: &mut Outbox) -> Vec<String> {
    let mut out = Vec::new();
    while let Some(id) = outbox
        .advance("a", 0., MoveReaders::default(), |_| None)
        .send
    {
        out.push(id);
    }
    out
}

#[test]
fn rule_1_only_the_name_makes_an_entry_the_message() {
    let mut outbox = outbox(SendState::Taken);
    // The same words at the same time under another name are another message.
    let settled = settle(&mut outbox, &whole(vec![read("c-2", 4, "m4")]));
    assert_eq!(settled, Settled::default());
    // Other words under its name are the message: a host may add to them.
    let mut other = read("c-1", 4, "m4");
    other["content"]["text"] = "Something else".into();
    let settled = settle(&mut outbox, &whole(vec![other]));
    assert_eq!(settled.arrived[0].id, "c-1");
    // Something else under its name says nothing about it.
    let mut unread = read("c-1", 4, "m4");
    unread["kind"] = "aNewKind".into();
    assert_eq!(
        settle(&mut outbox, &whole(vec![unread])),
        Settled::default()
    );
}

#[test]
fn rule_2_an_entry_the_fonso_has_read_names_the_message_and_its_stored_one() {
    let states = [
        SendState::Sending,
        SendState::Held,
        SendState::Taken,
        lost(),
        SendState::TryLater("busy".into()),
        SendState::NotSent("this Fonso is paused".into()),
        SendState::Unconfirmed,
    ];
    for state in states {
        let mut outbox = outbox(state.clone());
        let settled = settle(&mut outbox, &whole(vec![read("c-1", 4, "m4")]));
        let arrived = Arrived {
            id: "c-1".into(),
            message: Some("m4".into()),
        };
        assert_eq!(settled.arrived, [arrived], "{state:?}");
        // The caller keeps its pictures first, so the row is still there.
        assert!(!settled.changed && outbox.get("c-1").is_some());
        outbox.drop_ids(&["c-1".into()]);
        assert_eq!(
            settle(&mut outbox, &whole(vec![read("c-1", 4, "m4")])),
            Settled::default()
        );
    }
}

#[test]
fn rule_2_the_recorded_waiting_entry_reads_as_held() {
    let recorded: Value = serde_json::from_str(WAITING).unwrap();
    let mut outbox = outbox(lost());
    let settled = settle(&mut outbox, &whole(vec![recorded["entries"][0].clone()]));
    assert!(settled.changed && settled.arrived.is_empty());
    assert_eq!(state(&outbox), SendState::Held);
    assert!(outbox.offers("c-1").is_empty());
}

/// Every send recorded in `queuedSends` means as an entry what it means there.
/// Only its members are recorded: the entry around them is made up here.
#[test]
fn rule_2_every_recorded_send_means_the_same_as_an_entry() {
    let recorded = [
        fixture_bytes!("phone-reader-send-held-v1/02-page-held.json").as_slice(),
        fixture_bytes!("phone-reader-send-held-v1/08-page-steer-held.json"),
        fixture_bytes!("phone-reader-send-held-v1/09-page-given-up.json"),
        fixture_bytes!("phone-reader-send-awaits-v2/02-page-restarting.json"),
        fixture_bytes!("phone-reader-send-unknown-v1/01-newest-page.json"),
        fixture_bytes!("phone-reader-send-host-refused-v1/02-newest-page.json"),
        fixture_bytes!("phone-reader-send-not-delivered-v1/02-newest-page.json"),
        fixture_bytes!("phone-reader-catalog-withdrawn-v1/04-page-unsent-withdrawn.json"),
        fixture_bytes!("phone-reader-catalog-withdrawn-v1/05-page-unsent-refresh-failed.json"),
        fixture_bytes!("phone-reader-account-wait-v2/05-queued-limit.json"),
        fixture_bytes!("phone-reader-account-wait-v2/06-queued-selection.json"),
        fixture_bytes!("phone-reader-account-wait-v2/07-queued-final.json"),
        fixture_bytes!("phone-reader-capacity-wait-v1/04-queued-unsent.json"),
        fixture_bytes!("phone-reader-media-limit-v1/03-unsent-media-limit.json"),
        fixture_bytes!("phone-reader-run-stopped-v1/04-unsent-tool-loop.json"),
        fixture_bytes!("phone-reader-queued-sends-v1/10-unsent-entries.synthetic.json"),
    ];
    let mut read = 0;
    for row in recorded.iter().flat_map(|bytes| queued_sends(bytes)) {
        let sent: QueuedSend = serde_json::from_value(row.clone()).unwrap();
        let id = &*sent.client_message_id;
        let as_entry = match &*sent.state {
            "queued" => "waiting",
            "unsent" => "refused",
            state => state,
        };
        let mut members = row.clone();
        members.as_object_mut().unwrap().remove("clientMessageId");
        let entry = person(id, 1, as_entry, members);
        let read_entry: Entry = serde_json::from_value(entry.clone()).unwrap();
        assert_eq!(QueuedSend::of_entry(&read_entry), Some(sent.clone()));

        let mut today = with(vec![message(id, SendState::Taken)]);
        let wait = today.apply_queue_entry(id, &sent, T0);
        let mut listed = with(vec![message(id, SendState::Taken)]);
        let settled = settle(&mut listed, &whole(vec![entry]));
        assert_eq!(settled.wait, wait, "{row}");
        listed.sent[0].listed = Listed::default();
        assert_eq!(listed.sent, today.sent, "{row}");
        read += 1;
    }
    assert_eq!(read, 25);
}

/// What some of them mean, said here once more, so that both ways can't be
/// wrong together.
#[test]
fn rule_2_waits_and_reasons_keep_their_meaning() {
    let refused = |members: Value| {
        let mut outbox = outbox(SendState::Taken);
        let settled = settle(
            &mut outbox,
            &whole(vec![person("c-1", 1, "refused", members)]),
        );
        (outbox.sent.remove(0), settled.wait)
    };
    let (sent, wait) = refused(json!({
        "reason": "error", "runnerCode": "account_limit_exhausted",
        "endedAtMs": T0 - 20_000, "retryAfterMs": 120_000,
    }));
    assert!(matches!(sent.state, SendState::TryLater(_)));
    assert_eq!(sent.not_before, Some(T0 + 100_000));
    assert_eq!(wait, Some(Duration::from_secs(100)));

    let (sent, wait) = refused(json!({"reason": "host_refused", "cause": "attachment_unreadable"}));
    let words = "The Fonso\u{2019}s host can\u{2019}t read a file in this message.";
    assert_eq!(sent.state, SendState::HostRefused(Some(words.into())));
    assert!(sent.refusal().is_some() && wait.is_none());

    let (sent, _) = refused(json!({"reason": "runner_unavailable"}));
    assert_eq!(sent.state, SendState::RunnerUnavailable);
    let (sent, _) = refused(json!({"reason": "error", "runnerCode": "harness_broken"}));
    let broken = NeedsProgram {
        switched_off: false,
        broken: true,
        reason: None,
    };
    assert_eq!(sent.state, SendState::NeedsProgram(broken));
    // A member that can't be read hides neither the message nor its state.
    let (sent, _) = refused(json!({"reason": ["new"], "endedAtMs": "soon"}));
    assert_eq!(
        sent.state,
        SendState::NotSent("it was never delivered".into())
    );

    let mut outbox = outbox(SendState::Taken);
    settle(
        &mut outbox,
        &whole(vec![person("c-1", 1, "unknown", json!({}))]),
    );
    assert_eq!(state(&outbox), SendState::Unconfirmed);
}

#[test]
fn cost_declined_list_entry_stops_an_unanswered_send_and_uses_the_same_words() {
    let mut outbox = outbox(lost());
    let held = whole(vec![person(
        "c-1",
        1,
        "refused",
        json!({"reason": "error", "runnerCode": "spend_limit_reached",
            "detail": {"limit": {"reason": "declined"}}}),
    )]);
    let settled = settle(&mut outbox, &held);
    assert!(settled.changed && settled.wait.is_none() && settled.arrived.is_empty());
    super::super::cost_declined_tests::assert_stopped(&outbox.sent[0]);
}

/// The entry proves that the host took the message, so nothing sends it again,
/// whatever this app was about to do.
#[test]
fn rule_2_an_entry_ends_every_try_of_its_own() {
    let held = whole(vec![person("c-1", 1, "waiting", json!({}))]);
    let mut waits = outbox(SendState::Sending);
    waits.unreached("c-1", "no link".into());
    assert!(waits.sent[0].resends());
    let mut due = waits.clone_for_test();
    due.due_retries_at(0., T0);
    assert_eq!(due.due_retries_at(9., T0).due, ["c-1"]);
    let mut moves = outbox(SendState::DeferredByMove);
    moves.sent[0].movement = Some(Wait::default());
    moves.sent[0].ready = true;
    for mut outbox in [waits, due, moves, outbox(lost())] {
        assert!(settle(&mut outbox, &held).changed);
        assert_eq!(state(&outbox), SendState::Taken);
        assert!(!outbox.has_move_queue("a"));
        assert!(outbox.due_retries_at(1e6, T0 + 1).due.is_empty());
        assert!(go(&mut outbox).is_empty(), "a taken message went again");
    }
    // One whose request is out has its answer still to come.
    let mut out = outbox(SendState::Sending);
    assert_eq!(settle(&mut out, &held), Settled::default());
    assert_eq!(state(&out), SendState::Sending);
}

/// An ending stays in the list for days. It counts once, so what the person
/// does after it stands.
#[test]
fn rule_2_an_ending_is_taken_in_once() {
    let refused = person("c-1", 1, "refused", json!({"reason": "runner_unavailable"}));
    let held = whole(vec![refused]);
    let mut outbox = outbox(SendState::Taken);
    settle(&mut outbox, &held);
    let new = outbox.retry("c-1").unwrap();
    assert_ne!(new, "c-1", "an ended id can't be taken again");
    assert_eq!(settle(&mut outbox, &held), Settled::default());
    assert_eq!(state(&outbox), SendState::Sending);
}

#[test]
fn rule_2_a_withdrawn_message_goes_without_a_word() {
    for state in [SendState::Taken, SendState::Sending, lost()] {
        let mut outbox = outbox(state);
        let mut held = whole(vec![person("c-1", 1, "waiting", json!({}))]);
        let gone = json!({"log": "a", "asOf": 10, "after": 9, "entries": [withdrawn("c-1", 10)]});
        assert_eq!(held.noticed(&answer(gone)), Taken::Done);
        let settled = settle(&mut outbox, &held);
        assert!(settled.changed && settled.arrived.is_empty());
        assert!(outbox.sent.is_empty() && outbox.offers("c-1").is_empty());
        // An answer that comes after it finds nothing and brings nothing back.
        outbox.set_state("c-1", SendState::Taken);
        assert!(outbox.sent.is_empty());
    }
}

/// Opening the watch anew forgets what was withdrawn. The name is then asked
/// for, once, and the answer brings the withdrawal back.
#[test]
fn rule_2_a_withdrawal_forgotten_by_the_list_is_asked_for_once() {
    let mut outbox = outbox(SendState::Taken);
    let mut held = whole(vec![person("c-1", 1, "waiting", json!({}))]);
    settle(&mut outbox, &held);
    // It's withdrawn while the app is away, and the watch opens anew.
    let opened = json!({"log": "a", "asOf": 12, "stretches": [{"from": "0"}]});
    assert_eq!(held.opened(&answer(opened)), Taken::Done);
    assert!(held.entry("c-1").is_none() && !held.is_withdrawn("c-1"));
    assert_eq!(settle(&mut outbox, &held), Settled::default());

    let asked = asks(&outbox, &held);
    assert_eq!(asked, ["c-1"]);
    outbox.asked(&asked);
    assert!(asks(&outbox, &held).is_empty(), "asked while it's out");
    let read = json!({"log": "a", "asOf": 12, "entries": [withdrawn("c-1", 11)]});
    assert_eq!(held.read(&answer(read), held.openings()), Taken::Done);
    // Even before the outbox has taken it in, the name isn't open any more.
    let mut before = outbox.clone_for_test();
    before.answered(&asked);
    assert!(asks(&before, &held).is_empty());

    assert!(settle(&mut outbox, &held).changed);
    assert!(!outbox.never_seen(&[]));
    outbox.answered(&asked);
    assert!(outbox.sent.is_empty() && asks(&outbox, &held).is_empty());
}

/// A refused message stays in the outbox, also through a restart. If somebody
/// takes it back meanwhile, only its name can tell.
#[test]
fn rule_2_a_refused_message_withdrawn_while_the_app_was_closed_goes() {
    let refused = person("c-1", 1, "refused", json!({"reason": "expired"}));
    let mut outbox = outbox(SendState::Taken);
    settle(&mut outbox, &whole(vec![refused]));
    let mut outbox = reopened(&outbox);
    let before = outbox.sent.clone();
    let mut held = whole(vec![]);
    let asked = asks(&outbox, &held);
    assert_eq!(asked, ["c-1"]);

    // Chat Views may have forgotten it. Then the words stay for the person.
    let mut forgotten = outbox.clone_for_test();
    forgotten.asked(&asked);
    assert!(!forgotten.never_seen(&asked));
    forgotten.answered(&asked);
    assert_eq!(forgotten.sent[0].state, before[0].state);
    assert!(asks(&forgotten, &held).is_empty());

    let read = json!({"log": "a", "asOf": 9, "entries": [withdrawn("c-1", 8)]});
    held.read(&answer(read), held.openings());
    settle(&mut outbox, &held);
    assert!(outbox.sent.is_empty());
}

/// A message that goes under a new id is another one to the list, whatever was
/// asked about the first.
#[test]
fn rule_3_a_new_id_begins_anew() {
    let mut outbox = outbox(SendState::Taken);
    outbox.asked(&ids(&["c-1"]));
    outbox.sent[0].state = SendState::RunnerUnavailable;
    let new = outbox.retry("c-1").unwrap();
    outbox.answered(&ids(&["c-1"]));
    outbox.sent[0].state = lost();
    assert_eq!(asks(&outbox, &whole(vec![])), [new]);
}

#[test]
fn rule_3_asks_only_for_open_messages_the_list_should_have() {
    let open = |state: SendState, held: &Held| !asks(&outbox(state), held).is_empty();
    let held = whole(vec![]);
    assert!(open(lost(), &held) && open(SendState::Taken, &held) && open(SendState::Held, &held));
    for state in [
        SendState::Sending,
        SendState::TryLater("busy".into()),
        SendState::NotSent("paused".into()),
        SendState::Unconfirmed,
        SendState::HostRefused(None),
        SendState::DeferredByMove,
    ] {
        assert!(!open(state.clone(), &held), "asked for {state:?}");
    }
    // Its entry is there, in whatever state.
    for entry in [
        read("c-1", 1, "m1"),
        person("c-1", 1, "waiting", json!({})),
        withdrawn("c-1", 1),
    ] {
        assert!(!open(lost(), &whole(vec![entry])));
    }
    // Nothing is held, the end isn't held, or what is held may be old.
    assert!(!open(lost(), &Held::new()));
    let mut above = Held::new();
    let page = json!({"log": "a", "asOf": 9, "stretches": [{"before": "5"}]});
    above.opened(&answer(page));
    assert!(!open(lost(), &above));
    let mut old = whole(vec![]);
    old.opened(&answer(json!({"log": "a", "asOf": 20})));
    assert!(!open(lost(), &old));
    // The Simple view of the end is enough.
    let mut simple = Held::new();
    let page = json!({"log": "a", "asOf": 9, "view": "simple", "stretches": [{}]});
    simple.opened(&answer(page));
    assert!(open(lost(), &simple));
}

#[test]
fn rule_3_asks_for_a_hundred_at_most_and_none_twice_at_a_time() {
    let sent = (0..130).map(|n| message(&format!("c-{n}"), lost()));
    let mut outbox = with(sent.collect());
    let held = whole(vec![]);
    let first = asks(&outbox, &held);
    assert_eq!((first.len(), &*first[0], &*first[99]), (100, "c-0", "c-99"));
    outbox.asked(&first);
    let second = asks(&outbox, &held);
    assert_eq!((second.len(), &*second[0]), (30, "c-100"));
    outbox.asked(&second);
    assert!(asks(&outbox, &held).is_empty());
    // A read that failed leaves them open.
    outbox.answered(&first);
    assert_eq!(asks(&outbox, &held), first);
}

/// It goes again under its id, after a moment, from its place among the
/// Fonso's messages.
#[test]
fn rule_4_a_message_never_seen_goes_again_in_its_place() {
    let mut outbox = with(vec![
        message("c-0", SendState::Taken),
        message("c-1", lost()),
        message("c-2", SendState::Sending),
    ]);
    outbox.sent[1].uncertain = true;
    outbox.asked(&ids(&["c-1"]));
    assert!(outbox.never_seen(&ids(&["c-1"])));
    outbox.answered(&ids(&["c-1"]));
    assert!(matches!(state_of(&outbox, "c-1"), SendState::TryLater(_)));
    assert!(asks(&outbox, &whole(vec![])).iter().all(|id| id != "c-1"));

    assert!(outbox.due_retries_at(0., T0).due.is_empty());
    outbox.ready("c-2");
    assert_eq!(outbox.due_retries_at(5., T0).due, ["c-1"]);
    assert_eq!(go(&mut outbox), ["c-1"], "the later one waits for its turn");
    assert!(outbox.get("c-2").unwrap().resends());
    // It surely isn't there, so what the next try says of it is believed.
    let busy = CallError::Module(serde_json::from_value(refused_for_now()).unwrap());
    let answer = outbox.get("c-1").unwrap().recorded_delivery(Err(busy));
    outbox.apply_delivery_at("c-1", answer, T0);
    assert!(outbox.get("c-1").unwrap().resends());
    // And its tries end ten minutes after the first refusal, as ever.
    assert!(outbox.due_retries_at(6., T0 + 599_000).due.is_empty());
    assert!(outbox.due_retries_at(700., T0 + 600_000).marked);
    assert!(!outbox.get("c-1").unwrap().resends());
}

#[test]
fn a_cached_account_refusal_uses_only_the_matching_entries_original_wait() {
    let mut pending = outbox(SendState::Sending);
    let receipt = serde_json::to_vec(
        &json!({"result":{"ok":false,"code":"not_delivered","terminal":true,
        "reason":"error","runnerCode":"account_limit_exhausted","retryAfterMs":90_000}}),
    )
    .unwrap();
    let delivery = pending.sent[0].recorded_delivery(Ok(receipt));
    pending.apply_delivery_at("c-1", delivery, T0);
    assert_eq!(pending.sent[0].not_before, None);
    assert!(pending.retry("c-1").is_none());

    let refused = |code| {
        person(
            "c-1",
            1,
            "refused",
            json!({
                "reason":"error","runnerCode":code,"endedAtMs":T0-20_000,"retryAfterMs":90_000
            }),
        )
    };
    assert_eq!(
        settle(
            &mut pending,
            &whole(vec![refused("account_selection_refused")])
        ),
        Settled::default()
    );
    settle(
        &mut pending,
        &whole(vec![refused("account_limit_exhausted")]),
    );
    assert_eq!(pending.sent[0].cached_account(), None);
    assert_eq!(pending.sent[0].not_before, Some(T0 + 70_000));
}

#[test]
fn an_unanswered_id_can_expire_between_queueing_and_dispatch_even_after_restart() {
    let mut pending = outbox(lost());
    pending.sent[0].at = T0;
    pending.sent[0].uncertain = true;
    assert!(pending.never_seen(&ids(&["c-1"])));
    let restarted = reopened(&pending);
    let next = restarted.get("c-1").unwrap();
    let cutoff = T0 + 169_200_000;
    assert!(!next.late_repeat(cutoff - 1));
    assert!(next.late_repeat(cutoff));

    let mut never_left = message("c-2", SendState::Sending);
    never_left.at = T0;
    assert!(!never_left.late_repeat(cutoff + 86_400_000));
}

#[test]
fn rule_4_a_message_never_seen_waits_with_the_others_for_a_move() {
    let mut outbox = with(vec![
        message("c-1", lost()),
        message("c-2", SendState::DeferredByMove),
    ]);
    outbox.sent[1].movement = Some(Wait::default());
    outbox.sent[1].ready = true;
    assert!(outbox.never_seen(&ids(&["c-1"])));
    assert_eq!(state(&outbox), SendState::DeferredByMove);
    let readers = MoveReaders {
        destination: super::super::MoveDestination::Local {
            key: ("pi".into(), "ses_b".into()),
            runner: None,
            ready: true,
        },
        ..MoveReaders::default()
    };
    let next = outbox.advance("a", 0., readers, |_| None);
    assert_eq!(next.send.as_deref(), Some("c-1"), "a later one went first");
}

#[test]
fn a_direct_outcome_unknown_stays_unconfirmed_without_a_chat_entry() {
    let answer = json!({
        "code": "runner_refused",
        "detail": {"class": "final", "runnerCode": "outcome_unknown"},
        "message": "the runner answered outcome_unknown: This chat was replaced. The message may already have run.",
    });
    for previous in [false, true] {
        let mut pending = outbox(SendState::Sending);
        if previous {
            pending.sent[0].state = lost();
            pending.sent[0].uncertain = true;
            pending.asked(&ids(&["c-1"]));
            assert_eq!(pending.retry("c-1").as_deref(), Some("c-1"));
        }
        let error = serde_json::from_value(answer.clone()).unwrap();
        let delivery = pending.sent[0].recorded_delivery(Err(CallError::Module(error)));
        pending.apply_delivery_at("c-1", delivery, T0);
        for opened in [false, true] {
            if opened {
                pending = reopened(&pending);
            }
            assert_eq!(
                state(&pending),
                SendState::Unconfirmed,
                "previous={previous}, opened={opened}"
            );
            let missing = whole(vec![]);
            settle(&mut pending, &missing);
            assert!(asks(&pending, &missing).is_empty());
            assert!(!pending.never_seen(&ids(&["c-1"])));
            assert_eq!(pending.offers("c-1"), [Choice::Delete]);
            assert!(pending.retry("c-1").is_none());
            assert!(go(&mut pending).is_empty());
        }
    }
}

#[test]
fn a_replaced_pending_message_stops_for_both_old_queues() {
    for id in ["queued", "held"] {
        let row = json!({
            "id": id, "kind": "person", "state": "unknown", "rev": 1, "simple": true,
            "place": "~001767225600000", "atMs": 1767225600000_i64,
            "content": {
                "acceptedAtMs": 1767225600000_i64, "endedAtMs": 1767225600000_i64,
                "effectId": format!("app-{id}"), "parts": [], "state": "unknown", "text": "words",
            },
        });
        let mut pending = with(vec![message(id, SendState::Held)]);
        settle(&mut pending, &whole(vec![row]));
        assert_eq!(pending.sent[0].state, SendState::Unconfirmed);
        assert_eq!(pending.offers(id), [Choice::Delete]);
        assert!(pending.retry(id).is_none());
        assert!(go(&mut pending).is_empty());
    }
}

#[test]
fn missing_local_bytes_cannot_turn_uncertainty_into_a_new_send_after_a_restart() {
    let mut pending = outbox(SendState::Unconfirmed);
    pending.sent[0].files.push(Staged {
        name: "diagram.png".into(),
        mime: "image/png".into(),
        bytes: Arc::from(vec![]),
    });
    pending.sent[0].missing.push((0, "a".repeat(64)));
    let mut opened = reopened(&pending);
    assert_eq!(opened.sent[0].missing.len(), 1);
    assert_eq!(state(&opened), SendState::Unconfirmed);
    assert!(!opened.never_seen(&ids(&["c-1"])));
    assert_eq!(opened.offers("c-1"), [Choice::Delete]);
    assert!(opened.retry("c-1").is_none());
    assert!(go(&mut opened).is_empty());
}

/// What was asked before the message moved on says nothing about it now.
#[test]
fn rule_4_a_late_never_seen_changes_nothing() {
    for now in [SendState::Sending, SendState::Taken, SendState::Held] {
        let mut outbox = outbox(lost());
        outbox.asked(&ids(&["c-1"]));
        outbox.sent[0].state = now.clone();
        assert!(!outbox.never_seen(&ids(&["c-1", "c-9"])));
        assert_eq!(state(&outbox), now);
    }
}

#[test]
fn rule_4_a_taken_message_never_seen_stays_with_the_person() {
    let held = whole(vec![]);
    for taken in [SendState::Taken, SendState::Held] {
        let mut outbox = outbox(taken);
        outbox.asked(&asks(&outbox, &held));
        assert!(outbox.never_seen(&ids(&["c-1"])));
        outbox.answered(&ids(&["c-1"]));
        for _ in 0..2 {
            assert!(matches!(state(&outbox), SendState::Unknown(_)));
            assert_eq!(outbox.offers("c-1"), [Choice::TryAgain, Choice::Delete]);
            assert!(outbox.due_retries_at(1e6, T0).due.is_empty());
            assert!(asks(&outbox, &held).is_empty(), "asked again for nothing");
            // It's the same after a restart.
            outbox = reopened(&outbox);
        }
        // Its entry turns up after all.
        settle(
            &mut outbox,
            &whole(vec![person("c-1", 9, "waiting", json!({}))]),
        );
        assert_eq!(state(&outbox), SendState::Taken);
    }
}

/// A message with files can have gone a second time under a new id that the
/// closed app never heard of. Sending it again by itself could make it two.
#[test]
fn rule_4_a_message_with_files_from_before_a_restart_stays_with_the_person() {
    let mut outbox = outbox(SendState::Sending);
    outbox.sent[0].files.push(Staged {
        name: "a.png".into(),
        mime: "image/png".into(),
        bytes: Arc::from(vec![1]),
    });
    outbox.sent[0].uploads.push(Default::default());
    let mut closed = reopened(&outbox);
    let held = whole(vec![]);
    assert_eq!(asks(&closed, &held), ["c-1"]);
    assert!(!closed.never_seen(&ids(&["c-1"])));
    assert_eq!(closed.offers("c-1"), [Choice::TryAgain, Choice::Delete]);
    assert!(closed.due_retries_at(1e6, T0).due.is_empty());
    assert!(asks(&closed, &held).is_empty());
    // Once the app knows the id its last request had, it can be sure.
    closed.retry("c-1");
    let lost = CallError::OutcomeUnknown("lost".into());
    let answer = closed.sent[0].recorded_delivery(Err(lost));
    closed.apply_delivery_at("c-1", answer, T0);
    assert_eq!(asks(&closed, &held), ["c-1"]);
    assert!(closed.never_seen(&ids(&["c-1"])));
}

#[test]
fn rule_5_offers_what_the_message_can_do_in_each_state() {
    use Choice::{CallDoctor, Delete, Discard, Edit, SendNow, TryAgain};
    let after = |state: &str, members: Value| {
        let mut outbox = outbox(SendState::Taken);
        settle(&mut outbox, &whole(vec![person("c-1", 1, state, members)]));
        outbox.offers_at("c-1", T0)
    };
    assert_eq!(after("waiting", json!({})), [SendNow]);
    assert_eq!(after("waiting", held_until(T0 + 600_000)), []);
    assert_eq!(after("unknown", json!({})), [Delete]);
    let gone = json!({"reason": "runner_unavailable"});
    assert_eq!(after("refused", gone), [TryAgain, Edit, Delete]);
    let host = json!({"reason": "host_refused"});
    assert_eq!(after("refused", host), [CallDoctor, Edit, Delete]);
    let expired = json!({"reason": "expired"});
    assert_eq!(after("refused", expired), [TryAgain, Discard]);
    let limit = json!({"runnerCode": "account_limit_exhausted", "endedAtMs": T0});
    assert_eq!(after("refused", limit), [Discard], "its wait isn't over");

    assert_eq!(outbox(SendState::Sending).offers("c-1"), []);
    assert_eq!(outbox(lost()).offers("c-1"), [TryAgain, Delete]);
    let mut waits = outbox(SendState::Sending);
    waits.unreached("c-1", "no link".into());
    waits.due_retries_at(0., T0);
    waits.due_retries_at(7., T0);
    assert_eq!(waits.offers("c-1"), [Choice::TryNow, Delete]);
    // One that joins the running turn has nothing to be moved into.
    let mut steer = outbox(SendState::Taken);
    steer.sent[0].steer = true;
    assert_eq!(steer.offers("c-1"), []);
    // Another device's message.
    assert_eq!(steer.offers("c-2"), []);
}

#[test]
fn rule_6_a_refused_message_keeps_its_words_and_files() {
    let refused = json!({"reason": "expired"});
    let mut held = whole(vec![person("c-1", 1, "refused", refused)]);
    let mut outbox = outbox(SendState::Taken);
    outbox.sent[0].text = "> as you said\n\nShip it".into();
    outbox.sent[0].files.push(Staged {
        name: "a.png".into(),
        mime: "image/png".into(),
        bytes: Arc::from(vec![1]),
    });
    let (text, files) = (outbox.sent[0].text.clone(), outbox.sent[0].files.clone());
    for _ in 0..3 {
        settle(&mut outbox, &held);
        let sent = outbox.get("c-1").unwrap();
        assert_eq!((&sent.text, &sent.files), (&text, &files));
        outbox = reopened(&outbox);
    }
    let mut edits = outbox.clone_for_test();
    edits.edit("c-1");
    assert_eq!(edits.take_editing("a")[0].text, text);
    // Taken back on another device, it's gone here as well.
    let gone = json!({"log": "a", "asOf": 10, "after": 9, "entries": [withdrawn("c-1", 10)]});
    held.noticed(&answer(gone));
    settle(&mut outbox, &held);
    assert!(outbox.sent.is_empty());
}

/// The runner that took over a session keeps the session's id, so a message can
/// arrive in its chat. How it waits or ended there is another chat's matter.
#[test]
fn rule_7_a_message_can_arrive_in_the_chat_that_took_over() {
    let mut outbox = outbox(SendState::Taken);
    let mut took = |entry: Value| outbox.settle_from_at(SESSION, "pi", &whole(vec![entry]), T0);
    for entry in [
        person("c-1", 1, "refused", json!({})),
        withdrawn("c-1", 1),
        person("c-1", 1, "waiting", held_until(T0)),
    ] {
        assert_eq!(took(entry), Settled::default());
    }
    assert_eq!(took(read("c-1", 1, "m1")).arrived.len(), 1);
    assert!(outbox.asks_for(SESSION, "pi", &whole(vec![])).is_empty());
    let other = outbox.settle_from_at("ses_b", HARNESS, &whole(vec![read("c-1", 1, "m1")]), T0);
    assert_eq!(other, Settled::default());
}

/// The Fonso got another harness and with it a new session.
fn new_home(chat: &Key) -> Home<'_> {
    Home {
        agent: "a",
        chat,
        runner: Some("pi"),
        computer: Some("studio"),
        binding: Some(3),
    }
}

#[test]
fn what_was_never_delivered_goes_along_to_the_fonsos_new_session() {
    let chat: Key = ("pi".into(), "ses_new".into());
    let home = new_home(&chat);
    let refused = person("c-1", 1, "refused", json!({"reason": "expired"}));
    for before in [
        SendState::NotSent("It waited too long".into()),
        SendState::Taken,
        lost(),
    ] {
        let mut outbox = outbox(before.clone());
        outbox.sent[0].files.push(Staged {
            name: "a.png".into(),
            mime: "image/png".into(),
            bytes: Arc::from(vec![1]),
        });
        outbox.sent[0].uploads = vec![Upload::Done("/old/a.png".into())];
        assert!(!outbox.follow(&home, &whole(vec![])), "nothing says so yet");
        assert!(outbox.follow(&home, &whole(vec![refused.clone()])));
        assert!(!outbox.follow(&home, &whole(vec![refused.clone()])), "once");
        let settled = outbox.settle_from_at("ses_new", "pi", &whole(vec![refused.clone()]), T0);
        assert!(settled.changed, "{before:?}");

        let mut outbox = reopened(&outbox);
        let sent = &outbox.sent[0];
        assert_eq!((&sent.harness, &sent.session), (&chat.0, &chat.1));
        assert_eq!(sent.runner(), Some("pi"));
        assert_eq!(sent.computer.as_deref(), Some("studio"));
        assert_eq!(sent.uploads_for_test(), [Upload::NotDone]);
        assert!(matches!(sent.state, SendState::NotSent(_)), "{before:?}");
        assert!(go(&mut outbox).is_empty(), "nothing goes by itself");
        let again = outbox.retry("c-1").expect("it can go again");
        assert_ne!(again, "c-1", "as a new message");
    }
}

#[test]
fn a_message_that_may_have_arrived_goes_along_as_such() {
    let chat: Key = ("pi".into(), "ses_new".into());
    let mut outbox = outbox(SendState::Taken);
    let unknown = whole(vec![person("c-1", 1, "unknown", json!({}))]);
    assert!(outbox.follow(&new_home(&chat), &unknown));
    outbox.settle_from_at("ses_new", "pi", &unknown, T0);
    assert_eq!(state(&outbox), SendState::Unconfirmed);
}

#[test]
fn a_message_under_way_or_taken_goes_nowhere() {
    let chat: Key = ("pi".into(), "ses_new".into());
    let home = new_home(&chat);
    let refused = person("c-1", 1, "refused", json!({}));
    let mut out = outbox(SendState::Sending);
    assert!(!out.follow(&home, &whole(vec![refused.clone()])));
    assert_eq!(out.sent[0].session, SESSION);

    let mut taken = outbox(SendState::Taken);
    for entry in [
        person("c-1", 1, "waiting", held_until(T0)),
        read("c-1", 1, "m1"),
        withdrawn("c-1", 1),
    ] {
        assert!(!taken.follow(&home, &whole(vec![entry])));
    }
    let another = Home { agent: "b", ..home };
    assert!(!taken.follow(&another, &whole(vec![refused])));
    assert_eq!(taken.sent[0].session, SESSION);
}

/// One message all the way, answer by answer.
#[test]
fn the_way_of_one_message() {
    let mut outbox = Outbox::default();
    let mut held = whole(vec![]);
    outbox.enqueue(message("c-1", SendState::Sending));
    outbox.ready("c-1");
    assert_eq!(go(&mut outbox), ["c-1"]);
    assert_eq!(settle(&mut outbox, &held), Settled::default());
    assert!(asks(&outbox, &held).is_empty() && outbox.offers("c-1").is_empty());

    // The answer is lost.
    let lost = CallError::OutcomeUnknown("lost".into());
    let answered = outbox.sent[0].recorded_delivery(Err(lost));
    outbox.apply_delivery_at("c-1", answered, T0);
    assert!(matches!(state(&outbox), SendState::Unknown(_)));
    assert_eq!(outbox.offers("c-1"), [Choice::TryAgain, Choice::Delete]);

    // It's asked for by name, and Chat Views holds it for the runner.
    let asked = asks(&outbox, &held);
    assert_eq!(asked, ["c-1"]);
    outbox.asked(&asked);
    let waits = person("c-1", 9, "waiting", held_until(T0 + 600_000));
    let read_by_name = json!({"log": "a", "asOf": 9, "entries": [waits]});
    assert_eq!(
        held.read(&answer(read_by_name), held.openings()),
        Taken::Done
    );
    assert!(settle(&mut outbox, &held).changed);
    outbox.answered(&asked);
    assert_eq!(state(&outbox), SendState::Held);
    assert!(asks(&outbox, &held).is_empty() && outbox.offers("c-1").is_empty());

    // The runner is back, and the message waits for its turn there.
    let mut notice = |after: u64, entry: Value| {
        let told = json!({"log": "a", "asOf": after + 1, "after": after, "entries": [entry]});
        assert_eq!(held.noticed(&answer(told)), Taken::Done);
        settle(&mut outbox, &held)
    };
    assert!(notice(9, person("c-1", 10, "waiting", json!({}))).changed);
    // A version that says the same changes nothing.
    assert!(!notice(10, person("c-1", 11, "waiting", json!({}))).changed);
    // The Fonso reads it.
    let settled = notice(11, read("c-1", 12, "m4"));
    assert_eq!(settled.arrived[0].message.as_deref(), Some("m4"));
    assert_eq!(state(&outbox), SendState::Taken);
    outbox.drop_ids(&ids(&["c-1"]));
    assert_eq!(settle(&mut outbox, &held), Settled::default());
    assert!(asks(&outbox, &held).is_empty() && outbox.offers("c-1").is_empty());
}

fn state_of(outbox: &Outbox, id: &str) -> SendState {
    outbox.get(id).unwrap().state
}

fn refused_for_now() -> Value {
    json!({"code": "runner_refused", "message": "busy", "detail": {"class": "transient"}})
}

/// The outbox after the app was closed and opened again.
fn reopened(outbox: &Outbox) -> Outbox {
    let kept = serde_json::to_string(&outbox.kept()).unwrap();
    let kept: std::collections::BTreeMap<String, Vec<SavedMessage>> =
        serde_json::from_str(&kept).unwrap();
    let mut opened = Outbox::default();
    for (agent, saved) in &kept {
        opened.restore_kept(agent, saved, CLOSED_WHILE_SENDING);
    }
    opened
}

impl Outbox {
    fn clone_for_test(&self) -> Self {
        with(self.sent.clone())
    }
}
