//! Paces a reply's live text so it reads as it is written, a line at a time,
//! rather than a paragraph each time the display stream sends a batch. It
//! follows the same rule as the Alfonso phone app:
//!
//! - **Words:** received text joins a pool, and a clock reveals whole words
//!   from it, never half a word. A run with no break, such as a long path,
//!   reveals anyway once [`UNBROKEN`] characters of it wait.
//! - **Speed:** characters per second are the pool's backlog over the gap
//!   expected before the next batch (never under [`SPAN_FLOOR`]), and never
//!   below [`MIN_RATE`]. The expected gap starts at [`FIRST_GAP`] and follows
//!   each observed gap between batches of the same passage, by a 0.7/0.3
//!   average, each observation clamped to [`GAP_MIN`]..[`GAP_MAX`]. A
//!   backlog over [`BACKLOG`] characters, as when a reply is opened mid-way,
//!   reveals at least that backlog over [`BACKLOG_SPAN`].
//! - **The end:** once the stream says the message is complete, what is left
//!   drains within [`DRAIN`].
//! - **Passages:** each text and reasoning block of a reply is a passage of
//!   its own, revealed in the reply's order: the clock paces the first one
//!   not shown whole, and what comes after it waits. A passage's last word
//!   shows without a space after it once a later block has been announced;
//!   words that still arrive in it afterwards join it at its place. Thinking
//!   not yet revealed shows at once when a later passage of text starts. A
//!   `say` message shows whole, as it arrives.
//! - **Formatting:** for display only, bold, italic, strikethrough and inline
//!   code left open at the revealed point are closed ([`closed`]), and a
//!   Markdown link reveals whole, once its closing `)` has arrived.
//!
//! The pane holds a passage's stored copy back until every received word of
//! it is revealed, so the reply never jumps ahead of the reveal. What the
//! reveal has once let show stays shown ([`Reveal::released`]), and a place
//! the stored copy has taken keeps it: words the stream sends there later
//! are neither shown nor paced.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use crate::transcript::{Block, BlockKind, Live, Message};

/// The gap expected between batches before one has been seen, in seconds.
const FIRST_GAP: f32 = 0.3;
/// The bounds each observed gap between batches is clamped to, in seconds.
const GAP_MIN: f32 = 0.08;
const GAP_MAX: f32 = 1.0;
/// The shortest span a backlog is spread over, in seconds.
const SPAN_FLOOR: f32 = 0.12;
/// The slowest reveal, in characters per second.
const MIN_RATE: f32 = 30.0;
/// A backlog over this many characters reveals within [`BACKLOG_SPAN`].
const BACKLOG: usize = 400;
const BACKLOG_SPAN: f32 = 0.5;
/// How long what is left takes to show once the message is complete.
const DRAIN: f32 = 0.15;
/// A run with no break reveals anyway once this many of its characters wait.
pub const UNBROKEN: usize = 24;
/// A gap between clock steps longer than this means the reply was not on
/// screen, so everything received shows at once.
const AWAY: Duration = Duration::from_millis(500);
/// The longest wait [`Reveal::due_in`] gives, well inside [`AWAY`].
const STEP_MAX: Duration = Duration::from_millis(200);
/// Text after a `[` with no `]` for this long is not a link label.
const LINK_LABEL_MAX: usize = 200;

/// The reveal of one reply being written.
#[derive(Clone, Debug)]
pub struct Reveal {
    pub message_id: String,
    /// The reply's [`Live::epoch`]: a reply begun anew under the same id
    /// gets a reveal of its own.
    pub epoch: u64,
    /// How far each passage is revealed, by its block's order: a byte
    /// offset on a character boundary.
    shown: BTreeMap<u64, usize>,
    /// How much of each passage had arrived when last observed, in bytes.
    got: BTreeMap<u64, usize>,
    /// The passage being paced, by its block's order.
    current: Option<u64>,
    /// The gap expected before the next batch, in seconds.
    gap: f32,
    /// When the current passage last grew.
    last_arrival: Option<Instant>,
    last_step: Option<Instant>,
    /// Characters the clock has earned but not yet revealed.
    budget: f32,
    /// When the message was marked complete, and how many characters were
    /// waiting then.
    ended: Option<(Instant, usize)>,
    /// Nothing waiting can be revealed until more arrives, such as the
    /// first half of a word, so the clock has stopped.
    idle: bool,
    /// How much of each passage, in bytes, is known to be finished although
    /// the message isn't marked complete ([`Self::settle`]): its last word
    /// shows without waiting for a space.
    settled: BTreeMap<u64, usize>,
    /// Every place of the reply up to this one has shown, and stays shown
    /// whatever arrives later above it.
    released: Option<u64>,
    /// Whether thinking is shown. Thinking no pane shows is not paced and
    /// holds nothing back.
    shows_reasoning: bool,
    /// The place of the reply's last block when last observed: a later
    /// announcement lets the passage before it show its last word.
    last_block: Option<u64>,
    /// The places the stored copy has taken, showing its part there or,
    /// where it holds none, nothing. They stay taken: every word of the
    /// live block there counts as shown, so words the stream sends there
    /// later are neither shown nor paced.
    projected: BTreeSet<u64>,
}

/// The passages of `live` the clock paces, in order: its text and reasoning
/// blocks.
fn passages(live: &Live) -> impl Iterator<Item = &Block> {
    live.blocks.iter().filter(|block| {
        !block.withdrawn && matches!(block.kind, BlockKind::Text | BlockKind::Reasoning)
    })
}

/// `at`, or the nearest character boundary of `passage` below it.
fn upto(passage: &str, at: usize) -> usize {
    let at = at.min(passage.len());
    (0..=at)
        .rev()
        .find(|&i| passage.is_char_boundary(i))
        .unwrap_or(0)
}

impl Reveal {
    pub fn new(message_id: &str) -> Self {
        Self {
            message_id: message_id.to_string(),
            epoch: 0,
            shown: BTreeMap::new(),
            got: BTreeMap::new(),
            current: None,
            gap: FIRST_GAP,
            last_arrival: None,
            last_step: None,
            budget: 0.,
            ended: None,
            idle: false,
            settled: BTreeMap::new(),
            released: None,
            shows_reasoning: true,
            last_block: None,
            projected: BTreeSet::new(),
        }
    }

    /// The reveal of a reply whose words were written before the pane
    /// started showing it: all of them (`all`), or those each block held
    /// when the watch first saw it ([`Block::before_watch`]). Those show at
    /// once, as the stored messages do, and only words that arrive later
    /// are paced. Without it, opening a chat replayed its last reply word
    /// by word, even when the Alfonso had finished it long before.
    ///
    /// The parts its `stored` copy already holds have shown as stored
    /// messages do, and keep their places: the live words there are never
    /// typed. A copy can arrive, and show, before the reply's frames.
    pub fn caught_up(live: &Live, all: bool, stored: Option<&Message>) -> Self {
        let mut reveal = Self::new(&live.message_id);
        reveal.epoch = live.epoch;
        if let Some(stored) = stored.filter(|copy| copy.message_id == live.message_id) {
            reveal
                .projected
                .extend((0..stored.parts.len()).filter_map(|at| stored.order_of(at)));
        }
        for block in passages(live) {
            let already = if all {
                block.text.len()
            } else {
                block.before_watch
            };
            let at = upto(&block.text, already);
            reveal.shown.insert(block.order, at);
            reveal.got.insert(block.order, at);
        }
        reveal.keep_projected(live);
        reveal.last_block = live.blocks.last().map(|block| block.order);
        reveal
    }

    /// Whether this is the reveal of `live`: the same message, begun the
    /// same time.
    pub fn of(&self, live: &Live) -> bool {
        self.message_id == live.message_id && self.epoch == live.epoch
    }

    /// Every word of each passage at a place the stored copy has taken
    /// counts as revealed, however many arrive there, so none of them is
    /// paced and none holds back the passages after it.
    fn keep_projected(&mut self, live: &Live) {
        for block in passages(live) {
            if self.projected.contains(&block.order) {
                self.shown.insert(block.order, block.text.len());
            }
        }
    }

    /// Whether the stored copy has taken the place at `order`
    /// ([`Self::release`]), so it keeps it whatever the stream sends there.
    pub fn taken(&self, order: u64) -> bool {
        self.projected.contains(&order)
    }

    /// How far `block`'s words show: a passage as far as the clock has
    /// revealed it, a `say` message whole, anything else not at all.
    pub fn shown(&self, block: &Block) -> usize {
        match block.kind {
            BlockKind::Text | BlockKind::Reasoning if block.withdrawn => 0,
            BlockKind::Text | BlockKind::Reasoning => upto(
                &block.text,
                self.shown.get(&block.order).copied().unwrap_or(0),
            ),
            BlockKind::Message => block.text.len(),
            _ => 0,
        }
    }

    /// The last place that has shown and stays shown.
    pub fn released(&self) -> Option<u64> {
        self.released
    }

    /// Whether thinking is shown, so an empty reasoning block can still
    /// show something and holds back what follows it.
    pub fn showing_reasoning(&self) -> bool {
        self.shows_reasoning
    }

    /// The passage the clock paces in `live`: the first one not yet shown
    /// whole.
    fn current_of<'a>(&self, live: &'a Live) -> Option<&'a Block> {
        passages(live).find(|block| self.shown(block) < block.text.len())
    }

    /// Whether `block`'s last word shows without a space after it: the
    /// message is complete, its stored copy shows the passage finished, or
    /// a later block of the reply has been announced.
    fn ends(&self, live: &Live, block: &Block) -> bool {
        self.ended.is_some()
            || self
                .settled
                .get(&block.order)
                .is_some_and(|&settled| settled >= block.text.len())
            || live
                .blocks
                .last()
                .is_some_and(|last| last.order > block.order)
    }

    /// Takes in what has arrived of the reply at `now`: each passage so
    /// far, whether the stream marked it complete, and its `stored` copy.
    pub fn observe(&mut self, live: &Live, stored: Option<&Message>, now: Instant) {
        if stored.is_some_and(|copy| copy.message_id == live.message_id) {
            self.keep_projected(live);
        }
        // Thinking not yet revealed shows at once when a later passage of
        // text starts, as it did when a reply's text started.
        let text_from = passages(live)
            .filter(|block| block.kind == BlockKind::Text && !block.text.is_empty())
            .map(|block| block.order)
            .max();
        for block in passages(live) {
            if block.kind == BlockKind::Reasoning
                && text_from.is_some_and(|text| text > block.order)
            {
                self.shown.insert(block.order, block.text.len());
            }
        }
        let current = self.current_of(live).map(|block| block.order);
        if current != self.current && current.is_some() {
            // Another passage starts its own pool.
            self.current = current;
            self.last_arrival = None;
            self.budget = 0.;
        }
        let mut grew = false;
        for block in passages(live) {
            let got = self.got.entry(block.order).or_insert(0);
            if block.text.len() > *got {
                *got = block.text.len();
                grew = true;
                if Some(block.order) == self.current {
                    self.arrived(now);
                }
            }
        }
        let last_block = live.blocks.last().map(|block| block.order);
        let announced = last_block != self.last_block;
        self.last_block = last_block;
        if self.idle && (grew || announced || live.written) {
            // The clock starts again from now, not from when it stopped.
            self.idle = false;
            self.last_step = Some(now);
            self.budget = 0.;
        }
        if !live.written {
            // A reply kept while its stream opened again counts as complete
            // until the stream goes on with it.
            self.ended = None;
        } else if self.ended.is_none() {
            let waiting = self.waiting(live);
            self.ended = Some((now, waiting));
        }
    }

    /// Takes in that `stored`, the reply's copy, finishes every passage of
    /// the reply although the stream hasn't marked it complete: a host
    /// stores a reply only once its words are final, whatever words the
    /// copy holds at a passage's place, and whether it holds anything there
    /// at all. A finished passage's last word then shows at the usual pace
    /// without waiting for a space, so the copy can take its place. Words
    /// that arrive after it are paced as before.
    pub fn settle(&mut self, live: &Live, stored: &Message, now: Instant) {
        if stored.message_id != live.message_id {
            return;
        }
        let mut changed = false;
        for block in passages(live) {
            if !block.text.is_empty() && self.settled.get(&block.order) != Some(&block.text.len()) {
                self.settled.insert(block.order, block.text.len());
                changed = true;
            }
        }
        if changed && self.idle {
            // The clock starts again from now, not from when it stopped.
            self.idle = false;
            self.last_step = Some(now);
            self.budget = 0.;
        }
    }

    /// Shows thinking whole, for a chat no pane of which shows it
    /// (`shows` false): pacing words no one sees would only call for
    /// frames, and an empty reasoning block then holds nothing back.
    /// Reasoning that arrives later is skipped the same way at the next
    /// step, and the text is paced as usual.
    pub fn show_reasoning(&mut self, shows: bool, live: &Live) {
        self.shows_reasoning = shows;
        if shows {
            return;
        }
        for block in passages(live) {
            if block.kind == BlockKind::Reasoning && self.shown(block) < block.text.len() {
                self.shown.insert(block.order, block.text.len());
                if self.current == Some(block.order) {
                    self.budget = 0.;
                }
            }
        }
    }

    /// Records what of the reply now shows, with its `stored` copy, so it
    /// stays shown, and which places the copy has taken, so it keeps them
    /// ([`Live::pieces`]).
    pub fn release(&mut self, live: &Live, stored: Option<&Message>, calls_run: bool) {
        let pieces = live.pieces(stored, Some(self), calls_run);
        if pieces.reached > self.released {
            self.released = pieces.reached;
        }
        self.projected.extend(pieces.taken);
    }

    /// Every word received of `live` shown, as when a later message is
    /// already stored after it: the reply is over, and no word of it is
    /// typed again. Whether that showed more.
    pub fn show_whole(&mut self, live: &Live) -> bool {
        self.show_all(live)
    }

    /// One more batch of the current passage arrived at `now`.
    fn arrived(&mut self, now: Instant) {
        if let Some(previous) = self.last_arrival {
            let observed = now
                .duration_since(previous)
                .as_secs_f32()
                .clamp(GAP_MIN, GAP_MAX);
            self.gap = 0.7 * self.gap + 0.3 * observed;
        }
        self.last_arrival = Some(now);
    }

    /// The characters received but not yet revealed.
    fn waiting(&self, live: &Live) -> usize {
        passages(live)
            .map(|block| {
                block
                    .text
                    .get(self.shown(block)..)
                    .map_or(0, |rest| rest.chars().count())
            })
            .sum()
    }

    /// Whether any received word is still to be revealed.
    pub fn pending(&self, live: &Live) -> bool {
        self.waiting(live) > 0
    }

    /// Whether the clock is running: something received can still be
    /// revealed without waiting for more.
    pub fn running(&self, live: &Live) -> bool {
        !self.idle && self.pending(live)
    }

    /// How long after the last step the next word can show, while the clock
    /// runs: the characters it still has to earn up to the end of the next
    /// whole word, at the current speed. The pane draws again then, rather
    /// than at every refresh of the screen: a step between two words shows
    /// nothing new, and each frame redraws the whole window. None when
    /// nothing can show until more arrives. The wait never passes
    /// [`STEP_MAX`], so the clock is never stopped for longer than [`AWAY`]
    /// and taken for a reply that left the screen.
    pub fn due_in(&self, live: &Live) -> Option<Duration> {
        if !self.running(live) {
            return None;
        }
        let block = self.current_of(live)?;
        let (passage, at) = (&block.text, self.shown(block));
        let waiting = passage.get(at..).map_or(0, |rest| rest.chars().count());
        let ended = self.ends(live, block);
        let need = (1..=waiting).find(|&n| reveal_to(passage, at, n, ended) > at)?;
        let short = (need as f32 - self.budget).max(0.);
        let wait = Duration::from_secs_f32(short / self.rate(waiting));
        Some(wait.min(STEP_MAX))
    }

    /// Characters a second, with `waiting` of the current passage to show.
    fn rate(&self, waiting: usize) -> f32 {
        let mut rate = (waiting as f32 / self.gap.max(SPAN_FLOOR)).max(MIN_RATE);
        if waiting > BACKLOG {
            rate = rate.max(waiting as f32 / BACKLOG_SPAN);
        }
        if let Some((_, then)) = self.ended {
            rate = rate.max(then as f32 / DRAIN);
        }
        rate
    }

    /// Every passage of `live` shown whole. Whether that showed more.
    fn show_all(&mut self, live: &Live) -> bool {
        let mut moved = false;
        for block in passages(live) {
            if self.shown(block) < block.text.len() {
                self.shown.insert(block.order, block.text.len());
                moved = true;
            }
        }
        moved
    }

    /// Moves the reveal on to `now`, and says whether it moved.
    pub fn step(&mut self, live: &Live, now: Instant) -> bool {
        let since = self.last_step.map(|at| now.saturating_duration_since(at));
        self.last_step = Some(now);
        // Off screen for a while: show everything received at once.
        if since.is_some_and(|since| since > AWAY) {
            self.budget = 0.;
            return self.show_all(live);
        }
        let ended_long_ago = self
            .ended
            .is_some_and(|(at, _)| now.saturating_duration_since(at).as_secs_f32() >= DRAIN);
        if ended_long_ago {
            return self.show_all(live);
        }
        let Some(block) = self.current_of(live) else {
            // Nothing can show until more arrives.
            self.budget = 0.;
            self.idle = true;
            return false;
        };
        self.current = Some(block.order);
        let (passage, at) = (&block.text, self.shown(block));
        let waiting = passage.get(at..).map_or(0, |rest| rest.chars().count());
        let ended = self.ends(live, block);
        if waiting == 0 || reveal_to(passage, at, waiting, ended) == at {
            // Nothing can show until more arrives.
            self.budget = 0.;
            self.idle = true;
            return false;
        }
        let rate = self.rate(waiting);
        let dt = since.map_or(0., |since| since.as_secs_f32());
        self.budget = (self.budget + rate * dt).min(waiting as f32);
        let to = reveal_to(passage, at, self.budget as usize, ended);
        if to > at {
            self.budget -= passage[at..to].chars().count() as f32;
            self.budget = self.budget.max(0.);
            self.shown.insert(block.order, to);
            return true;
        }
        false
    }
}

/// Where a reveal of `passage` from byte `at`, allowed `budget` more
/// characters, should end: after the last whole word within the budget. With
/// no break in reach, a run already [`UNBROKEN`] characters long reveals up
/// to the budget. The last word of what has arrived counts as whole only
/// once the message is complete (`ended`). A link reveals whole once its
/// closing `)` has arrived, and not before.
fn reveal_to(passage: &str, at: usize, budget: usize, ended: bool) -> usize {
    if budget == 0 {
        return at;
    }
    let rest = &passage[at..];
    // The byte offset `budget` characters on.
    let reach = rest
        .char_indices()
        .nth(budget)
        .map_or(passage.len(), |(i, _)| at + i);
    let within = &passage[at..reach];
    let mut to = match within.rfind(char::is_whitespace) {
        Some(i) => {
            let space = within[i..].chars().next().map_or(1, char::len_utf8);
            at + i + space
        }
        None => at,
    };
    if reach == passage.len() && ended {
        // The message is complete, so its last word is whole.
        to = reach;
    } else if to == at {
        // No break in reach: a long enough run reveals anyway.
        let run = rest
            .find(char::is_whitespace)
            .map_or(rest.chars().count(), |i| rest[..i].chars().count());
        if run >= UNBROKEN {
            to = reach;
        }
    }
    link_bound(passage, at, to, ended)
}

/// `to`, unless it falls inside a Markdown link: then the end of the link
/// once its closing `)` has arrived, or where the link starts until it has.
/// In a passage that has `ended`, a bracket or parenthesis left open will
/// never close, so it is plain text and holds nothing back.
fn link_bound(passage: &str, at: usize, to: usize, ended: bool) -> usize {
    let Some(open) = passage[..to].rfind('[') else {
        return to;
    };
    let after = &passage[open..];
    let Some(close) = after.find(']') else {
        // A label still arriving holds the reveal at the `[`, unless it is
        // too long to be one, or the passage has ended without closing it.
        let label = passage[open..].chars().count();
        return if label > LINK_LABEL_MAX || ended {
            to
        } else {
            open.max(at)
        };
    };
    let label_end = open + close;
    if to <= label_end {
        return open.max(at);
    }
    if !passage[label_end + 1..].starts_with('(') {
        // A bracket that is not a link.
        return to;
    }
    match passage[label_end..].find(')') {
        Some(end) if to <= label_end + end => label_end + end + 1,
        Some(_) => to,
        None if ended => to,
        None => open.max(at),
    }
}

/// `prefix` with bold, italic, strikethrough and inline code left open at its
/// end closed, so a half-revealed span renders as styled text rather than as
/// its markers. Inside an open code fence nothing is closed: a fence renders
/// as code however it ends.
pub fn closed(prefix: &str) -> String {
    let fences = prefix
        .lines()
        .filter(|line| line.trim_start().starts_with("```"))
        .count();
    if fences % 2 == 1 {
        return prefix.to_string();
    }
    let mut open: Vec<&'static str> = Vec::new();
    let mut in_code = false;
    let mut in_fence = false;
    let mut line_start = true;
    let chars: Vec<char> = prefix.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if line_start && chars[i..].iter().take(3).collect::<String>() == "```" {
            in_fence = !in_fence;
        }
        if c == '\n' {
            line_start = true;
            i += 1;
            continue;
        }
        if in_fence {
            line_start = false;
            i += 1;
            continue;
        }
        let next = chars.get(i + 1).copied();
        let prev = i.checked_sub(1).map(|p| chars[p]);
        if c == '`' {
            in_code = !in_code;
        } else if !in_code {
            let mut toggle = |marker: &'static str| match open.iter().rposition(|m| *m == marker) {
                Some(p) => {
                    open.remove(p);
                }
                None => open.push(marker),
            };
            if c == '*' && next == Some('*') {
                toggle("**");
                i += 1;
            } else if c == '~' && next == Some('~') {
                toggle("~~");
                i += 1;
            } else if c == '*' {
                // A list bullet, or a star with space on both sides, is
                // not italic.
                let bullet = line_start && next.is_some_and(char::is_whitespace);
                let spaced =
                    prev.is_none_or(char::is_whitespace) && next.is_none_or(char::is_whitespace);
                if !bullet && !spaced {
                    toggle("*");
                }
            }
        }
        if !c.is_whitespace() {
            line_start = false;
        }
        i += 1;
    }
    // The reveal stops just after a word separator. Markdown cannot close
    // emphasis against whitespace, so leave that separator outside the
    // temporary marks. Inside a code span it belongs to the code instead.
    let words = if in_code || open.is_empty() {
        prefix
    } else {
        prefix.trim_end()
    };
    let mut shown = words.to_string();
    if in_code {
        shown.push('`');
    }
    for marker in open.iter().rev() {
        shown.push_str(marker);
    }
    shown.push_str(&prefix[words.len()..]);
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::transcript::{Block, BlockKind, Live, Message, page};

    /// A reply of a reasoning passage (order 0) and a text passage (order
    /// 1), each there only once it has words, as the stream announces a
    /// block when it starts.
    fn reply(reasoning: &str, text: &str, written: bool) -> Live {
        let blocks = [
            (0, BlockKind::Reasoning, reasoning),
            (1, BlockKind::Text, text),
        ]
        .into_iter()
        .filter(|(_, _, words)| !words.is_empty())
        .map(|(order, kind, words)| Block::passage(order, kind, words))
        .collect();
        Live::of_blocks("m", blocks, written)
    }

    /// What of `reasoning` and `text` shows, formatting left open closed.
    fn shown(reveal: &Reveal, reasoning: &str, text: &str) -> (String, String) {
        let live = reply(reasoning, text, false);
        let words = |order: u64| {
            live.block(order).map_or(String::new(), |block| {
                closed(&block.text[..reveal.shown(block)])
            })
        };
        (words(0), words(1))
    }

    /// A stored copy holding `text` at its place, and a call after it.
    fn stored_text(text: &str) -> Message {
        let body = serde_json::json!({"result": {"messages": [{
            "messageId": "m", "ordinal": 1, "role": "assistant",
            "parts": [
                {"type": "text", "text": text, "order": 1},
                {"type": "tool", "tool": "read", "callId": "c", "order": 2}
            ]
        }]}});
        page(body.to_string().as_bytes())
            .unwrap()
            .messages
            .remove(0)
    }

    fn at(start: Instant, seconds: f32) -> Instant {
        start + Duration::from_secs_f32(seconds)
    }

    /// Runs the clock from `from` to `to` seconds in 16 ms steps.
    fn run(reveal: &mut Reveal, text: &str, start: Instant, from: f32, to: f32) {
        let mut t = from;
        while t <= to {
            reveal.step(&reply("", text, false), at(start, t));
            t += 0.016;
        }
    }

    /// The clock says when the next word is due, and a step then shows it:
    /// the pane draws once per word, not at every refresh in between.
    #[test]
    fn the_clock_says_when_the_next_word_is_due() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let text = "Seven words arrive here in one batch ";
        reveal.observe(&reply("", text, false), None, start);
        reveal.step(&reply("", text, false), start);
        let due = reveal
            .due_in(&reply("", text, false))
            .expect("words wait to show");
        // 37 characters over the first gap of 0.3 s: "Seven " takes 6 of
        // them, so about 49 ms.
        assert!(
            due > Duration::from_millis(30) && due < Duration::from_millis(70),
            "{due:?}"
        );
        // A step just before it shows nothing; one at it shows the word.
        let mut early = reveal.clone();
        assert!(!early.step(&reply("", text, false), start + due / 2));
        assert!(reveal.step(
            &reply("", text, false),
            start + due + Duration::from_millis(1)
        ));
        assert_eq!(shown(&reveal, "", text).1, "Seven ");
        // The half word at the end can't show until more arrives.
        let mut held = Reveal::new("m");
        held.observe(&reply("", "Wai", false), None, start);
        held.step(&reply("", "Wai", false), start);
        assert_eq!(held.due_in(&reply("", "Wai", false)), None);
    }

    /// Hidden reasoning isn't paced: the clock doesn't run for it, and the
    /// text that follows is paced as usual.
    #[test]
    fn skipped_reasoning_runs_no_clock() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let reasoning = "Thinking about the next step here ";
        reveal.observe(&reply(reasoning, "", false), None, start);
        reveal.show_reasoning(false, &reply(reasoning, "", false));
        reveal.step(&reply(reasoning, "", false), start);
        assert!(!reveal.running(&reply(reasoning, "", false)));
        assert_eq!(reveal.due_in(&reply(reasoning, "", false)), None);
        let text = "The answer comes now ";
        let later = at(start, 0.3);
        reveal.observe(&reply(reasoning, text, false), None, later);
        reveal.show_reasoning(false, &reply(reasoning, "", false));
        reveal.step(&reply(reasoning, text, false), later);
        assert!(
            reveal.running(&reply(reasoning, text, false)),
            "the text isn't paced"
        );
        assert!(reveal.due_in(&reply(reasoning, text, false)).is_some());
    }

    #[test]
    fn a_batch_reveals_whole_words_over_the_expected_gap() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let text = "The quick brown fox jumps over the lazy dog again and again ";
        reveal.observe(&reply("", text, false), None, start);
        reveal.step(&reply("", text, false), start);
        run(&mut reveal, text, start, 0.016, 0.1);
        let (_, part) = shown(&reveal, "", text);
        assert!(!part.is_empty() && part.len() < text.len(), "{part:?}");
        // Never half a word: what shows ends on a break.
        assert!(part.ends_with(' '), "{part:?}");
        // The speed follows what is left over the expected gap, so the
        // reveal stays about one gap behind: most has shown by then, and the
        // slowest speed finishes the rest.
        run(&mut reveal, text, start, 0.116, 0.3);
        let (_, part) = shown(&reveal, "", text);
        assert!(part.len() > text.len() / 2, "{part:?}");
        run(&mut reveal, text, start, 0.316, 2.0);
        assert_eq!(shown(&reveal, "", text).1, text);
    }

    /// The text before a tool call ends with no space after it, and the
    /// stream marks the reply complete only after the call. Once the stored
    /// copy shows the text finished, its last word shows; text that arrives
    /// after it waits for a break again.
    #[test]
    fn a_finished_passage_shows_its_last_word_and_later_words_still_wait() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let text = "I'll check it before showing you.";
        reveal.observe(&reply("", text, false), None, start);
        reveal.step(&reply("", text, false), start);
        run(&mut reveal, text, start, 0.016, 1.0);
        assert_eq!(shown(&reveal, "", text).1, "I'll check it before showing ");
        reveal.settle(&reply("", text, false), &stored_text(text), at(start, 1.0));
        assert!(
            reveal.running(&reply("", text, false)),
            "the clock stayed stopped"
        );
        run(&mut reveal, text, start, 1.016, 1.5);
        assert_eq!(shown(&reveal, "", text).1, text);
        // The model writes again after the call.
        let more = "I'll check it before showing you. Here is wh";
        reveal.observe(&reply("", more, false), None, at(start, 1.6));
        run(&mut reveal, more, start, 1.616, 3.0);
        assert_eq!(
            shown(&reveal, "", more).1,
            "I'll check it before showing you. Here is ",
            "half a word showed after the finished passage"
        );
    }

    #[test]
    fn the_last_word_waits_until_it_is_complete_or_the_message_ends() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let text = "Hello wor";
        reveal.observe(&reply("", text, false), None, start);
        reveal.step(&reply("", text, false), start);
        run(&mut reveal, text, start, 0.016, 1.0);
        assert_eq!(shown(&reveal, "", text).1, "Hello ", "half a word showed");
        reveal.observe(&reply("", text, true), None, at(start, 1.0));
        run(&mut reveal, text, start, 1.016, 1.3);
        assert_eq!(shown(&reveal, "", text).1, text);
    }

    #[test]
    fn a_stall_stops_the_clock_and_the_next_batch_does_not_flush() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let text = "Hello wor";
        reveal.observe(&reply("", text, false), None, start);
        reveal.step(&reply("", text, false), start);
        run(&mut reveal, text, start, 0.016, 0.3);
        assert!(
            !reveal.running(&reply("", text, false)),
            "the clock runs with nothing it can show"
        );
        // Two seconds later the rest of the word and a lot more arrive.
        let more = "Hello world, and then a good many more words after that one ";
        reveal.observe(&reply("", more, false), None, at(start, 2.3));
        assert!(reveal.running(&reply("", more, false)));
        reveal.step(&reply("", more, false), at(start, 2.316));
        let (_, part) = shown(&reveal, "", more);
        assert!(
            part.len() < more.len(),
            "a stall flushed the next batch: {part:?}"
        );
    }

    #[test]
    fn a_long_run_with_no_break_reveals_anyway() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let text = "/a/very/long/path/with/no/break/at/all/in/it";
        reveal.observe(&reply("", text, false), None, start);
        reveal.step(&reply("", text, false), start);
        run(&mut reveal, text, start, 0.016, 0.2);
        assert!(
            !shown(&reveal, "", text).1.is_empty(),
            "an unbroken run never showed"
        );
    }

    #[test]
    fn the_expected_gap_follows_the_batches() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        reveal.observe(&reply("", "a ", false), None, start);
        reveal.observe(&reply("", "a b ", false), None, at(start, 1.0));
        // 0.7 × 0.3 + 0.3 × 1.0
        assert!((reveal.gap - 0.51).abs() < 1e-4, "{}", reveal.gap);
        // A gap is clamped before it counts.
        reveal.observe(&reply("", "a b c ", false), None, at(start, 1.01));
        assert!(
            (reveal.gap - (0.7 * 0.51 + 0.3 * GAP_MIN)).abs() < 1e-4,
            "{}",
            reveal.gap
        );
    }

    #[test]
    fn a_large_backlog_catches_up_within_half_a_second() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let text = "word ".repeat(200);
        // A slow stream: the expected gap is as long as it gets, so without
        // the catch-up speed about 600 characters would still wait.
        reveal.gap = GAP_MAX;
        reveal.observe(&reply("", &text, false), None, start);
        reveal.step(&reply("", &text, false), start);
        run(&mut reveal, &text, start, 0.016, 0.5);
        let (_, part) = shown(&reveal, "", &text);
        assert!(
            text.len() - part.len() < BACKLOG,
            "{} wait",
            text.len() - part.len()
        );
    }

    #[test]
    fn a_completed_message_drains_within_the_drain_time() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let text = "One two three four five six seven eight nine ten.";
        reveal.gap = GAP_MAX;
        reveal.observe(&reply("", text, true), None, start);
        reveal.step(&reply("", text, false), start);
        run(&mut reveal, text, start, 0.016, DRAIN + 0.02);
        assert_eq!(shown(&reveal, "", text).1, text);
        assert!(!reveal.pending(&reply("", text, false)));
    }

    #[test]
    fn the_text_starting_shows_the_reasoning_whole() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let reasoning = "Thinking about this for a while now ";
        reveal.observe(&reply(reasoning, "", false), None, start);
        reveal.step(&reply(reasoning, "", false), start);
        reveal.observe(&reply(reasoning, "Answer ", false), None, at(start, 0.016));
        assert_eq!(shown(&reveal, reasoning, "Answer ").0, reasoning);
    }

    #[test]
    fn a_reply_off_screen_shows_everything_when_it_returns() {
        let start = Instant::now();
        let mut reveal = Reveal::new("m");
        let text = "Plenty of words arrived while nobody was looking at them ";
        reveal.observe(&reply("", text, false), None, start);
        reveal.step(&reply("", text, false), start);
        reveal.step(&reply("", text, false), at(start, 2.0));
        assert_eq!(shown(&reveal, "", text).1, text);
    }

    #[test]
    fn a_link_reveals_whole_once_it_is_closed() {
        // Still arriving: the reveal stops before the link.
        let text = "See [the docs](https://example.com/a";
        assert_eq!(
            link_bound(text, 0, text.len(), false),
            text.find('[').unwrap()
        );
        // Closed: a point inside it moves to its end.
        let text = "See [the docs](https://example.com/a) for more ";
        let inside = text.find("example").unwrap();
        assert_eq!(
            link_bound(text, 0, inside, false),
            text.find(')').unwrap() + 1
        );
        // A bracket that is not a link is left alone.
        let text = "an [aside] here ";
        assert_eq!(link_bound(text, 0, text.len(), false), text.len());
    }

    #[test]
    fn a_revealed_words_space_belongs_outside_its_temporary_marks() {
        assert_eq!(closed("**Implementing stream "), "**Implementing stream** ");
        assert_eq!(closed("*one **two\n"), "*one **two***\n");
        assert_eq!(closed("~~old\u{a0}"), "~~old~~\u{a0}");
        assert_eq!(closed("**done**  "), "**done**  ");
        assert_eq!(closed("`code "), "`code `");
    }

    #[test]
    fn spans_left_open_close_for_display() {
        assert_eq!(closed("This is **bold te"), "This is **bold te**");
        assert_eq!(closed("an *ital"), "an *ital*");
        assert_eq!(closed("a ~~gone"), "a ~~gone~~");
        assert_eq!(closed("run `cargo te"), "run `cargo te`");
        assert_eq!(closed("**bold and *both"), "**bold and *both***");
        // Closed spans, bullets and spaced stars stay as written.
        assert_eq!(closed("**done** and `ok`"), "**done** and `ok`");
        assert_eq!(closed("* a bullet"), "* a bullet");
        assert_eq!(closed("2 * 3 is six"), "2 * 3 is six");
        // Markers inside code are not formatting.
        assert_eq!(closed("`a*b` then **x"), "`a*b` then **x**");
        // Inside an open fence nothing is closed.
        assert_eq!(closed("```rust\nlet x = **y"), "```rust\nlet x = **y");
    }

    /// A copy of the reply: each `(order, type, text)` part, at its place.
    fn copy_of(parts: &[(u64, &str, &str)]) -> Message {
        let parts: Vec<_> = parts
            .iter()
            .map(|(order, kind, text)| match *kind {
                "tool" => serde_json::json!({"type": "tool", "tool": "read", "callId": "c", "order": order}),
                _ => serde_json::json!({"type": kind, "text": text, "order": order}),
            })
            .collect();
        let body = serde_json::json!({"result": {"messages": [{
            "messageId": "m", "ordinal": 1, "role": "assistant", "parts": parts
        }]}});
        page(body.to_string().as_bytes())
            .unwrap()
            .messages
            .remove(0)
    }

    /// The reply's stored copy finishes every passage of the reply, so each
    /// passage's last word shows without the stream's end: whatever the
    /// copy holds at the passage's place, or nothing there, and whether or
    /// not a later part follows it. A host stores a reply only once its
    /// words are final. Without the copy, or with another message's, the
    /// last word still waits for a space.
    #[test]
    fn the_replys_stored_copy_finishes_its_passages() {
        let start = Instant::now();
        let live = reply("Looking first.", "I'll check it before showing you.", false);
        let last_word = |copy: Option<&Message>| {
            let mut reveal = Reveal::new("m");
            reveal.observe(&live, None, start);
            if let Some(copy) = copy {
                reveal.settle(&live, copy, start);
            }
            reveal.step(&live, start);
            let mut t = 0.016;
            while t < 2.0 {
                reveal.step(&live, at(start, t));
                t += 0.016;
            }
            shown(
                &reveal,
                "Looking first.",
                "I'll check it before showing you.",
            )
            .1 == "I'll check it before showing you."
        };
        let reasoning = (0, "reasoning", "Looking first.");
        let text = (1, "text", "I'll check it before showing  you.");
        assert!(last_word(Some(&copy_of(&[
            reasoning,
            text,
            (2, "tool", "")
        ]))));
        assert!(last_word(Some(&copy_of(&[reasoning, text]))));
        assert!(last_word(Some(&copy_of(&[
            reasoning,
            (1, "text", "I'll check it before"),
            (2, "tool", "")
        ]))));
        assert!(last_word(Some(&copy_of(&[reasoning]))));
        assert!(!last_word(None));
        let mut other = copy_of(&[reasoning, text]);
        other.message_id = "n".into();
        assert!(!last_word(Some(&other)));
    }

    /// A passage's last word waits for a space while it is the reply's last
    /// block, and shows once a later block is announced, so the passage
    /// never holds back the block after it.
    #[test]
    fn a_later_announcement_lets_a_passage_show_its_last_word() {
        let start = Instant::now();
        let text = Block::passage(0, BlockKind::Text, "Checking the order.");
        let alone = Live::of_blocks("m", vec![text.clone()], false);
        let mut reveal = Reveal::new("m");
        reveal.observe(&alone, None, start);
        let mut t = 0.0;
        while t < 1.0 {
            reveal.step(&alone, at(start, t));
            t += 0.016;
        }
        assert_eq!(reveal.shown(&alone.blocks[0]), "Checking the ".len());
        let followed = Live::of_blocks(
            "m",
            vec![text, Block::passage(1, BlockKind::Reasoning, "")],
            false,
        );
        reveal.observe(&followed, None, at(start, 1.0));
        while t < 2.0 {
            reveal.step(&followed, at(start, t));
            t += 0.016;
        }
        assert_eq!(
            reveal.shown(&followed.blocks[0]),
            "Checking the order.".len()
        );
    }

    /// Words that arrive in an earlier passage after later places showed
    /// join it at its place: nothing shown is lost or typed again, and the
    /// later places stay shown while the new words reveal.
    #[test]
    fn late_words_in_an_earlier_passage_join_it_without_moving_what_shows() {
        use crate::transcript::Piece;
        let start = Instant::now();
        let reply_of = |first: &str| {
            let mut call = Block::passage(1, BlockKind::Text, "");
            call.kind = BlockKind::Tool;
            call.call_id = Some("c1".into());
            call.tool = Some("bash".into());
            Live::of_blocks(
                "m",
                vec![
                    Block::passage(0, BlockKind::Text, first),
                    call,
                    Block::passage(2, BlockKind::Text, "After. "),
                ],
                false,
            )
        };
        let shape = |live: &Live, reveal: &Reveal| -> Vec<String> {
            live.pieces(None, Some(reveal), true)
                .list
                .iter()
                .map(|piece| match piece {
                    Piece::Live { block, words, .. } => format!("{} {words}", block.order),
                    Piece::Stored { at, .. } => format!("stored {at}"),
                })
                .collect()
        };
        let before = reply_of("Before. ");
        let mut reveal = Reveal::new("m");
        reveal.observe(&before, None, start);
        let mut t = 0.0;
        while t < 1.0 {
            reveal.step(&before, at(start, t));
            reveal.release(&before, None, true);
            t += 0.016;
        }
        assert_eq!(shape(&before, &reveal), ["0 Before. ", "1 ", "2 After. "]);
        let grown = reply_of("Before. And more words. ");
        reveal.observe(&grown, None, at(start, 1.0));
        reveal.step(&grown, at(start, 1.016));
        let mid = shape(&grown, &reveal);
        assert!(
            mid[0].starts_with("0 Before. ") && mid[0].len() < "0 Before. And more words. ".len(),
            "{mid:?}"
        );
        assert_eq!(
            &mid[1..],
            ["1 ", "2 After. "],
            "a place already shown moved or went"
        );
        while t < 3.0 {
            reveal.step(&grown, at(start, t));
            t += 0.016;
        }
        assert_eq!(
            shape(&grown, &reveal),
            ["0 Before. And more words. ", "1 ", "2 After. "]
        );
    }

    /// A passage that has ended shows a bracket it never closed as the text
    /// it is, and the reveal goes on past it; one still being written waits
    /// at an open bracket, which may begin a link.
    #[test]
    fn an_open_bracket_holds_only_a_passage_still_being_written() {
        let start = Instant::now();
        let words = "Checking the range [0, 5) now.";
        let text = Block::passage(0, BlockKind::Text, words);
        let mut call = Block::passage(1, BlockKind::Text, "");
        call.kind = BlockKind::Tool;
        for (blocks, whole) in [(vec![text.clone()], false), (vec![text, call], true)] {
            let live = Live::of_blocks("m", blocks, false);
            let mut reveal = Reveal::new("m");
            reveal.observe(&live, None, start);
            let mut t = 0.0;
            while t < 2.0 {
                reveal.step(&live, at(start, t));
                t += 0.016;
            }
            let shown = &words[..reveal.shown(&live.blocks[0])];
            match whole {
                true => assert_eq!(shown, words),
                false => assert_eq!(shown, "Checking the range "),
            }
        }
    }

    /// Once the stored copy has taken a passage's place, every word of the
    /// live block there counts as shown, however many arrive: none is typed
    /// or paced, so none can show again or hold back what follows.
    #[test]
    fn a_place_the_copy_has_taken_paces_none_of_its_live_words() {
        let start = Instant::now();
        let copy = copy_of(&[(1, "text", "Checking the order."), (2, "tool", "")]);
        let live = Live::of_blocks(
            "m",
            vec![Block::passage(
                1,
                BlockKind::Text,
                "Checking the order. Then more words ",
            )],
            false,
        );
        let mut reveal = Reveal::caught_up(&live, false, Some(&copy));
        assert!(reveal.taken(1));
        assert_eq!(reveal.shown(&live.blocks[0]), live.blocks[0].text.len());
        reveal.observe(&live, Some(&copy), start);
        reveal.step(&live, start);
        assert!(!reveal.pending(&live), "the words past the copy were paced");
    }

    /// A stored copy takes a passage's place once the reveal has shown every
    /// word the stream sent there, though the copy holds fewer words and the
    /// stream never ended the reply. Until then the live words show as far
    /// as the reveal has come. Words that arrive there later never show.
    #[test]
    fn a_copy_takes_a_passage_once_the_reveal_has_shown_it_and_keeps_it() {
        use crate::transcript::Piece;
        let start = Instant::now();
        let words = "Done now, with a few more words";
        let live = reply("", words, false);
        let copy = copy_of(&[(1, "text", "Done.")]);
        let shape = |live: &Live, reveal: &Reveal| -> Vec<String> {
            live.pieces(Some(&copy), Some(reveal), true)
                .list
                .iter()
                .map(|piece| match piece {
                    Piece::Live { words, .. } => format!("live {words}"),
                    Piece::Stored { at, .. } => format!("stored {at}"),
                })
                .collect()
        };
        // The reveal has begun when the copy arrives.
        let mut reveal = Reveal::new("m");
        reveal.observe(&live, None, start);
        run(&mut reveal, words, start, 0.0, 0.1);
        let begun = reveal.shown(&live.blocks[0]);
        assert!(begun > 0 && begun < words.len(), "{begun}");
        let mut t = 0.1;
        let mut revealing = 0;
        loop {
            assert!(t < 2.0, "never handed over: {:?}", shape(&live, &reveal));
            reveal.observe(&live, Some(&copy), at(start, t));
            reveal.settle(&live, &copy, at(start, t));
            reveal.step(&live, at(start, t));
            reveal.release(&live, Some(&copy), true);
            let shows = shape(&live, &reveal);
            if shows == ["stored 0"] {
                break;
            }
            assert!(
                shows.len() == 1 && words.starts_with(shows[0].trim_start_matches("live ")),
                "{shows:?}"
            );
            revealing += 1;
            t += 0.016;
        }
        assert!(revealing > 0, "the copy took words still revealing");
        assert_eq!(reveal.shown(&live.blocks[0]), words.len());
        let late = reply("", &format!("{words}, and then some"), false);
        reveal.observe(&late, Some(&copy), at(start, 2.0));
        reveal.settle(&late, &copy, at(start, 2.0));
        reveal.step(&late, at(start, 2.0));
        reveal.release(&late, Some(&copy), true);
        assert_eq!(shape(&late, &reveal), ["stored 0"]);
        assert!(!reveal.pending(&late));
    }
}
