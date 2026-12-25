//! How a reply being written gives way to its stored copy.
//!
//! A reply's stored copy is the message with its id; nothing else is taken
//! for it, by its words or otherwise. A host stores a reply only once its
//! words are final, so the copy stands for the reply whatever words it
//! holds: shorter than the stream showed, or different. The reveal only
//! finishes the words already showing before the copy takes their place.
//! When every part of the copy carries its `order`, distinct and ascending,
//! each live block gives way to the stored part at its own place: a call as
//! soon as its part is there, a passage once the reveal has shown all of
//! it. A live block at a place the copy doesn't hold goes the same way,
//! leaving nothing there. Nothing moves: each place shows one piece, live
//! or stored, and a place the copy has taken keeps it whatever the stream
//! sends there later. An announced passage can stay empty even while the
//! next call runs. If it gains words later, they fill its original
//! position. A copy whose parts carry no order, or carry it unevenly,
//! can't be matched place by place, and neither can a reply from the plain
//! feed, whose places are this app's own: the live reply then keeps its
//! place whole until the reveal has shown all its words, and the copy
//! replaces it whole.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use super::display::{BlockKind, LiveCall};
use super::live::{Block, Live, tool_ended};
use super::{Message, Part, Role};
use crate::reveal::Reveal;

/// How long a complete reply stays shown with no stored copy found, once its
/// session is out of a turn. A runner stores every reply it streams, so a
/// reply with no copy by then is one [`Live::stored_copy`] can't find, and
/// its words would otherwise stay under the chat's last message for good.
/// The phone lets such a reply go the same way.
pub const UNMATCHED_GRACE: Duration = Duration::from_secs(10);

/// How a stored message places its parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Every part carries an `order`, each greater than the one before.
    Ordered,
    /// No part carries one: a reply the runner doesn't order, or one from
    /// before it did.
    Unordered,
    /// Some parts carry one and others don't, or the orders don't rise.
    Malformed,
}

impl Message {
    /// How the message places its parts ([`Placement`]).
    pub fn placement(&self) -> Placement {
        let mut last: Option<u64> = None;
        let mut placed = 0;
        for at in 0..self.parts.len() {
            if let Some(order) = self.order_of(at) {
                if last.is_some_and(|last| order <= last) {
                    return Placement::Malformed;
                }
                last = Some(order);
                placed += 1;
            }
        }
        match placed {
            0 if !self.parts.is_empty() => Placement::Unordered,
            n if n == self.parts.len() => Placement::Ordered,
            _ => Placement::Malformed,
        }
    }

    /// The part at `order`, and where it is in the parts, for a message
    /// whose parts are all placed.
    pub fn part_at(&self, order: u64) -> Option<(usize, &Part)> {
        let at = (0..self.parts.len()).find(|&at| self.order_of(at) == Some(order))?;
        Some((at, &self.parts[at]))
    }

    /// The message's text and its reasoning, each passage after the other.
    pub fn prose(&self) -> (String, String) {
        let (mut text, mut reasoning) = (String::new(), String::new());
        for part in &self.parts {
            match part {
                Part::Text(t) => text.push_str(t),
                Part::Reasoning { text: r, .. } => reasoning.push_str(r),
                _ => {}
            }
        }
        (text, reasoning)
    }
}

/// One place of a reply as the chat shows it while the reply is written.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece<'a> {
    /// The stored part at that place, at index `at` of its message's parts,
    /// and its `order`, unless the copy replaces the reply whole. `progress`
    /// is its call's live progress, while the copy hasn't ended the call.
    Stored {
        at: usize,
        order: Option<u64>,
        part: &'a Part,
        progress: Option<&'a LiveCall>,
    },
    /// A live block, as far as it shows: a passage's revealed `words` (a
    /// `say` message's whole), or a call. `growing` while more can still
    /// show.
    Live {
        block: &'a Block,
        words: &'a str,
        growing: bool,
    },
}

/// A reply's pieces in display order, and whether its stored copy now
/// stands for it whole, so the chat draws the copy as it draws any stored
/// message.
#[derive(Clone, Debug, PartialEq)]
pub struct Pieces<'a> {
    pub list: Vec<Piece<'a>>,
    pub landed: bool,
    /// The last place that shows something, which stays shown from now on
    /// ([`Reveal::release`]).
    pub reached: Option<u64>,
    /// The places the stored copy has taken: those showing its part, and
    /// those it holds nothing at, which show nothing. They stay taken
    /// whatever the stream sends there later ([`Reveal::release`]).
    pub taken: Vec<u64>,
}

/// Whether a block can show anything ([`Live::standing`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    /// It shows.
    Shows,
    /// It never shows: withdrawn, a kind the chat doesn't draw, thinking
    /// the chat hides, or a block the reply ended or its copy passed with
    /// nothing in it.
    Never,
    /// It may still show, so what comes after it waits.
    Waits,
}

impl Live {
    /// The transcript's copy of this reply, among `messages`: the message
    /// with its id, and no other.
    pub fn stored_copy<'a>(&self, messages: &'a [Message]) -> Option<&'a Message> {
        messages.iter().find(|m| m.message_id == self.message_id)
    }

    /// Whether the transcript, `messages`, holds this reply in a copy that
    /// stands for all of it, given whether its calls can still run
    /// ([`Self::pieces`]).
    pub fn landed(&self, messages: &[Message], calls_run: bool) -> bool {
        self.stored_copy(messages)
            .is_some_and(|stored| self.pieces(Some(stored), None, calls_run).landed)
    }

    /// Whether this complete reply has had no stored copy in `messages` for
    /// [`UNMATCHED_GRACE`] at `now`, so it is let go. While its session is in
    /// a turn (`in_turn`), only a reply that another one followed before the
    /// stream named it again is.
    pub fn unmatched(&self, messages: &[Message], in_turn: bool, now: Instant) -> bool {
        self.unmatched_at(messages, in_turn)
            .is_some_and(|at| now >= at)
    }

    /// When this complete reply would be let go as unmatched, if it has no
    /// stored copy in `messages`.
    pub fn unmatched_at(&self, messages: &[Message], in_turn: bool) -> Option<Instant> {
        let since = if in_turn {
            self.passed_at.filter(|_| self.unconfirmed)
        } else {
            self.written_at
        };
        since
            .filter(|_| self.stored_copy(messages).is_none())
            .map(|at| at + UNMATCHED_GRACE)
    }

    /// The reply's pieces in display order, with its `stored` copy, how far
    /// `reveal` has shown it, and whether its calls can still run.
    ///
    /// Walk the places in order. Pace words before later calls, but never
    /// hide a call that was already shown just because more words arrived
    /// in an earlier passage.
    pub fn pieces<'a>(
        &'a self,
        stored: Option<&'a Message>,
        reveal: Option<&Reveal>,
        calls_run: bool,
    ) -> Pieces<'a> {
        let stored = match stored.map(|copy| (copy, copy.placement())) {
            // The places of a plain reply's blocks are only the order they
            // arrived in, which no copy's places say anything about.
            Some((copy, Placement::Ordered)) if !self.plain => Some(copy),
            Some((copy, _)) => {
                // A copy that can't be matched place by place stands for the
                // reply whole once the reveal has shown every word the reply
                // has, whatever words the copy holds; a reply that only
                // brings the copy's calls up to date has nothing of its own
                // to show, so the copy stands at once. A call the stream
                // still shows keeps its live progress or its end on the
                // stored part until the copy ends the call itself.
                let caught_up = reveal.is_none_or(|reveal| !reveal.pending(self));
                if self.blocks.is_empty() || caught_up {
                    let list: Vec<Piece> = copy
                        .parts
                        .iter()
                        .enumerate()
                        .map(|(at, part)| {
                            let block = self.blocks.iter().find(|block| {
                                block.call.as_ref().is_some_and(|call| call.stored_as(part))
                            });
                            Piece::Stored {
                                at,
                                order: None,
                                part,
                                progress: self.progress_for(block, part, calls_run),
                            }
                        })
                        .collect();
                    let landed = list
                        .iter()
                        .all(|piece| matches!(piece, Piece::Stored { progress: None, .. }));
                    return Pieces {
                        list,
                        landed,
                        reached: None,
                        taken: self.blocks.iter().map(|block| block.order).collect(),
                    };
                }
                None
            }
            None => None,
        };
        let shows_reasoning = reveal.is_none_or(Reveal::showing_reasoning);
        let released = reveal.and_then(Reveal::released);
        let last_stored =
            stored.and_then(|copy| (0..copy.parts.len()).rev().find_map(|at| copy.order_of(at)));
        // Some runners announce the entire step before sending any words.
        // A bare announcement isn't progress, but once later content arrives
        // there's no reason to wait for a known, possibly empty passage.
        let last_content = self
            .blocks
            .iter()
            .rev()
            .find(|block| {
                !block.withdrawn && (block.call.is_some() || !block.text.trim().is_empty())
            })
            .map(|block| block.order);
        let mut orders: Vec<u64> = self.blocks.iter().map(|b| b.order).collect();
        if let Some(copy) = stored {
            orders.extend((0..copy.parts.len()).filter_map(|at| copy.order_of(at)));
            orders.sort_unstable();
            orders.dedup();
        }
        let mut list = Vec::new();
        let mut landed = stored.is_some();
        let mut held = false;
        let mut reached = None;
        let mut taken = Vec::new();
        for order in orders {
            let block = self.block(order);
            let part = stored.and_then(|copy| copy.part_at(order));
            let sticky = released.is_some_and(|released| order <= released);
            if held && !sticky {
                let shows = block.is_some_and(|block| {
                    self.standing(block, shows_reasoning, last_stored) != Standing::Never
                });
                if shows || part.is_some() {
                    landed = false;
                }
                continue;
            }
            if let Some((at, part)) = part
                && block.is_none_or(|block| {
                    block.withdrawn || self.gives_way(block, Some(part), reveal)
                })
            {
                let progress = self.progress_for(block, part, calls_run);
                landed &= progress.is_none();
                list.push(Piece::Stored {
                    at,
                    order: Some(order),
                    part,
                    progress,
                });
                reached = Some(order);
                taken.push(order);
                continue;
            }
            let Some(block) = block else {
                continue;
            };
            // The copy holds nothing at this place, so once the block has
            // shown what it has, nothing stands here.
            if stored.is_some() && part.is_none() && self.gives_way(block, None, reveal) {
                taken.push(order);
                continue;
            }
            match self.standing(block, shows_reasoning, last_stored) {
                Standing::Never => {}
                Standing::Waits
                    if matches!(block.kind, BlockKind::Text | BlockKind::Reasoning)
                        && last_content.is_some_and(|later| later > order) => {}
                Standing::Waits => {
                    held = true;
                    landed = false;
                }
                Standing::Shows => {
                    landed = false;
                    let before = list.len();
                    match block.kind {
                        BlockKind::Text | BlockKind::Reasoning => {
                            let shown = reveal.map_or(block.text.len(), |r| r.shown(block));
                            if shown < block.text.len() {
                                held = true;
                            }
                            if shown > 0 {
                                list.push(Piece::Live {
                                    block,
                                    words: &block.text[..shown],
                                    growing: !self.written || shown < block.text.len(),
                                });
                            }
                        }
                        BlockKind::Message => list.push(Piece::Live {
                            block,
                            words: &block.text,
                            growing: !self.written && !block.frozen,
                        }),
                        _ => list.push(Piece::Live {
                            block,
                            words: "",
                            growing: false,
                        }),
                    }
                    if list.len() > before {
                        reached = Some(order);
                    }
                }
            }
        }
        Pieces {
            list,
            landed,
            reached,
            taken,
        }
    }

    /// Whether `block` can show anything. `shows_reasoning`: some pane
    /// shows thinking. `last_stored`: the highest place the stored copy
    /// holds, past which a block with nothing in it may still be written.
    fn standing(&self, block: &Block, shows_reasoning: bool, last_stored: Option<u64>) -> Standing {
        if block.withdrawn {
            return Standing::Never;
        }
        // An empty block the reply ended, or the stored copy passed, gets
        // nothing more.
        let passed = self.written || last_stored.is_some_and(|last| last > block.order);
        match block.kind {
            BlockKind::Reasoning if !shows_reasoning => Standing::Never,
            BlockKind::Text | BlockKind::Reasoning | BlockKind::Message => {
                if !block.text.trim().is_empty() {
                    Standing::Shows
                } else if passed || block.frozen {
                    Standing::Never
                } else {
                    Standing::Waits
                }
            }
            // A call shows once its tool and call are known, as the row of
            // a call whose input is still being written.
            BlockKind::Tool => {
                if block.call.is_some() || (block.tool.is_some() && block.call_id.is_some()) {
                    Standing::Shows
                } else if passed {
                    Standing::Never
                } else {
                    Standing::Waits
                }
            }
            // A call's result belongs to its call's row; a file the reply
            // carries has no row of its own; a kind this app doesn't know
            // isn't drawn.
            BlockKind::ToolResult | BlockKind::File | BlockKind::Other(_) => Standing::Never,
        }
    }

    /// Whether the stored copy can take `block`'s place now, showing its
    /// `part` there, or nothing where it holds none. A call's part takes its
    /// place at once: it holds the call's input, and the call's live
    /// progress shows on it until the copy ends the call; a call the copy
    /// doesn't hold goes at once too. A passage the reveal has begun gives
    /// way once it has shown all of its words, whatever words the copy
    /// holds; one it hasn't begun, or anything else, at once, since nothing
    /// of it shows yet. A place the copy has already taken stays taken, so
    /// words that arrive there late never show.
    fn gives_way(&self, block: &Block, part: Option<&Part>, reveal: Option<&Reveal>) -> bool {
        match (&block.kind, part) {
            (BlockKind::Tool, None | Some(Part::Tool { .. })) => true,
            _ => reveal.is_none_or(|reveal| {
                let shown = reveal.shown(block);
                reveal.taken(block.order) || shown == 0 || shown >= block.text.len()
            }),
        }
    }

    /// The live progress a stored call `part` shows, from the block at its
    /// place or from the progress kept for it: only while the copy hasn't
    /// ended the call and the session's calls can still run. Out of a turn
    /// the stored part shows with no live progress.
    fn progress_for<'a>(
        &'a self,
        block: Option<&'a Block>,
        part: &'a Part,
        calls_run: bool,
    ) -> Option<&'a LiveCall> {
        if !matches!(part, Part::Tool { .. }) || tool_ended(part) {
            return None;
        }
        let from_block = block
            .and_then(|block| block.call.as_ref())
            .filter(|call| match part {
                Part::Tool {
                    call_id: Some(id), ..
                } => **id == *call.call_id,
                _ => true,
            });
        from_block
            .or_else(|| self.progress.iter().find(|call| call.stored_as(part)))
            .filter(|_| calls_run)
    }
}

/// Logs, once per message, a stored copy of a reply being written whose
/// parts carry their places unevenly. Its words are not logged.
pub(super) fn log_misplaced(logged: &mut HashSet<String>, lives: &[&Live], messages: &[Message]) {
    for live in lives {
        let Some(copy) = live.stored_copy(messages) else {
            continue;
        };
        if copy.role == Role::Assistant
            && copy.placement() == Placement::Malformed
            && logged.insert(live.message_id.clone())
        {
            log_line!(
                "transcript: the stored copy of {} places its parts unevenly; it replaces the reply whole",
                live.message_id
            );
            if logged.len() > 64 {
                logged.clear();
            }
        }
    }
}
