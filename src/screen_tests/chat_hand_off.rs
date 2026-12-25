//! A voice call's hand-off in the chat, from the samples recorded in
//! `fixtures/phone-reader-simple-hand-off-v6/`. The person spoke to the
//! Alfonso on a call twice. The call module's record of their words came
//! for the first hand-off (`m3`); no record came for the second (`m7`).
//! Between the two, the Alfonso answered with `say`.

use std::{collections::HashMap, time::Instant};

use alfonso_chat::rows::{Row, What, rows};
use alfonso_core::wire::{
    ask_calls::Standing,
    transcript::{Readable, Transcripts, Update, page},
    wake,
};
use rune::Runtime;

use super::window_of;
use crate::{
    chat::{
        items::{Item, LineTone},
        levels::Level,
        live,
        pane::Made,
    },
    state::App,
};

const SIMPLE: &[u8] =
    include_bytes!("../../fixtures/phone-reader-simple-hand-off-v6/01-simple-page.json");
const FULL: &[u8] =
    include_bytes!("../../fixtures/phone-reader-simple-hand-off-v6/02-full-page.json");
const RECORDS: &[u8] =
    include_bytes!("../../fixtures/phone-reader-simple-hand-off-v6/03-hand-off-records.json");

const SAID: &str = "You said on the call: \u{ab}Is the release ready to tag?\u{bb}";
const FALLBACK: &str = "From your call";
/// The call module's framing for the Alfonso, around the person's words.
const FRAME_HEAD: &str = "The person said on the call:";
const FRAME_TAIL: &str = "Answer with say, replying to this message.";
/// The Alfonso's answer with `say`, after the first hand-off.
const ANSWER: &str = "Yes, the release is ready to tag.";

/// The levels that draw a hand-off as the line with the person's words.
const LINE_LEVELS: [Level; 3] = [Level::Conversation, Level::Activity, Level::Work];

/// How the read of what came with each of the person's messages ended.
#[derive(Clone, Copy)]
enum Read {
    /// It answered with the recorded records.
    Recorded,
    /// It failed, so no message has a record.
    Failed,
}

/// The chat's items, from the recorded full page or Simple page once the
/// data layer has read what came with its messages. `said` replaces the
/// person's words in the first hand-off's record; `marked` false clears the
/// hand-off marks after that read, which makes the items this app made of a
/// hand-off before it drew one.
fn items(simple: bool, read: Read, said: Option<&str>, marked: bool) -> Vec<Item> {
    let key = ("broca".into(), "alfonso:head".into());
    let mut chats = Transcripts::with_notice_records(true);
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    let page = page(if simple { SIMPLE } else { FULL }).unwrap();
    chats.apply_test(
        &key,
        if simple {
            Update::SimpleOlder(page)
        } else {
            Update::Page(page)
        },
    );
    let now = Instant::now();
    let asked = chats.begin_wakes(&key, now).unwrap();
    let answer = match read {
        Read::Recorded => Ok(wake::decode_records(RECORDS).unwrap()),
        Read::Failed => Err(wake::ReadError::Failed("the sample's read failed".into())),
    };
    chats.apply_wakes(&key, &asked, answer, now);
    let chat = chats.of(&key).unwrap();
    let mut messages = if simple {
        chat.simple.messages.clone()
    } else {
        chat.messages.clone()
    };
    assert_eq!(
        messages.len(),
        if simple { 4 } else { 9 },
        "every row landed"
    );
    for message in &mut messages {
        message.marks.hand_off &= marked;
    }
    let mut records = chat.notice_records.clone();
    if let Some(said) = said {
        records.get_mut("m3").unwrap().as_mut().unwrap().data["said"] = said.into();
    }
    // The newest message's day is "today", so times read as they did
    // before dates were added to other days' times.
    let today = messages
        .iter()
        .filter_map(|m| m.created_at_ms)
        .max()
        .unwrap_or(0);
    let held = live::Held {
        zone: alfonso_core::clock::Zone::Utc,
        now: today,
        messages: &messages,
        wakes: &chat.wakes,
        notice_records: &records,
        rode: &chat.notices,
        writing: &[],
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live: false,
    };
    live::items(&held, "Fonso", &|_| None)
}

fn rows_at(items: &[Item], level: Level) -> Vec<Row> {
    rows(items, &level.view(), &HashMap::new(), false)
}

fn keys(rows: &[Row]) -> Vec<&str> {
    rows.iter().map(|row| row.key.as_str()).collect()
}

/// Where the row keyed `key` stands, and the words of the quiet line it is.
fn line(rows: &[Row], key: &str) -> (usize, String) {
    let at = keys(rows)
        .iter()
        .position(|one| *one == key)
        .unwrap_or_else(|| panic!("no row {key}: {:?}", keys(rows)));
    let What::Item(Item::Line(line)) = &rows[at].what else {
        panic!("{key} is not a line: {:?}", rows[at].what);
    };
    assert_eq!(line.tone, LineTone::Quiet, "{key}");
    (at, line.text.clone())
}

/// Whether anything in `rows`, drawn or kept behind a press, holds the
/// call module's framing.
fn frames(rows: &[Row]) -> bool {
    let all = format!("{rows:?}");
    all.contains(FRAME_HEAD) || all.contains(FRAME_TAIL)
}

#[test]
fn a_hand_off_is_the_persons_words_from_the_call_below_everything() {
    for simple in [false, true] {
        let items = items(simple, Read::Recorded, None, true);
        for level in LINE_LEVELS {
            let rows = rows_at(&items, level);
            let (first, words) = line(&rows, "m3:hand-off");
            assert_eq!(words, SAID, "{level:?}, simple {simple}");
            let (second, words) = line(&rows, "m7:hand-off");
            assert_eq!(words, FALLBACK, "{level:?}, simple {simple}");
            // Each stands in its message's place: after the person's first
            // message, around the Alfonso's answer to the first call.
            let answer = rows
                .iter()
                .position(|row| matches!(&row.what, What::Item(Item::Said(said)) if said.markdown == ANSWER))
                .expect("the answer is drawn");
            assert!(
                keys(&rows)[..first].contains(&"m1:0") && first < answer && answer < second,
                "{level:?}, simple {simple}: {:?}",
                keys(&rows)
            );
            assert!(!frames(&rows), "{level:?}, simple {simple}: {rows:?}");
        }
    }
}

#[test]
fn everything_shows_a_hand_off_as_the_module_sent_it() {
    for simple in [false, true] {
        let drawn = rows_at(
            &items(simple, Read::Recorded, None, true),
            Level::Everything,
        );
        let before = rows_at(
            &items(simple, Read::Recorded, None, false),
            Level::Everything,
        );
        assert_eq!(drawn, before, "simple {simple}");
        // The module's card with the record: its first line of framing.
        let card = drawn
            .iter()
            .find_map(|row| match &row.what {
                What::Item(Item::Arrivals(arrivals)) if row.key == "m3:wake" => {
                    Some(arrivals.rows[0].text.as_str())
                }
                _ => None,
            })
            .expect("the first hand-off's card is drawn");
        assert_eq!(card, FRAME_HEAD);
        assert!(
            !format!("{drawn:?}").contains("on the call: \u{ab}")
                && !keys(&drawn).iter().any(|key| key.ends_with(":hand-off")),
            "simple {simple}: {drawn:?}"
        );
    }
}

#[test]
fn without_a_record_a_hand_off_says_only_where_it_came_from() {
    let items = items(false, Read::Failed, None, true);
    for level in LINE_LEVELS {
        let rows = rows_at(&items, level);
        for id in ["m3", "m7"] {
            assert_eq!(
                line(&rows, &format!("{id}:hand-off")).1,
                FALLBACK,
                "{level:?}"
            );
        }
        assert!(!frames(&rows), "{level:?}: {rows:?}");
    }
}

// The record can come after the hand-off is drawn. Its words then fill the
// line, and every row keeps its key, so nothing below the line moves.
#[test]
fn the_record_arriving_moves_no_row() {
    let without = items(false, Read::Failed, None, true);
    let with = items(false, Read::Recorded, None, true);
    for level in LINE_LEVELS {
        let (before, after) = (rows_at(&without, level), rows_at(&with, level));
        assert_eq!(keys(&before), keys(&after), "{level:?}");
        assert_eq!(line(&after, "m3:hand-off").1, SAID);
    }
}

// Words said over several lines keep their lines, all of them.
#[test]
fn a_hand_off_said_over_several_lines_shows_every_line() {
    let said = "first\nsecond\nthird\nfourth\nfifth\nsixth\nseventh";
    let items = items(false, Read::Recorded, Some(said), true);
    for level in LINE_LEVELS {
        assert_eq!(
            line(&rows_at(&items, level), "m3:hand-off").1,
            format!("You said on the call: \u{ab}{said}\u{bb}"),
            "{level:?}"
        );
    }
}

/// Whether some element `rt` draws has exactly the words `words`.
fn shows(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.text.as_deref() == Some(words))
}

/// Whether some element `rt` draws holds the call module's framing.
fn shows_framing(rt: &Runtime<App>) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && [e.text.as_deref(), e.label.as_deref()]
                .into_iter()
                .flatten()
                .any(|words| words.contains(FRAME_HEAD) || words.contains(FRAME_TAIL))
    })
}

/// Draws frames until `drawn` holds, for at most a second of frames.
fn until(rt: &mut Runtime<App>, drawn: impl Fn(&Runtime<App>) -> bool) -> bool {
    for _ in 0..60 {
        if drawn(rt) {
            return true;
        }
        rt.frame(1. / 60.);
    }
    drawn(rt)
}

#[test]
fn the_window_draws_the_line_at_three_levels_and_the_card_at_everything() {
    let multi = "first\nsecond\nthird";
    let items = items(false, Read::Recorded, Some(multi), true);
    let said = format!("You said on the call: \u{ab}{multi}\u{bb}");
    let mut rt = window_of((1250., 1060.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let shown = agent.clone();
    rt.update(move |s, tx| {
        s.show_alone(shown.clone());
        s.chats.get_mut(&shown).unwrap().replace(
            items,
            false,
            String::new(),
            Made {
                mark: 992,
                messages: 9,
                simple_reads: 0,
                says: false,
            },
        );
        tx.focus(crate::holder::pane_key(2), false);
    });
    for level in LINE_LEVELS {
        let picked = agent.clone();
        rt.update(move |s, _| s.chat_pick(crate::state::FIRST, &picked, level));
        assert!(
            until(&mut rt, |rt| shows(rt, &said) && shows(rt, FALLBACK)),
            "{level:?} draws both lines"
        );
        assert!(!shows_framing(&rt), "{level:?} draws the framing");
    }
    rt.update(move |s, _| s.chat_pick(crate::state::FIRST, &agent, Level::Everything));
    assert!(
        until(&mut rt, |rt| shows(rt, FRAME_HEAD)),
        "Everything draws the module's card"
    );
    assert!(!shows(&rt, &said) && !shows(&rt, FALLBACK));
}
