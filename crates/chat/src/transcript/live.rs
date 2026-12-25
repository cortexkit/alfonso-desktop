//! The replies being written, as the ordered display stream places them.
//!
//! Each assistant message being written is one sequence of blocks, kept in
//! the order the runner gave them (`order`). A message begins at order 0
//! and its orders come one by one, a block apps don't draw announced at its
//! place like any other, so a block is placed only at 0, again at a place
//! already held, or right after one ([`Transcript::continues`]); one past
//! a missing place lost its predecessor, and nothing of its message from
//! there on is placed. A block's announcement fixes its place before
//! anything else of it arrives; its text, its call's progress and its end
//! only fill that place. Content is matched to its block by the message's
//! id and the block's order, and a call or a `say` message also by its
//! call's id, so nothing crosses from one message or call to another. A
//! reply streamed under a live id is read under its stored id once either
//! source names the pair ([`super::identity`]).
//!
//! Content that arrives before its block's announcement waits, a bounded
//! number of frames, until the block is announced; a gap or a baseline
//! drops it. A frame of a reply the runner doesn't order places nothing:
//! a call's frame only brings a stored call up to date. That holds for a
//! single such reply on the ordered feed, which waits for its stored copy;
//! a live view whose runner orders nothing is the plain feed
//! ([`super::plain`]), held in the same replies and blocks.

use std::time::Instant;

use super::display::{
    Announced, Baseline, BaselineBlock, BlockKind, Display, Frame, LiveCall, Mode, Phase,
};
use super::{Message, Part, ReplyMethod, RichUi, Transcript};

/// How many blocks one message keeps. A message past it is a stream this
/// app can't follow; later announcements of it are left out.
const BLOCKS_KEPT: usize = 1024;

/// How many frames wait for their block's announcement at most. The oldest
/// goes when another arrives.
const PENDING_KEPT: usize = 64;

/// How many replies [`Transcript::finished`] keeps at most. The transcript
/// watch delivers each within moments, so a few cover any burst of steps.
const FINISHED_KEPT: usize = 4;

/// One block of a reply being written, at its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub order: u64,
    pub kind: BlockKind,
    /// The call a tool or `say` block belongs to.
    pub call_id: Option<String>,
    /// A call's tool, once known.
    pub tool: Option<String>,
    /// The key a `say` block's stored part carries too, when the stream
    /// gives it.
    pub call_key: Option<String>,
    /// The words so far of a text, reasoning or `say` block. A text block's
    /// leading tag ([`untagged`]) is left out.
    pub text: String,
    /// The method on the latest write to this text or `say` block. A write
    /// without a method does not keep the previous step's method.
    pub reply_method: ReplyMethod,
    /// The start of a text block while it may still be a tag, held back
    /// until it is known to be one or not.
    head: String,
    /// Whether the start of a text block has been told apart from a tag.
    started: bool,
    /// How much of its text, in bytes, came in a baseline: words written
    /// before this watch saw them, which a pane that starts showing the
    /// reply shows at once.
    pub before_watch: usize,
    /// Words whose later frames were lost, of a `say` message or of a plain
    /// reply kept from before its stream opened: a correct start that won't
    /// grow.
    pub frozen: bool,
    /// A `say` message from which no message was sent: its place shows
    /// nothing.
    pub withdrawn: bool,
    /// The call's progress, from its frames.
    pub call: Option<LiveCall>,
}

impl Block {
    /// A block announced at its place, with nothing in it yet.
    pub fn announced(announced: &Announced) -> Self {
        Self::new(announced)
    }

    /// A text, reasoning or `say` block at `order` holding `text`, as a
    /// baseline gives it: how a sample or a test builds one.
    pub fn passage(order: u64, kind: BlockKind, text: &str) -> Self {
        let mut block = Self::new(&Announced {
            message_id: String::new(),
            order,
            kind,
            call_id: None,
            tool: None,
        });
        block.set_text(text);
        block
    }

    fn new(announced: &Announced) -> Self {
        Block {
            order: announced.order,
            kind: announced.kind.clone(),
            call_id: announced.call_id.clone(),
            tool: announced.tool.clone(),
            call_key: None,
            text: String::new(),
            reply_method: ReplyMethod::Unknown,
            head: String::new(),
            started: false,
            before_watch: 0,
            frozen: false,
            withdrawn: false,
            call: None,
        }
    }

    /// A text, reasoning or `say` block: words the chat shows.
    pub fn is_prose(&self) -> bool {
        matches!(
            self.kind,
            BlockKind::Text | BlockKind::Reasoning | BlockKind::Message
        )
    }

    /// Whether `call_id` is this block's call. A block not yet told its call
    /// takes the one named.
    fn takes_call(&self, call_id: &str) -> bool {
        self.call_id.as_deref().is_none_or(|own| own == call_id)
    }

    /// The block announced again at its place: what it is, its tool and its
    /// call change, never where it stands. Announced for another call, it
    /// starts over as that call's.
    fn announced_again(&mut self, announced: &Announced) {
        if announced
            .call_id
            .as_ref()
            .is_some_and(|call| self.call_id.as_ref().is_some_and(|own| own != call))
        {
            *self = Block::new(announced);
            return;
        }
        self.kind = announced.kind.clone();
        if announced.call_id.is_some() {
            self.call_id = announced.call_id.clone();
        }
        if announced.tool.is_some() {
            self.tool = announced.tool.clone();
        }
    }

    /// More of a text block's words. Its start is held back until it is
    /// known whether it is a tag.
    fn push_text(&mut self, chunk: &str) {
        if self.started {
            self.text.push_str(chunk);
            return;
        }
        self.head.push_str(chunk);
        if let Some(reply) = untagged(&self.head) {
            self.text.push_str(reply);
            self.head.clear();
            self.started = true;
        }
    }

    /// A text block's words from its start, as a baseline gives them, tag
    /// and all.
    fn set_text(&mut self, text: &str) {
        self.text.clear();
        self.head.clear();
        self.started = false;
        match self.kind {
            BlockKind::Text => self.push_text(text),
            _ => self.text.push_str(text),
        }
    }

    /// Whether `text` tells this block's words again from their start.
    /// Another passage may begin with a word this one begins with too, but a
    /// whole line of the same words is no coincidence.
    pub(super) fn told_by(&self, text: &str) -> bool {
        const LINE: usize = 40;
        !self.text.is_empty()
            && (text.starts_with(&self.text) || text.len() >= LINE && self.text.starts_with(text))
    }

    /// Whether `chunk` tells the words kept of this block again from their
    /// start, as a stream opened in the middle of a reply does before it goes
    /// on. The block is then emptied to take them, so its start doesn't
    /// stand twice.
    pub(super) fn told_again(&mut self, chunk: &str) -> bool {
        if !self.frozen || self.withdrawn || self.text.is_empty() {
            return false;
        }
        let mut again = self.clone();
        again.set_text(chunk);
        let told = self.told_by(&again.text);
        if told {
            self.set_text("");
            self.frozen = false;
        }
        told
    }

    /// A call's newer frame. A call that has ended never runs again: a
    /// running frame delayed or replayed after its end changes nothing.
    fn update_call(&mut self, call: LiveCall, now: Instant) {
        progress(&mut self.call, call, now);
        if self.tool.is_none() {
            self.tool = self.call.as_ref().map(|call| call.tool.clone());
        }
        if self.call_id.is_none() {
            self.call_id = self.call.as_ref().map(|call| call.call_id.clone());
        }
    }
}

/// `held` after the call's newer frame `call`, received at `now`. A call
/// that has ended never runs again.
fn progress(held: &mut Option<LiveCall>, mut call: LiveCall, now: Instant) {
    if let Some(previous) = held.as_ref() {
        if previous.ended() && call.phase == Phase::Running {
            return;
        }
        // A frame without a key says nothing about the key learned earlier.
        match (&previous.call_key, &call.call_key) {
            (Some(old), Some(new)) if old != new => return,
            (Some(old), None) => call.call_key = Some(old.clone()),
            _ => {}
        }
        // Nor does a frame without a view pin say anything of the pin.
        if call.schema_pin.is_none() {
            call.schema_pin = previous.schema_pin.clone();
        }
    }
    *held = Some(LiveCall {
        received: Some(now),
        ..call
    });
}

/// One assistant message being written, as the display stream has placed
/// it so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub message_id: String,
    /// Which time this reply was begun in this transcript. A gap or a
    /// baseline that places the same message again begins it anew, with a
    /// new number, so what was shown of the earlier one (how far it was
    /// revealed) is not taken for it.
    pub epoch: u64,
    pub rich_ui: Option<RichUi>,
    /// Its blocks, by ascending order. Holes stay empty.
    pub blocks: Vec<Block>,
    /// The progress of the message's stored calls that no block of it
    /// holds: a call of a reply the runner doesn't order, or one whose
    /// block was already handed over.
    pub progress: Vec<LiveCall>,
    /// The stream marked the message complete. It stays shown until the
    /// transcript holds every word of it, so the text never vanishes in
    /// between.
    pub written: bool,
    /// When it was marked complete, or moved aside for the next message.
    pub written_at: Option<Instant>,
    /// It came from the plain feed, whose runner gives its blocks no
    /// places: the places of its blocks only keep them in the order they
    /// arrived, so its stored copy replaces it whole, never place by place.
    pub plain: bool,
    /// The place the next block of a plain reply takes. It only grows, so a
    /// place whose passage went when frames were lost is never given to
    /// another, which would take what was shown of the old one.
    pub(super) plain_next: u64,
    /// It is what the chat showed before its stream opened again, and the
    /// stream has said nothing of it since. It stays until its stored copy
    /// arrives, unless another reply tells its words again
    /// ([`Transcript::told_anew`]).
    pub(super) unconfirmed: bool,
    /// When another reply began while this one was unconfirmed. Its stored
    /// copy is then due even while the turn goes on.
    pub(super) passed_at: Option<Instant>,
}

impl Live {
    /// A reply of `blocks`, in any order, as a sample or a test builds one.
    pub fn of_blocks(message_id: &str, mut blocks: Vec<Block>, written: bool) -> Self {
        blocks.sort_by_key(|block| block.order);
        blocks.dedup_by_key(|block| block.order);
        Live {
            message_id: message_id.to_string(),
            blocks,
            written,
            ..Live::default()
        }
    }

    /// The block at `order`.
    pub fn block(&self, order: u64) -> Option<&Block> {
        let at = self.blocks.binary_search_by_key(&order, |b| b.order).ok()?;
        Some(&self.blocks[at])
    }

    fn block_mut(&mut self, order: u64) -> Option<&mut Block> {
        let at = self.blocks.binary_search_by_key(&order, |b| b.order).ok()?;
        Some(&mut self.blocks[at])
    }

    /// Pi can announce a tool in order but report its progress without an
    /// order after storing the reply. The page may not have arrived yet.
    /// Only an unambiguous announcement can already place that call.
    fn announced_tool(&mut self, id: &str) -> Option<&mut Block> {
        let mut matches = self
            .blocks
            .iter_mut()
            .filter(|block| block.kind == BlockKind::Tool && block.call_id.as_deref() == Some(id));
        let found = matches.next()?;
        matches.next().is_none().then_some(found)
    }

    /// The block `announced` names: announced again at its place, or a new
    /// one there. Whether it is held.
    pub(super) fn announce(&mut self, announced: &Announced) -> bool {
        match self
            .blocks
            .binary_search_by_key(&announced.order, |b| b.order)
        {
            Ok(at) => self.blocks[at].announced_again(announced),
            Err(_) if self.blocks.len() >= BLOCKS_KEPT => {
                log_line!(
                    "display: {} announced more than {BLOCKS_KEPT} blocks; leaving the rest out",
                    self.message_id
                );
                return false;
            }
            Err(at) => self.blocks.insert(at, Block::new(announced)),
        }
        // A call whose progress was kept for its stored part before its
        // block was announced (as when frames are replayed) keeps it, so an
        // ended call never shows as running again.
        let block = self.block_mut(announced.order).expect("just announced");
        if block.kind == BlockKind::Tool
            && let Some(id) = block.call_id.clone()
            && let Some(at) = self.progress.iter().position(|call| call.call_id == id)
        {
            let kept = self.progress.remove(at);
            let block = self.block_mut(announced.order).expect("just announced");
            if block
                .call
                .as_ref()
                .is_none_or(|shown| !shown.ended() || kept.ended())
            {
                block.call = Some(kept);
            }
        }
        true
    }

    /// Every call the reply shows from the stream: its blocks' and the
    /// progress of its stored calls.
    pub fn calls(&self) -> impl Iterator<Item = &LiveCall> {
        self.blocks
            .iter()
            .filter_map(|block| block.call.as_ref())
            .chain(&self.progress)
    }

    /// Whether the reply says something with `say`.
    pub fn speaks_with_say(&self) -> bool {
        self.blocks
            .iter()
            .any(|block| block.kind == BlockKind::Message && !block.withdrawn)
    }

    /// Whether the stream has given anything of the reply.
    fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.progress.is_empty()
    }

    /// Applies content to the block it names. Whether there was such a
    /// block: content for a block not yet announced waits for it.
    pub(super) fn content(&mut self, frame: &Frame) -> bool {
        let rich = match frame {
            Frame::Text { rich_ui, .. } | Frame::Say { rich_ui, .. } => rich_ui.clone(),
            _ => None,
        };
        let Some((_, order)) = place(frame) else {
            return true;
        };
        let Some(block) = self.block_mut(order) else {
            return false;
        };
        let applied = match frame {
            Frame::Text {
                reasoning,
                chunk,
                reply_method,
                ..
            } => match (&block.kind, reasoning) {
                (BlockKind::Text, false) => {
                    block.push_text(chunk);
                    block.reply_method = *reply_method;
                    true
                }
                (BlockKind::Reasoning, true) => {
                    block.text.push_str(chunk);
                    true
                }
                _ => false,
            },
            Frame::Say {
                call_id,
                call_key,
                chunk,
                reply_method,
                ..
            } if block.kind == BlockKind::Message && block.takes_call(call_id) => {
                block.call_id = Some(call_id.clone());
                if call_key.is_some() {
                    block.call_key = call_key.clone();
                }
                // A frozen message's text is a correct start, and what
                // follows the lost frames would not join it.
                if !block.frozen && !block.withdrawn {
                    block.text.push_str(chunk);
                }
                block.reply_method = *reply_method;
                true
            }
            Frame::SayEnded {
                call_id, withdrawn, ..
            } if block.kind == BlockKind::Message
                && block.call_id.as_deref() == Some(call_id.as_str()) =>
            {
                if *withdrawn {
                    block.withdrawn = true;
                } else {
                    block.frozen = true;
                }
                true
            }
            // Content of another kind or call than the block's is not its
            // own, and changes nothing.
            _ => false,
        };
        if applied && rich.is_some() {
            self.rich_ui = rich;
        }
        true
    }
}

/// Which message and place a frame of content names: none for a frame that
/// names no order, or a `say` message's state frame that leaves out its
/// message, which then applies nowhere.
pub(super) fn place(frame: &Frame) -> Option<(&str, u64)> {
    match frame {
        Frame::Text {
            message_id,
            order: Some(order),
            ..
        }
        | Frame::Say {
            message_id,
            order: Some(order),
            ..
        }
        | Frame::SayEnded {
            message_id: Some(message_id),
            order: Some(order),
            ..
        } => Some((message_id, *order)),
        Frame::Tool(call) => Some((&call.message_id, call.order?)),
        Frame::Block(announced) => Some((&announced.message_id, announced.order)),
        _ => None,
    }
}

/// Where a call's stored part stands, for a frame of the call.
pub(super) enum Stored {
    /// The transcript holds no such call.
    Not,
    /// It holds the call, still running.
    Running,
    /// It holds the call, ended: the stream has nothing newer to say.
    Ended,
    /// There is a tool there, but it carries a different call key.
    Different,
}

impl Transcript {
    /// Applies a display notice. A baseline is authoritative: what the
    /// stream showed before it and the runner hasn't stored is replaced by
    /// its blocks. An oversized frame invalidates the same live state as a
    /// gap. The transcript still delivers the saved reply separately. Each
    /// notice is read in the mode of its live view, which the watch has
    /// checked is the one its ring opened with.
    pub(super) fn display(&mut self, display: Display) {
        let now = Instant::now();
        self.left_at = None;
        self.streaming = true;
        match display {
            Display::Baseline(baseline) if baseline.mode == Mode::Plain => {
                self.plain_baseline(*baseline, now);
            }
            Display::Baseline(mut baseline) => {
                self.aliases.baseline(&mut baseline);
                self.baseline(*baseline, now);
            }
            Display::Frames(batch) => {
                for one in batch.frames {
                    match batch.mode {
                        Mode::Plain => self.plain_frame(one.frame, now),
                        Mode::Ordered => self.frame(one.frame, now),
                    }
                }
            }
            Display::Expired(expiry) if expiry.mode == Mode::Plain => {
                self.plain_expired(expiry.opens);
            }
            Display::Expired(_) => self.frame(Frame::Gap, now),
        }
    }

    /// Applies one frame at `now`, read under the stored id of each reply
    /// it names that was renamed.
    pub(super) fn frame(&mut self, mut frame: Frame, now: Instant) {
        self.aliases.frame(&mut frame);
        match frame {
            // The replies the stream showed and the runner didn't store are
            // gone; announcements after this place them again from the
            // start.
            Frame::Gap => {
                self.live = None;
                self.finished.clear();
                self.pending.clear();
                self.missing_start = true;
            }
            Frame::End => {
                if let Some(live) = self.live.as_mut() {
                    live.written = true;
                    live.written_at.get_or_insert(now);
                }
            }
            Frame::Block(announced) => self.announce(&announced, now),
            Frame::Rekey {
                live_id,
                message_id,
            } => self.join(&live_id, &message_id),
            Frame::Tool(call) => self.call(*call, now),
            Frame::Text { .. } | Frame::Say { .. } | Frame::SayEnded { .. } => {
                let Some((message_id, _)) = place(&frame) else {
                    return;
                };
                let message_id = message_id.to_string();
                let placed = self
                    .live_of(&message_id)
                    .is_some_and(|live| live.content(&frame));
                if !placed {
                    self.hold(frame);
                }
            }
            Frame::Other => {}
        }
    }

    /// The reply being written or kept with id `message_id`.
    pub(super) fn live_of(&mut self, message_id: &str) -> Option<&mut Live> {
        self.live
            .iter_mut()
            .chain(self.finished.iter_mut())
            .find(|live| live.message_id == message_id)
    }

    /// The reply `message_id`, made the one being written if it is new:
    /// the reply written before it moves aside, marked complete.
    pub(super) fn begin(&mut self, message_id: &str, now: Instant) -> &mut Live {
        let held = self
            .live
            .iter()
            .chain(&self.finished)
            .any(|live| live.message_id == message_id);
        if !held {
            for kept in self.finished.iter_mut().filter(|live| live.unconfirmed) {
                kept.passed_at.get_or_insert(now);
            }
            if let Some(left) = self.live.take()
                && !left.is_empty()
            {
                self.finished.push(Live {
                    written: true,
                    written_at: left.written_at.or(Some(now)),
                    ..left
                });
                if self.finished.len() > FINISHED_KEPT {
                    self.finished.remove(0);
                }
            }
            self.epochs += 1;
            self.live = Some(Live {
                message_id: message_id.to_string(),
                epoch: self.epochs,
                ..Live::default()
            });
        }
        self.live_of(message_id).expect("held or just begun")
    }

    /// A block announced at its place, then whatever waited for it. An
    /// announcement that doesn't continue its message is left out.
    fn announce(&mut self, announced: &Announced, now: Instant) {
        if !self.continues(announced) {
            return;
        }
        if !self.begin(&announced.message_id, now).announce(announced) {
            return;
        }
        let place_named = (announced.message_id.as_str(), announced.order);
        let (waiting, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|frame| place(frame) == Some(place_named));
        self.pending = rest;
        for frame in waiting {
            self.frame(frame, now);
        }
    }

    /// Whether `announced` continues its message as the ordered feed
    /// promises, every place announced in turn from 0: at 0, at a place the
    /// message already holds (announced again, as when a call turns out to
    /// be a `say` message), or right after one. A place past one never
    /// announced is a block whose predecessor was lost, after a gap or
    /// otherwise, so it and every place after it are left out until the
    /// stored copy says where everything stands.
    fn continues(&self, announced: &Announced) -> bool {
        let Some(before) = announced.order.checked_sub(1) else {
            return true;
        };
        let held = self
            .live
            .iter()
            .chain(&self.finished)
            .find(|live| live.message_id == announced.message_id)
            .is_some_and(|live| {
                live.block(announced.order).is_some() || live.block(before).is_some()
            });
        if !held {
            log_line!(
                "display: {} announced place {} with no place {before}; left out until it is stored",
                announced.message_id,
                announced.order
            );
        }
        held
    }

    /// A frame of content or a call kept until its block is announced.
    fn hold(&mut self, frame: Frame) {
        // After a gap, only a message begun since, from its first place, may
        // have content wait for its blocks: never queue a fragment of a reply
        // the gap cut short to play into a later announcement. A stored call
        // still takes progress, which isn't held.
        let begun = place(&frame).is_some_and(|(id, _)| {
            self.live
                .iter()
                .chain(&self.finished)
                .any(|live| live.message_id == id && !live.blocks.is_empty())
        });
        if self.missing_start && !begun {
            return;
        }
        self.pending.push(frame);
        if self.pending.len() > PENDING_KEPT {
            self.pending.remove(0);
        }
    }

    /// A call's frame: its block's progress, or a stored call's.
    pub(super) fn call(&mut self, call: LiveCall, now: Instant) {
        let message_id = call.message_id.clone();
        if let Some(order) = call.order
            && let Some(block) = self
                .live_of(&message_id)
                .and_then(|live| live.block_mut(order))
        {
            // Only the block's own call takes the frame.
            if block.kind == BlockKind::Tool && block.takes_call(&call.call_id) {
                block.update_call(call, now);
            }
            return;
        }
        let stored = self.stored_call(&call);
        if call.order.is_none()
            && matches!(stored, Stored::Running | Stored::Not)
            && let Some(block) = self
                .live_of(&message_id)
                .and_then(|live| live.announced_tool(&call.call_id))
        {
            block.update_call(call, now);
            return;
        }
        match stored {
            Stored::Running => {
                let live = match self.live_of(&message_id) {
                    Some(live) => live,
                    None => {
                        self.epochs += 1;
                        self.finished.push(Live {
                            message_id: message_id.clone(),
                            epoch: self.epochs,
                            written: true,
                            written_at: Some(now),
                            ..Live::default()
                        });
                        if self.finished.len() > FINISHED_KEPT {
                            self.finished.remove(0);
                        }
                        self.finished.last_mut().unwrap()
                    }
                };
                match live
                    .progress
                    .iter_mut()
                    .position(|c| c.call_id == call.call_id)
                {
                    Some(at) => {
                        let mut held = Some(live.progress.remove(at));
                        progress(&mut held, call, now);
                        live.progress.extend(held);
                    }
                    None => live.progress.push(LiveCall {
                        received: Some(now),
                        ..call
                    }),
                }
            }
            // An ended stored call keeps what its copy says.
            Stored::Ended | Stored::Different => {}
            // A call of an ordered reply waits for its block; one of a
            // reply the runner doesn't order places nothing.
            Stored::Not if call.order.is_some() => self.hold(Frame::Tool(Box::new(call))),
            Stored::Not => {}
        }
    }

    /// Where the transcript holds `call`: the tool part of its message with
    /// its id, and at its place when both name one.
    pub(super) fn stored_call(&self, call: &LiveCall) -> Stored {
        let Some(message) = self.copy_of(&call.message_id).first() else {
            return Stored::Not;
        };
        let found = message.parts.iter().enumerate().find(|(at, part)| {
            matches!(part, Part::Tool { call_id: Some(id), .. } if **id == *call.call_id)
                && match (call.order, message.order_of(*at)) {
                    (Some(order), Some(stored)) => order == stored,
                    _ => true,
                }
        });
        match found {
            None => Stored::Not,
            Some((_, part)) if !call.stored_as(part) => Stored::Different,
            Some((_, part)) if tool_ended(part) => Stored::Ended,
            Some(_) => Stored::Running,
        }
    }

    /// A baseline at `now`: its blocks replace whatever the stream showed
    /// before, with their words so far, which count as written before the
    /// watch. A reply it names again keeps its stamp and whether it was
    /// marked complete, unless the plain feed showed it: what that feed
    /// showed is retired with its live view.
    fn baseline(&mut self, baseline: Baseline, now: Instant) {
        let before: Vec<Live> = self
            .finished
            .drain(..)
            .chain(self.live.take())
            .filter(|live| !live.plain)
            .collect();
        self.pending.clear();
        self.missing_start = false;
        self.plain_awaits_end = false;
        for entry in &baseline.blocks {
            self.baseline_block(entry, &before, now);
        }
        for call in baseline.calls {
            self.call(call, now);
        }
        if baseline.frame == Frame::End {
            self.frame(Frame::End, now);
        }
    }

    fn baseline_block(&mut self, entry: &BaselineBlock, before: &[Live], now: Instant) {
        let BaselineBlock {
            block: announced,
            text,
            frozen,
            call_key,
            rich_ui,
            reply_method,
            call,
        } = entry;
        let was = before
            .iter()
            .find(|live| live.message_id == announced.message_id);
        if !self.continues(announced) {
            return;
        }
        let live = self.begin(&announced.message_id, now);
        if live.blocks.is_empty()
            && let Some(was) = was
        {
            live.rich_ui = was.rich_ui.clone();
            live.written = was.written;
            live.written_at = was.written_at;
        }
        if rich_ui.is_some() {
            live.rich_ui = rich_ui.clone();
        }
        if !live.announce(announced) {
            return;
        }
        let block = live.block_mut(announced.order).expect("just announced");
        if let Some(text) = text {
            block.set_text(text);
        }
        if matches!(block.kind, BlockKind::Text | BlockKind::Message) {
            block.reply_method = *reply_method;
        }
        block.before_watch = block.text.len();
        block.frozen = *frozen;
        if call_key.is_some() {
            block.call_key = call_key.clone();
        }
        if let Some(call) = call {
            block.update_call(call.clone(), now);
        }
    }
}

/// Whether a stored tool part has ended: it has an end, a status, an error
/// state, or a reason it went unanswered.
pub(crate) fn tool_ended(part: &Part) -> bool {
    matches!(part, Part::Tool { finished_at_ms, status, is_error, unanswered, .. }
        if finished_at_ms.is_some() || status.is_some() || is_error.is_some() || unanswered.is_some())
}

impl Message {
    /// The `order` the part at `at` carries, when it carries one.
    pub fn order_of(&self, at: usize) -> Option<u64> {
        self.orders.get(at).copied().flatten()
    }
}

/// How the start of a reply's text reads against the tag a model writes at a
/// reply's start, such as "§12§ ": a number between two section signs and
/// the spaces after it. Magic Context numbers what a model sees that way,
/// and the model echoes the tag; the host strips it before storing the
/// reply, but a display stream can show it as written, so the live words
/// would start with it and differ from the stored copy.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Start {
    /// The text may still turn out to be a tag; it waits.
    Undecided,
    /// A tag and its spaces end at this byte; the reply starts there.
    Tag(usize),
    /// It isn't a tag.
    Text,
}

pub(super) fn start_of(text: &str) -> Start {
    let Some(rest) = text.strip_prefix('§') else {
        return if text.is_empty() {
            Start::Undecided
        } else {
            Start::Text
        };
    };
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let after = &rest[digits..];
    if after.is_empty() {
        return Start::Undecided;
    }
    let Some(after) = after.strip_prefix('§').filter(|_| digits > 0) else {
        return Start::Text;
    };
    let reply = after.trim_start();
    if reply.is_empty() {
        return Start::Undecided;
    }
    Start::Tag(text.len() - reply.len())
}

/// `text` from a reply's start without its tag ([`Start`]), or `None` while
/// it may still be one.
pub(super) fn untagged(text: &str) -> Option<&str> {
    match start_of(text) {
        Start::Undecided => None,
        Start::Tag(at) => Some(&text[at..]),
        Start::Text => Some(text),
    }
}
