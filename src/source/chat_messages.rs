//! The chats' lists told as messages, for whoever reads a chat and draws no
//! rows of it: the dialog of a call, the log of a reply's steps, the map of the
//! context.
//!
//! Each poll says which of these are open and what they read
//! ([`Data::tell_chats`]). Two that read the same part of a chat share one
//! [`Messages`], and it goes when nobody reads it any more: the list it was made
//! from stays, so making it again needs no request.

use std::collections::HashMap;

use alfonso_chat::list::messages::Messages;
use alfonso_chat::list::now::Now;
use alfonso_chat::list::shown::Place;
use alfonso_core::wire::transcript::Key;

use super::Data;
use crate::shown::{Change, ShownBy};

/// Which part of a chat somebody reads: what lies around the entry of this
/// name, or the chat's end.
pub(crate) type Around = Option<String>;

/// The messages of every part that is read.
#[derive(Default)]
pub(crate) struct Told {
    by: HashMap<Key, Chat>,
    /// The highest version any of them ever had. Messages that are made for a
    /// part anew begin above it, so nobody takes what they kept of the last
    /// ones for theirs.
    last: u64,
}

impl Told {
    pub(crate) fn of(&self, chat: &Key, around: Option<&str>) -> Option<&Messages> {
        let parts = &self.by.get(chat)?.parts;
        parts.get(&around.map(str::to_owned))
    }
}

#[derive(Default)]
struct Chat {
    parts: HashMap<Around, Messages>,
    now: Now,
    /// The revision of the list that `now` was read from.
    now_at: Option<u64>,
}

impl Data {
    /// The messages of the chat's end, or of what lies around an entry. None
    /// until a poll was told that somebody reads them and the chat is held.
    /// Whoever draws from this is drawn again when they change.
    pub(crate) fn messages(&self, chat: &Key, around: Option<&str>) -> Option<&Messages> {
        ShownBy::of(&self.chat_messages, chat).of(chat, around)
    }

    /// [`Self::messages`] for the poll and for a press. It marks nothing.
    pub(crate) fn peek_messages(&self, chat: &Key, around: Option<&str>) -> Option<&Messages> {
        ShownBy::peek(&self.chat_messages).of(chat, around)
    }

    /// Whether the chat is in a turn, as its list says. False while nobody
    /// reads its messages.
    pub(crate) fn told_in_turn(&self, chat: &Key) -> bool {
        let told = ShownBy::of(&self.chat_messages, chat).by.get(chat);
        told.is_some_and(|told| told.now.in_turn())
    }

    /// Takes in what came for the chats in `read`, which is all that the
    /// windows read as messages now. Called in each poll after the lists took
    /// their answers, and never from a draw. When nothing came, it compares
    /// one number for each.
    pub(crate) fn tell_chats(&mut self, read: &[(Key, Around)]) {
        let mut told = std::mem::take(ShownBy::quiet(&mut self.chat_messages));
        let mut changed = Vec::new();
        told.by.retain(|chat, held| {
            let had = held.parts.len();
            held.parts
                .retain(|around, _| read.iter().any(|(of, at)| (of, at) == (chat, around)));
            if held.parts.len() != had {
                changed.push(chat.clone());
            }
            !held.parts.is_empty()
        });
        for (chat, around) in read {
            if self.tell(&mut told, chat, around) {
                changed.push(chat.clone());
            }
        }
        ShownBy::apply(&mut self.chat_messages, |held| {
            *held = told;
            Change::Keys(changed)
        });
    }

    /// Makes the messages of one more part at once, for whoever goes there now
    /// and says that they read it in the next poll. That leaves no frame
    /// without them.
    pub(crate) fn tell_chat(&mut self, chat: &Key, around: &Around) {
        let mut told = std::mem::take(ShownBy::quiet(&mut self.chat_messages));
        let changed = self.tell(&mut told, chat, around);
        ShownBy::apply_key(&mut self.chat_messages, chat, |held| {
            *held = told;
            changed
        });
    }

    /// Whether something that a reader of this part sees changed.
    fn tell(&self, told: &mut Told, chat: &Key, around: &Around) -> bool {
        let revision = self.chat_list_revision(chat);
        let Some(follow) = self.held_chat_list(chat) else {
            return false;
        };
        let of = told.by.entry(chat.clone()).or_default();
        let mut changed = false;
        if of.now_at.replace(revision) != Some(revision) {
            let was = of.now.in_turn();
            // The rows only tell which call runs, and nobody asks that here.
            of.now.take(follow.held(), &[], None);
            changed = of.now.in_turn() != was;
        }
        changed |= !of.parts.contains_key(around);
        let last = told.last;
        let messages = of.parts.entry(around.clone());
        let messages = messages.or_insert_with(|| Messages::after(last));
        let place = match around {
            Some(entry) => Place::Around(entry),
            None => Place::End,
        };
        changed |= messages.take(follow.held(), revision, place);
        told.last = last.max(messages.version());
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alfonso_chat::list::sample::Sample;
    use alfonso_core::wire::Link;
    use serde_json::json;

    fn chat() -> Key {
        ("claude-code".into(), "one".into())
    }

    /// The names of the messages that `around` gives.
    fn names(data: &Data, around: Option<&str>) -> Option<Vec<String>> {
        let messages = data.messages(&chat(), around)?;
        Some(
            messages
                .all()
                .iter()
                .map(|it| it.message_id.clone())
                .collect(),
        )
    }

    #[test]
    fn a_chat_is_told_while_somebody_reads_it() {
        let mut data = Data::new(Link::Connecting);
        let end = [(chat(), None)];
        data.tell_chats(&end);
        assert_eq!(names(&data, None), None, "nothing is held");

        let row = |name: &str, role: &str| {
            let parts = json!([{"type": "text", "text": "Hello"}]);
            json!({"messageId": name, "role": role, "parts": parts})
        };
        let page = json!({"messages": [row("m1", "user"), row("m2", "assistant")]});
        let mut sample = Sample::of_page(&page);
        data.hold_chat_list(&chat(), &sample);
        data.tell_chats(&end);
        let both = Some(vec!["m1".to_owned(), "m2".to_owned()]);
        assert_eq!(names(&data, None), both);
        let version = ShownBy::version(&data.chat_messages);
        data.tell_chats(&end);
        assert_eq!(ShownBy::version(&data.chat_messages), version);

        // Two parts of one chat, and one of them is closed again.
        let two = [(chat(), None), (chat(), Some("m1".to_owned()))];
        data.tell_chats(&two);
        assert_eq!(names(&data, Some("m1")), both);
        data.tell_chats(&end);
        assert_eq!(names(&data, Some("m1")), None);
        assert_eq!(names(&data, None), both);
        assert!(ShownBy::version(&data.chat_messages) > version);

        // Made anew, they are never taken for the ones from before.
        let kept = data.messages(&chat(), Some("m1")).map(Messages::version);
        data.tell_chat(&chat(), &Some("m1".to_owned()));
        assert_eq!(names(&data, Some("m1")), both);
        let anew = data.messages(&chat(), Some("m1")).map(Messages::version);
        assert_eq!(kept, None);
        assert!(anew > data.messages(&chat(), None).map(Messages::version));

        let version = ShownBy::version(&data.chat_messages);
        data.hear_chat_list(&chat(), &sample.writes(&row("m3", "assistant")));
        data.tell_chats(&end);
        let three = ["m1", "m2", "m3"].map(str::to_owned).to_vec();
        assert_eq!(names(&data, None), Some(three));
        assert!(ShownBy::version(&data.chat_messages) > version);
    }
}
