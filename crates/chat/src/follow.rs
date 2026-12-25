//! What to ask the chat's reader, when to ask again, and what a refusal
//! means, for one chat that is read and then watched.
//!
//! [`Follow`] waits for nothing. An app hands it what happened as an
//! [`Event`], with the time it happened at, and does what the [`Output`]
//! says: it changes the held chat, closes watches, sends requests, and comes
//! back at the moment named. All waiting, on a connection as on a clock, is
//! the app's.
//!
//! Three parts run beside each other: the stored messages ([`rows`]), and the
//! live words and the notices ([`live`]), which stand only while something
//! shows the chat. The service that answers is Occipital, called Chat Views
//! in front of the person.

mod live;
mod pause;
mod refusal;
mod rows;

pub use refusal::{
    CHAT_NO_LONGER_KEPT, Refusal, claim_error, describe, moved_away, not_offered, not_readable,
    read_failure, read_refusal, watch_capacity,
};

use crate::transcript::{Held, Key, Readable, Update, WatchedFloor};
use live::Live;
use refusal::log_route_dead;
use rows::Rows;
use serde_json::Value;
use std::sync::Arc;

/// A moment on the app's clock, in milliseconds from any start. It never
/// goes back.
pub type Millis = u64;

/// Names one request of a page. Ids count up and are never used twice, so an
/// answer to a request the reader gave up is told from the one it waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RequestId(u64);

/// Names one watch, as [`RequestId`] names a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WatchId(u64);

/// What happened, for [`Follow::handle`]. One about a request or a watch that
/// is no longer waited for is dropped without a trace.
#[derive(Debug)]
pub enum Event {
    /// Who runs the chat, found out by the app.
    Readable(Readable),
    /// Whether something shows the chat.
    Shown(bool),
    Reply(RequestId, Result<Vec<u8>, Refusal>),
    /// The subscription stands. The service may still refuse the watch, which
    /// then ends.
    Opened(WatchId),
    Notice(WatchId, Vec<u8>),
    /// A watch ended or was refused, also when it never opened.
    Ended(WatchId, Result<(), Refusal>),
    /// A cut let go of rows the claim stood on: read the newest page again.
    /// The app hears it from [`Follow::watched_floor`].
    Reread,
    /// The moment [`Output::wake_at`] named has come.
    Tick,
    /// The app's whole connection went away or came back, for an app that
    /// hears of it before its requests fail. With `false` whatever was open
    /// is gone, and nothing is asked or said until it is back; then all goes
    /// on at once from what is held.
    Connection(bool),
}

/// What an app chooses about its reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// How many messages the newest page has.
    pub page: u64,
}

/// What the app does after an event: the updates first, then what is closed,
/// then the requests.
#[derive(Default)]
pub struct Output {
    /// For the held chat, in this order. After [`Update::NotReadable`] there
    /// is nothing more to read: the reader has closed everything and answers
    /// no event.
    pub updates: Vec<Update>,
    pub close: Vec<WatchId>,
    pub requests: Vec<Request>,
    /// Hand in [`Event::Tick`] at this moment. It replaces the last one, and
    /// `None` says that nothing waits for a moment.
    pub wake_at: Option<Millis>,
    /// Lines for the app's log.
    pub log: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Call {
        id: RequestId,
        what: Asked,
        params: Value,
    },
    Watch {
        id: WatchId,
        what: Watched,
        params: Value,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    Page,
}

impl Asked {
    /// The operation's name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Self::Page => "session.transcript_page",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watched {
    Transcript,
    Display,
    Notices,
}

impl Watched {
    /// The operation's name on the wire.
    pub fn name(self) -> &'static str {
        match self {
            Self::Transcript => "session.transcript_watch",
            Self::Display => "session.display_watch",
            Self::Notices => "session.notices_watch",
        }
    }
}

/// Reads and watches one chat. Holds no connection, clock or task.
#[derive(Debug)]
pub struct Follow {
    chat: Key,
    limits: Limits,
    /// The claim held when the chat was last read, until the first start uses
    /// it.
    resume: Option<Held>,
    readable: Option<Readable>,
    shown: bool,
    /// Whether the chat was shown since it last became readable.
    was_shown: bool,
    /// What happened while the app's connection is away.
    away: Option<Away>,
    /// No app may read this chat.
    over: bool,
    last_id: u64,
    rows: Option<Rows>,
    words: Option<Live>,
    notices: Option<Live>,
}

/// What to make up for once the connection is back.
#[derive(Debug, Default)]
struct Away {
    /// Who runs the chat, when the app found out meanwhile.
    readable: Option<Readable>,
    /// Whether live words and notices were watched.
    watched: bool,
    /// Whether the chat was hidden, if only for a moment.
    hidden: bool,
}

/// One event being handled: its time, and what comes out of it.
struct Turn<'a> {
    now: Millis,
    shown: bool,
    over: bool,
    last_id: &'a mut u64,
    out: Output,
}

impl Turn<'_> {
    fn say(&mut self, update: Update) {
        self.out.updates.push(update);
    }

    fn log(&mut self, line: String) {
        self.out.log.push(line);
    }

    fn close(&mut self, id: WatchId) {
        self.out.close.push(id);
    }

    fn next_id(&mut self) -> u64 {
        *self.last_id += 1;
        *self.last_id
    }

    fn call(&mut self, what: Asked, params: Value) -> RequestId {
        let id = RequestId(self.next_id());
        self.out.requests.push(Request::Call { id, what, params });
        id
    }

    fn watch(&mut self, what: Watched, params: Value) -> WatchId {
        let id = WatchId(self.next_id());
        self.out.requests.push(Request::Watch { id, what, params });
        id
    }

    /// Ends the whole follow with `last`, and returns `then`.
    fn over<T>(&mut self, last: Update, then: T) -> T {
        self.say(last);
        self.over = true;
        then
    }
}

impl Follow {
    /// Reads `chat` from the first [`Event::Readable`] on that says it can
    /// be. `resume` is the claim held when it was last read. The app's
    /// connection counts as there until it says otherwise.
    pub fn new(chat: Key, resume: Option<Held>, limits: Limits) -> Self {
        Self {
            chat,
            limits,
            resume,
            readable: None,
            shown: false,
            was_shown: false,
            away: None,
            over: false,
            last_id: 0,
            rows: None,
            words: None,
            notices: None,
        }
    }

    /// Where a cut of the held chat asks for a new page, while that is
    /// listened for. The app waits on it and hands in [`Event::Reread`].
    pub fn watched_floor(&self) -> Option<&Arc<WatchedFloor>> {
        self.rows.as_ref()?.watched_floor()
    }

    pub fn handle(&mut self, event: Event, now: Millis) -> Output {
        if self.over {
            return Output::default();
        }
        if let Event::Shown(shown) = event {
            if self.shown == shown {
                return self.nothing_new();
            }
            self.shown = shown;
        }
        let mut last_id = self.last_id;
        let mut turn = Turn {
            now,
            shown: self.shown,
            over: false,
            last_id: &mut last_id,
            out: Output::default(),
        };
        self.take(event, &mut turn);
        // A refusal on any part ends the whole follow, including the watches
        // of the others that are still open.
        if turn.over {
            self.over = true;
            self.stop(&mut turn);
        }
        let mut out = turn.out;
        self.last_id = last_id;
        out.wake_at = self.due();
        out
    }

    fn nothing_new(&self) -> Output {
        Output {
            wake_at: self.due(),
            ..Output::default()
        }
    }

    fn due(&self) -> Option<Millis> {
        [
            self.rows.as_ref().and_then(Rows::due),
            self.words.as_ref().and_then(Live::due),
            self.notices.as_ref().and_then(Live::due),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn take(&mut self, event: Event, turn: &mut Turn<'_>) {
        match event {
            Event::Readable(readable) => match &mut self.away {
                Some(away) => away.readable = Some(readable),
                None => self.readable(readable, turn),
            },
            Event::Connection(there) => {
                if there {
                    self.back(turn);
                } else if self.away.is_none() {
                    self.away = Some(Away {
                        watched: self.words.is_some(),
                        ..Away::default()
                    });
                    // Nothing is closed: it is gone already.
                    self.words = None;
                    self.notices = None;
                    if let Some(rows) = &mut self.rows {
                        rows.away();
                    }
                }
            }
            Event::Shown(shown) => {
                if let Some(away) = &mut self.away {
                    away.hidden |= !shown;
                    return;
                }
                if self.rows.is_none() {
                    return;
                }
                if shown {
                    self.show(turn);
                } else {
                    self.hide(turn);
                }
            }
            Event::Reply(id, result) => {
                if let Some(rows) = &mut self.rows {
                    rows.replied(id, result, turn);
                }
            }
            Event::Opened(id) => {
                if let Some(rows) = &mut self.rows {
                    rows.opened(id, turn);
                }
                for live in self.live() {
                    live.opened(id, turn);
                }
            }
            Event::Notice(id, bytes) => {
                if let Some(rows) = &mut self.rows {
                    rows.notice(id, &bytes, turn);
                }
                let mut ends_a_reply = false;
                for live in self.live() {
                    ends_a_reply |= live.notice(id, &bytes, turn);
                }
                if ends_a_reply && let Some(rows) = &mut self.rows {
                    rows.reply_ended(turn);
                }
            }
            Event::Ended(id, result) => {
                if let Some(rows) = &mut self.rows {
                    rows.ended(id, result.clone(), turn);
                }
                for live in self.live() {
                    live.ended(id, result.clone(), turn);
                }
            }
            Event::Reread => {
                if let Some(rows) = &mut self.rows {
                    rows.reread(turn);
                }
            }
            Event::Tick => {
                if let Some(rows) = &mut self.rows {
                    rows.tick(turn);
                }
                for live in self.live() {
                    live.tick(turn);
                }
            }
        }
    }

    fn readable(&mut self, readable: Readable, turn: &mut Turn<'_>) {
        turn.say(Update::Readable(readable));
        if self.readable.replace(readable) == Some(readable) {
            return;
        }
        self.stop(turn);
        if readable == Readable::Ready {
            let resume = self.resume.take();
            let rows = Rows::start(self.chat.clone(), self.limits, resume, turn);
            self.rows = Some(rows);
            self.was_shown = false;
            if self.shown {
                self.show(turn);
            }
        }
    }

    /// The connection is back. What happened meanwhile counts first, so that
    /// nothing is asked that would be given up at once.
    fn back(&mut self, turn: &mut Turn<'_>) {
        let Some(away) = self.away.take() else {
            return;
        };
        if away.watched && !self.shown {
            turn.say(Update::Unwatched);
        }
        if let Some(readable) = away.readable {
            let was = self.readable;
            self.readable(readable, turn);
            if was != Some(readable) {
                return;
            }
        }
        let Some(rows) = &mut self.rows else {
            return;
        };
        if self.shown && self.was_shown && away.hidden {
            rows.reply_ended(turn);
        }
        rows.back(turn);
        if self.shown {
            self.watch_live(turn);
        }
    }

    fn live(&mut self) -> impl Iterator<Item = &mut Live> {
        self.words.iter_mut().chain(&mut self.notices)
    }

    /// Something shows the chat again, or for the first time.
    fn show(&mut self, turn: &mut Turn<'_>) {
        if let Some(rows) = &mut self.rows {
            // A chat shown again may have ended a reply while its display
            // stream was closed, which an empty page waits for.
            if self.was_shown {
                rows.reply_ended(turn);
            }
            rows.shown(turn);
        }
        self.watch_live(turn);
    }

    /// The live words and the notices are watched from here on, each with
    /// fresh pauses.
    fn watch_live(&mut self, turn: &mut Turn<'_>) {
        self.was_shown = true;
        self.words = Some(Live::start(self.chat.clone(), Watched::Display, turn));
        self.notices = Some(Live::start(self.chat.clone(), Watched::Notices, turn));
    }

    /// A kept chat holds only its transcript's watch on Occipital
    /// ([`crate::transcript::WATCHES`]).
    fn hide(&mut self, turn: &mut Turn<'_>) {
        if let Some(rows) = &mut self.rows {
            rows.hidden();
        }
        self.stop_live(turn);
        turn.say(Update::Unwatched);
    }

    fn stop_live(&mut self, turn: &mut Turn<'_>) {
        for live in [self.words.take(), self.notices.take()]
            .into_iter()
            .flatten()
        {
            live.stop(turn);
        }
    }

    fn stop(&mut self, turn: &mut Turn<'_>) {
        if let Some(rows) = self.rows.take() {
            rows.stop(turn);
        }
        self.stop_live(turn);
    }
}

#[cfg(test)]
mod recorded_tests;
#[cfg(test)]
mod tests;
