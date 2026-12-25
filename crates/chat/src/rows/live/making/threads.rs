//! An ask and its answers: which card stands in full, and which is a line.
//!
//! A thread is everything in the chat about one ask: the cards of the calls
//! that asked, the answers that arrived, and what the Alfonso added. What
//! each shows depends on the ones above it, and on whether anything was said
//! between an answer and the card it goes into. So a thread is worked out
//! whole, from its first member to its last, whenever one of them changes or
//! something is said, or no longer said, right above an answer.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Bound::{Excluded, Included, Unbounded};

use super::super::door::{Given, opens_ask};
use super::super::{AskCard, Opens};
use super::Spot;
use super::asks::forget;

/// One message's part in an ask.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Member {
    /// The Alfonso asked, and the ask has this id, where it is known.
    Card { ask: Option<String>, card: AskCard },
    /// The Alfonso added an entry to an ask.
    Added { ask: String },
    /// The person's answer arrived.
    Answer(Given),
}

/// What a member shows after its thread was worked out.
pub(super) enum Shows {
    Card(AskCard),
    /// The earlier card an added entry points to.
    Earlier(Option<(String, Opens)>),
    /// An answer whose card stands above.
    Nothing,
}

#[derive(Default)]
pub(super) struct Threads {
    members: BTreeMap<Spot, Member>,
    /// The members that name an ask, by its id.
    by_ask: HashMap<String, BTreeSet<Spot>>,
    /// The cards without an answer of their own, and the answers, by the
    /// question's words: until the record of the call that asked is read, an
    /// answer finds its card by them.
    asking: HashMap<String, BTreeSet<Spot>>,
    answering: HashMap<String, BTreeSet<Spot>>,
    answers: BTreeSet<Spot>,
    /// Where the person or the Alfonso says something, a full card where an
    /// answer arrived included.
    said: BTreeSet<Spot>,
    /// Members whose threads are to be worked out again.
    stale: BTreeSet<Spot>,
}

impl Member {
    fn ask(&self) -> Option<&str> {
        match self {
            Member::Card { ask, .. } => ask.as_deref(),
            Member::Added { ask } => Some(ask),
            Member::Answer(given) => Some(&given.ask),
        }
    }

    fn open_question(&self) -> Option<&str> {
        match self {
            Member::Card { card, .. } if card.answers.is_empty() => Some(&card.question),
            _ => None,
        }
    }
}

impl Threads {
    pub fn put(&mut self, spot: Spot, member: Member) {
        let index = |held: &mut HashMap<String, BTreeSet<Spot>>, key: &str| {
            held.entry(key.to_owned()).or_default().insert(spot);
        };
        if let Some(ask) = member.ask() {
            index(&mut self.by_ask, ask);
        }
        if let Some(question) = member.open_question() {
            index(&mut self.asking, question);
        }
        if let Member::Answer(given) = &member {
            index(&mut self.answering, &given.question);
            self.answers.insert(spot);
        }
        self.members.insert(spot, member);
        self.stale.insert(spot);
    }

    pub fn remove(&mut self, spot: Spot) {
        let Some(member) = self.members.get(&spot) else {
            return;
        };
        // Whoever stood in a thread with it stands in one without it now.
        let beside = self.beside(member);
        self.stale.extend(beside);
        let Some(member) = self.members.remove(&spot) else {
            return;
        };
        self.stale.remove(&spot);
        let drop = |held: &mut HashMap<String, BTreeSet<Spot>>, key: &str| {
            forget(held, key, |spots| {
                spots.remove(&spot);
                spots.is_empty()
            });
        };
        if let Some(ask) = member.ask() {
            drop(&mut self.by_ask, ask);
        }
        if let Some(question) = member.open_question() {
            drop(&mut self.asking, question);
        }
        if let Member::Answer(given) = &member {
            drop(&mut self.answering, &given.question);
            self.answers.remove(&spot);
            // Its card said something, if it stood there.
            self.unsay(spot);
        }
    }

    /// Something is said at `spot`, which decides for the answers from there
    /// to the next place where something is.
    pub fn say(&mut self, spot: Spot) {
        if self.said.insert(spot) {
            self.look_below(spot);
        }
    }

    pub fn unsay(&mut self, spot: Spot) {
        if self.said.remove(&spot) {
            self.look_below(spot);
        }
    }

    fn look_below(&mut self, spot: Spot) {
        let next = self.said.range((Excluded(spot), Unbounded)).next();
        let end = next.map_or(Unbounded, |next| Included(*next));
        let answers = self.answers.range((Excluded(spot), end));
        self.stale.extend(answers);
    }

    /// The members one step away from `member` in its thread.
    fn beside(&self, member: &Member) -> BTreeSet<Spot> {
        let same_ask = member.ask().and_then(|ask| self.by_ask.get(ask));
        let same_words = match member {
            Member::Answer(given) => self.asking.get(&given.question),
            _ => member
                .open_question()
                .and_then(|question| self.answering.get(question)),
        };
        same_ask
            .into_iter()
            .chain(same_words)
            .flatten()
            .copied()
            .collect()
    }

    /// Works out the threads that need it and gives what their members show.
    /// `says_aloud` says of an answer's place whether a card there counts as
    /// said in the chat: in a voice call's hand-off it doesn't.
    pub fn settle(&mut self, says_aloud: impl Fn(Spot) -> bool) -> BTreeMap<Spot, Shows> {
        let mut shows = BTreeMap::new();
        while !self.stale.is_empty() {
            let mut thread = BTreeSet::new();
            while let Some(spot) = self.stale.pop_first() {
                if let Some(member) = self.members.get(&spot)
                    && thread.insert(spot)
                {
                    let beside = self.beside(member);
                    self.stale
                        .extend(beside.into_iter().filter(|spot| !thread.contains(spot)));
                }
            }
            self.work_out(&thread, &says_aloud, &mut shows);
            // A card that came or went where an answer arrived may stand
            // between another ask and its answer. Those further down in the
            // same run have seen it already.
        }
        shows
    }

    /// Goes over whole threads from the top, several at once: one answer's
    /// card can stand between another ask and its answer.
    fn work_out(
        &mut self,
        thread: &BTreeSet<Spot>,
        says_aloud: &impl Fn(Spot) -> bool,
        shows: &mut BTreeMap<Spot, Shows>,
    ) {
        // The cards so far as they stand, and where each ask was last
        // answered or asked.
        let mut cards: BTreeMap<Spot, AskCard> = BTreeMap::new();
        let mut asked: HashMap<String, Spot> = HashMap::new();
        for spot in thread {
            // Seen from here on, whatever above changed on the way.
            self.stale.remove(spot);
            match self.members.get(spot).cloned() {
                None => {}
                Some(Member::Card { ask, card }) => {
                    cards.insert(*spot, card);
                    if let Some(ask) = ask {
                        asked.insert(ask, *spot);
                    }
                }
                Some(Member::Added { ask }) => {
                    let card = asked.get(&ask).and_then(|spot| cards.get(spot));
                    let earlier = card.and_then(|card| opens_ask(card, &ask));
                    shows.insert(*spot, Shows::Earlier(earlier));
                }
                Some(Member::Answer(given)) => {
                    let by_words = || {
                        let mut cards = cards.iter().rev();
                        cards.find(|(_, card)| given.may_answer(card))
                    };
                    let card = asked.get(&given.ask).copied();
                    let card = card.or_else(|| by_words().map(|(spot, _)| *spot));
                    // A card is said itself, so nothing was said since if it
                    // is the last thing said.
                    let since = self.said.range(..spot).next_back();
                    let quiet = card.filter(|card| since.is_none_or(|since| since <= card));
                    let ask = given.ask.clone();
                    if let Some(card) = quiet {
                        if let Some(held) = cards.get_mut(&card) {
                            given.onto(held);
                        }
                        asked.insert(ask, card);
                        shows.insert(*spot, Shows::Nothing);
                        self.unsay(*spot);
                    } else {
                        let earlier = card.and_then(|card| cards.get_mut(&card));
                        let full = given.apart(earlier);
                        cards.insert(*spot, full);
                        asked.insert(ask, *spot);
                        if says_aloud(*spot) {
                            self.say(*spot);
                        }
                    }
                }
            }
        }
        let cards = cards.into_iter();
        shows.extend(cards.map(|(spot, card)| (spot, Shows::Card(card))));
    }
}
