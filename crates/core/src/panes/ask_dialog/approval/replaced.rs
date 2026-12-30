//! An open page of a card that a newer card replaces.
//!
//! A request can grow while it waits for the person: whoever asks then files
//! a new card that names the old one, and withdraws the old one. The old card
//! leaves the list first, so for a moment there is no card at all. An open
//! page says nothing during that moment, takes no answer, and then goes over
//! to the new card. Only when no new card comes does it say that the request
//! is over.

use std::time::{Duration, Instant};

use crate::panes::ask_dialog::NO_LONGER_WAITING;
use crate::wire::asks::Refused;
use crate::wire::consent::{Approvals, WITHDRAWN_FIRST};

/// How long the page of a withdrawn card waits for the card that replaces it
/// before it says that the request is over.
pub const WAIT: Duration = Duration::from_secs(1);

/// The line over a card that took the place of the one the person had open.
pub const CHANGED: &str = "This request changed while you had it open. Please look again.";

/// The same line when the person had answered the old card, and the service
/// said that the answer came too late.
pub const CHANGED_BEFORE_ANSWER: &str =
    "This request changed before your answer arrived, so nothing was decided. Please look again.";

/// The page of a card that its requester withdrew and that nothing replaced.
/// "Answered or ended" would leave open whether somebody decided it.
pub const WITHDRAWN: &str =
    "This request ended without an answer. If it\u{2019}s still needed, a new one comes for it.";

/// Where the person's own answer to the open card stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    /// None was given, or the page has said what became of it.
    #[default]
    None,
    /// It is on its way. The page belongs to the old card until it is back.
    OnItsWay,
    /// The service said that the card was withdrawn before the answer.
    TooLate,
    /// Its reply was lost, so nobody can say here whether it counted. The
    /// page says so and stays.
    Unsure,
}

impl Answer {
    /// Where the answer stands once a reply to it was read: `refused` is why
    /// it was turned away, if it was.
    pub fn read(refused: Option<&Refused>) -> Self {
        match refused {
            Some(refused) if refused.closed && refused.reason == WITHDRAWN_FIRST => Self::TooLate,
            // What the page says when the card is gone by the time it looks
            // for what became of an answer whose reply was lost.
            Some(refused) if refused.closed && refused.reason == NO_LONGER_WAITING => Self::Unsure,
            _ => Self::None,
        }
    }
}

/// What the open page of a card does now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// The card still waits on its list.
    Listed,
    /// The card was withdrawn: the page stays as it is, takes no answer and
    /// says nothing, until the time given or, with none, until the answer on
    /// its way is back.
    Waits(Option<Instant>),
    /// This card takes the open one's place.
    Goes(String),
    /// The page says that the request is over.
    Over,
}

/// The open page of a card, as far as going over to another card goes.
pub struct Page<'a> {
    pub id: &'a str,
    /// The paired computer whose card it is; none for this computer's own.
    pub computer: Option<&'a str>,
    pub answer: Answer,
    /// Since when the page has waited for a replacement.
    pub since: Option<Instant>,
    /// The page already says that the request is over.
    pub told: bool,
}

/// What `page` does at `now`, with the cards of every list in `approvals`.
pub fn next(page: &Page<'_>, approvals: &Approvals, now: Instant) -> Next {
    if approvals.held_on(page.id, page.computer) {
        return Next::Listed;
    }
    let withdrawn = !page.told && approvals.was_withdrawn(page.id, page.computer);
    match page.answer {
        Answer::OnItsWay if withdrawn => return Next::Waits(None),
        Answer::OnItsWay | Answer::Unsure => return Next::Over,
        Answer::None | Answer::TooLate => {}
    }
    if let Some(card) = approvals.replacement(page.id, page.computer) {
        return Next::Goes(card.id.clone());
    }
    let until = page.since.unwrap_or(now) + WAIT;
    if withdrawn && now < until {
        Next::Waits(Some(until))
    } else {
        Next::Over
    }
}

/// The line over the card that takes the open one's place: `answer` is where
/// the answer to the open card stands, `unread` the line it still showed. A
/// request that changes twice in a row still says that the answer to its
/// first card came too late.
pub fn line(answer: Answer, unread: Option<&'static str>) -> &'static str {
    match unread {
        Some(CHANGED_BEFORE_ANSWER) => CHANGED_BEFORE_ANSWER,
        _ if answer == Answer::TooLate => CHANGED_BEFORE_ANSWER,
        _ => CHANGED,
    }
}

#[cfg(test)]
mod tests;
