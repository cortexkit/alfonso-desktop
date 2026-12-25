//! What a reader shows of the messages between two Alfonsos.

use std::collections::{HashMap, HashSet};

use crate::clock::Zone;
use chrono::NaiveDate;

use crate::wire::peers::{Failure, Message, Page, Position, Request, Urgency};

/// Moves the selection through the messages.
pub const MOVE_HINT: &str = "Earlier and later messages";
/// Copies the words of the selected message.
pub const COPY_HINT: &str = "Copy message";
/// Reads the latest messages again.
pub const REFRESH_HINT: &str = "Refresh";

pub const TITLE: &str = "Their conversation";
pub const PAGE_SIZE: u32 = 50;
pub const EARLIER_REPLY: &str = "Answers an earlier message";

/// Whom the card's message woke and when, as the line the chat already
/// shows over that card ("Woke Clio at 17:45"). The dialog repeats the
/// chat's own words, so the two can't disagree about the time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wake {
    pub line: String,
}

impl Wake {
    pub fn words(&self) -> String {
        self.line.clone()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    pub other: String,
    pub own: String,
    pub at: Option<String>,
    pub woke: Option<Wake>,
    pub fallback: Option<String>,
    /// The card is a message `own` sent. The chat holds such a message's
    /// words but seldom its id, so the dialog finds it by those words
    /// ([`Conversation::finding`]).
    pub sent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    Newest,
    Refresh,
    Around(String),
    Older(String),
    Later(String),
}

impl Read {
    pub fn request<'a>(&'a self, other: &'a str, own: &'a str) -> Request<'a> {
        Request {
            agent_a: other,
            agent_b: own,
            position: match self {
                Self::Newest | Self::Refresh => None,
                Self::Around(id) => Some(Position::Around(id)),
                Self::Older(cursor) => Some(Position::Before(cursor)),
                Self::Later(cursor) => Some(Position::After(cursor)),
            },
            limit: Some(PAGE_SIZE),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Landing {
    Normal,
    Absent,
    Newest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice<'a> {
    Reading,
    ReadingOlder,
    Empty,
    Absent,
    Newest,
    Failed(&'a Failure),
}

impl Notice<'_> {
    pub fn words(&self) -> &str {
        match self {
            Self::Reading => "Reading…",
            Self::ReadingOlder => "Reading earlier messages…",
            Self::Empty => "There are no messages in their conversation.",
            Self::Absent => "This message is not in their conversation.",
            Self::Newest => "Showing the newest messages.",
            Self::Failed(error) => error.words(),
        }
    }

    pub fn shows_fallback(self) -> bool {
        matches!(self, Self::Empty | Self::Absent | Self::Failed(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conversation {
    target: Option<String>,
    // Oldest first, including when two consecutive pages share a timestamp.
    messages: Vec<Message>,
    next: Option<String>,
    newer: Option<String>,
    reading: Option<Read>,
    failure: Option<Failure>,
    landing: Landing,
    selected: Option<String>,
    /// A sent message to find among the newest ones read: who sent it and
    /// its words.
    wanted: Option<(String, String)>,
}

/// Whether `body` is the message whose words a chat's card holds as `held`.
/// A card can hold a long message cut short, ending in an ellipsis; then the
/// start has to match, and only when enough of it is held to tell.
fn same_words(body: &str, held: &str) -> bool {
    const ENOUGH: usize = 40;
    let body = body.trim();
    if body == held {
        return true;
    }
    let start = held.trim_end_matches('\u{2026}').trim_end_matches("...");
    start.len() < held.len() && start.len() >= ENOUGH && body.starts_with(start.trim_end())
}

impl Conversation {
    /// With no id to open at, the card's message is the newest one `from`
    /// sent with the words `text`, among the newest messages read. Nothing
    /// further back is read to look for it: when it isn't there, the
    /// conversation opens at its newest message.
    pub fn finding(mut self, from: &str, text: &str) -> Self {
        let text = text.trim();
        if self.target.is_none() && !text.is_empty() {
            self.wanted = Some((from.to_owned(), text.to_owned()));
        }
        self
    }

    pub fn new(target: Option<String>) -> Self {
        let first = target.clone().map_or(Read::Newest, Read::Around);
        Self {
            wanted: None,
            target,
            messages: Vec::new(),
            next: None,
            newer: None,
            reading: Some(first),
            failure: None,
            landing: Landing::Normal,
            selected: None,
        }
    }

    pub fn reading(&self) -> Option<&Read> {
        self.reading.as_ref()
    }

    pub fn refresh(&mut self) {
        if self.reading.is_none() {
            self.reading = Some(self.newer.clone().map_or(Read::Refresh, Read::Later));
            self.failure = None;
        }
    }

    pub fn has_older(&self) -> bool {
        self.reading.is_none() && self.failure.is_none() && self.next.is_some()
    }

    pub fn older(&mut self) {
        if self.has_older() {
            self.reading = self.next.clone().map(Read::Older);
        }
    }

    pub fn has_later(&self) -> bool {
        self.reading.is_none() && self.failure.is_none() && !self.at_newest()
    }

    /// Whether the held range has no cursor toward newer messages.
    pub fn at_newest(&self) -> bool {
        self.newer.is_none()
    }

    pub fn later(&mut self) {
        if self.has_later() {
            self.reading = self.newer.clone().map(Read::Later);
        }
    }

    pub fn messages(&self) -> &[Message] {
        &self.messages
    }

    pub fn notice(&self) -> Option<Notice<'_>> {
        match (&self.reading, &self.failure, self.landing) {
            (Some(Read::Older(_)), _, _) => Some(Notice::ReadingOlder),
            (Some(_), _, _) => Some(Notice::Reading),
            (_, Some(error), _) => Some(Notice::Failed(error)),
            (_, _, Landing::Absent) => Some(Notice::Absent),
            _ if self.messages.is_empty() => Some(Notice::Empty),
            (_, _, Landing::Newest) => Some(Notice::Newest),
            _ => None,
        }
    }

    /// Applies the one outstanding request. Returns true when the reader
    /// should reveal the initial landing position, rather than keep its scroll.
    pub fn complete(&mut self, answer: Result<Page, Failure>) -> bool {
        let Some(read) = self.reading.take() else {
            return false;
        };
        let Page {
            mut messages,
            next,
            newer,
        } = match answer {
            Ok(page) => page,
            Err(Failure::Refused(refusal))
                if matches!(read, Read::Around(_)) && refusal.code == "not_found" =>
            {
                self.landing = Landing::Absent;
                self.reading = Some(Read::Newest);
                return false;
            }
            Err(error) => {
                self.failure = Some(error);
                return false;
            }
        };
        match read {
            Read::Refresh => self.join_newest(messages, next),
            Read::Older(_) | Read::Later(_) => {
                // Each cursor belongs to one end of the held range. The server
                // orders each page, including messages with equal timestamps.
                let mut held: HashSet<_> = self.messages.iter().map(|m| m.id.clone()).collect();
                messages.retain(|m| held.insert(m.id.clone()));
                if matches!(read, Read::Older(_)) {
                    self.next = next;
                    self.messages.splice(0..0, messages.into_iter().rev());
                } else {
                    self.newer = newer;
                    self.messages.extend(messages.into_iter().rev());
                }
                false
            }
            Read::Around(_) | Read::Newest => {
                self.messages = messages.into_iter().rev().collect();
                self.next = next;
                self.newer = newer;
                // A card with no id names its message by its sender and its
                // words; it is looked for in this newest page only.
                if read == Read::Newest
                    && self.target.is_none()
                    && let Some((from, text)) = &self.wanted
                {
                    self.target = self
                        .messages
                        .iter()
                        .rev()
                        .find(|m| m.from_agent_id == *from && same_words(&m.body, text))
                        .map(|m| m.id.clone());
                }
                self.selected = match (read, &self.target) {
                    (Read::Around(id), _) if self.index(&id).is_some() => Some(id),
                    (Read::Newest, Some(found)) => self.index(found).map(|_| found.clone()),
                    (Read::Newest, None) => self.messages.last().map(|m| m.id.clone()),
                    _ => None,
                };
                true
            }
        }
    }

    fn join_newest(&mut self, messages: Vec<Message>, next: Option<String>) -> bool {
        let mut known: HashMap<_, _> = self
            .messages
            .iter_mut()
            .map(|m| (m.id.clone(), m))
            .collect();
        if messages.iter().any(|m| known.contains_key(&m.id)) {
            let mut added = Vec::new();
            for message in messages.into_iter().rev() {
                if let Some(held) = known.remove(&message.id) {
                    *held = message;
                } else {
                    added.push(message);
                }
            }
            // A shared message joins the two reads. The older continuation
            // still belongs to the last earlier page already held.
            self.messages.extend(added);
            return false;
        }
        // With no overlap we cannot tell which messages lie between the two
        // sets. Start a continuous list from the new page and its cursor.
        let replaced = !self.messages.is_empty();
        self.messages = messages.into_iter().rev().collect();
        self.next = next;
        self.selected = None;
        if replaced {
            self.landing = Landing::Newest;
        }
        true
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn is_card_message(&self, id: &str) -> bool {
        self.target.as_deref() == Some(id)
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.messages.iter().position(|m| m.id == id)
    }

    pub fn position(&self) -> Option<usize> {
        self.selected()
            .and_then(|id| self.index(id))
            .or_else(|| self.messages.len().checked_sub(1))
    }

    /// Arrows skip day lines and stop at either end of the messages held.
    pub fn step(&mut self, earlier: bool) -> bool {
        let Some(index) = self.position() else {
            return false;
        };
        let next = if earlier {
            index.checked_sub(1)
        } else {
            Some(index + 1)
        };
        let next = next.and_then(|i| self.messages.get(i));
        let Some(message) = next.or_else(|| self.selected.is_none().then(|| &self.messages[index]))
        else {
            return false;
        };
        self.selected = Some(message.id.clone());
        true
    }

    pub fn copies(&self) -> Option<&str> {
        self.selected()
            .and_then(|id| self.index(id))
            .map(|i| self.messages[i].body.as_str())
    }

    pub fn row<'a>(&'a self, index: usize, parties: &Parties<'a>, now: i64, zone: Zone) -> Row<'a> {
        let message = &self.messages[index];
        let date = day(message.sent_at, zone);
        let day_line = date
            .filter(|date| index == 0 || day(self.messages[index - 1].sent_at, zone) != Some(*date))
            .map(|date| day_words(date, now, zone));
        let own_side = message.from_agent_id == parties.own_id;
        let sender = if own_side { parties.own } else { parties.other };
        let quote = message
            .reply_to_id
            .as_deref()
            .map(|id| match self.index(id) {
                Some(i) => Quote::Held(&self.messages[i]),
                None => Quote::Earlier,
            });
        let time = time_words(message.sent_at, zone);
        let urgent = message.urgency == Urgency::High;
        let urgency = if urgent { ", urgent" } else { "" };
        Row {
            message,
            day_line,
            own_side,
            quote,
            time: time.clone(),
            ringed: self.selected() == Some(&message.id),
            urgent,
            label: format!("{sender}, {time}{urgency}: {}", message.body),
        }
    }
}

pub struct Parties<'a> {
    pub own_id: &'a str,
    pub own: &'a str,
    pub other: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Quote<'a> {
    Held(&'a Message),
    Earlier,
}

pub struct Row<'a> {
    pub message: &'a Message,
    pub day_line: Option<String>,
    pub own_side: bool,
    pub quote: Option<Quote<'a>>,
    pub time: String,
    pub ringed: bool,
    pub urgent: bool,
    pub label: String,
}

fn day(ms: i64, zone: Zone) -> Option<NaiveDate> {
    zone.at(ms).map(|t| t.date_naive())
}

fn day_words(date: NaiveDate, now: i64, zone: Zone) -> String {
    match day(now, zone) {
        Some(today) if date == today => "Today".into(),
        Some(today) if today.pred_opt() == Some(date) => "Yesterday".into(),
        _ => date.format("%b %-d, %Y").to_string(),
    }
}

pub fn time_words(ms: i64, zone: Zone) -> String {
    zone.at(ms)
        .map_or_else(|| "—".into(), |time| time.format("%H:%M").to_string())
}

#[cfg(test)]
mod tests;
