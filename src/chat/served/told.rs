//! Tells the window a chat, one thing after the other, from what a test has: pages,
//! messages it read already, and what is said of the chat as a whole.

use std::collections::HashMap;

use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::{Answer, State};
use alfonso_core::wire::transcript::{Key, Message, QueuedSend, page_messages};
use serde_json::{Value, json};

use super::rows::rows;
use crate::source::Data;

/// What was told of one chat so far.
pub(crate) struct Told {
    pub(crate) sample: Sample,
    /// Its stored messages, as the test gave them.
    pub(crate) messages: Vec<Message>,
    waiting: Vec<Value>,
}

pub(crate) type Chats = HashMap<Key, Told>;

impl Data {
    /// Holds `chat` as this page has it, bare or in the `result` of a reply, in place
    /// of what was held of it.
    #[track_caller]
    pub(crate) fn hold_chat_page(&mut self, chat: &Key, page: &Value) {
        let page = page.get("result").unwrap_or(page);
        let told = Told {
            sample: Sample::of_page(page),
            messages: match page.get("messages") {
                Some(_) => page_messages(page.to_string().as_bytes()),
                None => Vec::new(),
            },
            waiting: Vec::new(),
        };
        self.hold_chat_list(chat, &told.sample);
        self.told_chats.insert(chat.clone(), told);
    }

    /// Holds `chat` with these messages, in place of what was held of it.
    #[track_caller]
    pub(crate) fn hold_messages(&mut self, chat: &Key, messages: &[Message]) -> Sample {
        self.hold_chat_page(chat, &json!({"messages": rows(messages)}));
        let told = self.told_chats.get_mut(chat).expect("it is held by now");
        told.messages = messages.to_vec();
        told.sample.clone()
    }

    /// The stored messages that a test gave of `chat`.
    #[track_caller]
    pub(crate) fn told_messages(&self, chat: &Key) -> &[Message] {
        &self.told_chats[chat].messages
    }

    /// The watch tells of messages that are stored now, new ones or others in the
    /// place of those with their names.
    #[track_caller]
    pub(crate) fn chat_stores(&mut self, chat: &Key, messages: &[Message]) {
        self.tell_told(chat, |told| {
            for message in messages {
                let is_it = |own: &&mut Message| own.message_id == message.message_id;
                match told.messages.iter_mut().find(is_it) {
                    Some(own) => own.clone_from(message),
                    None => told.messages.push(message.clone()),
                }
            }
            told.sample.stores(&rows(messages))
        });
    }

    /// The watch tells of a step that is being written, a row with all of it so far.
    #[track_caller]
    pub(crate) fn chat_writes(&mut self, chat: &Key, row: &Value) {
        self.tell_told(chat, |told| told.sample.writes(row));
    }

    /// The watch tells how the chat stands in what `content` names.
    #[track_caller]
    pub(crate) fn chat_says(&mut self, chat: &Key, content: Value) {
        self.tell_told(chat, |told| told.sample.stands(content));
    }

    /// The Fonso begins to work, or rests.
    #[track_caller]
    pub(crate) fn chat_works(&mut self, chat: &Key, works: bool) {
        let state = if works { "busy" } else { "idle" };
        self.chat_says(chat, json!({"activity": {"state": state}}));
    }

    /// The watch tells of the person's messages that wait or were given back. One
    /// that was among them and isn't any more is on its way into the turn: its entry
    /// stays and no longer waits.
    #[track_caller]
    pub(crate) fn chat_waits(&mut self, chat: &Key, sends: &[QueuedSend]) {
        self.chat_waits_with(chat, sends, &json!([]));
    }

    /// The same for messages that each hold `parts`, as Chat Views tells them.
    #[track_caller]
    pub(crate) fn chat_waits_with(&mut self, chat: &Key, sends: &[QueuedSend], parts: &Value) {
        self.tell_told(chat, |told| {
            let now = sends.iter().map(|send| waiting(send, parts));
            let mut now: Vec<Value> = now.collect();
            for was in &told.waiting {
                if !now.iter().any(|now| now["id"] == was["id"]) {
                    let mut gone = was.clone();
                    gone["state"] = json!(State::Settled);
                    now.push(gone);
                }
            }
            told.waiting.clone_from(&now);
            told.sample.waits(&now)
        });
    }

    #[track_caller]
    fn tell_told(&mut self, chat: &Key, tell: impl FnOnce(&mut Told) -> Answer) {
        if !self.told_chats.contains_key(chat) {
            self.hold_chat_page(chat, &json!({"messages": []}));
        }
        let told = self.told_chats.get_mut(chat).expect("it is held by now");
        let answer = tell(told);
        self.hear_chat_list(chat, &answer);
    }
}

fn waiting(send: &QueuedSend, parts: &Value) -> Value {
    let state = match send.state.as_str() {
        "queued" => State::Waiting,
        "unsent" => State::Refused,
        _ => State::Unknown,
    };
    let mut content = json!(send);
    let members = content.as_object_mut().expect("a send has members");
    members.retain(|_, value| !value.is_null());
    content["text"] = "".into();
    content["parts"] = parts.clone();
    json!({
        "id": send.client_message_id, "kind": "person", "simple": true, "state": state,
        "content": content,
    })
}
