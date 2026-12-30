//! What the outbox learns from the chats' lists.
//!
//! A message of the person's is the entry of its own name, so whether it
//! arrived is asked of the list by that name and of nothing else. The rules are
//! the outbox's (`alfonso_core::wire::outbox`, its module `list`). Here they are
//! called in their order, whenever something came in, and the few reads they ask
//! for go out.
//!
//! One that arrived leaves the outbox, and with it the drafts file. That doesn't
//! mean that every pane shows its entry: one can stand in the Simple view while
//! the list holds the entry for the whole one. So it stays in
//! [`Data::chat_arrived`] until no pane draws it as unsent any more.
//!
//! Quick sessions have an outbox of their own, with the messages that their
//! computers took (`quick_sessions/chats/sent.rs`). A chat's name says which of
//! the two has its messages. Everything else is the same for both.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alfonso_chat::list::follow::{Failure, Of, What};
use alfonso_chat::list::shared::{Answer, Held, View};
use alfonso_core::wire::call_options;
use alfonso_core::wire::outbox::{Arrived, Home, Outbox, SendState, Settled};
use alfonso_core::wire::quick_chat::listed_computer;
use alfonso_core::wire::transcript::{Key, Message};
use alfonso_core::wire::{chat_list_failure, full_read_options};
use alfonso_core::{log_line, wire::result_or_bare};

use super::reach::WritePlace;
use super::{Data, Live, chat_list};
use crate::chat::files::Files;
use crate::shown::{Shown, ShownBy};

/// How long a read by name that failed waits before the next one.
const PAUSE: Duration = Duration::from_secs(5);

/// Messages that were found by their names, each with its name.
pub(super) type Named = Vec<(String, Message)>;

/// The reads by name that failed, and until when each chat waits.
#[derive(Default)]
pub(crate) struct Pauses(HashMap<Key, Instant>);

impl Data {
    fn outbox_of(&self, chat: &Key) -> &Shown<Outbox> {
        match listed_computer(chat) {
            Some(_) => &self.quick_sessions.chats.sent,
            None => &self.outbox,
        }
    }

    fn outbox_mut(&mut self, chat: &Key) -> &mut Shown<Outbox> {
        match listed_computer(chat) {
            Some(_) => &mut self.quick_sessions.chats.sent,
            None => &mut self.outbox,
        }
    }

    /// Brings the messages in the outbox to where the lists have them. Returns
    /// how long until one of them stands differently by itself.
    pub(crate) fn settle_listed(&mut self, files: &mut Shown<Files>) -> Option<Duration> {
        self.follow_fonsos();
        let mut wait: Option<Duration> = None;
        for chat in self.chats_of_sent() {
            let lists = ShownBy::peek(&self.chat_lists);
            let Some(follow) = lists.chats().of(&chat) else {
                continue;
            };
            let outbox = match listed_computer(&chat) {
                Some(_) => &mut self.quick_sessions.chats.sent,
                None => &mut self.outbox,
            };
            let outbox = Shown::quiet(outbox);
            let settled = outbox.settle_from(&chat.1, &chat.0, follow.held());
            let found = stored(follow.held(), &settled.arrived);
            wait = wait
                .into_iter()
                .chain(self.take_settled(files, &chat, settled, found))
                .min();
        }
        wait
    }

    /// Has what a Fonso's last session never delivered belong to its new one, when
    /// that one's list has it.
    fn follow_fonsos(&mut self) {
        let mut moved: Vec<(String, Key)> = Vec::new();
        for sent in &Shown::peek(&self.outbox).sent {
            if sent.session.is_empty() || moved.iter().any(|(agent, _)| *agent == sent.agent) {
                continue;
            }
            let chat = self.chat_of(&sent.agent);
            let chat = chat.filter(|chat| (&chat.0, &chat.1) != (&sent.harness, &sent.session));
            moved.extend(chat.map(|chat| (sent.agent.clone(), chat)));
        }
        for (agent, chat) in moved {
            let place = self.write_place(&agent);
            if matches!(place, WritePlace::Waiting(_)) {
                continue;
            }
            let runner = self.chat_runner(&agent, &chat);
            let lists = ShownBy::peek(&self.chat_lists);
            let Some(follow) = lists.chats().of(&chat) else {
                continue;
            };
            let home = Home {
                agent: &agent,
                chat: &chat,
                runner: runner.as_deref(),
                computer: place.fingerprint(),
                binding: place.number(),
            };
            Shown::apply(&mut self.outbox, |outbox| {
                outbox.follow(&home, follow.held())
            });
        }
    }

    /// The chats that messages in the outbox can be in, on the computer that
    /// each went to: the Fonso's chat now, and the one it was sent to.
    fn chats_of_sent(&self) -> Vec<Key> {
        let mut chats: Vec<Key> = Vec::new();
        for sent in &Shown::peek(&self.outbox).sent {
            if sent.session.is_empty() || !self.sent_computer(sent) {
                continue;
            }
            let here = self.chat_of(&sent.agent);
            let here = here.filter(|(_, session)| *session == sent.session);
            let went = (sent.harness.clone(), sent.session.clone());
            for chat in here.into_iter().chain([went]) {
                if !chats.contains(&chat) {
                    chats.push(chat);
                }
            }
        }
        for sent in &Shown::peek(&self.quick_sessions.chats.sent).sent {
            let chat = (sent.harness.clone(), sent.session.clone());
            if !chats.contains(&chat) {
                chats.push(chat);
            }
        }
        chats
    }

    fn take_settled(
        &mut self,
        files: &mut Shown<Files>,
        chat: &Key,
        settled: Settled,
        found: Named,
    ) -> Option<Duration> {
        if !settled.arrived.is_empty() {
            let outbox = Shown::peek(self.outbox_of(chat));
            let ids: Vec<String> = settled.arrived.iter().map(|one| one.id.clone()).collect();
            // The entry's row draws from the pictures that the draft used.
            Shown::apply(files, |files| files.settle_listed(outbox, &ids, &found));
            let mut arrived: Vec<_> = outbox
                .sent
                .iter()
                .filter(|sent| ids.contains(&sent.id))
                .cloned()
                .collect();
            for sent in &mut arrived {
                sent.state = SendState::Taken;
            }
            self.chat_arrived.extend(arrived);
            Shown::apply(self.outbox_mut(chat), |outbox| {
                outbox.drop_ids(&ids);
                true
            });
        } else if settled.changed {
            Shown::apply(self.outbox_mut(chat), |_| true);
        }
        settled.wait
    }

    /// Takes what Chat Views said of the messages `ids` in `chat`.
    fn told_by_name(&mut self, chat: &Key, ids: &[String], answer: Result<Answer, Failure>) {
        let answer = match answer {
            Ok(answer) => answer,
            Err(failure) => {
                log_line!("chat list: {}: messages by name: {failure:?}", chat.1);
                let pauses = &mut self.chat_pauses.0;
                pauses.insert(chat.clone(), Instant::now() + PAUSE);
                Shown::quiet(self.outbox_mut(chat)).answered(ids);
                return;
            }
        };
        let lists = ShownBy::peek(&self.chat_lists);
        let held = lists.chats().of(chat).map(|follow| follow.held());
        let log = held.and_then(|held| held.resume(View::Simple));
        // Under another name the chat's numbers and entries are others, and the
        // follower is about to change over.
        if log.is_none_or(|(log, _)| log != answer.log) {
            Shown::quiet(self.outbox_mut(chat)).answered(ids);
            return;
        }
        let mut said = Held::new();
        said.opened(&answer);
        let outbox = Shown::quiet(self.outbox_mut(chat));
        let settled = outbox.settle_from(&chat.1, &chat.0, &said);
        let found = stored(&said, &settled.arrived);
        self.chat_told.push((chat.clone(), settled, found));
        let outbox = Shown::quiet(self.outbox_mut(chat));
        let differs = outbox.confirm_missing_listed_retries(&answer.never_seen, &said)
            | outbox.never_seen(&answer.never_seen);
        outbox.answered(ids);
        if differs {
            Shown::apply(self.outbox_mut(chat), |_| true);
        }
    }
}

/// The stored messages that `arrived` became, by the name each was sent under.
fn stored(held: &Held, arrived: &[Arrived]) -> Named {
    let message = |one: &Arrived| {
        let parts = held.entry(&one.id)?.content.get("parts")?;
        let message = serde_json::json!({
            "messageId": one.message.as_ref()?,
            "role": "user",
            "parts": parts,
        });
        Some((one.id.clone(), serde_json::from_value(message).ok()?))
    };
    arrived.iter().filter_map(message).collect()
}

impl Live {
    /// Settles the outbox with the lists, and asks Chat Views for the messages
    /// that a list should have and hasn't.
    pub(super) fn settle_listed(&self, data: &mut Data, files: &mut Shown<Files>) {
        for (chat, settled, found) in std::mem::take(&mut data.chat_told) {
            data.take_settled(files, &chat, settled, found);
        }
        if let Some(wait) = data.settle_listed(files) {
            self.wake_in(wait);
        }
        for chat in data.chats_of_sent() {
            self.ask_for_sent(data, &chat);
        }
    }

    fn ask_for_sent(&self, data: &mut Data, chat: &Key) {
        let lists = ShownBy::peek(&data.chat_lists);
        let (Some(follow), Some(conn)) = (lists.chats().of(chat), lists.connection(chat)) else {
            return;
        };
        let ids = data
            .outbox_of(chat)
            .asks_for(&chat.1, &chat.0, follow.held());
        if ids.is_empty() {
            return;
        }
        let mut entries = ids.clone();
        for id in &ids {
            if let Some(original) = data
                .outbox_of(chat)
                .sent_as(id)
                .filter(|sent| sent.is_listed_retry())
                .and_then(|sent| sent.replacing())
                && !entries.iter().any(|entry| entry == original)
            {
                entries.push(original.to_owned());
            }
        }
        let now = Instant::now();
        if let Some(until) = data.chat_pauses.0.get(chat) {
            if let Some(left) = until
                .checked_duration_since(now)
                .filter(|left| !left.is_zero())
            {
                self.wake_in(left);
                return;
            }
            data.chat_pauses.0.remove(chat);
        }
        let what = What::Read {
            view: View::Full,
            entries: u32::try_from(entries.len()).unwrap_or(u32::MAX),
            of: Of::Entries(entries),
        };
        let options = match conn.paired_fingerprint() {
            Some(_) => full_read_options(),
            None => call_options(),
        };
        let (op, params) = chat_list::request(chat, &what);
        Shown::quiet(data.outbox_mut(chat)).asked(&ids);
        let (out, chat) = (self.out.clone(), chat.clone());
        self.runtime.spawn(async move {
            let read = conn.call(op, &params, options).await;
            let answer = read
                .map_err(|error| chat_list_failure(&error).0)
                .and_then(|bytes| {
                    result_or_bare(&bytes)
                        .and_then(serde_json::from_value::<Answer>)
                        .map_err(|error| Failure::Other(error.to_string()))
                });
            out.change(move |data| {
                let current = ShownBy::peek(&data.chat_lists).connection(&chat);
                if current.is_some_and(|current| current.same_connection(&conn)) {
                    data.told_by_name(&chat, &ids, answer);
                } else {
                    Shown::quiet(data.outbox_mut(&chat)).answered(&ids);
                }
            });
        });
    }
}
