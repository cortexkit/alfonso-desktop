//! What a message, or one block of a reply being written, became.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::super::door::Sender;
use super::super::{
    Block, Entry, FallbackReply, Item, LiveCall, Made, Phase, Piece as Shown, Rider, Trailing,
    Twice, Writing, call_row, fallback_note,
};
use super::Spot;
use super::asks::{Noted, Question};
use super::threads::Member;
use crate::rows::items;
use crate::rows::steps::{HandOff, Laid, LaidThing, Order, Thing};
use crate::transcript::{BlockKind, ReplyMethod, RichUi};

/// One item or entry of a unit, as a part of the chat.
pub(super) struct Slot {
    /// As the unit was made, whatever stands around it.
    pub made: Thing,
    /// As it stands in this chat. None for an answer whose card stands
    /// above it.
    pub shown: Option<Thing>,
    /// Which of the unit's items it comes from.
    item: usize,
    begins_work: Option<bool>,
    pub hand_off: Option<HandOff>,
    open: bool,
}

/// What a unit told of itself that others ask for by its place, each with
/// its slot.
#[derive(Default)]
pub(super) struct Told {
    pub rooms: Vec<(String, String)>,
    pub senders: Vec<(String, Sender)>,
    /// Messages of the person that these words quote.
    pub quotes: Vec<(u32, String)>,
    /// The person's own words, by their message's id.
    pub written: Vec<(u32, String)>,
    pub members: Vec<(u32, Member)>,
    /// Words of a reply being written that may be the chat's last.
    pub words: Vec<u32>,
}

/// The smallest thing that is made again: a stored message, or a block of a
/// reply being written.
#[derive(Default)]
pub(super) struct Unit {
    /// What a block was made from. None for a stored message.
    pub stamp: Option<Stamp>,
    /// The calls whose messages stand at its end.
    pub riders: Vec<Rider>,
    pub slots: Vec<Slot>,
    pub asked: Vec<Question>,
    pub rooms_asked: Vec<String>,
    pub senders_asked: Vec<String>,
    pub told: Told,
    replies: Vec<FallbackReply>,
}

impl Unit {
    /// A unit of what a builder made. `growing`: more of it is to come.
    pub fn new(made: Made, noted: &mut Noted, growing: bool) -> Self {
        let mut unit = Unit {
            replies: made.fallback_replies,
            ..Unit::default()
        };
        for (at, item) in made.items.into_iter().enumerate() {
            unit.lay(at, item, None, growing);
        }
        let first_of = |at: usize| slot(unit.slots.partition_point(|slot| slot.item < at));
        let by_slot = |places: Vec<(usize, String)>| -> Vec<(u32, String)> {
            let places = places.into_iter();
            places.map(|(at, id)| (first_of(at), id)).collect()
        };
        let members = std::mem::take(&mut noted.members).into_iter();
        let told = Told {
            rooms: std::mem::take(&mut noted.rooms_told),
            senders: std::mem::take(&mut noted.senders_told),
            quotes: by_slot(made.answers_to),
            written: by_slot(made.written),
            members: members
                .filter_map(|(row, member)| {
                    let at = unit.slots.iter().position(|slot| slot.made.id() == row)?;
                    Some((slot(at), member))
                })
                .collect(),
            words: made
                .replies
                .into_iter()
                .map(|(at, _)| first_of(at))
                .collect(),
        };
        unit.told = told;
        unit
    }

    fn lay(&mut self, item: usize, what: Item, hand_off: Option<HandOff>, growing: bool) {
        let mut put = |made: Thing, begins_work: Option<bool>| {
            // A call still to end changes again without a word of its own.
            let runs = matches!(&made, Thing::Entry(entry) if matches!(&**entry, Entry::Call(call)
                if matches!(call.trailing, Some(Trailing::Running { .. }))));
            self.slots.push(Slot {
                shown: Some(made.clone()),
                made,
                item,
                begins_work,
                hand_off,
                open: growing || runs,
            });
        };
        match what {
            Item::Work { entries, .. } => {
                for (at, entry) in entries.into_iter().enumerate() {
                    // A hand-off's own entries share no block with others.
                    let begins = hand_off.is_some().then_some(at == 0);
                    put(Thing::Entry(Arc::new(entry)), begins);
                }
            }
            Item::HandOff { line, sent } if hand_off.is_none() => {
                self.lay(item, *line, Some(HandOff::Line), growing);
                for one in sent {
                    self.lay(item, one, Some(HandOff::Sent), growing);
                }
            }
            // No hand-off is part of another one.
            Item::HandOff { .. } => {}
            // Whether they are the chat's last words is found out later.
            // Until then they stand as said.
            Item::Reply(said) => put(Thing::Item(Arc::new(Item::Said(said))), Some(false)),
            what => put(Thing::Item(Arc::new(what)), Some(false)),
        }
    }

    pub fn slot_mut(&mut self, spot: Spot) -> Option<&mut Slot> {
        self.slots.get_mut(spot.nth as usize)
    }

    pub fn shows(&self) -> bool {
        self.slots.iter().any(|slot| slot.shown.is_some())
    }

    /// Whether the item at this place is something said to the person.
    fn is_said(&self, item: usize) -> bool {
        let at = self.slots.partition_point(|slot| slot.item < item);
        let slot = self.slots.get(at);
        slot.is_some_and(
            |slot| matches!(&slot.made, Thing::Item(item) if matches!(**item, Item::Said(_))),
        )
    }
}

fn slot(at: usize) -> u32 {
    u32::try_from(at).unwrap_or(u32::MAX)
}

impl Slot {
    /// Changes how it stands, and says whether that is new.
    pub fn show(&mut self, shown: Option<Thing>) -> bool {
        let same = match (&self.shown, &shown) {
            (None, None) => true,
            (Some(Thing::Item(held)), Some(Thing::Item(new))) => {
                Arc::ptr_eq(held, new) || held == new
            }
            (Some(Thing::Entry(held)), Some(Thing::Entry(new))) => Arc::ptr_eq(held, new),
            _ => false,
        };
        if !same {
            self.shown = shown;
        }
        !same
    }

    /// Its words, as the last ones of a reply that goes on (`last`) or as
    /// said.
    pub fn words(&self, last: bool) -> Thing {
        match &self.made {
            Thing::Item(item) if last => match &**item {
                Item::Said(said) => Thing::Item(Arc::new(Item::Reply(said.clone()))),
                _ => self.made.clone(),
            },
            _ => self.made.clone(),
        }
    }

    /// Its words with or without the person's words they answer.
    pub fn quoting(&self, stands: bool) -> Thing {
        match &self.made {
            Thing::Item(item) if !stands => match &**item {
                Item::Said(said) => Thing::Item(Arc::new(Item::Said(items::Said {
                    quote: None,
                    ..said.clone()
                }))),
                _ => self.made.clone(),
            },
            _ => self.made.clone(),
        }
    }
}

/// A message of the chat, or a reply being written, with its units in their
/// order: one for a stored message, one for each block of a reply.
pub(super) struct Piece {
    pub id: Arc<str>,
    /// It is a reply being written with no stored message.
    pub loose: bool,
    pub units: BTreeMap<u64, Unit>,
    /// The note that another model wrote it, after the slot it stands under.
    note: Option<(u64, usize, Thing)>,
}

impl Piece {
    pub fn new(id: Arc<str>, loose: bool) -> Self {
        Self {
            id,
            loose,
            units: BTreeMap::new(),
            note: None,
        }
    }

    pub fn shows(&self) -> bool {
        self.units.values().any(Unit::shows)
    }

    /// Finds the last of its words the person reads, for the note under them.
    /// Words still shown from the display stream keep it back until they
    /// stand as stored, so it never moves from one reply to another.
    pub fn place_note(&mut self) {
        let mut units = self.units.iter().rev();
        let last = units.find_map(|(block, unit)| {
            let mut replies = unit.replies.iter().rev();
            // Words to nobody carry no note.
            let read = replies.find(|reply| unit.is_said(reply.at))?;
            Some((*block, unit, read))
        });
        self.note = last
            .filter(|(.., reply)| !reply.live)
            .map(|(block, unit, reply)| {
                let after = unit.slots.partition_point(|slot| slot.item < reply.after);
                let note = fallback_note(reply.key.clone(), reply.models.clone());
                (block, after, Thing::Item(Arc::new(note)))
            });
    }

    /// Its parts as they stand. `ask_cards`: the chat takes the person's
    /// answers, and only there does the note name its message.
    pub fn lay_out<'a>(&'a self, ask_cards: bool, out: &mut Vec<Laid<'a>>) {
        for (block, unit) in &self.units {
            let note = self.note.as_ref().filter(|(under, ..)| under == block);
            for at in 0..=unit.slots.len() {
                if let Some((_, _, note)) = note.filter(|(_, after, _)| *after == at) {
                    out.push(Laid {
                        what: LaidThing::Kept(note),
                        begins_work: Some(false),
                        open: false,
                        hand_off: None,
                        origin: ask_cards.then(|| self.id.clone()),
                    });
                }
                if let Some(slot) = unit.slots.get(at)
                    && let Some(shown) = &slot.shown
                {
                    out.push(Laid {
                        what: LaidThing::Kept(shown),
                        begins_work: slot.begins_work,
                        open: slot.open,
                        hand_off: slot.hand_off,
                        origin: Some(self.id.clone()),
                    });
                }
            }
        }
    }
}

/// All that a block of a reply was made from, apart from what it asked and
/// from its stored message, which is named when it changes.
pub(super) enum Stamp {
    Stored {
        at: usize,
        ordered: bool,
        twice: bool,
        progress: Option<Box<LiveCall>>,
    },
    Live {
        block: Box<Block>,
        /// How many bytes of its words show.
        shown: usize,
        growing: bool,
        calls_run: bool,
        twice: bool,
        rich: Option<RichUi>,
        copy: bool,
    },
    /// Why the stored message failed, under all blocks.
    End,
}

/// What a call's row draws of its progress. A new frame of a call brings
/// more than that, such as when it was received.
fn progress(call: &LiveCall) -> impl PartialEq + '_ {
    let LiveCall {
        message_id: _,
        order: _,
        call_id,
        tool,
        input,
        phase,
        started_at_ms,
        finished_at_ms,
        output_bytes: _,
        is_error,
        unanswered,
        call_key,
        schema_pin,
        ran_ms: _,
        received: _,
    } = call;
    (
        (call_id, tool, input, phase, is_error),
        (started_at_ms, finished_at_ms),
        (unanswered, call_key, schema_pin),
    )
}

/// What the chat draws of a block of which `shown` bytes show.
fn drawn(block: &Block, shown: usize) -> impl PartialEq + '_ {
    let method: ReplyMethod = block.reply_method;
    (
        (block.order, &block.kind, &block.call_id, &block.tool),
        (block.text.get(..shown), method),
        block.call.as_ref().map(progress),
    )
}

fn shown_bytes(block: &Block, words: &str) -> usize {
    match block.kind {
        // Its words show whole, however much of them the piece names.
        BlockKind::Message => block.text.len(),
        _ => words.len(),
    }
}

impl Stamp {
    pub fn of(one: &Writing, shown: &Shown, twice: &Twice, ordered: bool) -> Self {
        match shown {
            Shown::Stored {
                at, part, progress, ..
            } => Stamp::Stored {
                at: *at,
                ordered,
                twice: call_row::of_part(part).is_some_and(|call| twice.stored.contains(call)),
                progress: progress.map(|call| Box::new(call.clone())),
            },
            Shown::Live {
                block,
                words,
                growing,
            } => Stamp::Live {
                shown: shown_bytes(block, words),
                block: Box::new((*block).clone()),
                growing: *growing,
                calls_run: runs(one, block),
                twice: call_row::of_block(block).is_some_and(|call| twice.live.contains(call)),
                rich: one.reply.rich_ui.clone(),
                copy: one.copy.is_some(),
            },
        }
    }

    /// Whether the same would be made of `now`.
    pub fn holds(&self, one: &Writing, now: &Shown, twice: &Twice, ordered: bool) -> bool {
        match (self, now) {
            (
                Stamp::Stored {
                    at,
                    ordered: was_ordered,
                    twice: was_twice,
                    progress: held,
                },
                Shown::Stored {
                    at: now_at,
                    part,
                    progress: call,
                    ..
                },
            ) => {
                let repeated =
                    call_row::of_part(part).is_some_and(|call| twice.stored.contains(call));
                at == now_at
                    && *was_ordered == ordered
                    && *was_twice == repeated
                    && held.as_deref().map(progress) == call.map(progress)
            }
            (
                Stamp::Live {
                    block: held,
                    shown,
                    growing: grew,
                    calls_run,
                    twice: was_twice,
                    rich,
                    copy,
                },
                Shown::Live {
                    block,
                    words,
                    growing,
                },
            ) => {
                let repeated =
                    call_row::of_block(block).is_some_and(|call| twice.live.contains(call));
                grew == growing
                    && *calls_run == runs(one, block)
                    && *was_twice == repeated
                    && *rich == one.reply.rich_ui
                    && *copy == one.copy.is_some()
                    && drawn(held, *shown) == drawn(block, shown_bytes(block, words))
            }
            _ => false,
        }
    }
}

/// Whether a call that hasn't ended can still be running. It says nothing of
/// any other block.
fn runs(one: &Writing, block: &Block) -> bool {
    one.calls_run && block.call.as_ref().is_some_and(|call| !call.ended())
}

/// Whether more of what `shown` draws is to come.
pub(super) fn grows(shown: &Shown) -> bool {
    match shown {
        Shown::Stored { .. } => false,
        Shown::Live { block, growing, .. } => {
            let ended = |call: &LiveCall| call.phase != Phase::Running;
            *growing || block.kind == BlockKind::Tool && !block.call.as_ref().is_some_and(ended)
        }
    }
}

/// The key of a place of a reply among its units: its order, or the part's
/// index where the stored copy stands for the reply whole.
pub(super) fn block_of(shown: &Shown) -> u64 {
    match shown {
        Shown::Stored {
            order: Some(order), ..
        } => *order,
        Shown::Stored { at, .. } => *at as u64,
        Shown::Live { block, .. } => block.order,
    }
}

/// The unit under all blocks of a reply.
pub(super) const END: u64 = u64::MAX;

/// A place in the chat, down to one slot.
impl Spot {
    pub fn piece(self) -> Order {
        self.place.0
    }
}
