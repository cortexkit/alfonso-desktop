//! A Fonso's chat for window tests, as Chat Views would have it: the window
//! holds a part of it, asks for more as it does over a connection, and gets the
//! answers when a test says so.

pub(crate) mod rows;
pub(crate) mod told;

use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::{Answer, Kind};
use alfonso_chat::list::thing::key;
use alfonso_core::wire::transcript::{Key, Message, Part};
use serde_json::{Value, json};

use crate::state::App;

pub(crate) struct Served {
    pub(crate) chat: Key,
    pub(crate) sample: Sample,
    /// The page it was made from last.
    pub(crate) page: Value,
}

/// Gives the Fonso `agent` the session `chat`.
pub(crate) fn lives_in(s: &mut App, agent: &str, chat: &Key) {
    let home = serde_json::from_value(json!({
        "agentId": agent, "activity": "idle", "pendingAskCount": 0,
        "residence": {"harness": chat.0, "session": chat.1, "state": "active"},
    }));
    let homes = &mut s.data.residences.rows;
    homes.insert(agent.to_owned(), home.unwrap());
}

/// Rows in the form of a page, from messages of the person's and replies.
pub(crate) fn page(rows: &[Value]) -> Value {
    json!({"messages": rows})
}

/// The key of the row of the person's message `message`. This and the next ones
/// are made from what a test serves, never from what a window shows: a test that
/// looks for a wrong row has to fail.
pub(crate) fn person(message: &str) -> String {
    key(message, Kind::Person)
}

/// The key of the row of the text that is part `part` of the reply `message`.
pub(crate) fn text(message: &str, part: usize) -> String {
    key(&format!("{message}#k{part}"), Kind::Passage)
}

/// The key of the row of the call `call` of the reply `message`.
pub(crate) fn call(message: &str, call: &str) -> String {
    key(&format!("{message}#c{call}"), Kind::Call)
}

/// The key of the row of the first call that `message` makes.
#[track_caller]
pub(crate) fn first_call(message: &Message) -> String {
    let id = message.parts.iter().find_map(|part| match part {
        Part::Tool { call_id, .. } => call_id.as_deref(),
        _ => None,
    });
    call(&message.message_id, id.expect("the call has an id"))
}

/// The key of the row of the block that its runner numbers `order` in the step
/// `message`, by the name the step was written under.
pub(crate) fn numbered(message: &str, order: u64, kind: Kind) -> String {
    key(&format!("{message}#{order}"), kind)
}

/// The key of the row of what the call `call` of the reply `message` sent the
/// person.
pub(crate) fn say(message: &str, call: &str) -> String {
    key(&format!("{message}#c{call}"), Kind::Say)
}

impl Served {
    /// `agent` has a chat with the rows of `page`, and the window holds all of
    /// them.
    #[track_caller]
    pub(crate) fn new(s: &mut App, agent: &str, chat: &Key, page: &Value) -> Self {
        let served = Self::of(s, agent, chat, page);
        s.data.hold_chat_list(chat, &served.sample);
        served
    }

    /// The window holds only the newest `entries`, as after a watch's opening.
    #[track_caller]
    pub(crate) fn ending(
        s: &mut App,
        agent: &str,
        chat: &Key,
        page: &Value,
        entries: usize,
    ) -> Self {
        let served = Self::of(s, agent, chat, page);
        s.data.hold_chat_end(chat, &served.whole(), entries);
        served
    }

    fn of(s: &mut App, agent: &str, chat: &Key, page: &Value) -> Self {
        lives_in(s, agent, chat);
        Self {
            chat: chat.clone(),
            sample: Sample::of_page(page),
            page: page.clone(),
        }
    }

    /// The chat is another list now, of these rows.
    #[track_caller]
    pub(crate) fn is_now(&mut self, s: &mut App, page: &Value) {
        self.sample = Sample::of_page(page);
        self.page.clone_from(page);
        s.data.hold_chat_list(&self.chat, &self.sample);
    }

    pub(crate) fn whole(&self) -> Answer {
        self.sample.opening()
    }

    /// Answers one read, if the window has asked for any.
    pub(crate) fn answers(&self, s: &mut App) -> bool {
        s.data.serve_chat_list(&self.chat, &self.whole())
    }

    /// The watch tells of rows that are stored now.
    #[track_caller]
    pub(crate) fn stores(&mut self, s: &mut App, rows: &[Value]) {
        let answer = self.sample.stores(rows);
        s.data.hear_chat_list(&self.chat, &answer);
    }

    /// The watch tells of a step that is being written, with all of it so far.
    #[track_caller]
    pub(crate) fn writes(&mut self, s: &mut App, row: &Value) {
        let answer = self.sample.writes(row);
        s.data.hear_chat_list(&self.chat, &answer);
    }

    /// The watch tells how the chat stands in what `content` names.
    #[track_caller]
    pub(crate) fn stands(&mut self, s: &mut App, content: Value) {
        let answer = self.sample.stands(content);
        s.data.hear_chat_list(&self.chat, &answer);
    }

    /// The watch tells of what a read beside the rows brought: the records of
    /// calls, or what woke the Fonso.
    #[track_caller]
    pub(crate) fn knows(&mut self, s: &mut App, reply: &Value) {
        let answer = self.sample.knows(reply);
        s.data.hear_chat_list(&self.chat, &answer);
    }

    /// The watch tells of the messages that `page` lists as waiting or refused.
    #[track_caller]
    pub(crate) fn waits(&mut self, s: &mut App, page: &Value) {
        let waits = crate::chat::scenes::waiting_in(page, &["Waiting for the running turn"; 9]);
        let answer = self.sample.waits(&waits);
        s.data.hear_chat_list(&self.chat, &answer);
    }
}
