//! What a message's items need from outside the message.
//!
//! A [`Builder`](super::Builder) makes the items of one message. Whatever it
//! needs to know besides that message is a question it asks its [`Door`].
//! [`Running`] answers from what the messages before told, for a chat made
//! from the top. The chat made message by message ([`super::making`])
//! answers from what it holds, and notes who asked what, so that a new
//! answer makes only those messages again.

use std::collections::HashMap;
use std::sync::Arc;

use super::{AskState, Held, Marks};
use crate::ask_calls::{Recipient, Standing};
use crate::context::MessageState;
use crate::notices::{Notice as Rode, NoticeRecord};
use crate::rows::items::{AskCard, Item, Opens};
use crate::transcript::{Message, Transcript, hand_off_words};
use crate::wake::WakeRecord;
use crate::words;

/// Answers a message's questions about everything outside it.
///
/// `'a` is how long the chat's own data is held for.
pub(super) trait Door<'a> {
    /// An Alfonso's name, by its id.
    fn name(&mut self, agent: &str) -> Option<String>;
    /// How the ask stands that this call filed ([`super::AskStanding`]).
    fn standing(&mut self, call: &str, failed: bool) -> AskState;
    /// Whom this reply went to ([`super::ReplyRecipient`]).
    fn recipient(&mut self, call: &str, sent: Option<&str>) -> Option<Recipient>;
    /// What Magic Context last said of the message.
    fn mark(&mut self, message: &str) -> Option<&'a MessageState>;

    /// What woke the Alfonso with this message, as recorded.
    fn woke(&mut self, message: &str) -> Option<&'a WakeRecord>;
    /// The record of the module's notice that this message is.
    fn notice_record(&mut self, message: &str) -> Option<&'a NoticeRecord>;
    /// What the person said on the call that this message hands off.
    fn said_on_call(&mut self, message: &Message) -> Option<&'a str>;
    /// What came with the call's result.
    fn came_with(&mut self, call: &str) -> Option<&'a [Rode]>;
    /// Whether the turn this message ended said anything through `say`.
    fn turn_said(&mut self, message: &str) -> Option<bool>;
    /// The name the message first streamed under ([`Transcript::streamed_as`]).
    fn streamed_as(&mut self, message: &str) -> String;
    /// Whether it is the Alfonso's newest message while it works.
    fn newest(&mut self, message: &str) -> bool;

    /// The room's name, as the last notice before this place gave it.
    fn room(&mut self, id: &str) -> Option<String>;
    fn names_room(&mut self, id: String, name: String);
    /// Who sent the message with this id, by name and agent id, as the last
    /// arrival of it before this place says.
    fn sender_of(&mut self, message: &str) -> Option<Sender>;
    fn arrived_from(&mut self, message: &str, sender: Sender);

    /// `card` is about to be put at `at` among the items: a question the
    /// Alfonso asked, whose ask has this id where that is known.
    fn asked(&mut self, at: usize, ask: Option<String>, card: &AskCard);
    /// The question of `ask` and what its card opens, for the row `row` of an
    /// entry the Alfonso added to it, where the chat holds that card.
    fn earlier(&mut self, items: &[Item], row: &str, ask: &str) -> Option<(String, Opens)>;
    /// The person answered an ask. Gives the card to put where the answer
    /// arrived, if one stands there.
    fn answered(&mut self, items: &mut [Item], given: Given) -> Option<AskCard>;
}

/// Who sent a message: its name, and its agent id where it gives one.
pub(super) type Sender = (String, Option<String>);

/// The person's answer to an ask, as it arrived in the chat.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Given {
    pub ask: String,
    pub question: String,
    pub answer: String,
    /// The id of the card that stands where the answer arrived.
    pub id: String,
    pub page: Arc<words::Page>,
}

impl Given {
    /// The answer names its ask, so the card opens it even before the
    /// record of the call that filed it is read. How it ended is the
    /// dialog's to read: the row says only that it was answered.
    fn opens(&self, answers: &[(Option<String>, String)]) -> Opens {
        let row = Standing::Checking.closed_row(&self.ask, &self.question);
        Opens {
            ask: row.id,
            outcome: row.outcome,
            answer: answers.first().map(|(_, answer)| answer.clone()),
            closed_at: row.closed_at,
        }
    }

    /// Whether `card` can be the one it answers, going by the question's
    /// words alone.
    pub fn may_answer(&self, card: &AskCard) -> bool {
        card.question == self.question && card.answers.is_empty() && !card.stub
    }

    /// Puts the answer into the card that asked.
    pub fn onto(self, card: &mut AskCard) {
        // The ask itself may have given the answer already, and gives a
        // form's answers where this record only counts them.
        if card.answers.is_empty() {
            card.answers = vec![(None, self.answer.clone())];
        }
        card.open = Some(false);
        // A card that knew its ask as waiting keeps the id and no longer
        // opens it to answer.
        if card.opens.as_ref().is_none_or(|opens| opens.closed_at == 0) {
            card.opens = Some(self.opens(&card.answers));
        }
        card.wake_words = Some(self.page);
    }

    /// A card of its own, where the answer arrived. The card before it, if
    /// the chat holds one, becomes one line and gives its answers to this.
    pub fn apart(self, earlier: Option<&mut AskCard>) -> AskCard {
        let mut answers = vec![(None, self.answer.clone())];
        let mut count = None;
        if let Some(card) = earlier {
            card.stub = true;
            card.open = Some(false);
            if !card.answers.is_empty() {
                answers = std::mem::take(&mut card.answers);
            }
            count = card.count.clone();
        }
        AskCard {
            opens: Some(self.opens(&answers)),
            id: self.id,
            wake_words: Some(self.page),
            question: self.question,
            stub: false,
            count,
            answers,
            open: Some(false),
            stands: String::new(),
        }
    }
}

/// The question of the card and what it opens, if that is `ask`.
pub(super) fn opens_ask(card: &AskCard, ask: &str) -> Option<(String, Opens)> {
    let opens = card.opens.as_ref().filter(|opens| opens.ask == ask)?;
    Some((card.question.clone(), opens.clone()))
}

/// What the messages so far told the ones after them.
#[derive(Clone, Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(super) struct Told {
    /// A room's name by its id, as the notices that carry its posts write
    /// it.
    rooms: HashMap<String, String>,
    /// Who sent each message this Alfonso received, by the message's id: a
    /// reply names only the id it answers. Only an arrival that names its
    /// sender is kept, by name and by agent id where it gives one.
    sender_of: HashMap<String, Sender>,
    /// Where each ask's card stands in full, as the item's place, by the
    /// ask's id, for the asks whose id is known.
    asked: HashMap<String, usize>,
}

/// The door of a chat made from the top: the messages come in their order,
/// so what they told so far is what stands before the next one.
pub(super) struct Running<'a, 'd> {
    pub held: &'a Held<'a>,
    pub transcript: Option<&'a Transcript>,
    pub name_of: &'a dyn Fn(&str) -> Option<String>,
    pub marks: Option<&'a Marks<'a>>,
    /// Whether the Alfonso speaks with `say`.
    pub says: bool,
    pub newest: Option<&'a str>,
    pub told: &'d mut Told,
}

impl<'a> Door<'a> for Running<'a, '_> {
    fn name(&mut self, agent: &str) -> Option<String> {
        (self.name_of)(agent)
    }

    fn standing(&mut self, call: &str, failed: bool) -> AskState {
        (self.held.standing)(call, failed)
    }

    fn recipient(&mut self, call: &str, sent: Option<&str>) -> Option<Recipient> {
        (self.held.recipient)(call, sent)
    }

    fn mark(&mut self, message: &str) -> Option<&'a MessageState> {
        let marks = self.marks?;
        marks.states.state(&marks.session, message)
    }

    fn woke(&mut self, message: &str) -> Option<&'a WakeRecord> {
        self.held.wakes.get(message)?.as_ref()
    }

    fn notice_record(&mut self, message: &str) -> Option<&'a NoticeRecord> {
        self.held.notice_records.get(message)?.as_ref()
    }

    fn said_on_call(&mut self, message: &Message) -> Option<&'a str> {
        hand_off_words(self.held.notice_records, message)
    }

    fn came_with(&mut self, call: &str) -> Option<&'a [Rode]> {
        self.held.rode.get(call).map(Vec::as_slice)
    }

    fn turn_said(&mut self, message: &str) -> Option<bool> {
        self.transcript?.turn_said(message)
    }

    fn streamed_as(&mut self, message: &str) -> String {
        match self.transcript {
            Some(chat) => chat.streamed_as(message).to_owned(),
            None => message.to_owned(),
        }
    }

    fn newest(&mut self, message: &str) -> bool {
        self.newest == Some(message)
    }

    fn room(&mut self, id: &str) -> Option<String> {
        self.told.rooms.get(id).cloned()
    }

    fn names_room(&mut self, id: String, name: String) {
        self.told.rooms.insert(id, name);
    }

    fn sender_of(&mut self, message: &str) -> Option<Sender> {
        self.told.sender_of.get(message).cloned()
    }

    fn arrived_from(&mut self, message: &str, sender: Sender) {
        self.told.sender_of.insert(message.to_owned(), sender);
    }

    fn asked(&mut self, at: usize, ask: Option<String>, _: &AskCard) {
        if let Some(ask) = ask {
            self.told.asked.insert(ask, at);
        }
    }

    fn earlier(&mut self, items: &[Item], _: &str, ask: &str) -> Option<(String, Opens)> {
        match &items[*self.told.asked.get(ask)?] {
            Item::Ask(card) => opens_ask(card, ask),
            _ => None,
        }
    }

    /// An answer is in its ask's card, and the card stands in full once.
    /// While nothing was said since the question, that is where the Alfonso
    /// asked. After other words, the card stands in full where the answer
    /// was given, and where the Alfonso asked it is one line.
    fn answered(&mut self, items: &mut [Item], given: Given) -> Option<AskCard> {
        // Its card by the ask's id, once the record of the call that filed
        // it is read. Until then, the newest card with the question's
        // words and no answer.
        let at = self.told.asked.get(&given.ask).copied().or_else(|| {
            items
                .iter()
                .rposition(|item| matches!(item, Item::Ask(card) if given.may_answer(card)))
        });
        let since_spoken = at.is_some_and(|at| {
            let since = &items[at + 1..];
            since.iter().any(|item| speaks(item, self.says))
        });
        let ask = given.ask.clone();
        let card = at.and_then(|at| match &mut items[at] {
            Item::Ask(card) => Some(card),
            _ => None,
        });
        match at {
            Some(at) if !since_spoken => {
                if let Some(card) = card {
                    given.onto(card);
                }
                self.told.asked.insert(ask, at);
                None
            }
            _ => {
                let card = given.apart(card);
                // A later answer to the same ask, as a form's next round
                // brings, finds the card here.
                self.told.asked.insert(ask, items.len());
                Some(card)
            }
        }
    }
}

/// Whether the person or the Alfonso says something with `item`, so that an
/// answer after it no longer goes into a card before it. The plain words of
/// an Alfonso that `says` things with its tool are said to nobody.
pub(super) fn speaks(item: &Item, says: bool) -> bool {
    match item {
        Item::User(_) | Item::Said(_) | Item::Ask(_) | Item::AskReply(_) => true,
        Item::Reply(_) => !says,
        _ => false,
    }
}
