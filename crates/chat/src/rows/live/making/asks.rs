//! Who asked what, and with which answer it was made.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::Hash;
use std::ops::Bound::{Excluded, Included, Unbounded};

use super::super::door::{Door, Given, Sender};
use super::super::{AskCard, AskState, Item, Opens, Recipient, Rode};
use super::threads::Member;
use super::{Kind, Place, Seen};
use crate::context::MessageState;
use crate::notices::NoticeRecord;
use crate::transcript::{Message, hand_off_words};
use crate::wake::WakeRecord;

/// A question whose answer can change while the message that asked it stays
/// as it is.
///
/// What the transcript keeps of a message beside it (its records, its name
/// on the display stream, its turn's report) isn't here: only the message
/// itself asks for it, and the transcript names the message as changed. What
/// other messages told is in [`Nearest`], since there the place counts.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Question {
    Name(String),
    /// The call, and whether it failed.
    Standing(String, bool),
    /// The call, and the sent message's id as its own reply gives it.
    Recipient(String, Option<String>),
    Mark(String),
    CameWith(String),
    Newest(String),
    /// Whether the Alfonso speaks with `say`.
    Says,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Answer {
    Name(Option<String>),
    Standing(AskState),
    Recipient(Option<Recipient>),
    Mark(Option<MessageState>),
    /// Never compared: the transcript says when it changed.
    CameWith,
    Yes(bool),
}

impl Question {
    /// Whether it is a question of this kind to the app, about `of` if given.
    fn is(&self, kind: Kind, of: Option<&str>) -> bool {
        let (own, about) = match self {
            Question::Name(agent) => (Kind::Name, agent),
            Question::Standing(call, _) => (Kind::Standing, call),
            Question::Recipient(call, _) => (Kind::Recipient, call),
            Question::Mark(message) => (Kind::Mark, message),
            Question::CameWith(_) | Question::Newest(_) | Question::Says => return false,
        };
        own == kind && of.is_none_or(|of| about == of)
    }

    /// The first question there can be of this kind about `of`.
    fn first(kind: Kind, of: &str) -> Question {
        let of = of.to_owned();
        match kind {
            Kind::Name => Question::Name(of),
            Kind::Standing => Question::Standing(of, false),
            Kind::Recipient => Question::Recipient(of, None),
            Kind::Mark => Question::Mark(of),
        }
    }

    /// What the app answers now. None for a question that isn't for it.
    pub fn ask(&self, seen: &Seen) -> Option<Answer> {
        let app = seen.outside;
        Some(match self {
            Question::Name(agent) => Answer::Name(app.name(agent)),
            Question::Standing(call, failed) => Answer::Standing(app.standing(call, *failed)),
            Question::Recipient(call, sent) => {
                Answer::Recipient(app.recipient(call, sent.as_deref()))
            }
            Question::Mark(message) => Answer::Mark(app.mark(message).cloned()),
            Question::CameWith(_) | Question::Newest(_) | Question::Says => return None,
        })
    }
}

/// The questions the chat asked, each with its last answer and who asked it.
#[derive(Default)]
pub(super) struct Asked {
    by: BTreeMap<Question, (Answer, BTreeSet<Place>)>,
}

impl Asked {
    /// Notes that the unit at `place` asked, and gives the others that were
    /// made with another answer.
    pub fn note(&mut self, place: Place, question: Question, answer: Answer) -> Vec<Place> {
        let (held, by) = self
            .by
            .entry(question)
            .or_insert_with(|| (answer.clone(), BTreeSet::new()));
        let mut stale = Vec::new();
        if *held != answer {
            *held = answer;
            stale.extend(by.iter().copied().filter(|other| *other != place));
        }
        by.insert(place);
        stale
    }

    pub fn forget(&mut self, place: Place, question: &Question) {
        if let Some((_, by)) = self.by.get_mut(question) {
            by.remove(&place);
            if by.is_empty() {
                self.by.remove(question);
            }
        }
    }

    /// Takes a new answer and gives who asked for it, if it is another one.
    pub fn answer(&mut self, question: &Question, answer: Answer) -> Vec<Place> {
        match self.by.get_mut(question) {
            Some((held, by)) if *held != answer => {
                *held = answer;
                by.iter().copied().collect()
            }
            _ => Vec::new(),
        }
    }

    pub fn who_asked(&self, question: &Question) -> Vec<Place> {
        let by = self.by.get(question).map(|(_, by)| by);
        by.into_iter().flatten().copied().collect()
    }

    /// The questions of this kind that were asked, about `of` if given.
    pub fn of_kind(&self, kind: Kind, of: Option<&str>) -> Vec<Question> {
        let from = Question::first(kind, of.unwrap_or_default());
        let asked = self.by.range(from..).map(|(question, _)| question);
        let asked = asked.take_while(|question| question.is(kind, of));
        asked.cloned().collect()
    }
}

/// What messages told about things by their id, and who asked for it. The
/// answer is what the nearest message above told.
///
/// A place that tells something and asks for the same is taken to ask first:
/// whoever told it before asking needs no answer from outside.
pub(super) struct Nearest<V> {
    told: HashMap<String, BTreeMap<Place, V>>,
    asked: HashMap<String, BTreeMap<Place, Option<V>>>,
}

impl<V> Default for Nearest<V> {
    fn default() -> Self {
        Self {
            told: HashMap::new(),
            asked: HashMap::new(),
        }
    }
}

impl<V: Clone + PartialEq> Nearest<V> {
    pub fn above(&self, id: &str, place: Place) -> Option<&V> {
        let told = self.told.get(id)?;
        told.range(..place).next_back().map(|(_, value)| value)
    }

    /// The unit at `place` tells `new` now and no longer `old`. Gives the
    /// units below that may have asked for what differs.
    pub fn tell(&mut self, place: Place, old: &[(String, V)], new: &[(String, V)]) -> Vec<Place> {
        let mut looks = Vec::new();
        let ids: BTreeSet<&String> = old.iter().chain(new).map(|(id, _)| id).collect();
        for id in ids {
            // A unit that tells a thing twice is known by the last.
            let last = |told: &[(String, V)]| {
                let one = told.iter().rev().find(|(other, _)| other == id);
                one.map(|(_, value)| value.clone())
            };
            let value = last(new);
            if value == last(old) {
                continue;
            }
            let told = self.told.entry(id.clone()).or_default();
            match value {
                Some(value) => told.insert(place, value),
                None => told.remove(&place),
            };
            let next = told.range((Excluded(place), Unbounded)).next();
            let end = next.map_or(Unbounded, |(next, _)| Included(*next));
            if told.is_empty() {
                self.told.remove(id);
            }
            if let Some(asked) = self.asked.get(id) {
                let below = asked.range((Excluded(place), end));
                looks.extend(below.map(|(asker, _)| *asker));
            }
        }
        looks
    }

    pub fn note(&mut self, place: Place, id: &str, answer: Option<V>) {
        let asked = self.asked.entry(id.to_owned()).or_default();
        asked.insert(place, answer);
    }

    pub fn forget(&mut self, place: Place, id: &str) {
        forget(&mut self.asked, id, |asked| {
            asked.remove(&place);
            asked.is_empty()
        });
    }

    /// Whether the unit at `place` was made with another answer.
    pub fn is_stale(&self, place: Place, id: &str) -> bool {
        let asked = self.asked.get(id).and_then(|asked| asked.get(&place));
        asked.is_some_and(|answer| answer.as_ref() != self.above(id, place))
    }
}

#[cfg(test)]
impl<V> Nearest<V> {
    /// Whether anyone was told something, and whether anyone asks for what
    /// was told twice.
    pub fn uses(&self) -> (bool, bool) {
        let answered = |asked: &BTreeMap<Place, Option<V>>| asked.values().any(Option::is_some);
        let twice = |id: &String| self.told.get(id).is_some_and(|told| told.len() > 1);
        let mut asked = self.asked.iter().filter(|(_, asked)| answered(asked));
        let any = asked.clone().next().is_some();
        (any, asked.any(|(id, _)| twice(id)))
    }
}

/// Changes what is held for `key`, and lets the entry go if `change` says
/// that nothing is left in it.
pub(super) fn forget<K, V, Q>(
    held: &mut HashMap<K, V>,
    key: &Q,
    change: impl FnOnce(&mut V) -> bool,
) where
    K: Borrow<Q> + Hash + Eq,
    Q: Hash + Eq + ?Sized,
{
    if held.get_mut(key).is_some_and(change) {
        held.remove(key);
    }
}

/// The door of a message made alone: it answers from what the chat holds, and
/// notes each question with its answer.
pub(super) struct Noting<'a, 'd> {
    pub seen: &'a Seen<'a>,
    pub place: Place,
    pub newest: Option<&'d str>,
    pub rooms: &'d Nearest<String>,
    pub senders: &'d Nearest<Sender>,
    pub noted: Noted,
}

/// What one unit asked and told while it was made.
#[derive(Default)]
pub(super) struct Noted {
    pub asked: Vec<(Question, Answer)>,
    pub rooms_asked: Vec<(String, Option<String>)>,
    pub senders_asked: Vec<(String, Option<Sender>)>,
    pub rooms_told: Vec<(String, String)>,
    pub senders_told: Vec<(String, Sender)>,
    /// Cards of asks, answers and what was added to an ask, each with the id
    /// of its row.
    pub members: Vec<(String, Member)>,
}

impl Noted {
    fn note(&mut self, question: Question, answer: Answer) {
        if self.asked.iter().all(|(asked, _)| *asked != question) {
            self.asked.push((question, answer));
        }
    }
}

/// What the unit told itself so far, or else what stands above it, noted.
fn nearest<V: Clone + PartialEq>(
    id: &str,
    place: Place,
    told: &[(String, V)],
    above: &Nearest<V>,
    asked: &mut Vec<(String, Option<V>)>,
) -> Option<V> {
    if let Some((_, own)) = told.iter().rev().find(|(own, _)| own == id) {
        return Some(own.clone());
    }
    let answer = above.above(id, place).cloned();
    if asked.iter().all(|(other, _)| other != id) {
        asked.push((id.to_owned(), answer.clone()));
    }
    answer
}

impl<'a> Door<'a> for Noting<'a, '_> {
    fn name(&mut self, agent: &str) -> Option<String> {
        let name = self.seen.outside.name(agent);
        let question = Question::Name(agent.to_owned());
        self.noted.note(question, Answer::Name(name.clone()));
        name
    }

    fn standing(&mut self, call: &str, failed: bool) -> AskState {
        let state = self.seen.outside.standing(call, failed);
        let question = Question::Standing(call.to_owned(), failed);
        self.noted.note(question, Answer::Standing(state.clone()));
        state
    }

    fn recipient(&mut self, call: &str, sent: Option<&str>) -> Option<Recipient> {
        let found = self.seen.outside.recipient(call, sent);
        let question = Question::Recipient(call.to_owned(), sent.map(str::to_owned));
        self.noted.note(question, Answer::Recipient(found.clone()));
        found
    }

    fn mark(&mut self, message: &str) -> Option<&'a MessageState> {
        let state = self.seen.outside.mark(message);
        let question = Question::Mark(message.to_owned());
        self.noted.note(question, Answer::Mark(state.cloned()));
        state
    }

    fn woke(&mut self, message: &str) -> Option<&'a WakeRecord> {
        self.seen.chat.wakes.get(message)?.as_ref()
    }

    fn notice_record(&mut self, message: &str) -> Option<&'a NoticeRecord> {
        self.seen.chat.notice_records.get(message)?.as_ref()
    }

    fn said_on_call(&mut self, message: &Message) -> Option<&'a str> {
        hand_off_words(&self.seen.chat.notice_records, message)
    }

    fn came_with(&mut self, call: &str) -> Option<&'a [Rode]> {
        let question = Question::CameWith(call.to_owned());
        self.noted.note(question, Answer::CameWith);
        self.seen.chat.notices.get(call).map(Vec::as_slice)
    }

    fn turn_said(&mut self, message: &str) -> Option<bool> {
        self.seen.chat.turn_said(message)
    }

    fn streamed_as(&mut self, message: &str) -> String {
        self.seen.chat.streamed_as(message).to_owned()
    }

    fn newest(&mut self, message: &str) -> bool {
        let newest = self.newest == Some(message);
        let question = Question::Newest(message.to_owned());
        self.noted.note(question, Answer::Yes(newest));
        newest
    }

    fn room(&mut self, id: &str) -> Option<String> {
        let noted = &mut self.noted;
        let (told, asked) = (&noted.rooms_told, &mut noted.rooms_asked);
        nearest(id, self.place, told, self.rooms, asked)
    }

    fn names_room(&mut self, id: String, name: String) {
        self.noted.rooms_told.push((id, name));
    }

    fn sender_of(&mut self, message: &str) -> Option<Sender> {
        let noted = &mut self.noted;
        let (told, asked) = (&noted.senders_told, &mut noted.senders_asked);
        nearest(message, self.place, told, self.senders, asked)
    }

    fn arrived_from(&mut self, message: &str, sender: Sender) {
        self.noted.senders_told.push((message.to_owned(), sender));
    }

    // What the cards and answers of one ask show is worked out from all of
    // them together (`threads.rs`), so here each is put down as if it stood
    // alone.

    fn asked(&mut self, _: usize, ask: Option<String>, card: &AskCard) {
        let member = Member::Card {
            ask,
            card: card.clone(),
        };
        self.noted.members.push((card.id.clone(), member));
    }

    fn earlier(&mut self, _: &[Item], row: &str, ask: &str) -> Option<(String, Opens)> {
        let member = Member::Added {
            ask: ask.to_owned(),
        };
        self.noted.members.push((row.to_owned(), member));
        None
    }

    fn answered(&mut self, _: &mut [Item], given: Given) -> Option<AskCard> {
        let member = Member::Answer(given.clone());
        self.noted.members.push((given.id.clone(), member));
        Some(given.apart(None))
    }
}
