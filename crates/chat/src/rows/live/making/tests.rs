//! The parts made message by message held to the ones made from the top,
//! after every change: for each question by name ([`questions`]), in
//! recorded chats ([`recorded`]), in made-up ones ([`made_up`]), and by how
//! much is made again for each kind of change ([`costs`]).

mod costs;
mod made_up;
mod questions;
mod recorded;

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::*;
use super::{Kind, Making, Outside, Seen};
use crate::ask_calls::Standing;
use crate::chat_levels::Level;
use crate::map_states::{MapRequest, MapStates};
use crate::notices::NoticeRecord;
use crate::rows::call_facts::HeldFacts;
use crate::rows::steps::tests::{Watched, equal};
use crate::rows::steps::{Parts, Touched, rising};
use crate::transcript::{Changes as Changed, LiveId, Update, page};
use crate::wake::{Party as Sender, WakeRecord};

/// What an app knows beside the chat.
struct App {
    names: HashMap<String, String>,
    asks: HashMap<String, AskState>,
    recipients: HashMap<String, Recipient>,
    states: MapStates,
    session: SessionRef,
    /// One read of Magic Context's marks, whose answer is given again and
    /// again.
    reading: Option<MapRequest>,
}

impl App {
    fn new() -> Self {
        let session = SessionRef {
            harness: "broca".into(),
            session: "made-up".into(),
            runner: "broca".into(),
        };
        let mut states = MapStates::default();
        states.show(std::slice::from_ref(&session));
        Self {
            names: HashMap::new(),
            asks: HashMap::new(),
            recipients: HashMap::new(),
            states,
            session,
            reading: None,
        }
    }

    /// Magic Context says this of a message: whether its thinking was
    /// dropped, and what the result of its call costs.
    fn marks(&mut self, chat: &Transcript, message: &str, dropped: bool, tokens: u64) {
        if self.reading.is_none() {
            let now = Instant::now();
            self.reading = self.states.request(&self.session, chat, now);
        }
        let Some(reading) = &self.reading else { return };
        let state = |kind: &str, key: &str| {
            json!({"part_ref": {"part_key": key}, "kind": kind, "tool": null,
                "tokens": tokens, "source": "counted",
                "state": if dropped { "dropped" } else { "live" }})
        };
        let gone = json!({"kind": "reasoning", "part_ref": {"part_key": "p2"},
            "size": {"bytes": null, "tokens": tokens}, "dropped_at_ms": null});
        let answer = json!({"state": "ready", "version": "v", "messages": [{
            "message_id": message, "state": "raw", "compartment_id": null,
            "outside_reason": null, "split": null, "stamped_parts": [],
            "dropped_parts": if dropped { json!([gone]) } else { json!([]) }, "items": [state("tool", "p1"), state("reasoning", "p2")],
        }]});
        let answer = crate::context::states(&serde_json::to_vec(&answer).unwrap()).unwrap();
        self.states.apply(reading, Ok(answer));
        assert!(self.states.state(&self.session, message).is_some());
    }
}

impl Outside for App {
    fn name(&self, agent: &str) -> Option<String> {
        self.names.get(agent).cloned()
    }

    fn standing(&self, call: &str, failed: bool) -> AskState {
        match self.asks.get(call) {
            _ if failed => (Standing::NotFiled, None),
            Some(state) => state.clone(),
            None => (Standing::Checking, None),
        }
    }

    fn recipient(&self, call: &str, sent: Option<&str>) -> Option<Recipient> {
        let mut found = self.recipients.get(call).cloned()?;
        found.message = found.message.or(sent.map(str::to_owned));
        Some(found)
    }

    fn mark(&self, message: &str) -> Option<&crate::context::MessageState> {
        self.states.state(&self.session, message)
    }
}

/// A chat with everything beside it that its items are made from.
struct Chat {
    held: Transcript,
    app: App,
    facts: HeldFacts,
    live: bool,
    conversation: bool,
    details_say: bool,
    ask_cards: bool,
    prompts: bool,
    speaker: String,
    now: i64,
    reveal: Option<Reveal>,
    key: Key,
}

const DAY: i64 = 24 * 60 * 60 * 1000;

impl Chat {
    fn new() -> Self {
        Self {
            held: Transcript::default(),
            app: App::new(),
            facts: HeldFacts::default(),
            live: false,
            conversation: false,
            details_say: false,
            ask_cards: true,
            prompts: false,
            speaker: "Alma".into(),
            now: DAY,
            reveal: None,
            key: ("broca".into(), "made-up".into()),
        }
    }

    /// The replies being written, as an app shows them.
    fn writing(&self) -> Vec<Writing<'_>> {
        let replies = self.held.finished.iter().chain(&self.held.live);
        replies
            .map(|reply| {
                let copy = reply.stored_copy(&self.held.messages);
                Writing::new(reply, copy, self.reveal.as_ref(), self.live)
            })
            .filter(|one| one.in_place_of.is_none() || !one.pieces.landed)
            .collect()
    }

    fn identity(&self) -> Identity<'_> {
        Identity {
            prompts: self.prompts,
            transcript: Some(&self.held),
            ..Identity::alfonso(&self.speaker)
        }
    }

    fn older(&self) -> &[Message] {
        if self.conversation {
            &self.held.simple.messages
        } else {
            &[]
        }
    }

    fn seen<T>(&self, of: impl FnOnce(&Seen) -> T) -> T {
        let older = &self.held.simple.messages;
        of(&Seen {
            chat: &self.held,
            conversation: self.conversation,
            writing: &self.writing(),
            live: self.live,
            zone: Zone::Utc,
            now: self.now,
            identity: &self.identity(),
            key: Some(&self.key),
            ask_cards: self.ask_cards,
            says: self.details_say || !self.conversation && speaks_with_say(older),
            outside: &self.app,
            facts: &self.facts,
        })
    }

    /// The chat made from the top, which is right by definition.
    fn the_whole(&self) -> (Vec<Item>, Origins) {
        let writing = self.writing();
        let held = Held {
            zone: Zone::Utc,
            now: self.now,
            messages: &self.held.messages,
            wakes: &self.held.wakes,
            notice_records: &self.held.notice_records,
            rode: &self.held.notices,
            writing: &writing,
            standing: &|call, failed| self.app.standing(call, failed),
            recipient: &|call, sent| self.app.recipient(call, sent),
            live: self.live,
        };
        let simple = self.older();
        let marks = Marks {
            states: &self.app.states,
            session: self.app.session.clone(),
            revision: 0,
        };
        let full = newest_assistant(&self.held.messages).map(|at| simple.len() + at);
        let newest = full.or_else(|| newest_assistant(simple));
        let says =
            speaks_with_say(&self.held.messages) || speaks_with_say(&self.held.simple.messages);
        Projection {
            held: &held,
            simple,
            identity: &self.identity(),
            name_of: &|agent| self.app.name(agent),
            ask_cards: self.ask_cards,
            chat: Some(&self.key),
            marks: Some(&marks),
            says: uses_say(self.details_say, says, &writing),
            newest: newest.filter(|_| self.live),
        }
        .complete(&mut Prefix::default(), 0)
    }
}

/// All that the transcript holds of its messages, to find by comparing what
/// a change touched.
#[derive(Default)]
struct Before {
    order: Vec<String>,
    messages: HashMap<String, Told>,
    notices: HashMap<String, Vec<Rode>>,
}

/// A message and what stands beside it in the transcript.
#[derive(PartialEq)]
struct Told {
    message: Message,
    woke: Option<Option<WakeRecord>>,
    record: Option<Option<NoticeRecord>>,
    said: Option<bool>,
    streamed_as: String,
}

impl Before {
    fn of(chat: &Transcript) -> Self {
        let all = || chat.simple.messages.iter().chain(&chat.messages);
        let told = |message: &Message| {
            let id = &message.message_id;
            Told {
                message: message.clone(),
                woke: chat.wakes.get(id).cloned(),
                record: chat.notice_records.get(id).cloned(),
                said: chat.turn_said(id),
                streamed_as: chat.streamed_as(id).to_owned(),
            }
        };
        Self {
            order: all().map(|message| message.message_id.clone()).collect(),
            messages: all()
                .map(|message| (message.message_id.clone(), told(message)))
                .collect(),
            notices: chat.notices.clone(),
        }
    }

    /// What differs from `self` in `now`.
    fn changes(&self, now: &Before) -> Changed {
        let mut changes = Changed::default();
        let mut name = |id: &String| {
            changes.messages.insert(id.as_str().into());
        };
        for id in self.messages.keys().chain(now.messages.keys()) {
            if self.messages.get(id) != now.messages.get(id) {
                name(id);
            }
        }
        // The ones that moved among the rest.
        let places: HashMap<&String, usize> = self
            .order
            .iter()
            .enumerate()
            .map(|(at, id)| (id, at))
            .collect();
        let held: Vec<(&String, usize)> = now
            .order
            .iter()
            .filter_map(|id| Some((id, *places.get(id)?)))
            .collect();
        let at: Vec<usize> = held.iter().map(|(_, at)| *at).collect();
        for ((id, _), stays) in held.iter().zip(rising(&at)) {
            if !stays {
                name(id);
            }
        }
        for call in self.notices.keys().chain(now.notices.keys()) {
            if self.notices.get(call) != now.notices.get(call) {
                changes.calls.insert(call.clone());
            }
        }
        changes
    }
}

/// A chat made both ways, checked after every change.
struct Bench {
    chat: Chat,
    before: Before,
    making: Making,
    views: Vec<Watched>,
    /// Something was written into the transcript with no update of its own,
    /// so it can't say so. What changed is then found by comparing.
    written_into: bool,
}

impl Bench {
    fn new(chat: Chat) -> Self {
        let mut bench = Self {
            chat,
            before: Before::default(),
            making: Making::default(),
            views: Level::ALL
                .into_iter()
                .map(|level| Watched::new(level.view()))
                .collect(),
            written_into: false,
        };
        bench.update().unwrap();
        bench
    }

    /// Takes what changed in the transcript and in the replies being
    /// written.
    fn update(&mut self) -> Result<Touched, String> {
        self.update_naming([])
    }

    /// The same, with messages named that didn't change.
    fn update_naming(&mut self, more: impl IntoIterator<Item = String>) -> Result<Touched, String> {
        let mut changes = self.chat.held.take_changes();
        let now = Before::of(&self.chat.held);
        if std::mem::take(&mut self.written_into) {
            let found = self.before.changes(&now);
            changes.messages.extend(found.messages);
            changes.calls.extend(found.calls);
        }
        changes.messages.extend(more.into_iter().map(Arc::from));
        self.before = now;
        let making = &mut self.making;
        let touched = self.chat.seen(|seen| making.update(seen, &changes));
        self.check(&touched)?;
        if self.making.lost > 0 {
            return Err("the places of the messages were lost".into());
        }
        Ok(touched)
    }

    /// The app has other answers to these.
    fn heard(&mut self, kind: Kind, of: &[&str]) -> Result<Touched, String> {
        let making = &mut self.making;
        let touched = self.chat.seen(|seen| making.heard(seen, kind, of));
        self.check(&touched)?;
        Ok(touched)
    }

    fn ask_again(&mut self, kinds: &[Kind]) -> Result<Touched, String> {
        let making = &mut self.making;
        let touched = self.chat.seen(|seen| making.ask_again(seen, kinds));
        self.check(&touched)?;
        Ok(touched)
    }

    /// Holds the parts, where each is from, and the rows of each view to the
    /// chat made from the top.
    fn check(&mut self, touched: &Touched) -> Result<(), String> {
        let (items, origins) = self.chat.the_whole();
        let mut expected = Parts::default();
        expected.take(&items, &|_| false, &self.chat.facts);
        let parts = |parts: &Parts| -> Vec<String> {
            let parts = parts.iter();
            parts
                .map(|part| {
                    format!(
                        "{} {:?} {:?} {:?}",
                        part.key, part.begins_work, part.hand_off, part.what
                    )
                })
                .collect()
        };
        equal("parts", &parts(self.making.parts()), &parts(&expected))?;
        for part in self.making.parts().iter() {
            let origin = origins.get(part.what.id()).map(String::as_str);
            if part.origin.as_deref() != origin {
                return Err(format!("{} is from {origin:?}: {part:?}", part.key));
            }
        }
        for (nth, watched) in self.views.iter_mut().enumerate() {
            let changes = watched.view.update(self.making.parts(), touched);
            watched
                .check(self.making.parts(), &items, &self.chat.facts, &changes)
                .map_err(|error| format!("view {nth}: {error}"))?;
        }
        Ok(())
    }
}

/// Messages as the chat's reader serves them.
fn served(messages: &[Value]) -> crate::transcript::Page {
    let body = json!({"result": {"messages": messages}});
    let page = page(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(page.messages.len(), messages.len(), "{:?}", page.unreadable);
    page
}

/// One message of parts. `more` are its other members.
fn message(id: &str, role: &str, parts: Value, more: Value) -> Message {
    let mut message = json!({"messageId": id, "role": role, "createdAtMs": DAY / 2,
        "parts": parts});
    let (Value::Object(message), Value::Object(more)) = (&mut message, more) else {
        panic!("members are an object");
    };
    message.extend(more);
    let message = Value::Object(std::mem::take(message));
    served(&[message]).messages.remove(0)
}

fn person(id: &str, text: &str) -> Message {
    let parts = json!([{"type": "text", "text": text}]);
    message(id, "user", parts, json!({}))
}

fn own(id: &str, parts: Value) -> Message {
    message(id, "assistant", parts, json!({"replyMethod": "say"}))
}

/// A message that delivers what a record says.
fn woken(id: &str) -> Message {
    let parts = json!([{"type": "text", "text": "Inbox: 1 notice"}]);
    let marks = json!({"notice": {"sender": "prefrontal", "deliveredAs": "idle_start"}});
    message(id, "user", parts, marks)
}

fn wake(items: Vec<WakeItem>) -> WakeRecord {
    WakeRecord {
        items,
        omitted_items: None,
        notice_record: None,
    }
}

fn arrived(refs: WakeRefs, from: Option<(&str, Option<&str>)>) -> WakeItem {
    WakeItem {
        refs,
        from: from.map(|(agent, name)| Sender {
            agent_id: agent.into(),
            display_name: name.map(str::to_owned),
        }),
        to: None,
        at: DAY / 2,
        excerpt: "BEN: The words it starts with.".into(),
    }
}

fn posted(room: &str) -> WakeItem {
    let refs = WakeRefs::RoomPost {
        room: room.into(),
        first_seq: 1,
        last_seq: 1,
    };
    arrived(refs, None)
}

fn answer(ask: &str, question: &str, words: &str) -> WakeItem {
    let refs = WakeRefs::AskAnswer {
        ask: ask.into(),
        question: question.into(),
        answer: Answer::Text(words.into()),
        by_person: true,
        round: None,
    };
    arrived(refs, None)
}

fn from_peer(id: &str, agent: &str, name: Option<&str>) -> WakeItem {
    let refs = WakeRefs::PeerMessage { id: id.into() };
    arrived(refs, Some((agent, name)))
}

fn rode(text: &str, wake: Option<WakeRecord>) -> Rode {
    Rode {
        wake,
        notice_record: None,
        sender: "prefrontal".into(),
        text: text.into(),
        delivered_as: None,
        speaks_for: None,
    }
}

impl Bench {
    fn turns(&mut self, messages: impl IntoIterator<Item = Message>) {
        let messages = messages.into_iter().collect();
        self.chat.held.apply_alone(Update::Turns(messages));
    }

    fn older(&mut self, messages: impl IntoIterator<Item = Message>) {
        let mut page = served(&[]);
        page.messages = messages.into_iter().collect();
        self.chat.held.apply_alone(Update::Older(page));
    }

    /// The items the chat shows, for a test that looks at one.
    fn shown(&self) -> Vec<Item> {
        let items = self
            .making
            .parts()
            .iter()
            .filter_map(|part| match &part.what {
                crate::rows::steps::Thing::Item(item) => Some((**item).clone()),
                crate::rows::steps::Thing::Entry(_) => None,
            });
        items.collect()
    }

    fn item(&self, id: &str) -> Item {
        let item = self.shown().into_iter().find(|item| item.id() == id);
        item.unwrap_or_else(|| panic!("no item {id}: {:?}", self.shown()))
    }
}
