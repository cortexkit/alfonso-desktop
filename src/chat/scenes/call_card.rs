//! Invented voice calls for pictures and window tests: the card of a call in
//! a chat, and the page it opens. The chats are made from entries of a chat's
//! list, as the entries of a real one are.

use alfonso_chat::list::making::{Making, News, Seen};
use alfonso_chat::list::shared::{Answer, Drawn, Entry, Held, Kind, Stretch, View};
use alfonso_chat::list::thing::{Outside, Setting};
use alfonso_chat::rows::steps::Thing;
use alfonso_chat::rows::tools::AskTo;
use alfonso_core::history::CallReading;
use alfonso_core::wire::ask_calls::Standing;
use alfonso_core::wire::context::MessageState;
use rune::Tx;
use serde_json::{Value, json};

use super::show;
use crate::{
    chat::{
        items::{CallCard, Item, Party},
        levels::Level,
        pane::Chat,
    },
    state::App,
};

pub(crate) const CHAT: &str = "call-card-chat";
pub(crate) const PAGE: &str = "call-card-page";
pub(crate) const LONG: &str = "call-card-page-long";
pub(crate) const LOST: &str = "call-card-not-kept";

/// The pane the scenes show the chat in.
const PANE: u64 = 2;
const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;

/// What the person asked for on the call. The stored message is `asked`.
pub(crate) const ASKED: &str =
    "Please add the walking time with a pram, and where the benches are.";
pub(crate) const ASKED_ID: &str = "asked";

/// An app that knows nothing beside the chat: no names, asks or marks.
struct Nothing;

impl Outside for Nothing {
    fn name(&self, _: &str) -> Option<String> {
        None
    }

    fn standing(&self, _: &str) -> Standing {
        Standing::Checking
    }

    fn mark(&self, _: &str) -> Option<&MessageState> {
        None
    }

    fn summary(&self, _: &str) -> Option<&Value> {
        None
    }
}

fn entry(id: &str, kind: Kind, at: usize, at_ms: i64, content: Value) -> Entry {
    let mut entry = Entry::new(id, kind);
    entry.rev = 1;
    entry.place = format!("{at:010}.00000");
    entry.message = Some(id.to_owned());
    entry.at_ms = Some(at_ms);
    entry.content = content.as_object().cloned().unwrap_or_default();
    entry
}

fn recorded(view: &str, data: Value) -> Value {
    json!({"sender": "colliculus", "view": format!("nv1:colliculus:{view}"), "data": data})
}

/// The message that ends a call of `minutes`, with its record.
fn ends(at: usize, began: i64, minutes: i64, more: Value) -> Entry {
    let mut data = json!({"call_id": "a-call", "started_at_ms": began,
        "duration_ms": minutes * MINUTE + 12_000, "lines": [], "omitted_lines": 0,
        "passed_on": []});
    for (name, value) in more.as_object().into_iter().flatten() {
        data[name] = value.clone();
    }
    let content = json!({"text": "The call has ended.", "noticeRecord": recorded("call:1", data)});
    let ended = began + minutes * MINUTE + 12_000;
    entry("ended", Kind::HandOff, at, ended, content)
}

/// Something the person said on a call that was passed on to the Fonso.
fn asked(id: &str, at: usize, at_ms: i64, words: &str) -> Entry {
    let record = recorded("hand_off:1", json!({"said": words}));
    let content = json!({"text": "The person said on a call.", "noticeRecord": record});
    entry(id, Kind::HandOff, at, at_ms, content)
}

fn reply(id: &str, at: usize, at_ms: i64, words: &str) -> Entry {
    let content = json!({"text": words, "final": true});
    entry(id, Kind::Passage, at, at_ms, content)
}

/// What was said, the voice of the Fonso first and then in turns.
fn talk(lines: &[&str]) -> Value {
    let lines = lines.iter().zip(["fonso", "person"].into_iter().cycle());
    lines
        .map(|(text, who)| json!({"who": who, "text": text}))
        .collect()
}

fn before_the_call(began: i64) -> Vec<Entry> {
    let question = json!({"text": "Which path should we recommend? Some visitors have a pram."});
    vec![
        entry("question", Kind::Person, 1, began - 9 * MINUTE, question),
        reply(
            "answer",
            2,
            began - 8 * MINUTE,
            "The **upper path**. It\u{2019}s level apart from one short ramp, and it stays dry \
             at every tide.\n\n- **Length:** 1.9 km, about 35 minutes with a pram\n- **Ramp:** \
             8 m at the lookout, with a rail",
        ),
    ]
}

/// A chat with a short call in it that asked the Fonso for one thing.
pub(crate) fn short_call(now: i64) -> Vec<Entry> {
    let began = now - 7 * MINUTE;
    let lines = talk(&[
        "Hi! The harbour walk is open here. What\u{2019}s on your mind?",
        "Which path is better with a pram?",
        "The upper one. It takes about thirty-five minutes, and there are two benches, one at \
         the ramp and one at the lookout.",
        "Can you check whether the ramp is open on Sundays?",
        "It is, all day.",
        ASKED,
        "I\u{2019}ve passed it on.",
    ]);
    let more = json!({"lines": lines, "camera": true, "passed_on": [ASKED_ID]});
    let mut chat = before_the_call(began);
    chat.extend([
        asked(ASKED_ID, 3, began + 5 * MINUTE, ASKED),
        reply(
            "done",
            4,
            began + 6 * MINUTE,
            "I\u{2019}ve added the walking time with a pram, thirty-five minutes, and the two \
             benches to the first page.",
        ),
        ends(5, began, 6, more),
    ]);
    chat
}

/// A call of the day before, long enough that its beginning wasn't kept.
pub(crate) fn long_call(now: i64) -> Vec<Entry> {
    let began = now - DAY + 3 * 60 * MINUTE;
    let mut said = vec![
        "So the leaflet goes to the printer on Monday, and the signs a week later.",
        "Who orders the signs?",
        "Wren does, as soon as you\u{2019}ve picked the wood. Shall I ask her for three offers?",
        "Yes, three offers, and by Thursday please. And the bench at the ramp needs paint.",
        "I\u{2019}ve passed both on.",
        "What else is open?",
    ];
    let turns = [
        "The map still names the old ferry stop. The new one is two hundred metres further \
         along the quay, beside the harbour office.",
        "Then let\u{2019}s move it on the map.",
        "And the opening hours for the winter aren\u{2019}t on the page yet.",
        "I\u{2019}ll look them up tonight.",
    ];
    said.extend(turns.iter().cycle().take(120));
    let more = json!({"lines": talk(&said), "camera": false, "omitted_lines": 34,
        "passed_on": ["offers", "bench"]});
    vec![
        asked(
            "offers",
            1,
            began,
            "Get three offers for the wood of the signs by Thursday.",
        ),
        asked("bench", 2, began, "The bench at the ramp needs paint."),
        ends(3, began, 48, more),
    ]
}

/// A call of which nothing was kept.
fn lost_call(now: i64) -> Vec<Entry> {
    let began = now - 7 * MINUTE;
    let mut chat = before_the_call(began);
    chat.extend([
        asked(ASKED_ID, 3, began + 5 * MINUTE, ASKED),
        reply(
            "done",
            4,
            began + 6 * MINUTE,
            "I\u{2019}ve added both to the first page.",
        ),
        ends(5, began, 6, json!({})),
    ]);
    chat
}

/// Shows these entries as the chat of the first Fonso on the rail, and gives
/// that Fonso and the card in the chat.
pub(crate) fn setup(s: &mut App, entries: Vec<Entry>) -> Option<(String, CallCard)> {
    let agent = show(s)?;
    let name = s.agent(&agent)?.name.clone();
    let mut answer = Answer::default();
    answer.log = "sample".into();
    answer.as_of = 1;
    answer.stretches = vec![Stretch::default()];
    answer.entries = entries;
    let mut held = Held::new();
    held.opened(&answer);
    let setting = Setting {
        addressee: Party::Alfonso {
            name: name.clone(),
            id: Some(agent.clone()),
        },
        waits_for: name.clone(),
        takes_back: true,
        speaker: name,
        ask_to: AskTo::Person,
        ask_cards: true,
        // Pictures and tests show the card, whether the app does yet or not.
        call_cards: true,
        names_commands: true,
        prompts: false,
        chat: None,
        zone: s.zone(),
        now: s.model.now,
    };
    let runs = held.runs(View::Full);
    let mut drawn = Drawn::new();
    let cut = drawn.next(&held, &runs);
    let seen = Seen {
        held: &held,
        setting: &setting,
        outside: &Nothing,
    };
    let mut making = Making::default();
    making.update(
        seen,
        News {
            cut: cut.as_ref(),
            ..News::default()
        },
    );
    let items: Vec<Item> = making
        .parts()
        .iter()
        .filter_map(|part| match &part.what {
            Thing::Item(item) => Some((**item).clone()),
            Thing::Entry(_) => None,
        })
        .collect();
    let card = items.iter().find_map(|item| match item {
        Item::CallCard(card) => Some(card.clone()),
        _ => None,
    })?;
    let chat = Chat::new(items, false, String::new(), Level::Conversation);
    s.put_chat(&agent, chat.over(making.parts()));
    s.chat_pick(s.windows.first_id(), &agent, Level::Conversation);
    s.pane_focus(None, PANE, true);
    Some((agent, card))
}

fn open(s: &mut App, entries: Vec<Entry>) {
    let Some((agent, card)) = setup(s, entries) else {
        return;
    };
    let reading = CallReading {
        pane: PANE,
        agent: Some(agent),
        call: card.into(),
        return_to: None,
    };
    crate::dialog::call_words::open(s, reading, &mut Tx::default());
}

pub(crate) fn chat(s: &mut App) {
    let entries = short_call(s.model.now);
    setup(s, entries);
}

pub(crate) fn page(s: &mut App) {
    let entries = short_call(s.model.now);
    open(s, entries);
}

pub(crate) fn long_page(s: &mut App) {
    let entries = long_call(s.model.now);
    open(s, entries);
}

pub(crate) fn not_kept(s: &mut App) {
    let entries = lost_call(s.model.now);
    setup(s, entries);
}
