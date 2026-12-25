//! A chat's parts, made message by message.
//!
//! [`items_with_origins`](super::items_with_origins) makes all items of a
//! chat from the top. Here each message is made alone. What its items need
//! from outside the message it asks through one [`Door`](super::door::Door),
//! which notes who asked and what the answer was. When an answer changes,
//! only the messages that asked are made again, so nothing walks the chat to
//! find out what a change means.
//!
//! A reply being written is a message, too, and in it each block is made
//! alone: one more word makes one block again, however long the reply and
//! the chat are.
//!
//! Three things a message can't know while it is made, since they depend on
//! what comes after it. They are settled once all messages that changed are
//! made: which card of an ask stands in full ([`threads`]), whether a quote
//! shows, and which words are the chat's last while the Alfonso works.
//!
//! The parts are the same as those of the chat made from the top, which is
//! right by definition and which the tests hold these to. Both ways use one
//! [`Builder`], so that a rule about a message's own items stands in one
//! place.

mod asks;
mod threads;
mod unit;

#[cfg(test)]
mod tests;

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Bound::{Excluded, Included, Unbounded};
use std::sync::Arc;

use self::asks::{Answer, Asked, Nearest, Noted, Noting, Question, forget};
use self::threads::{Member, Shows, Threads};
use self::unit::{END, Piece, Stamp, Unit, block_of, grows};
use super::door::Sender;
use super::{
    AsSet, AskState, AskTo, Builder, Identity, Item, Key, Made, Message, Party, Placement,
    Recipient, Role, Twice, Writing, speaks_with_say,
};
use crate::clock::{Zone, day_of};
use crate::context::MessageState;
use crate::rows::steps::{Gap, HandOff, Order, Parts, Thing, Touched, numbered, rising};
use crate::transcript::{CallFacts, Changes, Transcript};

/// What the app knows that a chat's messages ask for. Any answer can change
/// with no change of the chat: the app then says so ([`Making::heard`]), or
/// has all of them asked again ([`Making::ask_again`]).
pub trait Outside {
    /// An Alfonso's name, by its id.
    fn name(&self, agent: &str) -> Option<String>;
    /// How the ask stands that a call filed ([`super::AskStanding`]).
    fn standing(&self, call: &str, failed: bool) -> AskState;
    /// Whom a reply that names nobody went to ([`super::ReplyRecipient`]).
    fn recipient(&self, call: &str, sent: Option<&str>) -> Option<Recipient>;
    /// What Magic Context last said of a message.
    fn mark(&self, message: &str) -> Option<&MessageState>;
}

/// One of the questions of [`Outside`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Name,
    Standing,
    Recipient,
    Mark,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Name, Kind::Standing, Kind::Recipient, Kind::Mark];
}

/// A chat as it is at one moment, with all it is made from.
pub struct Seen<'a> {
    pub chat: &'a Transcript,
    /// The older conversation ([`Transcript::simple`]) stands before the
    /// messages.
    pub conversation: bool,
    pub writing: &'a [Writing<'a>],
    /// Whether the Alfonso is in a turn now.
    pub live: bool,
    pub zone: Zone,
    /// The model's clock. Only its day counts.
    pub now: i64,
    /// Its transcript isn't read here: `chat` is it.
    pub identity: &'a Identity<'a>,
    /// Where the chat's files are read from.
    pub key: Option<&'a Key>,
    /// The chat takes the person's answers, so its asks are cards.
    pub ask_cards: bool,
    /// The app knows from elsewhere that the Alfonso speaks with `say`: from
    /// the session's details, or from an older conversation that doesn't
    /// show. What the messages here say of it is found without this.
    pub says: bool,
    pub outside: &'a dyn Outside,
    /// What words the calls in a stretch's line.
    pub facts: &'a dyn CallFacts,
}

/// Where a unit stands: its message's place, and its block's in a reply
/// being written. A stored message is one unit, at 0.
type Place = (Order, u64);

/// Where one item or entry stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Spot {
    place: Place,
    nth: u32,
}

/// What a whole chat is made with ([`AsSet`]). When any of it changes, the
/// chat is made anew.
#[derive(PartialEq)]
struct Settings {
    speaker: String,
    addressee: Party,
    prompts: bool,
    ask_to: AskTo,
    ask_cards: bool,
    key: Option<Key>,
    conversation: bool,
    utc: bool,
    today: Option<chrono::NaiveDate>,
}

impl Settings {
    fn of(seen: &Seen) -> Self {
        Self {
            speaker: seen.identity.speaker.to_owned(),
            addressee: seen.identity.addressee.clone(),
            prompts: seen.identity.prompts,
            ask_to: seen.identity.ask_to.clone(),
            ask_cards: seen.ask_cards,
            key: seen.key.cloned(),
            conversation: seen.conversation,
            utc: matches!(seen.zone, Zone::Utc),
            today: day_of(seen.now, seen.zone),
        }
    }
}

/// A chat's parts, made message by message, and kept up to date by making
/// again only what a change reaches.
///
/// One is for one chat for good: it learns of another one through
/// [`Changes::all`].
#[derive(Default)]
pub struct Making {
    parts: Parts,
    settings: Option<Settings>,
    /// Every message, also one that shows nothing, and the replies being
    /// written.
    pieces: BTreeMap<Order, Piece>,
    places: HashMap<Arc<str>, Order>,
    /// The same for the replies being written that have no stored message.
    /// They are apart, since the older conversation can already hold a
    /// reply that the held messages don't.
    loose_places: HashMap<Arc<str>, Order>,
    /// The messages with a part in the chat, and the keys of their first
    /// and last one.
    filled: BTreeMap<Order, (Arc<str>, Arc<str>)>,
    /// The replies being written, as they were last seen: the ones with no
    /// stored message, then the others.
    loose: Vec<Arc<str>>,
    in_place: Vec<Arc<str>>,

    asked: Asked,
    /// Rooms' names, by the room's id.
    rooms: Nearest<String>,
    /// Who sent a message the Alfonso received, by that message's id.
    senders: Nearest<Sender>,
    /// The Alfonso's own messages, and the messages that hold something it
    /// said with `say`.
    own: BTreeSet<Order>,
    saying: BTreeSet<Order>,
    newest: Option<Arc<str>>,

    /// The person's messages, by where their words stand.
    written: BTreeMap<Spot, String>,
    /// The words that quote the person, and by the message quoted.
    quoting: BTreeMap<Spot, String>,
    quotes_of: HashMap<String, BTreeSet<Spot>>,
    threads: Threads,
    /// The words shown as the last of a reply that goes on.
    last_words: Option<Spot>,
    /// How often a change could not be taken in ([`Lost`]).
    #[cfg(test)]
    lost: usize,
}

/// What one update still has to do.
#[derive(Default)]
struct Work {
    /// The messages to look at, from the top. What a message tells reaches
    /// only those below it, so each is made at most once for all of it.
    pieces: BTreeMap<Order, Again>,
    quotes: BTreeSet<Spot>,
    /// Messages whose parts are to be laid out again, and the places of the
    /// ones that went.
    lay: BTreeSet<Order>,
    gone: BTreeSet<Order>,
    /// The chat is made anew, so no part stays that no message lays out.
    anew: bool,
    messages: usize,
    blocks: usize,
}

/// Why a message is looked at again.
#[derive(Default)]
struct Again {
    /// It changed itself.
    all: bool,
    /// These units asked something that has another answer now.
    units: BTreeSet<u64>,
    /// These may have: something that they asked for was told above them.
    look: BTreeSet<u64>,
}

impl Work {
    fn piece(&mut self, order: Order) -> &mut Again {
        self.pieces.entry(order).or_default()
    }

    fn again(&mut self, places: Vec<Place>) {
        for (order, block) in places {
            self.piece(order).units.insert(block);
        }
    }

    fn look(&mut self, places: Vec<Place>) {
        for (order, block) in places {
            self.piece(order).look.insert(block);
        }
    }
}

/// The messages a chat shows, in one list: the older conversation, the held
/// messages, and the replies being written that aren't stored yet.
struct List<'a> {
    seen: &'a Seen<'a>,
    older: &'a [Message],
    /// Where the older ones stand, found only when one is asked for.
    older_places: OnceCell<HashMap<&'a str, usize>>,
    loose: Vec<&'a Writing<'a>>,
}

impl<'a> List<'a> {
    fn new(seen: &'a Seen<'a>) -> Self {
        let mut loose: Vec<&Writing> = Vec::new();
        for one in seen.writing {
            let id = &one.reply.message_id;
            if one.in_place_of.is_none() && loose.iter().all(|other| other.reply.message_id != *id)
            {
                loose.push(one);
            }
        }
        Self {
            seen,
            older: if seen.conversation {
                &seen.chat.simple.messages
            } else {
                &[]
            },
            older_places: OnceCell::new(),
            loose,
        }
    }

    fn stored(&self) -> usize {
        self.older.len() + self.seen.chat.messages.len()
    }

    fn len(&self) -> usize {
        self.stored() + self.loose.len()
    }

    fn message(&self, at: usize) -> Option<&'a Message> {
        match at.checked_sub(self.older.len()) {
            Some(at) => self.seen.chat.messages.get(at),
            None => self.older.get(at),
        }
    }

    /// The id of what stands at a place, and whether that is a reply with no
    /// stored message.
    fn id(&self, at: usize) -> Option<(&'a str, bool)> {
        match at.checked_sub(self.stored()) {
            Some(at) => Some((&self.loose.get(at)?.reply.message_id, true)),
            None => Some((&self.message(at)?.message_id, false)),
        }
    }

    fn find(&self, id: &str, loose: bool) -> Option<usize> {
        if loose {
            let mut loose = self.loose.iter();
            let at = loose.position(|one| one.reply.message_id == id)?;
            return Some(self.stored() + at);
        }
        if let Some(at) = self.seen.chat.place(id) {
            return Some(self.older.len() + at);
        }
        let older = self.older_places.get_or_init(|| {
            let older = self.older.iter().enumerate();
            older
                .map(|(at, message)| (message.message_id.as_str(), at))
                .collect()
        });
        older.get(id).copied()
    }

    /// The reply being written that is this piece, or stands in the place of
    /// its message.
    fn reply(&self, piece: &Piece) -> Option<&'a Writing<'a>> {
        if piece.loose {
            let mut loose = self.loose.iter().copied();
            return loose.find(|one| *one.reply.message_id == *piece.id);
        }
        let mut writing = self.seen.writing.iter();
        writing.find(|one| {
            one.in_place_of == Some(&*piece.id)
                && one.copy.is_some_and(|copy| copy.role == Role::Assistant)
        })
    }
}

/// The chat held too little to take a change into: a message beside a new
/// one isn't known, or no number is left between two. It is made anew then.
struct Lost;

impl Making {
    /// Takes what changed since the last call: `changes` are what
    /// [`Transcript::take_changes`] gives. The replies being written are
    /// looked through anyway, and so is whether the Alfonso works. The answer
    /// is what [`View::update`](crate::rows::steps::View::update) takes.
    pub fn update(&mut self, seen: &Seen, changes: &Changes) -> Touched {
        self.step(seen, changes, Vec::new())
    }

    /// The app has another answer to one kind of question for each of these:
    /// agents by their id, calls by their key, or messages by their id.
    /// Naming one that no message asks for costs nothing.
    pub fn heard(&mut self, seen: &Seen, kind: Kind, of: &[&str]) -> Touched {
        let asked = of.iter().flat_map(|of| self.asked.of_kind(kind, Some(of)));
        let asked = asked.collect();
        self.step(seen, &Changes::default(), asked)
    }

    /// For an app that knows only that some answers changed: asks every
    /// question of these kinds once more.
    pub fn ask_again(&mut self, seen: &Seen, kinds: &[Kind]) -> Touched {
        let asked = kinds
            .iter()
            .flat_map(|kind| self.asked.of_kind(*kind, None));
        let asked = asked.collect();
        self.step(seen, &Changes::default(), asked)
    }

    /// The records of the calls with these keys arrived or changed
    /// ([`Parts::records`]).
    pub fn records<'a>(
        &mut self,
        calls: impl IntoIterator<Item = &'a str>,
        facts: &dyn CallFacts,
    ) -> Touched {
        self.parts.records(calls, facts)
    }

    /// The views with these pins arrived or changed ([`Parts::views`]).
    pub fn views<'a>(
        &mut self,
        pins: impl IntoIterator<Item = &'a str>,
        facts: &dyn CallFacts,
    ) -> Touched {
        self.parts.views(pins, facts)
    }

    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    fn step(&mut self, seen: &Seen, changes: &Changes, asked: Vec<Question>) -> Touched {
        let list = List::new(seen);
        let settings = Settings::of(seen);
        let mut work = Work::default();
        let anew = changes.all || self.settings.as_ref() != Some(&settings);
        self.settings = Some(settings);
        let taken = !anew && self.take_in(&list, changes, &mut work).is_ok();
        #[cfg(test)]
        {
            self.lost += usize::from(!anew && !taken);
        }
        if !taken {
            work = Work {
                anew: true,
                ..Work::default()
            };
            self.start_over();
            self.name_replies(&list, &mut BTreeSet::new());
            // An empty chat has a place for every message.
            let _ = self.put_in(&list, (0..list.len()).collect(), &mut work);
        }
        self.look_around(&list, changes, asked, &mut work);
        while let Some((order, again)) = work.pieces.pop_first() {
            self.make(order, &again, &list, &mut work);
        }
        self.settle(seen, &mut work);
        self.lay(seen, work)
    }

    /// Forgets everything but the parts, so that those the chat still has
    /// keep their places.
    fn start_over(&mut self) {
        *self = Self {
            parts: std::mem::take(&mut self.parts),
            settings: self.settings.take(),
            #[cfg(test)]
            lost: self.lost,
            ..Self::default()
        };
    }

    /// Finds the place of each message that came, went or changed.
    fn take_in(&mut self, list: &List, changes: &Changes, work: &mut Work) -> Result<(), Lost> {
        let mut named: BTreeSet<Arc<str>> = changes.messages.clone();
        self.name_replies(list, &mut named);
        let mut here = BTreeSet::new();
        for id in &named {
            for loose in [false, true] {
                if let Some(at) = list.find(id, loose) {
                    here.insert(at);
                } else if let Some(order) = self.places(loose).get(id).copied() {
                    self.drop_piece(order, work);
                }
            }
        }
        self.put_in(list, here, work)
    }

    /// Names the replies being written that came, went or changed places
    /// among each other, and those that now stand in a stored message's
    /// place or no longer do.
    fn name_replies(&mut self, list: &List, named: &mut BTreeSet<Arc<str>>) {
        let ids = |loose: bool| -> Vec<Arc<str>> {
            let mut writing: Vec<Arc<str>> = Vec::new();
            for one in list.seen.writing {
                let id = one.in_place_of.unwrap_or(&one.reply.message_id);
                if one.in_place_of.is_none() == loose && !writing.iter().any(|w| **w == *id) {
                    writing.push(id.into());
                }
            }
            writing
        };
        for (held, now) in [
            (&mut self.loose, ids(true)),
            (&mut self.in_place, ids(false)),
        ] {
            if *held != now {
                let stay = |a: &[Arc<str>], b: &[Arc<str>]| -> Vec<Arc<str>> {
                    a.iter().filter(|id| b.contains(id)).cloned().collect()
                };
                let moved = stay(held, &now) != stay(&now, held);
                let differs = |a: &[Arc<str>], b: &[Arc<str>]| {
                    let other = a.iter().filter(|id| moved || !b.contains(id));
                    other.cloned().collect::<Vec<_>>()
                };
                named.extend(differs(held, &now));
                named.extend(differs(&now, held));
                *held = now;
            }
        }
    }

    /// Gives each message at these places of the list its own place here,
    /// between the ones beside it, and has it made.
    fn put_in(&mut self, list: &List, at: BTreeSet<usize>, work: &mut Work) -> Result<(), Lost> {
        // Neighbors are placed together.
        struct Run {
            from: usize,
            above: Option<Order>,
            below: Option<Order>,
            kept: Vec<Option<Order>>,
        }
        let mut runs: Vec<Run> = Vec::new();
        for at in at {
            match runs.last_mut() {
                Some(run) if run.from + run.kept.len() == at => run.kept.push(None),
                _ => runs.push(Run {
                    from: at,
                    above: None,
                    below: None,
                    kept: vec![None],
                }),
            }
        }
        let place = |at: usize| {
            let (id, loose) = list.id(at).ok_or(Lost)?;
            self.places(loose).get(id).copied().ok_or(Lost)
        };
        let mut moved = Vec::new();
        for run in &mut runs {
            let end = run.from + run.kept.len();
            run.above = run.from.checked_sub(1).map(place).transpose()?;
            run.below = (end < list.len()).then(|| place(end)).transpose()?;
            if matches!((run.above, run.below), (Some(above), Some(below)) if above >= below) {
                return Err(Lost);
            }
            let held: Vec<Option<Order>> = (run.from..end).map(|at| place(at).ok()).collect();
            let within = |order: &Order| {
                run.above.is_none_or(|above| above < *order)
                    && run.below.is_none_or(|below| *order < below)
            };
            let inside: Vec<Order> = held.iter().copied().flatten().filter(within).collect();
            let staying = inside.iter().zip(rising(&inside));
            let staying: BTreeSet<Order> = staying
                .filter_map(|(order, stays)| stays.then_some(*order))
                .collect();
            for (kept, held) in run.kept.iter_mut().zip(held) {
                *kept = held.filter(|order| staying.contains(order));
                moved.extend(held.filter(|order| !staying.contains(order)));
            }
        }
        for order in moved {
            self.drop_piece(order, work);
        }
        for run in runs {
            let orders = numbered(run.above, &run.kept, run.below).ok_or(Lost)?;
            for (at, order) in (run.from..).zip(orders) {
                let Some((id, loose)) = list.id(at) else {
                    continue;
                };
                if !self.pieces.contains_key(&order) {
                    let id: Arc<str> = id.into();
                    self.places_mut(loose).insert(id.clone(), order);
                    self.pieces.insert(order, Piece::new(id, loose));
                }
                // Known before any message is made: who is the newest, and
                // how the Alfonso speaks.
                let message = list.message(at);
                let holds = |set: &mut BTreeSet<Order>, holds: bool| {
                    if holds {
                        set.insert(order);
                    } else {
                        set.remove(&order);
                    }
                };
                let own = message.is_some_and(|message| message.role == Role::Assistant);
                holds(&mut self.own, own);
                let says =
                    message.is_some_and(|message| speaks_with_say(std::slice::from_ref(message)));
                holds(&mut self.saying, says);
                work.piece(order).all = true;
            }
        }
        Ok(())
    }

    fn drop_piece(&mut self, order: Order, work: &mut Work) {
        let Some(piece) = self.pieces.get(&order) else {
            return;
        };
        let (id, loose) = (piece.id.clone(), piece.loose);
        let blocks: Vec<u64> = piece.units.keys().copied().collect();
        for block in blocks {
            self.swap((order, block), None, work);
        }
        self.places_mut(loose).remove(&id);
        self.pieces.remove(&order);
        self.own.remove(&order);
        self.saying.remove(&order);
        work.pieces.remove(&order);
        work.gone.insert(order);
    }

    /// Finds the messages that aren't named but were made with an answer
    /// that changed, and looks through the replies being written.
    fn look_around(
        &mut self,
        list: &List,
        changes: &Changes,
        asked: Vec<Question>,
        work: &mut Work,
    ) {
        let seen = list.seen;
        for call in &changes.calls {
            work.again(self.asked.who_asked(&Question::CameWith(call.clone())));
        }
        for question in asked {
            if let Some(answer) = question.ask(seen) {
                work.again(self.asked.answer(&question, answer));
            }
        }
        let says = Answer::Yes(self.says(seen));
        work.again(self.asked.answer(&Question::Says, says));

        let newest = self.own.last().filter(|_| seen.live);
        let newest = newest.and_then(|order| self.pieces.get(order));
        let newest = newest.map(|piece| piece.id.clone());
        if newest != self.newest {
            for (one, is) in [(&self.newest, false), (&newest, true)] {
                if let Some(id) = one {
                    let question = Question::Newest(id.to_string());
                    work.again(self.asked.answer(&question, Answer::Yes(is)));
                }
            }
            self.newest = newest;
        }
        for order in self.replies() {
            work.piece(order);
        }
    }

    /// Whether the Alfonso speaks with `say`, including anything underway.
    fn says(&self, seen: &Seen) -> bool {
        let mut writing = seen.writing.iter();
        seen.says || !self.saying.is_empty() || writing.any(|one| one.reply.speaks_with_say())
    }

    fn places(&self, loose: bool) -> &HashMap<Arc<str>, Order> {
        if loose {
            &self.loose_places
        } else {
            &self.places
        }
    }

    fn places_mut(&mut self, loose: bool) -> &mut HashMap<Arc<str>, Order> {
        if loose {
            &mut self.loose_places
        } else {
            &mut self.places
        }
    }

    /// Where the replies being written stand.
    fn replies(&self) -> Vec<Order> {
        let in_place = self.in_place.iter().map(|id| self.places.get(id));
        let loose = self.loose.iter().map(|id| self.loose_places.get(id));
        in_place.chain(loose).flatten().copied().collect()
    }

    /// Makes a message again as far as it has to be.
    fn make(&mut self, order: Order, again: &Again, list: &List, work: &mut Work) {
        let Some(piece) = self.pieces.get(&order) else {
            return;
        };
        let (id, reply) = (piece.id.clone(), list.reply(piece));
        let stale = |this: &Self, block: u64| {
            again.all
                || again.units.contains(&block)
                || again.look.contains(&block) && this.told_otherwise((order, block))
        };
        let mut went: BTreeSet<u64> = piece.units.keys().copied().collect();
        let mut made = false;
        if let Some(one) = reply {
            let twice = Twice::of(one);
            let ordered = one
                .copy
                .is_some_and(|copy| copy.placement() == Placement::Ordered);
            let name = |message: &str| list.seen.chat.streamed_as(message).to_owned();
            let riders = super::riders_of(one, &twice, name);
            for (shown, riders) in one.pieces.list.iter().zip(riders) {
                let block = block_of(shown);
                if !went.remove(&block) && self.unit((order, block)).is_some() {
                    // No place of a reply shows two things.
                    continue;
                }
                let holds = self.unit((order, block)).is_some_and(|unit| {
                    let stamp = unit.stamp.as_ref();
                    unit.riders == riders
                        && stamp.is_some_and(|stamp| stamp.holds(one, shown, &twice, ordered))
                });
                if holds && !stale(self, block) {
                    continue;
                }
                let stamp = Stamp::of(one, shown, &twice, ordered);
                self.build((order, block), list, Some(stamp), grows(shown), work, |b| {
                    b.piece(one, shown, &twice);
                    b.arrivals_of(&riders);
                });
                if let Some(unit) = self.unit_mut((order, block)) {
                    unit.riders = riders;
                }
                work.blocks += 1;
                made = true;
            }
            if let Some(copy) = one.copy.filter(|copy| copy.error.is_some()) {
                let held = self.unit((order, END));
                let holds = held.is_some_and(|unit| matches!(unit.stamp, Some(Stamp::End)));
                went.remove(&END);
                if !holds || stale(self, END) {
                    self.build((order, END), list, Some(Stamp::End), false, work, |b| {
                        b.failed(copy);
                    });
                    made = true;
                }
            }
        } else if let Some((message, older)) = list
            .find(&id, false)
            .and_then(|at| Some((list.message(at)?, at < list.older.len())))
        {
            went.remove(&0);
            let held = self.unit((order, 0));
            if held.is_none_or(|unit| unit.stamp.is_some()) || stale(self, 0) {
                self.build((order, 0), list, None, false, work, |b| {
                    b.stored(message, None, older);
                });
                work.messages += 1;
                made = true;
            }
        }
        made |= !went.is_empty();
        for block in went {
            self.swap((order, block), None, work);
        }
        if made {
            if let Some(piece) = self.pieces.get_mut(&order) {
                piece.place_note();
            }
            work.lay.insert(order);
        }
    }

    fn unit_mut(&mut self, (order, block): Place) -> Option<&mut Unit> {
        self.pieces.get_mut(&order)?.units.get_mut(&block)
    }

    fn unit(&self, (order, block): Place) -> Option<&Unit> {
        self.pieces.get(&order)?.units.get(&block)
    }

    /// Whether what messages above told is no longer what this unit was made
    /// with.
    fn told_otherwise(&self, place: Place) -> bool {
        self.unit(place).is_some_and(|unit| {
            let mut rooms = unit.rooms_asked.iter();
            let mut senders = unit.senders_asked.iter();
            rooms.any(|id| self.rooms.is_stale(place, id))
                || senders.any(|id| self.senders.is_stale(place, id))
        })
    }

    /// Makes one unit and puts it in the place of the one held there.
    fn build<'a>(
        &mut self,
        place: Place,
        list: &List<'a>,
        stamp: Option<Stamp>,
        growing: bool,
        work: &mut Work,
        what: impl for<'d> FnOnce(&mut Builder<'a, 'd>),
    ) {
        let seen = list.seen;
        let mut door = Noting {
            seen,
            place,
            newest: self.newest.as_deref(),
            rooms: &self.rooms,
            senders: &self.senders,
            noted: Noted::default(),
        };
        let mut made = Made::default();
        what(&mut Builder {
            as_set: AsSet {
                speaker: seen.identity.speaker,
                addressee: &seen.identity.addressee,
                prompts: seen.identity.prompts,
                ask_to: &seen.identity.ask_to,
                ask_cards: seen.ask_cards,
                chat: seen.key,
                has_transcript: true,
                zone: seen.zone,
                now: seen.now,
            },
            door: &mut door,
            made: &mut made,
            // Who a part is from is told by the message it is made for.
            origin: None,
            simple_row: false,
        });
        let mut noted = door.noted;
        let mut unit = Unit::new(made, &mut noted, growing);
        unit.stamp = stamp;
        if !unit.told.words.is_empty() {
            // Such words count as said to the person only where the Alfonso
            // has no tool to say them with.
            let says = Answer::Yes(self.says(seen));
            noted.asked.push((Question::Says, says));
        }
        self.swap(place, Some((unit, noted)), work);
    }

    /// Puts a unit in the place of the one held there, or takes that one
    /// out, and finds whom the difference reaches.
    fn swap(&mut self, place: Place, new: Option<(Unit, Noted)>, work: &mut Work) {
        let Some(piece) = self.pieces.get_mut(&place.0) else {
            return;
        };
        let old = piece.units.remove(&place.1).unwrap_or_default();
        for question in &old.asked {
            self.asked.forget(place, question);
        }
        for id in &old.rooms_asked {
            self.rooms.forget(place, id);
        }
        for id in &old.senders_asked {
            self.senders.forget(place, id);
        }
        let comes = new.is_some();
        let (mut unit, noted) = new.unwrap_or_default();
        let mut says = true;
        for (question, answer) in noted.asked {
            if let (Question::Says, Answer::Yes(answer)) = (&question, &answer) {
                says = *answer;
            }
            unit.asked.push(question.clone());
            work.again(self.asked.note(place, question, answer));
        }
        for (id, answer) in noted.rooms_asked {
            self.rooms.note(place, &id, answer);
            unit.rooms_asked.push(id);
        }
        for (id, answer) in noted.senders_asked {
            self.senders.note(place, &id, answer);
            unit.senders_asked.push(id);
        }
        work.look(self.rooms.tell(place, &old.told.rooms, &unit.told.rooms));
        work.look(
            self.senders
                .tell(place, &old.told.senders, &unit.told.senders),
        );

        self.swap_quotes(place, &old, &unit, work);
        self.swap_said(place, &old, &unit, says);
        if self.last_words.is_some_and(|spot| spot.place == place) {
            self.last_words = None;
        }
        if comes && let Some(piece) = self.pieces.get_mut(&place.0) {
            piece.units.insert(place.1, unit);
        }
    }

    fn swap_quotes(&mut self, place: Place, old: &Unit, new: &Unit, work: &mut Work) {
        let at = |nth: &u32| Spot { place, nth: *nth };
        for (nth, quoted) in &old.told.quotes {
            self.quoting.remove(&at(nth));
            work.quotes.remove(&at(nth));
            forget(&mut self.quotes_of, quoted, |spots| {
                spots.remove(&at(nth));
                spots.is_empty()
            });
        }
        for (nth, quoted) in &new.told.quotes {
            self.quoting.insert(at(nth), quoted.clone());
            let spots = self.quotes_of.entry(quoted.clone()).or_default();
            spots.insert(at(nth));
            work.quotes.insert(at(nth));
        }
        // Whether it is quoted once or by several decides for all of them.
        let quoted = |unit: &Unit| -> BTreeSet<String> {
            unit.told.quotes.iter().map(|(_, id)| id.clone()).collect()
        };
        for id in quoted(old).union(&quoted(new)) {
            work.quotes
                .extend(self.quotes_of.get(id).into_iter().flatten());
        }
        if old.told.written != new.told.written {
            for (nth, _) in &old.told.written {
                self.written.remove(&at(nth));
            }
            for (nth, id) in &new.told.written {
                self.written.insert(at(nth), id.clone());
            }
            // It decides for the quotes up to the person's next message.
            let from = Excluded(Spot { place, nth: 0 });
            let after = Spot {
                place,
                nth: u32::MAX,
            };
            let next = self.written.range((Excluded(after), Unbounded)).next();
            let end = next.map_or(Unbounded, |(next, _)| Included(*next));
            let quotes = self.quoting.range((from, end));
            work.quotes.extend(quotes.map(|(spot, _)| *spot));
        }
    }

    fn swap_said(&mut self, place: Place, old: &Unit, new: &Unit, says: bool) {
        let at = |nth: u32| Spot { place, nth };
        // An answer says something only if its card stands where it arrived,
        // which its thread decides.
        let said = |unit: &Unit, words: bool| -> BTreeSet<Spot> {
            let answer = |nth: u32| {
                let mut members = unit.told.members.iter();
                members.any(|(at, member)| *at == nth && matches!(member, Member::Answer(_)))
            };
            let slots = (0..).zip(&unit.slots);
            slots
                .filter(|(nth, slot)| match &slot.made {
                    Thing::Item(item) if slot.hand_off.is_none() => {
                        super::door::speaks(item, true)
                            && !answer(*nth)
                            && (words || !unit.told.words.contains(nth))
                    }
                    _ => false,
                })
                .map(|(nth, _)| at(nth))
                .collect()
        };
        for (nth, _) in &old.told.members {
            self.threads.remove(at(*nth));
        }
        for (nth, member) in &new.told.members {
            self.threads.put(at(*nth), member.clone());
        }
        // The old words may not have counted as said. To take back what
        // wasn't changes nothing.
        let (old, new) = (said(old, true), said(new, !says));
        for spot in old.difference(&new) {
            self.threads.unsay(*spot);
        }
        for spot in &new {
            self.threads.say(*spot);
        }
    }

    /// Works out what depends on what comes after a message.
    fn settle(&mut self, seen: &Seen, work: &mut Work) {
        let pieces = &self.pieces;
        let shows = self.threads.settle(|spot| {
            let unit = pieces
                .get(&spot.piece())
                .and_then(|piece| piece.units.get(&spot.place.1));
            let slot = unit.and_then(|unit| unit.slots.get(spot.nth as usize));
            slot.is_some_and(|slot| slot.hand_off != Some(HandOff::Sent))
        });
        for (spot, shows) in shows {
            let shown = match shows {
                Shows::Nothing => None,
                Shows::Card(card) => Some(Item::Ask(card)),
                Shows::Earlier(earlier) => match self.item(spot) {
                    Some(Item::AskReply(reply)) => Some(Item::AskReply(super::AskReplyCard {
                        earlier,
                        ..reply.clone()
                    })),
                    _ => continue,
                },
            };
            let shown = shown.map(|item| Thing::Item(Arc::new(item)));
            self.show(spot, shown, work);
        }

        for spot in std::mem::take(&mut work.quotes) {
            let Some(quoted) = self.quoting.get(&spot) else {
                continue;
            };
            // Only one of several answers to a message has to say what it
            // answers, unless other words of the person stand between.
            let alone = self.quotes_of.get(quoted).is_some_and(|all| all.len() == 1);
            let above = self.written.range(..spot).next_back();
            let stands = !alone || above.is_none_or(|(_, above)| above != quoted);
            let shown = self.slot(spot).map(|slot| slot.quoting(stands));
            self.show(spot, shown, work);
        }

        let last = self.last_words(seen);
        if last != self.last_words {
            for (spot, last) in [(self.last_words, false), (last, true)] {
                if let Some(spot) = spot {
                    let shown = self.slot(spot).map(|slot| slot.words(last));
                    self.show(spot, shown, work);
                }
            }
            self.last_words = last;
        }
    }

    /// The words of a reply being written that the chat ends on while the
    /// Alfonso works: more may come.
    fn last_words(&self, seen: &Seen) -> Option<Spot> {
        if !seen.live {
            return None;
        }
        let replies = self.replies().into_iter();
        let order = replies
            .filter(|order| self.pieces.get(order).is_some_and(Piece::shows))
            .max()?;
        let mut after = self.pieces.range((Excluded(order), Unbounded));
        if after.any(|(_, piece)| piece.shows()) {
            return None;
        }
        let units = self.pieces.get(&order)?.units.iter().rev();
        let (block, unit) = units.into_iter().find(|(_, unit)| unit.shows())?;
        let shown = unit.slots.iter().rposition(|slot| slot.shown.is_some())?;
        let nth = u32::try_from(shown).ok()?;
        unit.told.words.contains(&nth).then_some(Spot {
            place: (order, *block),
            nth,
        })
    }

    fn slot(&self, spot: Spot) -> Option<&unit::Slot> {
        self.unit(spot.place)?.slots.get(spot.nth as usize)
    }

    fn item(&self, spot: Spot) -> Option<&Item> {
        match &self.slot(spot)?.made {
            Thing::Item(item) => Some(item),
            Thing::Entry(_) => None,
        }
    }

    fn show(&mut self, spot: Spot, shown: Option<Thing>, work: &mut Work) {
        let piece = self.pieces.get_mut(&spot.piece());
        let unit = piece.and_then(|piece| piece.units.get_mut(&spot.place.1));
        if let Some(slot) = unit.and_then(|unit| unit.slot_mut(spot))
            && slot.show(shown)
        {
            work.lay.insert(spot.piece());
        }
    }

    /// Puts the parts of the messages that changed in the place of those
    /// they had.
    fn lay(&mut self, seen: &Seen, work: Work) -> Touched {
        for order in work.gone.iter().chain(&work.lay) {
            self.filled.remove(order);
        }
        // The messages between the same two that stay are laid out together.
        let mut gaps: Vec<(Option<Order>, Vec<Order>)> = Vec::new();
        for order in work.gone.union(&work.lay) {
            let above = self.filled.range(..order).next_back().map(|(at, _)| *at);
            match gaps.last_mut() {
                Some((same, orders)) if *same == above => orders.push(*order),
                _ => gaps.push((above, vec![*order])),
            }
        }
        if work.anew && gaps.is_empty() {
            gaps.push((None, Vec::new()));
        }
        let mut laid: Vec<Gap> = Vec::new();
        let mut counts: Vec<Vec<(Order, usize)>> = Vec::new();
        for (above, orders) in &gaps {
            let after = self
                .filled
                .range((above.map_or(Unbounded, Excluded), Unbounded));
            let below = after
                .into_iter()
                .next()
                .map(|(_, (first, _))| first.clone());
            let above = above.and_then(|above| self.filled.get(&above));
            let mut gap = Gap {
                above: above.map(|(_, last)| last.clone()),
                below,
                laid: Vec::new(),
            };
            let mut count = Vec::new();
            for order in orders {
                if let Some(piece) = self.pieces.get(order) {
                    let before = gap.laid.len();
                    piece.lay_out(seen.ask_cards, &mut gap.laid);
                    count.push((*order, gap.laid.len() - before));
                }
            }
            laid.push(gap);
            counts.push(count);
        }
        #[cfg_attr(not(any(test, feature = "test-support")), allow(unused_mut))]
        let (mut touched, keys) = self.parts.fit(&laid, seen.facts);
        drop(laid);
        for (keys, counts) in keys.into_iter().zip(counts) {
            let mut keys = keys.into_iter();
            for (order, count) in counts {
                let own: Vec<Arc<str>> = keys.by_ref().take(count).collect();
                if let (Some(first), Some(last)) = (own.first(), own.last()) {
                    self.filled.insert(order, (first.clone(), last.clone()));
                }
            }
        }
        #[cfg(any(test, feature = "test-support"))]
        {
            touched.messages = work.messages;
            touched.blocks = work.blocks;
        }
        touched
    }
}
