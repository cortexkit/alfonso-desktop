//! Which stored message a reply streamed under another id is.
//!
//! Some runners (Pi) stream a reply under an id they mint for it, a live
//! id, and store it under another. Chat Views names the pair from both
//! sides: the display stream's `rekey` frame ([`Frame::Rekey`]), after the
//! reply's blocks and before any frame naming the stored id, and the
//! `liveIDs` of an ordered transcript page or watch notice, which lists the
//! live id of each of its rows that streamed under one. Whichever arrives
//! first joins them: the live reply takes the stored id at once, so the
//! chat's handover finds its stored copy ([`super::live::Live`] by id
//! alone), and every later frame still naming the live id is read as the
//! stored message's.
//!
//! A reader of the plain feed may be told neither. A step with a call can
//! then be told by the call, whose `callKey` is the same in the stream and in
//! the stored row ([`Transcript::learn_by_calls`]).
//!
//! A rename is one to one and never changes within a session. One that
//! contradicts a rename already known is left out rather than guessed at.
//! The renames stay in memory while this transcript is open. They aren't
//! part of the saved chat or the cursor the reader sends to resume it.

use std::collections::{HashMap, VecDeque};

use serde::Deserialize;
use serde_json::Value;

use super::display::{Baseline, Frame};
use super::live::{Live, place};
use super::{Message, Transcript};

/// How many renames a transcript remembers, the oldest forgotten first.
/// Chat Views' ring of frames spans at most this many renames, so a frame
/// delayed within the current watch never names an older live id.
const RENAMES_KEPT: usize = 512;

/// A reply streamed under `live_id` and stored as `message_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveId {
    pub live_id: String,
    pub message_id: String,
}

#[derive(Deserialize)]
struct RawLiveId {
    #[serde(rename = "liveID")]
    live_id: String,
    #[serde(rename = "messageID")]
    message_id: String,
}

/// The renames a reply's `liveIDs` lists for its own `rows`. An entry that
/// can't be read, or that names a stored message the reply doesn't carry,
/// is left out with a line in the log: a reply lists only its own rows.
pub(super) fn reply_live_ids<'a>(
    listed: Option<Vec<Value>>,
    rows: impl IntoIterator<Item = &'a Message>,
) -> Vec<LiveId> {
    let Some(listed) = listed else {
        return Vec::new();
    };
    let rows: Vec<&str> = rows.into_iter().map(|m| m.message_id.as_str()).collect();
    listed
        .into_iter()
        .filter_map(|entry| match serde_json::from_value::<RawLiveId>(entry) {
            Ok(raw) if raw.live_id.is_empty() || raw.message_id.is_empty() => {
                log_line!("transcript: a live id with an empty name was left out");
                None
            }
            Ok(raw) if !rows.contains(&raw.message_id.as_str()) => {
                log_line!(
                    "transcript: a live id for {}, which the reply doesn't carry, was left out",
                    raw.message_id
                );
                None
            }
            Ok(raw) => Some(LiveId {
                live_id: raw.live_id,
                message_id: raw.message_id,
            }),
            Err(error) => {
                log_line!("transcript: a live id this app cannot read was left out: {error}");
                None
            }
        })
        .collect()
}

/// The renames a transcript knows, live id to stored id and back.
#[derive(Debug, Default)]
pub(super) struct Aliases {
    stored_of: HashMap<String, String>,
    live_of: HashMap<String, String>,
    /// Live ids, oldest first, for forgetting the oldest.
    learned: VecDeque<String>,
    /// The stored ids whose live id came or went since
    /// [`Self::take_touched`].
    touched: Vec<String>,
}

/// What [`Aliases::learn`] made of a rename.
#[derive(Debug, PartialEq, Eq)]
enum Learned {
    /// Known now, or already.
    Known,
    /// It contradicts a rename already known, or renames an id to itself.
    Conflicts,
}

impl Aliases {
    /// The stored id the reply streamed under `id` has, when it was renamed.
    pub(super) fn stored(&self, id: &str) -> Option<&str> {
        self.stored_of.get(id).map(String::as_str)
    }

    /// Notes that `live` is stored as `stored`. A rename is one to one: an
    /// id already on either side of another rename can't take this one.
    fn learn(&mut self, live: &str, stored: &str) -> Learned {
        if self.stored(live) == Some(stored) {
            return Learned::Known;
        }
        let taken = |id: &str| self.stored_of.contains_key(id) || self.live_of.contains_key(id);
        if live == stored || taken(live) || taken(stored) {
            return Learned::Conflicts;
        }
        self.stored_of.insert(live.to_owned(), stored.to_owned());
        self.live_of.insert(stored.to_owned(), live.to_owned());
        self.learned.push_back(live.to_owned());
        self.touched.push(stored.to_owned());
        if self.learned.len() > RENAMES_KEPT
            && let Some(oldest) = self.learned.pop_front()
            && let Some(stored) = self.stored_of.remove(&oldest)
        {
            self.live_of.remove(&stored);
            self.touched.push(stored);
        }
        Learned::Known
    }

    /// Forgets every rename, for a follow that starts over.
    pub(super) fn clear(&mut self) {
        let mut touched = std::mem::take(&mut self.touched);
        touched.extend(std::mem::take(&mut self.live_of).into_keys());
        *self = Self {
            touched,
            ..Self::default()
        };
    }

    /// The stored ids that got or lost a live id since the last call.
    pub(super) fn take_touched(&mut self) -> Vec<String> {
        std::mem::take(&mut self.touched)
    }

    /// Each stored id's live id.
    #[cfg(test)]
    pub(super) fn names(&self) -> &HashMap<String, String> {
        &self.live_of
    }

    /// `id` as the stored id of the reply it names.
    fn rename(&self, id: &mut String) {
        if let Some(stored) = self.stored(id) {
            *id = stored.to_owned();
        }
    }

    /// `frame` with every message it names as that message's stored id. A
    /// rename itself is left as it is.
    pub(super) fn frame(&self, frame: &mut Frame) {
        match frame {
            Frame::Block(announced) => self.rename(&mut announced.message_id),
            Frame::Text { message_id, .. } | Frame::Say { message_id, .. } => {
                self.rename(message_id);
            }
            Frame::SayEnded {
                message_id: Some(message_id),
                ..
            } => self.rename(message_id),
            Frame::Tool(call) => self.rename(&mut call.message_id),
            Frame::SayEnded { .. }
            | Frame::Rekey { .. }
            | Frame::Gap
            | Frame::End
            | Frame::Other => {}
        }
    }

    /// `baseline` with every message it names as that message's stored id.
    pub(super) fn baseline(&self, baseline: &mut Baseline) {
        for entry in &mut baseline.blocks {
            self.rename(&mut entry.block.message_id);
            if let Some(call) = &mut entry.call {
                self.rename(&mut call.message_id);
            }
        }
        for call in &mut baseline.calls {
            self.rename(&mut call.message_id);
        }
    }
}

impl Transcript {
    /// The name a reply first streamed under, for keeping the same text
    /// position and keyboard targets when the runner gives it a stored id.
    /// Reads, links and origins still use the stored id.
    pub fn streamed_as<'a>(&'a self, message_id: &'a str) -> &'a str {
        self.aliases
            .live_of
            .get(message_id)
            .map_or(message_id, String::as_str)
    }

    /// Joins each reply a transcript reply's `liveIDs` names to its stored
    /// row ([`Self::join`]).
    pub(super) fn learn_live_ids(&mut self, ids: &[LiveId]) {
        for id in ids {
            self.join(&id.live_id, &id.message_id);
        }
    }

    /// Joins each reply shown under an id no message has to the one of `rows`
    /// that holds a call of it. Without this its words would stand twice, live
    /// and stored, until the turn is over.
    pub(super) fn learn_by_calls(&mut self, rows: &[Message]) {
        if rows.is_empty() {
            return;
        }
        let stored = |id: &str| {
            rows.iter().any(|message| message.message_id == id) || self.place(id).is_some()
        };
        let pairs: Vec<LiveId> = self
            .live
            .iter()
            .chain(&self.finished)
            .filter(|reply| !stored(&reply.message_id))
            .filter_map(|reply| {
                let row = reply
                    .calls()
                    .filter_map(|call| call.call_key.as_deref())
                    .find_map(|key| rows.iter().find(|row| row.keyed_tool(key).is_some()))?;
                Some(LiveId {
                    live_id: reply.message_id.clone(),
                    message_id: row.message_id.clone(),
                })
            })
            .collect();
        self.learn_live_ids(&pairs);
    }

    /// Joins the reply streamed under `live` to the message stored as
    /// `stored`: the reply shown under the live id takes the stored id, its
    /// calls with it, and frames waiting for a block of it are the stored
    /// message's. A rename that contradicts one already known changes
    /// nothing.
    pub(super) fn join(&mut self, live: &str, stored: &str) {
        if self.aliases.learn(live, stored) == Learned::Conflicts {
            log_line!(
                "display: a rename of {live} to {stored} contradicts a rename already known; left out"
            );
            return;
        }
        let renamed = self
            .live
            .iter_mut()
            .chain(self.finished.iter_mut())
            .find(|reply| reply.message_id == live);
        if let Some(reply) = renamed {
            reply.renamed(stored);
            self.merge(stored);
        }
        for frame in &mut self.pending {
            self.aliases.frame(frame);
        }
        // Frames that waited under the stored id for a block shown under the
        // live one apply now; the rest wait on.
        let (theirs, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|frame| place(frame).is_some_and(|(id, _)| id == stored));
        self.pending = rest;
        let now = std::time::Instant::now();
        for frame in theirs {
            self.frame(frame, now);
        }
    }

    /// Makes one reply of the two held as `stored`, when a rename found a
    /// reply already held under the stored id, as one kept only for its
    /// stored calls' progress is: the one with the most blocks stays, in
    /// the place of the one being written if either is, and takes the
    /// other's blocks at places it lacks and the progress of calls it
    /// doesn't show.
    fn merge(&mut self, stored: &str) {
        let held: Vec<usize> = self
            .finished
            .iter()
            .enumerate()
            .filter(|(_, reply)| reply.message_id == stored)
            .map(|(at, _)| at)
            .collect();
        let in_live = self
            .live
            .as_ref()
            .is_some_and(|reply| reply.message_id == stored);
        if held.len() + usize::from(in_live) < 2 {
            return;
        }
        let mut replies: Vec<Live> = held
            .iter()
            .rev()
            .map(|&at| self.finished.remove(at))
            .collect();
        if in_live {
            replies.extend(self.live.take());
        }
        replies.sort_by_key(|reply| reply.blocks.len());
        let mut kept = replies.pop().expect("two replies");
        for other in replies {
            kept.absorb(other);
        }
        if in_live {
            self.live = Some(kept);
        } else {
            self.finished.push(kept);
        }
    }
}

impl Live {
    /// The reply as the message stored as `stored`, its calls with it.
    fn renamed(&mut self, stored: &str) {
        let was = std::mem::replace(&mut self.message_id, stored.to_owned());
        let calls = self
            .blocks
            .iter_mut()
            .filter_map(|block| block.call.as_mut())
            .chain(self.progress.iter_mut());
        for call in calls {
            if call.message_id == was {
                call.message_id = stored.to_owned();
            }
        }
    }

    /// Takes in `other`, another copy of the same reply: its blocks at
    /// places this one lacks, and the progress of calls this one doesn't
    /// show, matched by the call's id and never by its place. A plain
    /// reply's places are only the order its own blocks arrived in, so
    /// blocks are taken in only when neither copy is plain.
    fn absorb(&mut self, other: Live) {
        if !self.plain && !other.plain {
            for block in other.blocks {
                if let Err(at) = self.blocks.binary_search_by_key(&block.order, |b| b.order) {
                    self.blocks.insert(at, block);
                }
            }
        }
        for call in other.progress {
            if !self.calls().any(|shown| shown.call_id == call.call_id) {
                self.progress.push(call);
            }
        }
        self.written |= other.written;
        self.written_at = match (self.written_at, other.written_at) {
            (Some(one), Some(two)) => Some(one.min(two)),
            (one, two) => one.or(two),
        };
        if self.rich_ui.is_none() {
            self.rich_ui = other.rich_ui;
        }
    }
}
