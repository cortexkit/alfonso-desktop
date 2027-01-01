//! The temporary preview on an open approval card: a text Approvals keeps
//! in memory only, such as the Mail draft an agent asks to create, which the
//! card shows before it can be allowed. The wire is
//! [`crate::wire::consent::transient_preview`]; these are the rules of one
//! opening of the card around it.
//!
//! The text is read once for an opening, and only while the card is in
//! sight in the window the person is using: the app says so by giving a
//! [`Preview::ask`] the place the open is made from (`B`: the window and
//! its opening of the card, the computer that filed the card and the
//! connections to it). A reply is shown only while that place is the same;
//! anything else drops it. The text goes as soon as the window stops being
//! active, the card is covered or closed, the place changes, or the card
//! changes or expires; coming back opens it afresh. An open that failed is
//! not tried again until the person presses Try again. A card that changed
//! under its text says so and stays that way until the person opens the
//! card again or comes back to it, and a card whose text Approvals no longer
//! gives, because it changed, is not read again until the list shows it anew
//! ([`Refused`]). An Allow refused over the text it carried has the text read
//! afresh, once.
//!
//! Allow stays off until the text is shown whole for this very opening;
//! Decline never waits for it.

use std::collections::BTreeMap;

use card_words::{Reader, Text};
use sentences::Language;

use crate::wire::consent::Card;
use crate::wire::consent::transient_preview::{
    Hold, Marker, OpenFailed, Opened, Refusal, Reply, Ticket,
};

/// What the card shows while its text is being opened.
pub const OPENING: &str = "Opening the preview\u{2026}";
/// What the card shows when its text couldn't be opened.
pub const FAILED: &str = "The preview couldn\u{2019}t be opened. Nothing was approved.";
/// What the card shows when it changed under the text it had opened.
pub const CHANGED: &str = "This request changed. Review it again.";
/// The control that opens a text that failed to open once more.
pub const TRY_AGAIN: &str = "Try again";
/// Said after the text's label, over the text.
pub const SHOWN_HERE: &str = "shown only on this computer while open";

/// What a person reading an untranslated preview needs to know in their own
/// language. In English the preview already includes these sentences.
pub fn notes(card: &Card, language: Language) -> Vec<String> {
    let Some((served, module)) = card.preview_wording() else {
        return Vec::new();
    };
    let reader = Reader {
        language,
        names: &(),
    };
    let Some(words) = card_words::read(served, module, &reader) else {
        return Vec::new();
    };
    (0..)
        .map_while(|at| words.preview_note(at))
        .filter_map(|note| match note {
            Text::Ours(paragraphs) => Some(paragraphs),
            Text::AsWritten => None,
        })
        .flatten()
        .map(|paragraph| {
            paragraph
                .lines
                .iter()
                .map(sentences::text)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect()
}

/// The card as a text was opened for it: its marker, round and filing time.
/// A card still pending with all three unchanged waits on the same text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Version {
    marker: Marker,
    round: u64,
    created_at: i64,
}

fn version(card: &Card) -> Option<Version> {
    let Some(Ok(marker)) = &card.transient_preview else {
        return None;
    };
    (card.state == "pending").then(|| Version {
        marker: marker.clone(),
        round: card.round,
        created_at: card.created_at,
    })
}

/// Whether the card's own deadline has passed at `now`, in epoch
/// milliseconds: its text can no longer be approved.
pub fn expired(card: &Card, now: i64) -> bool {
    card.expires_at.is_some_and(|at| at <= now)
}

/// What the card shows in its text's place.
#[derive(Debug)]
pub enum Shown<'a> {
    Opening,
    Text(&'a Opened),
    Failed,
    Changed,
}

/// What a reply to an open did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landed {
    /// Not the open this card waits on, or not from where it was asked:
    /// dropped as it came.
    Ignored,
    Shown,
    Failed,
    /// The text isn't the one the card as listed waits on.
    Changed,
}

#[derive(Debug)]
enum Stage<B> {
    /// Nothing open: the next poll opens the text if the card is in sight.
    Due,
    Asked {
        ticket: Ticket,
        bound: B,
        version: Version,
    },
    Held {
        bound: B,
        version: Version,
        /// Whether the whole text has been laid out for this opening.
        drawn: bool,
    },
    Failed,
    Changed,
}

/// One opening's temporary preview. Its Debug, like the [`Hold`]'s, never
/// shows the text or the challenge.
#[derive(Debug)]
pub struct Preview<B> {
    hold: Hold,
    stage: Stage<B>,
    /// How many opens this has asked for, which names the newest.
    opens: u64,
}

impl<B> Default for Preview<B> {
    fn default() -> Self {
        Self {
            hold: Hold::default(),
            stage: Stage::Due,
            opens: 0,
        }
    }
}

impl<B: Clone + PartialEq> Preview<B> {
    /// Whether `card` carries a text to open: pending, with a marker this
    /// app can read.
    pub fn marked(card: &Card) -> bool {
        version(card).is_some()
    }

    /// Whether the app's poll should open `card`'s text now, when the card
    /// is in sight: nothing is open or on its way, the card waits with a
    /// readable marker and hasn't expired, and Approvals hasn't refused
    /// this very version as changed (`refused`).
    pub fn due(&self, card: &Card, now: i64, refused: &Refused) -> bool {
        matches!(self.stage, Stage::Due)
            && Self::marked(card)
            && !expired(card, now)
            && !refused.holds(card)
    }

    /// Starts opening `card`'s text from `bound`, if it is due. The ticket
    /// goes with the call and comes back with its reply.
    pub fn ask(&mut self, card: &Card, bound: B, now: i64, refused: &Refused) -> Option<Ticket> {
        if !self.due(card, now, refused) {
            return None;
        }
        let version = version(card)?;
        let ticket = self.hold.ask(card)?;
        self.opens += 1;
        self.stage = Stage::Asked {
            ticket: ticket.clone(),
            bound,
            version,
        };
        Some(ticket)
    }

    /// The open on its way, if one is.
    pub fn asked(&self) -> Option<&Ticket> {
        match &self.stage {
            Stage::Asked { ticket, .. } => Some(ticket),
            _ => None,
        }
    }

    /// Where the open on its way, or the text held, was asked from.
    pub fn bound(&self) -> Option<&B> {
        match &self.stage {
            Stage::Asked { bound, .. } | Stage::Held { bound, .. } => Some(bound),
            _ => None,
        }
    }

    /// Whether [`Preview::leave`] would change anything: something is
    /// open, on its way, or says the card changed.
    pub fn leaves(&self) -> bool {
        matches!(
            self.stage,
            Stage::Asked { .. } | Stage::Held { .. } | Stage::Changed
        )
    }

    /// The number of the newest open, which the text drawn for it carries.
    pub fn open_number(&self) -> u64 {
        self.opens
    }

    /// Takes the reply to `ticket`'s open, `bound` being where the card
    /// stands now and `card` the card as listed now. Only the open this
    /// card waits on, from the same place, is kept; one from another place
    /// drops what was asked, as leaving does. A refusal fails the open
    /// until Try again, but a text that isn't the one the card waits on
    /// says the card changed.
    pub fn receive(
        &mut self,
        ticket: &Ticket,
        bound: &B,
        card: Option<&Card>,
        result: Result<Reply, OpenFailed>,
    ) -> Landed {
        let Stage::Asked {
            ticket: asked,
            bound: asked_from,
            version,
        } = &self.stage
        else {
            return Landed::Ignored;
        };
        if asked != ticket {
            return Landed::Ignored;
        }
        if asked_from != bound {
            self.leave();
            return Landed::Ignored;
        }
        let (bound, version) = (asked_from.clone(), version.clone());
        let landed = match result {
            Ok(reply) => {
                if self.hold.receive(ticket, card, reply) {
                    self.stage = Stage::Held {
                        bound,
                        version,
                        drawn: false,
                    };
                    return Landed::Shown;
                }
                // A text that doesn't fit the card as listed: the card
                // changed, unless it is gone.
                if card.is_some_and(Self::marked) {
                    Landed::Changed
                } else {
                    Landed::Ignored
                }
            }
            Err(OpenFailed::Refused(Refusal::CardChanged)) if card.is_some_and(Self::marked) => {
                Landed::Changed
            }
            Err(_) => Landed::Failed,
        };
        self.hold.close();
        self.stage = match landed {
            Landed::Changed => Stage::Changed,
            Landed::Failed => Stage::Failed,
            Landed::Ignored | Landed::Shown => Stage::Due,
        };
        landed
    }

    /// Try again after a failed open: the next poll opens the text afresh.
    /// Returns whether it changed anything.
    pub fn retry(&mut self) -> bool {
        if !matches!(self.stage, Stage::Failed) {
            return false;
        }
        self.stage = Stage::Due;
        true
    }

    /// The person left the card: its window stopped being active or in
    /// sight, the card was covered, or the place it was opened from
    /// changed. The text, its challenge and any open on its way go, and
    /// coming back opens the text afresh; a changed card is read afresh
    /// then too. A failed open waits for Try again. Returns whether it
    /// changed anything.
    pub fn leave(&mut self) -> bool {
        self.hold.inactive();
        match self.stage {
            Stage::Due | Stage::Failed => false,
            Stage::Asked { .. } | Stage::Held { .. } | Stage::Changed => {
                self.stage = Stage::Due;
                true
            }
        }
    }

    /// Follows the card as listed now (`card`, none once it is gone) at
    /// `now`: the text and any open on its way go once the card settles,
    /// expires, or goes, and the card says it changed once it carries
    /// another marker, round or filing time. Returns whether it changed
    /// anything.
    pub fn follow(&mut self, card: Option<&Card>, now: i64) -> bool {
        if !self.outdated(card, now) {
            return false;
        }
        self.hold.close();
        let current = card.filter(|card| !expired(card, now)).and_then(version);
        self.stage = if current.is_some() {
            Stage::Changed
        } else {
            Stage::Due
        };
        true
    }

    /// Whether [`Preview::follow`] would change anything for `card` at
    /// `now`.
    pub fn outdated(&self, card: Option<&Card>, now: i64) -> bool {
        let (Stage::Asked {
            version: opened, ..
        }
        | Stage::Held {
            version: opened, ..
        }) = &self.stage
        else {
            return false;
        };
        card.filter(|card| !expired(card, now))
            .and_then(version)
            .as_ref()
            != Some(opened)
    }

    /// The card changed under its text: the text goes and the card says so.
    /// Returns whether it changed anything.
    pub fn changed(&mut self) -> bool {
        self.hold.close();
        if matches!(self.stage, Stage::Changed) {
            return false;
        }
        self.stage = Stage::Changed;
        true
    }

    /// The text of open `open` has been laid out whole. Returns whether
    /// that is news.
    pub fn drawn(&mut self, open: u64) -> bool {
        if !self.awaits_drawing(open) {
            return false;
        }
        if let Stage::Held { drawn, .. } = &mut self.stage {
            *drawn = true;
        }
        true
    }

    /// Whether open `open` is the text held now, not yet laid out whole.
    pub fn awaits_drawing(&self, open: u64) -> bool {
        matches!(self.stage, Stage::Held { drawn: false, .. }) && open == self.opens
    }

    /// What `card` shows in its text's place from `bound`, where it stands
    /// now (none while its window isn't the active one showing it): nothing
    /// for a card without a readable marker or past its deadline, and the
    /// text only while it was opened from the same place for the card as
    /// it is. `refused` says Approvals refused this version as changed.
    pub fn shown(
        &self,
        card: &Card,
        bound: Option<&B>,
        now: i64,
        refused: bool,
    ) -> Option<Shown<'_>> {
        if !Self::marked(card) || expired(card, now) {
            return None;
        }
        Some(match &self.stage {
            Stage::Failed => Shown::Failed,
            Stage::Changed => Shown::Changed,
            Stage::Due if refused => Shown::Changed,
            Stage::Held { .. } => self.text(card, bound).map_or(Shown::Opening, Shown::Text),
            Stage::Due | Stage::Asked { .. } => Shown::Opening,
        })
    }

    /// The text shown for `card` from `bound`.
    fn text(&self, card: &Card, bound: Option<&B>) -> Option<&Opened> {
        let Stage::Held {
            bound: held_from,
            version,
            ..
        } = &self.stage
        else {
            return None;
        };
        (bound == Some(held_from) && self::version(card).as_ref() == Some(version))
            .then(|| self.hold.get(card))
            .flatten()
    }

    /// The text an Allow of `card` may carry the challenge of: shown whole,
    /// for this card as it is, from the place it was opened from. Nothing
    /// for any other, so Allow stays off.
    pub fn allows(&self, card: &Card, bound: Option<&B>) -> Option<&Opened> {
        match &self.stage {
            Stage::Held { drawn: true, .. } => self.text(card, bound),
            _ => None,
        }
    }
}

/// The cards whose text Approvals no longer gives, because each changed, as
/// each was listed then. Until the list shows such a card anew, opening it
/// again would read a text the listed card doesn't wait on, so it isn't
/// opened and says it changed.
#[derive(Debug, Default)]
pub struct Refused {
    cards: BTreeMap<String, Card>,
}

impl Refused {
    /// The text Approvals has isn't the one `card`, as listed now, waits on.
    pub fn note(&mut self, card: &Card) {
        self.cards.insert(card.id.clone(), card.clone());
    }

    /// Whether `card` is listed just as it was when it was refused.
    pub fn holds(&self, card: &Card) -> bool {
        self.cards.get(&card.id) == Some(card)
    }

    /// Forgets each card the list (`listed`, looking a card up by its id)
    /// no longer shows as it was refused. Returns whether any went.
    pub fn follow<'a>(&mut self, listed: impl Fn(&str) -> Option<&'a Card>) -> bool {
        let before = self.cards.len();
        self.cards
            .retain(|id, card| listed(id).is_some_and(|now| now == card));
        self.cards.len() != before
    }

    /// Whether [`Refused::follow`] would forget any card.
    pub fn outdated<'a>(&self, listed: impl Fn(&str) -> Option<&'a Card>) -> bool {
        self.cards
            .iter()
            .any(|(id, card)| listed(id).is_none_or(|now| now != card))
    }

    pub fn is_empty(&self) -> bool {
        self.cards.is_empty()
    }
}

#[cfg(test)]
mod tests;
