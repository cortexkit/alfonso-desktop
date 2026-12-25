//! The plain feed: the live view of a chat whose runner doesn't order its
//! blocks, which Chat Views names with `mode: "plain"` beside its ring. Its
//! words, reasoning, calls and `say` messages arrive with no block
//! announcements and no places, and show as soon as they arrive.
//!
//! A reply on it is held as on the ordered feed, one [`Live`] of
//! [`Block`]s, so the chat draws it and hands it over to its stored copy
//! the same way. The places its blocks get here only keep them in the order
//! they arrived: content of the kind of the reply's last block continues
//! it, other content begins a block after it, and a call's or a `say`
//! message's content goes to the block of its own call wherever it stands.
//! Those places are this app's alone, so they are never matched to a stored
//! copy's: the copy replaces a plain reply whole ([`Live::plain`]).
//!
//! Content is matched to its reply by message id, and to a call or a `say`
//! message by its call id, so nothing crosses from one to another. A reply
//! already stored that no live reply holds shows nothing more from the
//! stream, so a late frame never draws it a second time; its stored calls
//! still take their progress.
//!
//! When frames are lost, at a `display_gap` or at a numbered
//! `windowExpired` within the stream, the words and reasoning shown so far
//! go, since a lost frame may have belonged to any of them, and what
//! arrives after shows as new passages, even of the same reply. A `say`
//! message shown so far stays as the correct start it is, and grows no
//! more. Calls stay with their progress: each frame of a call says all
//! there is to say of it, and a call Chat Views sends again after a gap
//! updates its own card. Places are never given twice in one reply, so
//! nothing remembered of a passage that went is taken for a new one.
//!
//! A `windowExpired` that opens the view stands for a baseline too large to
//! send: what the stream showed before is gone, and a reply was being
//! written then whose start the app never got. Nothing tells which reply
//! that is, so no unsaved content shows until the stream marks a reply
//! complete (`display_end`) or a baseline says where it stands; stored
//! calls still take their progress.
//!
//! [`Live`]: super::Live
//! [`Block`]: super::Block
//! [`Live::plain`]: super::Live::plain

use std::time::Instant;

use super::Transcript;
use super::display::{Announced, Baseline, BlockKind, Frame, LiveCall};
use super::live::Stored;

impl Transcript {
    /// Applies one frame of the plain feed at `now`, read under the stored
    /// id of each reply it names that was renamed.
    pub(super) fn plain_frame(&mut self, mut frame: Frame, now: Instant) {
        self.aliases.frame(&mut frame);
        match frame {
            Frame::Text {
                message_id,
                reasoning,
                chunk,
                rich_ui,
                reply_method,
                ..
            } => {
                let kind = if reasoning {
                    BlockKind::Reasoning
                } else {
                    BlockKind::Text
                };
                let again = self.plain_goes_on(&message_id, &kind, None, &chunk);
                let placed = || self.plain_place(&message_id, kind, None, None, now);
                let Some(order) = again.or_else(placed) else {
                    return;
                };
                let told = again.map(|order| (message_id.clone(), order));
                self.plain_content(Frame::Text {
                    message_id,
                    order: Some(order),
                    reasoning,
                    chunk,
                    rich_ui,
                    reply_method,
                });
                self.plain_told(told);
            }
            Frame::Say {
                message_id,
                call_id,
                call_key,
                chunk,
                rich_ui,
                reply_method,
                ..
            } => {
                let kind = BlockKind::Message;
                let again = self.plain_goes_on(&message_id, &kind, Some(&call_id), &chunk);
                let placed = || self.plain_place(&message_id, kind, Some(&call_id), None, now);
                let Some(order) = again.or_else(placed) else {
                    return;
                };
                let told = again.map(|order| (message_id.clone(), order));
                self.plain_content(Frame::Say {
                    message_id,
                    order: Some(order),
                    call_id,
                    call_key,
                    chunk,
                    rich_ui,
                    reply_method,
                });
                self.plain_told(told);
            }
            Frame::SayEnded {
                message_id,
                call_id,
                withdrawn,
                ..
            } => self.plain_say_ended(message_id.as_deref(), call_id, withdrawn),
            Frame::Tool(mut call) => {
                // A place the plain feed gives is none this app can trust.
                call.order = None;
                self.plain_call(*call, now);
            }
            Frame::Gap => self.plain_loss(),
            Frame::End => {
                self.plain_awaits_end = false;
                self.frame(Frame::End, now);
            }
            // The plain feed announces no blocks and renames no reply, and
            // reading it rejects a notice that does; either would mean
            // nothing beside the places given here.
            Frame::Block(_) | Frame::Rekey { .. } | Frame::Other => {}
        }
    }

    /// Frames of the plain feed were lost, at a gap or at a numbered
    /// `windowExpired` within the stream: each plain reply's words and
    /// reasoning go, its `say` messages stay and grow no more, and its calls
    /// stay with their progress. A reply left with nothing goes.
    pub(super) fn plain_loss(&mut self) {
        for live in self.live.iter_mut().chain(self.finished.iter_mut()) {
            if !live.plain {
                continue;
            }
            live.blocks
                .retain(|block| !matches!(block.kind, BlockKind::Text | BlockKind::Reasoning));
            for block in &mut live.blocks {
                if block.kind == BlockKind::Message {
                    block.frozen = true;
                }
            }
        }
        let gone =
            |live: &super::Live| live.plain && live.blocks.is_empty() && live.progress.is_empty();
        if self.live.as_ref().is_some_and(gone) {
            self.live = None;
        }
        self.finished.retain(|live| !gone(live));
    }

    /// A numbered `windowExpired` of the plain feed. Within the stream it
    /// lost a frame ([`Self::plain_loss`]); opening the view, it stands for
    /// a baseline too large to send, so everything shown before goes and no
    /// unsaved content shows until a reply is marked complete.
    pub(super) fn plain_expired(&mut self, opens: bool) {
        if !opens {
            self.plain_loss();
            return;
        }
        self.live = None;
        self.finished.clear();
        self.pending.clear();
        self.missing_start = false;
        self.plain_awaits_end = true;
    }

    /// A baseline of the plain feed at `now`: the reply being written is its
    /// words from their start, its `say` messages so far and its running
    /// calls. Those words count as written before the watch. A reply it
    /// names again keeps its stamp and whether it was marked complete.
    ///
    /// What the stream showed before and the baseline doesn't bring stays
    /// until its stored copy arrives, as a complete reply does
    /// ([`super::Live::unmatched`]): some runners' streams open without the
    /// words or the calls of the reply being written, which would otherwise
    /// vanish from the chat until its step is stored.
    pub(super) fn plain_baseline(&mut self, baseline: Baseline, now: Instant) {
        let before: Vec<_> = self
            .finished
            .drain(..)
            .chain(self.live.take())
            .filter(|live| live.plain)
            .collect();
        self.pending.clear();
        self.missing_start = false;
        self.plain_awaits_end = false;
        let Baseline {
            frame, says, calls, ..
        } = baseline;
        let ends = frame == Frame::End;
        let named = match &frame {
            Frame::Text { message_id, .. } => Some(message_id.clone()),
            _ => None,
        };
        let calls_run = self.calls_run();
        for was in &before {
            if named.as_ref() != Some(&was.message_id)
                && !was.landed(self.copy_of(&was.message_id), calls_run)
            {
                let mut kept = was.clone();
                for block in &mut kept.blocks {
                    // More words may have been written before the stream
                    // opened, and what follows them would not join these.
                    block.frozen = block.is_prose();
                }
                kept.written_at.get_or_insert(now);
                kept.written = true;
                kept.unconfirmed = true;
                kept.passed_at = None;
                self.finished.push(kept);
            }
        }
        if named.is_some() {
            self.plain_frame(frame, now);
        }
        for say in says {
            // A baseline has a `say` message from its start, so it takes the
            // place of what is kept of it.
            if let Frame::Say {
                message_id,
                call_id,
                ..
            } = &say
                && let Some(kept) = self
                    .finished
                    .iter_mut()
                    .find(|l| l.message_id == *message_id)
                && let Some(block) = kept.blocks.iter_mut().find(|block| {
                    block.kind == BlockKind::Message && block.call_id.as_ref() == Some(call_id)
                })
            {
                block.text.clear();
                block.frozen = false;
            }
            self.plain_frame(say, now);
        }
        for live in self.live.iter_mut().chain(self.finished.iter_mut()) {
            for block in &mut live.blocks {
                block.before_watch = block.text.len();
            }
        }
        // Only the reply whose words the baseline brings begins anew.
        if let Some(live) = self.live.as_mut()
            && let Some(was) = before.iter().find(|was| was.message_id == live.message_id)
        {
            live.written = was.written;
            live.written_at = was.written_at;
            if live.rich_ui.is_none() {
                live.rich_ui = was.rich_ui.clone();
            }
        }
        for call in calls {
            self.plain_frame(Frame::Tool(Box::new(call)), now);
        }
        for was in before {
            self.plain_calls_kept(was);
        }
        if ends {
            self.frame(Frame::End, now);
        }
    }

    /// Puts back the calls of `was` that the baseline left out of the same
    /// reply, after what it brought.
    fn plain_calls_kept(&mut self, was: super::Live) {
        let Some(live) = self
            .live
            .as_mut()
            .filter(|live| live.message_id == was.message_id)
        else {
            return;
        };
        for mut block in was.blocks {
            let held = live
                .blocks
                .iter()
                .any(|held| held.kind == block.kind && held.call_id == block.call_id);
            if block.kind == BlockKind::Tool && block.call_id.is_some() && !held {
                block.order = live.plain_next;
                live.plain_next += 1;
                live.blocks.push(block);
            }
        }
    }

    /// Whether the plain feed may show more of reply `message_id`: not
    /// while an oversized opening leaves the reply being written unknown,
    /// and only for a reply held live already or not yet stored.
    fn plain_shows(&self, message_id: &str) -> bool {
        if self.plain_awaits_end {
            return false;
        }
        let held = self
            .live
            .iter()
            .chain(&self.finished)
            .any(|live| live.message_id == message_id);
        held || self.place(message_id).is_none()
    }

    /// The stream goes on with words of reply `message_id`. One kept from
    /// before the stream opened ([`Self::plain_baseline`]) is then being
    /// written again.
    ///
    /// A stream opened in the middle of a reply may first tell all of it
    /// from its start. `chunk` then takes the place of the passage of `kind`
    /// it tells again, which this gives.
    fn plain_goes_on(
        &mut self,
        message_id: &str,
        kind: &BlockKind,
        call_id: Option<&str>,
        chunk: &str,
    ) -> Option<u64> {
        if !self.plain_shows(message_id) {
            return None;
        }
        let kept = |live: &super::Live| live.message_id == message_id && live.unconfirmed;
        if self.live.is_none()
            && let Some(at) = self.finished.iter().position(kept)
        {
            let mut live = self.finished.remove(at);
            live.written = false;
            live.written_at = None;
            self.live = Some(live);
        }
        let live = self.live_of(message_id).filter(|live| live.plain)?;
        let told = live.blocks.iter_mut().find_map(|block| {
            let own =
                block.kind == *kind && (call_id.is_none() || block.call_id.as_deref() == call_id);
            (own && block.told_again(chunk)).then_some(block.order)
        })?;
        live.unconfirmed = false;
        Some(told)
    }

    /// The words that told the passage at `told` again were written before
    /// this stream opened, so they show at once.
    fn plain_told(&mut self, told: Option<(String, u64)>) {
        if let Some((message_id, order)) = told
            && let Some(live) = self.live_of(&message_id)
            && let Some(block) = live.blocks.iter_mut().find(|block| block.order == order)
        {
            block.before_watch = block.text.len();
        }
    }

    /// The place in reply `message_id` that content of `kind` goes to,
    /// begun if need be: the block of its call for a call or a `say`
    /// message, the last block when it is of the same kind, and otherwise a
    /// new block after every place the reply has given, so a place a lost
    /// passage had is never given again. None when the reply may not show
    /// more, or is held as an ordered reply, or holds as many blocks as one
    /// keeps.
    fn plain_place(
        &mut self,
        message_id: &str,
        kind: BlockKind,
        call_id: Option<&str>,
        tool: Option<&str>,
        now: Instant,
    ) -> Option<u64> {
        if !self.plain_shows(message_id) {
            return None;
        }
        let live = self.begin(message_id, now);
        // A reply placed by the ordered feed keeps its places; one held
        // only for its stored calls' progress places nothing yet.
        if !live.plain && !live.blocks.is_empty() {
            return None;
        }
        live.plain = true;
        live.unconfirmed = false;
        let own = match (&kind, call_id) {
            (BlockKind::Tool | BlockKind::Message, Some(call_id)) => live
                .blocks
                .iter()
                .find(|b| b.kind == kind && b.call_id.as_deref() == Some(call_id)),
            _ => live
                .blocks
                .last()
                .filter(|last| last.kind == kind && !last.frozen),
        };
        if let Some(block) = own {
            return Some(block.order);
        }
        let order = live.plain_next;
        let placed = live.announce(&Announced {
            message_id: message_id.to_owned(),
            order,
            kind,
            call_id: call_id.map(str::to_owned),
            tool: tool.map(str::to_owned),
        });
        if !placed {
            return None;
        }
        live.plain_next = order.checked_add(1)?;
        Some(order)
    }

    /// Content of the plain feed at the place [`Self::plain_place`] gave it.
    fn plain_content(&mut self, frame: Frame) {
        let (Frame::Text { message_id, .. } | Frame::Say { message_id, .. }) = &frame else {
            return;
        };
        let message_id = message_id.clone();
        if let Some(live) = self.live_of(&message_id) {
            live.content(&frame);
        }
        self.told_anew(&message_id);
    }

    /// A runner that restarted writes its reply again under a new id. Once
    /// `message_id` tells the words of a reply kept from before the stream
    /// opened, that one goes, or the same words would stand twice.
    fn told_anew(&mut self, message_id: &str) {
        if !self.finished.iter().any(|live| live.unconfirmed) {
            return;
        }
        let Some(at) = self
            .live
            .as_ref()
            .filter(|live| live.message_id == message_id)
        else {
            return;
        };
        self.finished.retain(|kept| {
            let told = kept
                .blocks
                .iter()
                .find(|block| block.is_prose() && !block.text.is_empty())
                .is_some_and(|first| {
                    at.blocks
                        .iter()
                        .find(|block| block.kind == first.kind && !block.text.is_empty())
                        .is_some_and(|new| first.told_by(&new.text))
                });
            !(kept.unconfirmed && told)
        });
    }

    /// A `say` message stopped growing, or was withdrawn: it applies to the
    /// one plain reply showing the message of `call_id`, in `message_id`
    /// when the frame names it. With no message named and the call shown in
    /// two replies, it applies to neither.
    fn plain_say_ended(&mut self, message_id: Option<&str>, call_id: String, withdrawn: bool) {
        let mut shown = self
            .live
            .iter()
            .chain(&self.finished)
            .filter(|live| live.plain && message_id.is_none_or(|id| id == live.message_id))
            .filter_map(|live| {
                live.blocks
                    .iter()
                    .find(|b| {
                        b.kind == BlockKind::Message && b.call_id.as_deref() == Some(&call_id)
                    })
                    .map(|block| (live.message_id.clone(), block.order))
            });
        let (Some((message_id, order)), None) = (shown.next(), shown.next()) else {
            return;
        };
        if let Some(live) = self.live_of(&message_id) {
            live.content(&Frame::SayEnded {
                message_id: Some(message_id.clone()),
                order: Some(order),
                call_id,
                withdrawn,
            });
        }
    }

    /// A call's frame on the plain feed. A call the transcript doesn't hold
    /// gets its block in its reply, unless that reply may not show more;
    /// then the frame applies as on the ordered feed: to the block of its
    /// call, or as the progress of the stored call, or not at all when the
    /// stored call has ended.
    fn plain_call(&mut self, call: LiveCall, now: Instant) {
        if matches!(self.stored_call(&call), Stored::Not) {
            let (message_id, call_id, tool) = (
                call.message_id.clone(),
                call.call_id.clone(),
                call.tool.clone(),
            );
            self.plain_place(
                &message_id,
                BlockKind::Tool,
                Some(&call_id),
                Some(&tool),
                now,
            );
        }
        self.call(call, now);
    }
}
