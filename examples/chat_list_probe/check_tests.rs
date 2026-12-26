use super::*;
use alfonso_chat::list::{
    chats::{Chats, Room},
    follow::{Event, Limits, Screen, Sees, What},
    shared::{Growth, Taken},
    wire,
};
use serde_json::{Value, json};

const PLAIN: &[u8] = include_bytes!("../../fixtures/chat-list-draft-6/plain-text.json");
const KINDS: &[u8] = include_bytes!("../../fixtures/chat-list-draft-6/every-kind.json");
const WAITING: &[u8] = include_bytes!("../../fixtures/chat-list-draft-6/waiting.json");

fn answer(bytes: &[u8]) -> Answer {
    wire::answer(bytes).unwrap()
}

fn hold(answer: &Answer) -> Held {
    let mut held = Held::new();
    assert_eq!(held.opened(answer), Taken::Done);
    held
}

fn notice(opening: &Answer) -> Answer {
    Answer::told(&opening.log, View::Full, opening.as_of, opening.as_of + 1)
}

fn changed(before: &Snapshot, after: &Snapshot) -> Checks {
    let mut checks = Checks::default();
    checks.changed(before, after, |_| false);
    checks
}

fn faults(checks: &Checks) -> Vec<Problem> {
    checks.faults.iter().map(|fault| fault.problem).collect()
}

#[test]
fn recorded_openings_already_have_a_stable_list_when_returning() {
    let mut chats = Chats::new(Room {
        watched: 2,
        held: 2,
        chat: Limits {
            read: 60,
            ahead: 30,
            held: 100,
        },
    });
    let sees = Sees {
        view: View::Full,
        at_end: true,
        between: None,
    };
    for (i, bytes) in [PLAIN, KINDS].into_iter().enumerate() {
        let screen = Screen(i as u64);
        let chat = ("broca".into(), i.to_string());
        let open = chats.show(screen, &chat, sees.clone(), || None, 0);
        let watch = open
            .iter()
            .flat_map(|step| &step.output.asks)
            .find(|ask| {
                matches!(
                    ask.what,
                    What::Watch {
                        view: View::Full,
                        ..
                    }
                )
            })
            .unwrap();
        let steps = chats.handle(&chat, Event::Notice(watch.id, bytes.to_vec()), 1);
        assert!(steps.iter().any(|step| step.output.draw));
        let read = || panic!("a watched chat is already held");
        let before = Snapshot::from(chats.of(&chat).unwrap().held());
        assert!(!before.end().unwrap().1.is_empty());
        assert!(faults(&changed(&Snapshot::default(), &before)).is_empty());
        let leave = chats.leave(screen, 2);
        let show = chats.show(screen, &chat, sees.clone(), read, 2);
        for step in leave.iter().chain(&show) {
            assert!(
                !step
                    .output
                    .asks
                    .iter()
                    .any(|ask| matches!(ask.what, What::Watch { .. }))
            );
        }
        assert_eq!(Snapshot::from(chats.of(&chat).unwrap().held()), before);
    }
}

#[test]
fn a_recorded_waiting_entry_can_move_up_when_stored() {
    let opening = answer(PLAIN);
    let mut held = hold(&opening);
    let entry: Entry = serde_json::from_slice::<Value>(WAITING)
        .unwrap()
        .get("entries")
        .unwrap()
        .get(0)
        .cloned()
        .map(serde_json::from_value)
        .unwrap()
        .unwrap();
    assert_eq!(entry.state, State::Waiting);
    let mut queued = notice(&opening);
    let mut waiting = entry;
    waiting.rev = queued.as_of;
    queued.entries.push(waiting.clone());
    assert_eq!(held.noticed(&queued), Taken::Done);
    let before = Snapshot::from(&held);
    let mut stored = Answer::told(&queued.log, View::Full, queued.as_of, queued.as_of + 1);
    waiting.state = State::Settled;
    waiting.place = "0000000000.00000".into();
    waiting.rev = stored.as_of;
    stored.entries.push(waiting);
    assert_eq!(held.noticed(&stored), Taken::Done);
    assert!(changed(&before, &Snapshot::from(&held)).faults.is_empty());
}

#[test]
fn detects_reordering_even_when_places_stay_the_same() {
    let before = Snapshot::from(&hold(&answer(PLAIN)));
    let mut after = before.clone();
    after.runs[0].2.swap(0, 1);
    assert_eq!(faults(&changed(&before, &after)), [Problem::Order]);
    let mut after = before.clone();
    after.runs[0].2[0].place.push('a');
    after.runs[0].2[0].rev += 1;
    assert_eq!(faults(&changed(&before, &after)), [Problem::Place]);
}

#[test]
fn distinguishes_an_omission_from_a_withdrawal_or_a_forgotten_stretch() {
    let opening = answer(PLAIN);
    let mut held = hold(&opening);
    let before = Snapshot::from(&held);
    let mut after = before.clone();
    let old = after.runs[0].2.remove(0);
    assert_eq!(faults(&changed(&before, &after)), [Problem::Disappeared]);

    let mut withdrawn = old;
    withdrawn.state = State::Withdrawn;
    withdrawn.rev = opening.as_of + 1;
    withdrawn.place.clear();
    withdrawn.content.clear();
    let mut next = notice(&opening);
    next.entries.push(withdrawn);
    assert_eq!(held.noticed(&next), Taken::Done);
    let mut checks = Checks::default();
    checks.changed(&before, &Snapshot::from(&held), |id| held.is_withdrawn(id));
    assert_eq!(checks.withdrawn, 1);
    assert!(checks.faults.is_empty());

    let second = before.runs[0].2[1].place.clone();
    let mut held = hold(&opening);
    held.let_go(&Stretch::new(None, Some(second)));
    let checks = changed(&before, &Snapshot::from(&held));
    assert!(checks.faults.is_empty());
    assert_eq!(checks.withdrawn, 0);
}

#[test]
fn counts_a_rewrite_but_not_appended_words() {
    let mut opening = answer(PLAIN);
    let first = opening
        .entries
        .iter_mut()
        .find(|entry| entry.kind == Kind::Passage)
        .unwrap();
    first.state = State::Writing;
    let (id, rev, len) = (first.id.clone(), first.rev, first.text().unwrap().len());
    let mut held = hold(&opening);
    let before = Snapshot::from(&held);
    let mut next = notice(&opening);
    next.growth
        .push(Growth::new(&id, next.as_of, rev, " A little more."));
    assert_eq!(held.noticed(&next), Taken::Done);
    let longer = Snapshot::from(&held);
    assert!(changed(&before, &longer).rewrites.is_empty());

    let mut rewrite = held.entry(&id).unwrap().clone();
    rewrite.content.insert("text".into(), "Elsewhere.".into());
    rewrite.rev += 1;
    let mut next = Answer::told(&opening.log, View::Full, next.as_of, rewrite.rev);
    next.entries.push(rewrite);
    assert_eq!(held.noticed(&next), Taken::Done);
    let checks = changed(&longer, &Snapshot::from(&held));
    assert_eq!(
        checks.rewrites,
        [Rewrite {
            entry: id,
            kind: Kind::Passage,
            before_bytes: len + 15,
            after_bytes: 10
        }]
    );
    assert!(checks.faults.is_empty());
}

#[test]
fn flags_a_call_running_again_and_new_writing_on_finished_words() {
    let before = Snapshot::from(&hold(&answer(KINDS)));
    let mut after = before.clone();
    for (kind, state) in [
        (Kind::Call, State::Running),
        (Kind::Passage, State::Writing),
    ] {
        let entry = after.runs[0]
            .2
            .iter_mut()
            .find(|entry| entry.kind == kind)
            .unwrap();
        entry.state = state;
        entry.rev += 1;
    }
    assert_eq!(
        faults(&changed(&before, &after)),
        [Problem::State, Problem::State]
    );
    let mut after = before.clone();
    let passage = after.runs[0]
        .2
        .iter_mut()
        .find(|entry| entry.kind == Kind::Passage)
        .unwrap();
    passage
        .content
        .insert("text".into(), "Edited after settling.".into());
    passage.rev += 1;
    assert_eq!(faults(&changed(&before, &after)), [Problem::State]);
}

#[test]
fn reports_backdated_versions_that_the_follower_hides() {
    let opening = answer(PLAIN);
    let before = Snapshot::from(&hold(&opening));
    let mut next = notice(&opening);
    let mut call = opening
        .entries
        .iter()
        .find(|entry| entry.kind == Kind::Call)
        .unwrap()
        .clone();
    call.rev -= 1;
    next.entries.push(call);
    let mut checks = Checks::default();
    checks.live_versions(&before, &next, false);
    assert_eq!(faults(&checks), [Problem::Revision]);

    let mut after = before.clone();
    after.runs[0].2[0].rev -= 1;
    assert_eq!(faults(&changed(&before, &after)), [Problem::Revision]);
}

#[test]
fn rejects_two_names_for_the_same_kind_message_and_part() {
    let mut opening = answer(PLAIN);
    let mut alias = opening
        .entries
        .iter()
        .find(|entry| entry.kind == Kind::Call)
        .unwrap()
        .clone();
    alias.id = "another-name".into();
    alias.place.push('a');
    opening.entries.push(alias);
    let checks = changed(&Snapshot::default(), &Snapshot::from(&hold(&opening)));
    assert_eq!(faults(&checks), [Problem::Alias]);
}
