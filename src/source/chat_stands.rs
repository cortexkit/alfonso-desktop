//! How a Fonso's chat stands, for everybody who asks beside its rows: Stop, the
//! message box, a send. A pane's rows and these come from one state, so nothing
//! here can contradict what the person sees.

use std::ops::Deref;

use alfonso_chat::list::follow::Failure;
use alfonso_chat::list::now::Now;
use alfonso_chat::list::shared::View;
use alfonso_chat::list::words;
use alfonso_core::wire::outbox::Stands;
use alfonso_core::wire::transcript::{self, Key, Readable};

use super::Data;

/// How a chat stands ([`Now`]).
pub(crate) enum ChatNow<'a> {
    /// As the panes on it draw it.
    Drawn(&'a Now),
    /// No pane shows it, so it was made of what is held.
    Made(Box<Now>),
}

impl Deref for ChatNow<'_> {
    type Target = Now;

    fn deref(&self) -> &Now {
        match self {
            Self::Drawn(now) => now,
            Self::Made(now) => now,
        }
    }
}

impl Data {
    /// How `chat` stands. None while nothing of it is held.
    pub(crate) fn chat_now(&self, chat: &Key) -> Option<ChatNow<'_>> {
        let held = self.chat_list(chat)?.held();
        if self.chat_drawn.is_on_screen(chat)
            && let Some(now) = self.chat_drawn.now(chat)
        {
            return Some(ChatNow::Drawn(now));
        }
        let mut now = Now::new();
        let mut runs = held.runs(View::Full);
        if runs.is_empty() {
            runs = held.runs(View::Simple);
        }
        now.take(held, &runs, None);
        Some(ChatNow::Made(Box::new(now)))
    }

    /// The types of file that `chat` takes, where it has said. Only a pane that
    /// shows the chat has a message box to put a file in, so what the panes draw
    /// answers for it.
    pub(crate) fn chat_accepts(&self, chat: &Key) -> Option<&[String]> {
        self.chat_drawn.now(chat)?.accepts.as_deref()
    }

    /// The run that Stop would end in `chat`, where this app may stop it.
    pub(crate) fn chat_stoppable(&self, chat: &Key) -> Option<String> {
        self.chat_now(chat)?.stoppable().map(str::to_owned)
    }

    /// Whether Chat Views has told how `chat` stands since the app began to
    /// read it, and lets the app read it.
    pub(crate) fn chat_is_read(&self, chat: &Key) -> bool {
        self.chat_list(chat)
            .is_some_and(|follow| follow.refused().is_none() && follow.held().chat().is_some())
    }

    /// Whether `chat` is in a turn. False while nothing of it is held.
    pub(crate) fn chat_in_turn(&self, chat: &Key) -> bool {
        self.chat_now(chat).is_some_and(|now| now.in_turn())
    }

    /// Why the transcript of `chat` that a dialog shows has no rows. `reading` is
    /// what it says while the chat is on its way, which each dialog words in its
    /// own way.
    pub(crate) fn transcript_notice(&self, chat: Option<&Key>, reading: &str) -> String {
        if let Some(why) = chat.and_then(|chat| self.chat_list_words(chat)) {
            return why;
        }
        if chat.is_some_and(|chat| self.chat_list(chat).is_some() && self.holds_all_of(chat)) {
            return "No messages yet.".to_owned();
        }
        if let Some(chat) = chat.filter(|chat| self.chat_way_lost(chat)) {
            return self.chat_failure_words(chat, &Failure::RouteDead);
        }
        match self.link.no_link_reason() {
            Some(_) => alfonso_core::wire::reconnect::THERE_IS_NO_LINK.to_owned(),
            None => reading.to_owned(),
        }
    }

    /// Whether the runner that holds the chat of `agent` is one that takes
    /// messages. A chat that is read has one, and before that the runner that is
    /// recorded for it says so.
    pub(crate) fn fonso_readable(&self, agent: &str, chat: &Key) -> Readable {
        if self.chat_is_read(chat) {
            return Readable::Ready;
        }
        let forbidden = self
            .chat_list(chat)
            .and_then(|follow| follow.refused())
            .is_some_and(words::is_forbidden);
        if forbidden {
            return Readable::NotReadable;
        }
        let runner = self.chat_runner(agent, chat);
        transcript::readable_for(&chat.0, runner.as_deref())
    }

    /// Whether `chat` is still being unlocked, and nothing of it is there yet.
    pub(crate) fn chat_is_unlocking(&self, chat: &Key) -> bool {
        self.chat_list(chat).is_some_and(|follow| {
            let why = follow.refused().or(follow.trouble());
            follow.held().chat().is_none() && why.is_some_and(words::is_unlocking)
        })
    }

    /// What the outbox has to know of the chat of `agent`.
    pub(crate) fn chat_stands(&self, agent: &str, chat: &Key) -> Option<Stands> {
        let now = self.chat_now(chat)?;
        Some(Stands {
            readable: self.fonso_readable(agent, chat),
            takes_steer: now.takes_steer(),
            in_turn: now.in_turn(),
        })
    }
}
