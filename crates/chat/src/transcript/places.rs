//! Where each held message stands, and every write of the list of them.
//!
//! A chat can hold ten thousand messages while one more arrives every few
//! seconds, so nothing here goes over the whole list for one message. Each
//! message has a number, and the first one's number moves: a message at the
//! end gets the next number and an older page numbers down from the first,
//! so neither renumbers the others.
//!
//! The list changes through the functions of this file alone, because the
//! index, the noted changes ([`super::noting`]) and the calls and records to
//! ask about are all kept beside it. `Transcript::messages` can be written
//! from outside, as tests do; the next update sees that by the list's ends
//! and starts over ([`Transcript::adopt_rows`]).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::noting::{Noted, look};
use super::retention::tool_keys;
use super::{Message, Transcript};

/// The number of each held message, by its id.
#[derive(Default)]
pub(super) struct Places {
    /// The number of the first message held.
    first: i64,
    len: usize,
    /// The first message's, should an id repeat.
    by_id: HashMap<Arc<str>, i64>,
    last: Option<Arc<str>>,
}

impl Places {
    fn of(rows: &[Message]) -> Self {
        look(rows.len());
        let mut places = Self {
            by_id: HashMap::with_capacity(rows.len()),
            ..Self::default()
        };
        for row in rows {
            places.add_last(&row.message_id);
        }
        places
    }

    /// Whether this numbers `rows`, told by how many they are and by the
    /// first and the last.
    fn numbers(&self, rows: &[Message]) -> bool {
        rows.len() == self.len
            && rows
                .first()
                .is_none_or(|row| self.by_id.get(row.message_id.as_str()) == Some(&self.first))
            && rows.last().map(|row| row.message_id.as_str()) == self.last.as_deref()
    }

    pub(super) fn at(&self, id: &str) -> Option<usize> {
        usize::try_from(self.by_id.get(id)? - self.first).ok()
    }

    /// The number of the message at `at`.
    pub(super) fn number(&self, at: usize) -> i64 {
        self.first + at as i64
    }

    /// The numbers in use, the first and the one after the last.
    pub(super) fn span(&self) -> (i64, i64) {
        (self.first, self.number(self.len))
    }

    /// Whether some id stands at two places.
    pub(super) fn repeats(&self) -> bool {
        self.by_id.len() != self.len
    }

    fn add_last(&mut self, id: &str) {
        let number = self.number(self.len);
        let id: Arc<str> = Arc::from(id);
        self.by_id.entry(id.clone()).or_insert(number);
        self.last = Some(id);
        self.len += 1;
    }

    /// `rows`, none of them held, stand before the others now.
    fn add_first(&mut self, rows: &[Message]) {
        for row in rows.iter().rev() {
            self.first -= 1;
            self.len += 1;
            let id: Arc<str> = Arc::from(row.message_id.as_str());
            if self.last.is_none() {
                self.last = Some(id.clone());
            }
            self.by_id.insert(id, self.first);
        }
    }

    /// `gone` stood after `kept`, or before it when `from_start`, and don't
    /// any more. Only for a list in which no id repeats.
    fn drop(&mut self, gone: &[Message], kept: &[Message], from_start: bool) {
        for row in gone {
            self.by_id.remove(row.message_id.as_str());
        }
        self.len = kept.len();
        if from_start {
            self.first += gone.len() as i64;
        }
        self.last = kept.last().map(|row| Arc::from(row.message_id.as_str()));
    }

    #[cfg(test)]
    pub(super) fn ids(&self) -> usize {
        self.by_id.len()
    }
}

impl Transcript {
    /// Where the message `message` stands in [`Self::messages`], without
    /// walking the list: the first one, should its id repeat.
    pub fn place(&self, message: &str) -> Option<usize> {
        if self.places.numbers(&self.messages) {
            let at = self.places.at(message)?;
            look(1);
            if self
                .messages
                .get(at)
                .is_some_and(|row| row.message_id == message)
            {
                return Some(at);
            }
        }
        // The list was written from outside since the last update.
        look(self.messages.len());
        self.messages
            .iter()
            .position(|row| row.message_id == message)
    }

    /// The message `message` as a list of one, or an empty list when it
    /// isn't held: what [`super::Live::landed`] and its like look for a
    /// reply's stored copy in.
    pub(super) fn copy_of(&self, message: &str) -> &[Message] {
        self.place(message)
            .map_or(&[], |at| std::slice::from_ref(&self.messages[at]))
    }

    /// Starts over on a list written from outside this file. Nothing says
    /// what that changed, so everything counts as changed.
    pub(super) fn adopt_rows(&mut self) {
        if self.places.numbers(&self.messages) {
            return;
        }
        self.noted.all();
        let rows = std::mem::take(&mut self.messages);
        self.hold_rows(rows);
    }

    /// Holds `rows` as the whole list.
    fn hold_rows(&mut self, rows: Vec<Message>) {
        self.rows_came(&rows);
        self.messages = rows;
        self.number_anew();
    }

    fn number_anew(&mut self) {
        self.places = Places::of(&self.messages);
        self.turn_ends.renumbered();
        self.noted.rows_changed = true;
    }

    /// Notes what has to be asked or settled for `rows`, which are about to
    /// be held: calls whose notices nobody read, and rows shown without a
    /// record of what woke the agent ([`Transcript::stage_wakes`]).
    fn rows_came(&mut self, rows: &[Message]) {
        for row in rows {
            if row.needs_wake_read(true) && !self.wakes.contains_key(&row.message_id) {
                self.unsettled.push(row.message_id.clone());
            }
        }
        if self.notices_listening {
            self.calls_came.extend(
                tool_keys(rows)
                    .filter(|call| !self.notices_read.contains(*call))
                    .map(str::to_owned),
            );
        }
        self.noted.rows_changed = true;
    }

    /// Holds `rows` in place of the whole list, and names what differs. A
    /// list that keeps none of the held messages is another history.
    pub(super) fn replace_rows(&mut self, rows: Vec<Message>) {
        let old = std::mem::take(&mut self.messages);
        if !name_differences(&old, &rows, &mut self.noted) && !old.is_empty() {
            self.noted.all();
        }
        self.hold_rows(rows);
    }

    /// Holds `row` in place of the message with its id, or after the others.
    pub(super) fn put_row(&mut self, row: Message) {
        self.turn_ends.update_row(&row);
        match self.place(&row.message_id) {
            Some(at) if self.messages[at] == row => {}
            Some(at) => {
                self.noted.message(&row.message_id);
                self.rows_came(std::slice::from_ref(&row));
                self.messages[at] = row;
            }
            None => {
                self.noted.message(&row.message_id);
                self.add_rows(vec![row]);
            }
        }
    }

    /// Holds `rows` after the others. Their caller names them.
    fn add_rows(&mut self, rows: Vec<Message>) {
        self.rows_came(&rows);
        for row in &rows {
            self.places.add_last(&row.message_id);
        }
        self.messages.extend(rows);
    }

    /// Holds `older`, none of them held yet, before the others.
    pub(super) fn put_older(&mut self, mut older: Vec<Message>) {
        self.rows_came(&older);
        for row in &older {
            self.noted.message(&row.message_id);
        }
        self.places.add_first(&older);
        older.append(&mut self.messages);
        self.messages = older;
    }

    /// Holds `rows` in place of the first of them and all that follows it.
    ///
    /// The first rewritten message is found by its id, because a rewrite can
    /// number the history anew. The same messages have come again under new
    /// ordinals, all larger than every held one, after the program running
    /// the chat restarted, and comparing ordinals kept the old copies beside
    /// the new. A rewrite whose first message isn't held starts after the
    /// held messages numbered below it.
    pub(super) fn rewrite_rows(&mut self, rows: Vec<Message>) {
        let mut gone = match rows.first() {
            None => Vec::new(),
            Some(first) => match self.place(&first.message_id) {
                Some(at) => self.drop_last(at),
                None => {
                    let from = first.ordinal.unwrap_or(u64::MAX);
                    self.drop_rows(|held| held.ordinal.is_some_and(|ordinal| ordinal >= from))
                }
            },
        };
        // Each message is held once, whatever its number.
        if rows.iter().any(|row| self.place(&row.message_id).is_some()) {
            let rewritten: HashSet<&str> = rows.iter().map(|row| row.message_id.as_str()).collect();
            gone.extend(self.drop_rows(|held| rewritten.contains(held.message_id.as_str())));
        }
        let ids: Vec<String> = gone.iter().map(|row| row.message_id.clone()).collect();
        for row in &rows {
            self.turn_ends.update_row(row);
        }
        if !name_differences(&gone, &rows, &mut self.noted)
            && self.messages.is_empty()
            && !gone.is_empty()
        {
            self.noted.all();
        }
        self.add_rows(rows);
        for id in ids {
            if self.place(&id).is_none() {
                self.turn_ends.forget(&id);
            }
        }
    }

    /// Lets go of the messages from `at` on. Their caller names them.
    fn drop_last(&mut self, at: usize) -> Vec<Message> {
        let gone = self.messages.split_off(at);
        self.dropped(&gone, false);
        gone
    }

    /// Lets go of the `count` oldest messages. Their caller names them.
    pub(super) fn drop_first(&mut self, count: usize) {
        let kept = self.messages.split_off(count);
        let gone = std::mem::replace(&mut self.messages, kept);
        self.dropped(&gone, true);
    }

    fn dropped(&mut self, gone: &[Message], from_start: bool) {
        self.noted.rows_changed = true;
        if self.places.repeats() {
            self.number_anew();
            return;
        }
        self.places.drop(gone, &self.messages, from_start);
        self.turn_ends.numbered_within(self.places.span());
    }

    /// Lets go of the messages that `go`, wherever they stand, names them
    /// and returns them.
    fn drop_rows(&mut self, go: impl Fn(&Message) -> bool) -> Vec<Message> {
        look(self.messages.len());
        let (gone, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.messages).into_iter().partition(go);
        self.messages = kept;
        if !gone.is_empty() {
            for row in &gone {
                self.noted.message(&row.message_id);
            }
            self.number_anew();
        }
        gone
    }
}

/// Names each message that `new` doesn't hold as `old` did: one that came,
/// went, changed, or stands before one it stood after. Returns whether any
/// message is in both.
fn name_differences(old: &[Message], new: &[Message], noted: &mut Noted) -> bool {
    look(old.len() + new.len());
    let mut places = HashMap::with_capacity(old.len());
    for (at, row) in old.iter().enumerate() {
        places.entry(row.message_id.as_str()).or_insert(at);
    }
    let mut kept = vec![false; old.len()];
    // The furthest place a kept message had. Those that each stood past it
    // are in the order they were in.
    let mut reached = None;
    for row in new {
        let at = places.get(row.message_id.as_str()).copied();
        // An id that repeats is named rather than matched up.
        let Some(at) = at.filter(|&at| !kept[at]) else {
            noted.message(&row.message_id);
            continue;
        };
        kept[at] = true;
        if reached.is_some_and(|reached| at < reached) || old[at] != *row {
            noted.message(&row.message_id);
        }
        reached = reached.max(Some(at));
    }
    for (row, _) in old.iter().zip(&kept).filter(|(_, kept)| !**kept) {
        noted.message(&row.message_id);
    }
    kept.contains(&true)
}
