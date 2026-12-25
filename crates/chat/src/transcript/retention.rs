//! Letting go of a chat's older messages, so a chat someone paged back
//! through does not keep every page for as long as the app runs.
//!
//! The app reads a chat from Occipital, the module that serves chats, with a
//! claim: the version it holds, its newest message, and its floor, the oldest
//! message it holds. Occipital answers a claim only with what changed above
//! that floor. A cut drops the oldest held messages, so it must raise the
//! floor the next claim names, or Occipital would vouch for rows the app no
//! longer has.
//!
//! A chat nothing shows any more is cut too, and the one let go longest ago is
//! forgotten once too many are kept. A chat the app means to show again just
//! where the person left it is reserved ([`Transcripts::reserve`]): it keeps
//! its messages through both.

use super::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

/// What a chat's watch shares with the window about cuts. The watch runs on
/// the connection's runtime and forms its claims there; the cut happens on
/// the window's thread. The watch reads the raised floor here when it next
/// forms a claim, and learns here that a notice it already passed on named a
/// row the cut dropped, so the newest page must be read again.
#[derive(Debug, Default)]
pub struct WatchedFloor {
    cut: Mutex<Option<Cut>>,
    reread: AtomicBool,
    wake: tokio::sync::Notify,
}

/// The latest cut of a chat.
#[derive(Debug)]
struct Cut {
    /// The ordinal of the oldest message kept: a row below it is gone.
    ordinal: u64,
    /// The message the next claim names as its floor, when a cut dropped
    /// the one it named before.
    floor: Option<String>,
}

impl WatchedFloor {
    fn cut(&self, ordinal: u64, floor: Option<String>) {
        let mut cut = self.cut.lock().unwrap();
        *cut = Some(Cut {
            ordinal,
            floor: floor.or_else(|| cut.take().and_then(|cut| cut.floor)),
        });
    }

    pub fn floor(&self, original: &str) -> String {
        self.cut
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|cut| cut.floor.clone())
            .unwrap_or_else(|| original.to_owned())
    }

    pub fn before_cut(&self, row: &Message) -> bool {
        self.cut
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|cut| row.ordinal.is_some_and(|ordinal| ordinal < cut.ordinal))
    }

    fn has_cut(&self) -> bool {
        self.cut.lock().unwrap().is_some()
    }

    pub fn rereading(&self) -> bool {
        self.reread.load(Ordering::Relaxed)
    }

    pub async fn reread_requested(&self) {
        self.wake.notified().await;
    }

    fn request_reread(&self) {
        self.reread.store(true, Ordering::Relaxed);
        self.wake.notify_one();
    }
}

/// How many of a chat's newest messages a cut keeps.
const KEEP: usize = 300;
// Occipital's answer to a claim can rewrite any row of the chat's newest
// page, and the app must hold a row to apply its rewrite. So a cut never
// keeps less than a page.
const _: () = assert!(KEEP as u64 >= PAGE);
/// A chat is cut only when it holds more than this, so one that grows by a
/// message at a time is not cut on every arrival.
const CUT_OVER: usize = 400;

impl Transcripts {
    /// Nothing that shows `key`'s chat wants the older page being read for it
    /// any more: its answer is dropped when it comes, also where it has come
    /// and waits outside the transcript, and the page can be asked for again.
    pub fn let_older_go(&mut self, key: &Key) {
        if let Some(held) = self.by.get_mut(key).filter(|held| held.reading_older) {
            held.abandon_paging();
            held.content_changed();
        }
    }

    /// Whether `key`'s chat holds enough to be worth a cut. A reserved chat
    /// ([`Self::reserve`]) is never cut.
    pub fn needs_cut(&self, key: &Key) -> bool {
        !self.reserved.contains(key)
            && self
                .of(key)
                .is_some_and(|chat| chat.history_len() > CUT_OVER)
    }

    /// Cuts `key`'s chat to its newest messages when it holds enough to be
    /// worth it. The caller decides when: the app's window calls this only
    /// once every pane and dialog showing the chat stands at its newest end,
    /// so nobody is reading the rows that go.
    pub fn cut_if_large(&mut self, key: &Key) -> bool {
        self.needs_cut(key) && self.by.get_mut(key).is_some_and(Transcript::cut_history)
    }

    /// Keeps every message `key`'s chat holds until [`Self::unreserve`], for
    /// a reader who left it at an older message and will go back there. No
    /// cut takes them, and the chat isn't forgotten to make room for others
    /// once nothing shows it. That is all it does: it shows the chat nowhere,
    /// so the chat's watches still close as they do for any chat let go, and
    /// nothing is read for it. A chat that isn't held has nothing to keep.
    pub fn reserve(&mut self, key: &Key) {
        if self.by.contains_key(key) && !self.reserved.contains(key) {
            self.reserved.insert(key.clone());
        }
    }

    /// Ends `key`'s reservation. If nothing shows the chat, it is now cut and
    /// takes its place among the chats kept, as its release would have done.
    /// Returns whether that dropped messages.
    pub fn unreserve(&mut self, key: &Key) -> bool {
        if !self.reserved.remove(key) || self.followed(key) {
            return false;
        }
        let cut = self.by.get_mut(key).is_some_and(Transcript::cut_history);
        self.trim();
        cut
    }

    /// The chats reserved now.
    pub fn reserved(&self) -> impl Iterator<Item = &Key> {
        self.reserved.iter()
    }

    /// Forgets the kept transcripts let go longest ago until at most
    /// [`KEPT`] are kept beside the reserved ones, then stops the tasks of
    /// those let go longest ago until at most [`FOLLOWING_KEPT`] are still
    /// reading, and fewer when the chats on screen leave less than that of
    /// [`WATCHES`]. The [`WHOLE_KEPT`] let go last keep their display streams
    /// as well, as far as there is room beside one watch for each other one
    /// still reading. A reserved transcript's task stops like any other's.
    pub(super) fn trim(&mut self) {
        let mut kept: Vec<(u64, Key)> = self
            .by
            .iter()
            .filter_map(|(key, held)| Some((held.let_go?, key.clone())))
            .collect();
        kept.sort();
        let evictable = kept
            .iter()
            .filter(|(_, key)| !self.reserved.contains(key))
            .count();
        let mut forget = evictable.saturating_sub(KEPT);
        kept.retain(|(_, key)| {
            if forget == 0 || self.reserved.contains(key) {
                return true;
            }
            forget -= 1;
            if let Some(mut gone) = self.by.remove(key) {
                gone.stop();
            }
            false
        });
        let shown = self
            .by
            .values()
            .filter(|held| held.users > 0 && held.follow.is_some())
            .count();
        let room = WATCHES.saturating_sub(shown * WATCHES_SHOWN);
        let mut following: Vec<Key> = kept
            .into_iter()
            .map(|(_, key)| key)
            .filter(|key| self.by.get(key).is_some_and(|held| held.follow.is_some()))
            .collect();
        following.reverse();
        let reading = following.len().min(room).min(FOLLOWING_KEPT);
        let whole = ((room - reading) / (WATCHES_SHOWN - 1)).min(WHOLE_KEPT);
        for (at, key) in following.into_iter().enumerate() {
            let Some(held) = self.by.get_mut(&key) else {
                continue;
            };
            // One that closed its display stream has nothing to keep whole:
            // the stream opens again once the chat is shown.
            if at >= reading {
                held.stop();
            } else if at >= whole && held.whole {
                held.hide();
            }
        }
    }
}

impl Transcript {
    /// Identifies the history that an older-page request belongs to. A new
    /// follow or a replacement cancels the read even when the visible rows
    /// and the cursor stay the same. Appending a message does not.
    pub fn paging_epoch(&self) -> (u64, u64) {
        (self.generation, self.history_cut)
    }

    pub(super) fn stale_after_cut(&mut self, update: &Update) -> bool {
        let update = update.message_update();
        let Some(held) = &self.held else {
            return false;
        };
        let watched = &held.watched_floor;
        // A notice might already be crossing to the window when the cut
        // happens. Keep out both the stale rows and the version and message
        // ids that would claim the app held them.
        if watched.rereading() {
            if matches!(update, Update::Page(_)) {
                self.held = None;
                return false;
            }
            return matches!(
                update,
                Update::Rewritten(_) | Update::Turns(_) | Update::Held(_) | Update::Replaced(..)
            );
        }
        let missing_anchor = matches!(update, Update::Rewritten(rows) if rows
            .first()
            .is_some_and(|first| self.place(&first.message_id).is_none()))
            && watched.has_cut();
        let below_cut = matches!(update, Update::Rewritten(rows) | Update::Turns(rows) if rows.iter().any(|row| watched.before_cut(row)));
        if missing_anchor || below_cut {
            watched.request_reread();
            return true;
        }
        false
    }

    fn history_len(&self) -> usize {
        self.messages.len() + self.simple.messages.len()
    }

    fn cut_point(&self) -> Option<(usize, u64)> {
        let len = self.history_len();
        if len <= KEEP {
            return None;
        }
        // The Chat tab's Simple pages sit before the full transcript, not
        // alongside it. Retain their newest rows only if the full history
        // doesn't already fill the tail.
        self.simple
            .messages
            .iter()
            .chain(&self.messages)
            .enumerate()
            .skip(len - KEEP)
            .find_map(|(at, row)| Some((at, row.ordinal?)))
    }

    /// The rows a cut would drop, so a window can protect visible rows even
    /// when its view hides much of the transcript.
    pub fn rows_to_cut(&self) -> impl Iterator<Item = &Message> {
        self.simple
            .messages
            .iter()
            .chain(&self.messages)
            .take(self.cut_point().map_or(0, |(at, _)| at))
    }

    pub fn cut_history(&mut self) -> bool {
        self.noting(Self::cut_history_now)
    }

    fn cut_history_now(&mut self) -> bool {
        let Some((at, ordinal)) = self.cut_point() else {
            return false;
        };
        let simple_len = self.simple.messages.len();
        let full_at = at.saturating_sub(simple_len);
        let (dropped, kept) = self.messages.split_at(full_at);
        let (simple_dropped, simple_kept) = self.simple.messages.split_at(at.min(simple_len));
        if full_at > 0
            && let Some(held) = &self.held
        {
            let floor = held.floor();
            let raised = self
                .place(&floor)
                .is_some_and(|place| place < full_at)
                .then(|| kept[0].message_id.clone());
            held.watched_floor.cut(ordinal, raised);
        }
        let kept_ids: HashSet<_> = kept
            .iter()
            .chain(simple_kept)
            .map(|row| row.message_id.as_str())
            .collect();
        let dropped_ids: HashSet<_> = dropped
            .iter()
            .chain(simple_dropped)
            .map(|row| row.message_id.as_str())
            .filter(|id| !kept_ids.contains(id))
            .collect();
        for row in dropped.iter().chain(simple_dropped) {
            self.noted.message(&row.message_id);
        }
        self.wakes
            .retain(|id, _| !dropped_ids.contains(id.as_str()));
        self.notice_records
            .retain(|id, _| !dropped_ids.contains(id.as_str()));
        self.wake_transient
            .retain(|id| !dropped_ids.contains(id.as_str()));
        self.finished
            .retain(|reply| !dropped_ids.contains(reply.message_id.as_str()));
        let kept_calls: HashSet<_> = tool_keys(kept).chain(tool_keys(simple_kept)).collect();
        let dropped_calls: HashSet<_> = tool_keys(dropped)
            .chain(tool_keys(simple_dropped))
            .filter(|call| !kept_calls.contains(call))
            .collect();
        if let Some(reading) = &mut self.reading_notices {
            reading.retain(|call| !dropped_calls.contains(call.as_str()));
        }
        for call in &dropped_calls {
            if self.notices.contains_key(*call) {
                self.noted.call(call);
            }
        }
        self.notices
            .retain(|call, _| !dropped_calls.contains(call.as_str()));
        self.notices_due
            .retain(|call| !dropped_calls.contains(call.as_str()));
        self.notices_read
            .retain(|call| !dropped_calls.contains(call.as_str()));

        self.abandon_paging();
        if at > simple_len {
            self.drop_first(full_at);
            self.turn_ends.retain(&self.messages);
            self.older = Some(Before::Ordinal(ordinal));
            self.unsaved = true;
        }
        let simple_kept = self.simple.messages.split_off(at.min(simple_len));
        self.simple = SimpleHistory {
            next: (!simple_kept.is_empty()).then_some(Before::Ordinal(ordinal)),
            messages: simple_kept,
            reads: self.simple.reads,
            seeded: self.simple.seeded && self.simple.reads > 0,
            ..SimpleHistory::default()
        };
        self.noted.rows_changed = true;
        self.content_changed();
        true
    }

    /// Trimming or replacing history invalidates both kinds of page read.
    /// An obsolete page may still be in flight, or queued while we look up
    /// wake records for its messages. Neither may restore the old rows,
    /// even if the new history uses the same cursor and watch.
    pub(super) fn abandon_paging(&mut self) {
        self.history_cut += 1;
        self.reading_older = false;
        self.older_error = None;
        let pending = self.wake_pending.len();
        self.abandon_simple_read();
        self.wake_pending
            .retain(|(update, _)| !matches!(update, Update::Older(_)));
        if self.wake_pending.len() != pending {
            self.wake_reading = None;
        }
    }

    /// While a new history waits for its wake records, the cursor on screen
    /// still belongs to the old one. Don't start a new read from it.
    pub(super) fn replacing_history(&self) -> bool {
        self.wake_pending.iter().any(|(update, _)| {
            matches!(
                update.message_update(),
                Update::Page(_) | Update::Replaced(..) | Update::Rewritten(_)
            )
        })
    }
}

pub(super) fn tool_keys(rows: &[Message]) -> impl Iterator<Item = &str> {
    rows.iter()
        .flat_map(|row| &row.parts)
        .filter_map(|part| match part {
            Part::Tool {
                call_key: Some(call),
                ..
            } => Some(call.as_str()),
            _ => None,
        })
}

#[cfg(test)]
pub(super) mod tests;
