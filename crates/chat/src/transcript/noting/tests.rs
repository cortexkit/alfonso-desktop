use super::super::through;
use super::*;
use crate::activity::Activity;
use crate::transcript::{
    Before, Display, Frame, Held, Key, LastRun, Message, Page, Readable, ReplyMethod, Transcripts,
    Update, apply_claimed, notice, page,
};
use crate::wake::{Records, WakeRecord};
use serde_json::{Value, json};
use std::time::Instant;

/// Message `n` as Occipital serves it: every fourth is the person's, the
/// others are the agent's, each with a call.
fn row(n: usize) -> Value {
    if n.is_multiple_of(4) {
        return json!({"messageId": format!("m{n}"), "ordinal": n, "role": "user",
            "parts": [{"type": "text", "text": format!("question {n}")}]});
    }
    json!({"messageId": format!("m{n}"), "ordinal": n, "role": "assistant",
        "parts": [{"type": "text", "text": format!("answer {n}")},
            {"type": "tool", "callKey": format!("call{n}"), "tool": "read", "status": "completed"}]})
}

fn read(rows: Vec<Value>) -> Page {
    page(&serde_json::to_vec(&json!({"result": {"messages": rows, "version": "v1"}})).unwrap())
        .unwrap()
}

fn rows(range: std::ops::RangeInclusive<usize>) -> Page {
    read(range.map(row).collect())
}

/// Message `n` with other words than [`row`] gives it.
fn reworded(n: usize) -> Message {
    let mut value = row(n);
    value["parts"][0]["text"] = json!("other words");
    read(vec![value]).messages.remove(0)
}

fn key() -> Key {
    ("thalamus-harness".into(), "s".into())
}

/// A chat an app shows, holding `range` from its newest page, whose reader
/// has taken everything so far.
fn shown(range: std::ops::RangeInclusive<usize>) -> Transcripts {
    let mut all = Transcripts::default();
    all.apply_test(&key(), Update::Page(rows(range)));
    chat(&mut all).take_changes();
    all
}

fn chat(all: &mut Transcripts) -> &mut Transcript {
    all.by.get_mut(&key()).unwrap()
}

/// What `update` changed.
fn after(all: &mut Transcripts, update: Update) -> Changes {
    all.apply_test(&key(), update);
    chat(all).take_changes()
}

fn messages(ids: &[&str]) -> Changes {
    Changes {
        messages: ids.iter().map(|id| Arc::from(*id)).collect(),
        ..Changes::default()
    }
}

fn with_turn(changes: Changes) -> Changes {
    Changes {
        turn: true,
        ..changes
    }
}

fn words(message: &str, chunk: &str) -> Update {
    let mut display = Display::frames(vec![Frame::Text {
        message_id: message.into(),
        order: None,
        reasoning: false,
        chunk: chunk.into(),
        rich_ui: None,
        reply_method: ReplyMethod::Unknown,
    }]);
    if let Display::Frames(batch) = &mut display {
        batch.mode = crate::transcript::Mode::Plain;
    }
    Update::Display(display)
}

/// An app that holds one chat takes the follow's updates on the chat
/// itself, with no store around it, and hears the same changes.
#[test]
fn a_chat_held_alone_takes_updates_and_names_the_same_changes() {
    let mut alone = Transcript::default();
    let mut all = Transcripts::default();
    let updates: [fn() -> Update; 3] = [
        || Update::Page(rows(1..=6)),
        || words("live", "a word"),
        || Update::Page(rows(2..=7)),
    ];
    for update in updates {
        alone.take_update(update(), None);
        all.apply_test(&key(), update());
        assert_eq!(alone.take_changes(), chat(&mut all).take_changes());
    }
    assert_eq!(alone.messages, chat(&mut all).messages);

    let held = alone.messages.clone();
    alone.take_update(
        Update::NotReadable(crate::transcript::NotReadable {
            op: "session.transcript_page",
            message: "not here".into(),
            archive: None,
        }),
        None,
    );
    assert_eq!(alone.messages, held);
}

#[test]
fn a_new_message_is_named() {
    let mut all = shown(1..=6);
    let changes = after(&mut all, Update::Turns(rows(7..=7).messages));
    assert_eq!(changes, with_turn(messages(&["m7"])));
    let changes = after(&mut all, Update::Turns(rows(8..=8).messages));
    assert_eq!(
        changes,
        messages(&["m8"]),
        "the person's leaves the agent's newest message as it was"
    );
}

#[test]
fn the_newest_page_again_names_nothing() {
    let mut all = shown(1..=6);
    assert_eq!(
        after(&mut all, Update::Page(rows(1..=6))),
        Changes::default()
    );
    assert_eq!(
        after(&mut all, Update::Turns(rows(5..=6).messages)),
        Changes::default(),
        "nor do messages a watch repeats"
    );
}

#[test]
fn the_newest_page_with_one_message_changed_names_that_one() {
    let mut all = shown(1..=6);
    let mut newest = rows(1..=6);
    newest.messages[2] = reworded(3);
    assert_eq!(after(&mut all, Update::Page(newest)), messages(&["m3"]));
}

#[test]
fn an_older_page_names_what_it_brings_and_moves_every_place() {
    let mut all = shown(5..=8);
    // It overlaps what is held.
    assert_eq!(
        after(&mut all, Update::Older(rows(2..=5))),
        messages(&["m2", "m3", "m4"])
    );
    let chat = chat(&mut all);
    assert_eq!(chat.place("m2"), Some(0));
    assert_eq!(chat.place("m8"), Some(6));
    assert_eq!(chat.place("m1"), None);
}

#[test]
fn messages_let_go_are_named_and_the_others_keep_their_places() {
    let mut all = shown(1..=401);
    let chat = chat(&mut all);
    assert!(chat.cut_history());
    let gone: Vec<String> = (1..=101).map(|n| format!("m{n}")).collect();
    let gone: Vec<&str> = gone.iter().map(String::as_str).collect();
    assert_eq!(chat.take_changes(), messages(&gone));
    assert_eq!(chat.place("m101"), None);
    assert_eq!(chat.place("m102"), Some(0));
    assert_eq!(chat.place("m401"), Some(299));
}

#[test]
fn a_claim_that_cuts_the_end_names_the_old_end_and_the_new() {
    let mut all = shown(1..=6);
    // Message 4 comes again as it was, 5 with other words; 6 is gone and 7
    // and 9 are new.
    let mut end = rows(4..=4).messages;
    end.push(reworded(5));
    end.extend(rows(7..=7).messages);
    end.extend(rows(9..=9).messages);
    assert_eq!(
        after(&mut all, Update::Rewritten(end)),
        with_turn(messages(&["m5", "m6", "m7", "m9"]))
    );
    assert_eq!(chat(&mut all).place("m9"), Some(6));
}

#[test]
fn a_rewritten_history_keeps_nothing() {
    let mut all = shown(1..=6);
    let changes = after(
        &mut all,
        Update::Replaced(rows(11..=14).messages, Some(Before::Ordinal(11))),
    );
    assert_eq!(
        changes,
        Changes {
            all: true,
            turn: true,
            ..Changes::default()
        }
    );
    // A whole new list that holds some of the same messages isn't one.
    let changes = after(&mut all, Update::Replaced(rows(12..=15).messages, None));
    assert_eq!(changes, with_turn(messages(&["m11", "m15"])));
}

#[test]
fn a_record_that_arrives_late_names_its_message() {
    let mut all = shown(1..=6);
    all.by.get_mut(&key()).unwrap().readable = Readable::Ready;
    assert_eq!(
        after(&mut all, Update::Turns(rows(8..=8).messages)),
        Changes::default(),
        "it waits for its record"
    );
    let now = Instant::now();
    let asked = all.begin_wakes(&key(), now).unwrap();
    let record: WakeRecord = serde_json::from_value(json!({"items": []})).unwrap();
    let records = Records {
        messages: [("m8".to_owned(), record)].into(),
        notices: None,
    };
    all.apply_wakes(&key(), &asked, Ok(records), now);
    assert_eq!(chat(&mut all).take_changes(), messages(&["m8"]));
}

#[test]
fn a_calls_notices_name_the_call() {
    let mut all = shown(1..=3);
    let note = |text: &str| {
        serde_json::from_value(json!({"sender": "aft", "text": text}))
            .map(|note: crate::notices::Notice| vec![note])
            .unwrap()
    };
    let calls = ["call1".to_owned(), "call2".to_owned()];
    let mut answer = |answer: Vec<(&str, _)>| {
        let answer = answer
            .into_iter()
            .map(|(call, notes)| (call.to_owned(), notes))
            .collect();
        all.apply_notices(&key(), &calls, Ok(answer));
        chat(&mut all).take_changes()
    };
    let named = |calls: &[&str]| Changes {
        calls: calls.iter().map(|call| (*call).to_owned()).collect(),
        ..Changes::default()
    };
    assert_eq!(answer(vec![("call1", note("one"))]), named(&["call1"]));
    assert_eq!(answer(vec![("call1", note("one"))]), named(&[]));
    assert_eq!(answer(vec![("call1", note("two"))]), named(&["call1"]));
    assert_eq!(answer(Vec::new()), named(&["call1"]), "it has none now");
}

#[test]
fn a_live_step_that_takes_its_stored_id_names_both() {
    let mut all = shown(1..=3);
    assert_eq!(after(&mut all, words("live-1", "So")), Changes::default());
    assert_eq!(after(&mut all, words("live-1", " far")), Changes::default());
    let rename = crate::transcript::LiveId {
        live_id: "live-1".into(),
        message_id: "m5".into(),
    };
    assert_eq!(
        after(&mut all, Update::LiveIds(vec![rename])),
        messages(&["live-1", "m5"])
    );
    assert_eq!(chat(&mut all).live.as_ref().unwrap().message_id, "m5");
}

#[test]
fn a_reply_that_ends_or_is_dropped_is_named() {
    let mut all = shown(1..=3);
    after(&mut all, words("m5", "So far"));
    let end = |frame| Update::Display(Display::frames(vec![frame]));
    assert_eq!(after(&mut all, end(Frame::End)), messages(&["m5"]));
    assert_eq!(after(&mut all, end(Frame::Gap)), messages(&["m5"]));
}

#[test]
fn a_turn_that_ends_is_told() {
    let mut all = shown(1..=3);
    let turn = with_turn(Changes::default());
    let busy = || Update::Activity(Activity::Busy);
    assert_eq!(after(&mut all, busy()), turn);
    assert_eq!(after(&mut all, busy()), Changes::default());
    let run = |state: &str| {
        Update::Run(LastRun {
            run_id: "r".into(),
            state: state.into(),
            ..LastRun::default()
        })
    };
    assert_eq!(after(&mut all, run("paused")), turn, "its calls don't run");
    assert_eq!(after(&mut all, run("completed")), turn);
    assert_eq!(after(&mut all, Update::Activity(Activity::Idle)), turn);
}

#[test]
fn a_turns_report_names_its_message() {
    let mut all = shown(1..=6);
    let mut again = rows(1..=6);
    again.turn_ends = crate::transcript::ReportedEnds::decode(Some(json!(["m3"])));
    let changes = after(&mut all, Update::Page(again.clone()));
    assert_eq!(changes, messages(&["m1", "m2", "m3", "m4", "m5", "m6"]));
    assert_eq!(after(&mut all, Update::Page(again.clone())), messages(&[]));
    // Another version forgets the reports, and brings the same ones.
    again.version = Some("v2".into());
    assert_eq!(after(&mut all, Update::Page(again)), messages(&[]));
}

#[test]
fn the_older_conversation_counts_like_the_messages() {
    let mut all = shown(5..=8);
    assert_eq!(
        after(&mut all, Update::SimpleOlder(rows(1..=4))),
        messages(&["m1", "m2", "m3", "m4"])
    );
    // An older page holds two of them in full, so they move over to it.
    assert_eq!(
        after(&mut all, Update::Older(rows(3..=4))),
        messages(&["m3", "m4"])
    );
    // The page is the whole chat's again, and the older conversation goes.
    assert_eq!(
        after(&mut all, Update::Page(rows(3..=8))),
        messages(&["m1", "m2"])
    );
}

#[test]
fn a_chat_nobody_asks_about_keeps_few_names() {
    let mut all = shown(1..=3);
    chat(&mut all).noted.unchecked = true;
    for from in (0..=NAMES_KEPT).step_by(1000) {
        all.apply_test(&key(), Update::Turns(rows(from + 4..=from + 1003).messages));
        assert!(chat(&mut all).noted.changes.messages.len() <= NAMES_KEPT);
    }
    let changes = chat(&mut all).take_changes();
    assert!(changes.all && changes.messages.is_empty());
    let next = Update::Turns(rows(9_001..=9_001).messages);
    assert_eq!(after(&mut all, next), with_turn(messages(&["m9001"])));
}

#[test]
fn a_new_chat_has_everything_to_make() {
    assert!(Transcript::default().take_changes().all);
    let mut built = through::chat(3);
    assert_eq!(built.place("m2"), Some(1), "before any update");
    assert!(built.take_changes().all);
    built.messages.pop();
    assert_eq!(built.place("m3"), None, "a list written from outside");
    assert!(built.take_changes().all);
}

#[test]
fn a_repeated_id_stands_at_its_first_place() {
    let twice = || read(vec![row(1), row(2), row(1), row(3)]);
    let mut chat = Transcript::default();
    let mut page = twice();
    // The reader sorts a page, which puts the two copies side by side.
    page.messages.swap(1, 2);
    chat.apply(Update::Page(page));
    assert_eq!(chat.place("m1"), Some(0));
    chat.take_changes();
    chat.apply(Update::Rewritten(vec![reworded(2)]));
    let changes = chat.take_changes();
    assert!(changes.messages.contains("m2") && changes.messages.contains("m3"));
    chat.apply(Update::Turns(rows(4..=4).messages));
    assert_eq!(chat.place("m1"), Some(0));
}

/// What one update costs a chat of `len` messages: the names it gives and
/// the messages it looks at.
fn cost(all: &mut Transcripts, update: impl FnOnce(&mut Transcripts)) -> (usize, usize) {
    LOOKED.with(|looked| looked.set(0));
    update(all);
    let looked = LOOKED.with(std::cell::Cell::get);
    let changes = chat(all).take_changes();
    assert!(!changes.all);
    (changes.messages.len() + changes.calls.len(), looked)
}

#[test]
fn an_update_costs_the_same_in_a_long_chat() {
    let costs = |len: usize| {
        let mut all = Transcripts::default();
        let mut newest = rows(1..=len);
        newest.turn_ends = crate::transcript::ReportedEnds::decode(Some(json!([])));
        let mut held = Held::from_page(&newest).unwrap();
        all.apply_test(&key(), Update::Page(newest));
        let chat = chat(&mut all);
        chat.noted.unchecked = true;
        chat.readable = Readable::Ready;
        chat.notices_listening = true;
        chat.notices_read = chat
            .messages
            .iter()
            .map(|row| row.message_id.replace('m', "call"))
            .collect();
        for update in [
            Update::Held(Some(held.clone())),
            Update::Activity(Activity::Busy),
        ] {
            all.apply_test(&key(), update);
        }
        self::chat(&mut all).take_changes();

        // Each claim's answer vouches for every message held.
        let mut claim = |all: &mut Transcripts, n: usize, how: &str| {
            let mut body = json!({"claim": "matched", "vouchedFromMessageId": "m1",
                "newTurns": [row(n)], "version": "v1", "turnEnds": [format!("m{n}")]});
            if how == "diverged" {
                body["claim"] = json!(how);
                body.as_object_mut().unwrap().remove("newTurns");
                let mut row = row(n);
                row["parts"][0]["text"] = json!("rewritten");
                body["resync"] = json!({"messages": [row]});
            }
            let mut updates = Vec::new();
            let claimed = notice(&serde_json::to_vec(&body).unwrap()).unwrap();
            held = apply_claimed(&held, &claimed, &mut updates).unwrap();
            for update in updates {
                all.apply_test(&key(), update);
            }
        };
        let new = len + 1;
        // The first answer learns the ends of all the messages, once.
        claim(&mut all, new, "matched");
        self::chat(&mut all).take_changes();
        let message = cost(&mut all, |all| claim(all, new + 1, "matched"));
        let step = cost(&mut all, |all| claim(all, new + 1, "diverged"));
        let person = (new + 2).next_multiple_of(4);
        let record = cost(&mut all, |all| {
            all.apply_test(&key(), Update::Turns(rows(person..=person).messages));
            let now = Instant::now();
            let asked = all.begin_wakes(&key(), now).unwrap();
            all.apply_wakes(&key(), &asked, Ok(Records::default()), now);
        });
        all.apply_test(&key(), words("live", "So"));
        let word = cost(&mut all, |all| {
            all.apply_test(&key(), words("live", " far"))
        });
        [
            ("a new message", message),
            ("a step written again", step),
            ("a record, and the message that waited for it", record),
            ("one more word", word),
        ]
    };
    let short = costs(100);
    println!("(names, messages looked at): {short:?}");
    assert_eq!(short, costs(10_000));
    assert_eq!(short[3].1, (0, 0));
}

/// Numbers that look random and are the same on every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
}

/// Chats that get everything an app hands them, in any order. The comparison
/// inside every update is what this tests.
#[test]
fn made_up_chats_name_all_that_changes() {
    for seed in 0..12 {
        let mut dice = Dice(seed);
        let mut all = Transcripts::with_notice_records(seed % 2 == 0);
        all.apply_test(&key(), Update::Page(rows(5000..=5320)));
        chat(&mut all).readable = Readable::Ready;
        let (mut first, mut last, mut version) = (5000, 5320, 1);
        for step in 0..250 {
            let chosen = dice.below(18);
            // A page comes with all of the chat's end, some of it reworded.
            let mut end = |dice: &mut Dice, back: usize, new: usize| {
                let from = (last - back).max(first);
                last += new;
                let mut page = rows(from..=last);
                for message in &mut page.messages {
                    if dice.below(8) == 0 {
                        let n = message.ordinal.unwrap() as usize;
                        *message = reworded(n);
                    }
                }
                page
            };
            let update = match chosen {
                0 | 1 => Update::Turns(end(&mut dice, 1, 1).messages),
                2 => Update::Older(rows(first - 10..=first + 2)),
                3 => Update::SimpleOlder(rows(first - 30..=first - 1)),
                4 => Update::Rewritten(end(&mut dice, 4, 1).messages),
                5 => Update::Page(end(&mut dice, 99, 0)),
                6 => Update::Replaced(end(&mut dice, 20, 0).messages, None),
                7..=9 => {
                    let how = ["matched", "diverged", "cursor_expired"][chosen - 7];
                    if dice.below(4) == 0 {
                        version += 1;
                    }
                    let Some(held) = Held::of(&chat(&mut all).messages, Some("v1")) else {
                        continue;
                    };
                    let vouched = held.floor();
                    let mut body = json!({"claim": how, "version": format!("v{version}"),
                        "vouchedFromMessageId": vouched,
                        "turnEnds": [format!("m{}", last - dice.below(5))],
                        "turnSaid": {(format!("m{}", last - dice.below(5))): dice.below(2) == 0}});
                    last += 1;
                    let brought: Vec<Value> = (last - dice.below(6)..=last).map(row).collect();
                    if how == "matched" {
                        body["newTurns"] = json!(brought);
                    } else {
                        body["resync"] = json!({"messages": brought});
                    }
                    let claimed = notice(&serde_json::to_vec(&body).unwrap()).unwrap();
                    let mut updates = Vec::new();
                    apply_claimed(&held, &claimed, &mut updates).unwrap();
                    let last = updates.pop().unwrap();
                    for update in updates {
                        all.apply_test(&key(), update);
                    }
                    last
                }
                10 => words(&format!("live-{}", step / 20), "more "),
                11 => {
                    let frame = [Frame::End, Frame::Gap][dice.below(2)].clone();
                    Update::Display(Display::frames(vec![frame]))
                }
                12 => {
                    last += 1;
                    Update::LiveIds(vec![crate::transcript::LiveId {
                        live_id: format!("live-{}", step / 20),
                        message_id: format!("m{last}"),
                    }])
                }
                13 => Update::NoticesListening,
                14 => Update::NoticesNamed(vec![format!("call{}", last - dice.below(9))]),
                15 => Update::Activity([Activity::Busy, Activity::Idle][dice.below(2)].clone()),
                16 => Update::Unwatched,
                _ => {
                    chat(&mut all).cut_history();
                    continue;
                }
            };
            all.apply_test(&key(), update);
            let now = Instant::now();
            if dice.below(2) == 0
                && let Some(asked) = all.begin_wakes(&key(), now)
            {
                let record: WakeRecord = serde_json::from_value(json!({"items": []})).unwrap();
                let records = Records {
                    messages: [(asked.message_ids[0].clone(), record)].into(),
                    notices: Some([].into()),
                };
                all.apply_wakes(&key(), &asked, Ok(records), now);
            }
            if dice.below(3) == 0
                && let Some(calls) = all.notices_request(&key())
            {
                all.begin_notices(&key(), &calls);
                let note = json!({"sender": "aft", "text": format!("{step}")});
                let answer = match dice.below(3) {
                    0 => Err("no answer".to_owned()),
                    _ => Ok([(
                        calls[0].clone(),
                        vec![serde_json::from_value(note).unwrap()],
                    )]
                    .into()),
                };
                all.apply_notices(&key(), &calls, answer);
            }
            if let Some(oldest) = chat(&mut all).messages.first() {
                first = oldest.ordinal.unwrap() as usize;
            }
            if dice.below(10) == 0 {
                chat(&mut all).take_changes();
            }
        }
    }
}

#[test]
fn an_app_takes_a_chats_changes_through_its_chats_and_none_of_one_it_does_not_hold() {
    let mut all = shown(1..=6);
    all.apply_test(&key(), Update::Turns(vec![reworded(3)]));
    assert_eq!(all.take_changes(&key()), Some(messages(&["m3"])));
    assert_eq!(all.take_changes(&key()), Some(Changes::default()));
    assert_eq!(all.take_changes(&("broca".into(), "s".into())), None);
}
