//! The button of a card about a service whose saved sign-in lacks a
//! permission: what stands before the card's answers while the person hasn't
//! pressed it, while they sign in on the service's page, and while the module
//! that filed the card checks what the vault saved. The sign-in itself is the
//! Sign-ins & keys state's ([`State::start_for_card`]).
//!
//! The vault's word that a sign-in was saved doesn't settle the card: only the
//! module that filed it does, by changing the card or withdrawing it. So how a
//! sign-in ended is kept here for its card, as the card asked then, until one
//! of the two happens or the person presses again.
//!
//! [`State::start_for_card`]: crate::sign_ins::state::State::start_for_card

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::sign_ins::state::CardEnding;
use crate::wire::consent::Card;
use crate::wire::consent::sign_in::SignIn;

pub use crate::wire::consent::ACCESS_ADDED;

pub const OPEN_AGAIN: &str = "Open the page again";
pub const STOP: &str = "Stop waiting";
pub const CHECKING: &str = "Checking…";
/// The line under [`CHECKING`].
pub const SAVED: &str = "The sign-in is saved.";
/// The line under the button once the check took longer than [`CHECK_FOR`].
pub const STILL_CHECKING: &str = "The sign-in is saved. Service Connections is still checking it.";
/// How long a saved sign-in may take to change or close its card before the
/// button comes back.
pub const CHECK_FOR: Duration = Duration::from_secs(20);

/// The sign-in behind `card`'s button: only a card that still waits has one.
pub fn button(card: &Card) -> Option<&SignIn> {
    card.sign_in.as_deref().filter(|_| card.state == "pending")
}

/// The sign-in a press on the button opens. `drawn` is what the button was
/// drawn for: a card can change under its id while it is open, and a press
/// meant for what it said before opens nothing.
pub fn pressed<'a>(card: &'a Card, drawn: &SignIn) -> Option<&'a SignIn> {
    button(card).filter(|sign_in| *sign_in == drawn)
}

/// The end of every such card's title, after the service's name.
const TITLE_END: &str = " needs more access";

/// The service's name: from the card's title, or else the name `listed` that
/// Sign-ins & keys shows for the saved sign-in. Never made from the sign-in's
/// id.
pub fn service(card: &Card, listed: Option<&str>) -> Option<String> {
    card.title
        .strip_suffix(TITLE_END)
        .or(listed)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
}

/// What `service` is called where nothing names it, inside a sentence.
pub const UNNAMED: &str = "the service";

/// The line under the button: what a press does, and what comes after it.
/// `fonso` is the Fonso whose call the sign-in stopped, where the card names
/// it.
pub fn what_it_does(service: Option<&str>, fonso: Option<&str>) -> String {
    let mut page = service.unwrap_or("The page").to_owned();
    page.push_str(" opens in your browser.");
    format!("{page} {}", goes_on(fonso))
}

/// What the Fonso does once the access is there.
pub fn goes_on(fonso: Option<&str>) -> String {
    format!(
        "{} then carries on by itself.",
        fonso.unwrap_or("The Fonso")
    )
}

/// The line in the button's place while the person signs in.
pub fn waiting(service: Option<&str>) -> String {
    format!("Waiting for {}…", service.unwrap_or(UNNAMED))
}

/// The line in the button's place on a card of the paired computer
/// `computer`.
pub fn elsewhere(computer: &str) -> String {
    format!("Do this in Alfonso on {computer}.")
}

/// The line under the button while another sign-in or new key is under way:
/// the vault takes one at a time.
pub fn busy() -> String {
    format!(
        "Another sign-in is open. Finish or cancel it in {} first.",
        crate::views::SIGN_INS_PLACE
    )
}

/// What a card asks for, all of which can change while it is open.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asked {
    title: String,
    prompt: String,
    facts: Vec<(String, String)>,
    sign_in: SignIn,
}

impl Asked {
    fn of(card: &Card) -> Option<Self> {
        Some(Self {
            title: card.title.clone(),
            prompt: card.prompt.clone(),
            facts: card.facts.clone(),
            sign_in: card.sign_in.as_deref()?.clone(),
        })
    }
}

/// Where a card stands after its last sign-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing<'a> {
    /// The vault saved it, and the card is being checked.
    Checking,
    /// The button is back, with this line, and whether it is a failure.
    Again { line: &'a str, failed: bool },
}

struct Ended {
    asked: Asked,
    how: CardEnding,
    at: Instant,
    /// The check took longer than [`CHECK_FOR`].
    late: bool,
}

/// How each waiting card's last sign-in ended, by the card's id.
#[derive(Default)]
pub struct Endings(BTreeMap<String, Ended>);

impl Endings {
    /// `card`'s sign-in ended `how` at `now`.
    pub fn keep(&mut self, card: &Card, how: CardEnding, now: Instant) {
        if let Some(asked) = Asked::of(card) {
            self.0.insert(
                card.id.clone(),
                Ended {
                    asked,
                    how,
                    at: now,
                    late: false,
                },
            );
        }
    }

    /// The person pressed the button of card `id` again.
    pub fn forget(&mut self, id: &str) {
        self.0.remove(id);
    }

    pub fn standing(&self, id: &str) -> Option<Standing<'_>> {
        let ended = self.0.get(id)?;
        Some(match &ended.how {
            CardEnding::Saved if !ended.late => Standing::Checking,
            CardEnding::Saved => Standing::Again {
                line: STILL_CHECKING,
                failed: false,
            },
            CardEnding::Failed(words) => Standing::Again {
                line: Cow::as_ref(words),
                failed: true,
            },
        })
    }

    /// Whether [`Endings::settle`] would change anything.
    pub fn due(&self, cards: &BTreeMap<String, Card>, now: Instant) -> bool {
        self.0
            .iter()
            .any(|(id, ended)| ended.is_over(cards.get(id)) || ended.turns_late(now))
    }

    /// Forgets the cards among the waiting `cards` that left or changed, and
    /// ends each check that took longer than [`CHECK_FOR`].
    pub fn settle(&mut self, cards: &BTreeMap<String, Card>, now: Instant) {
        self.0.retain(|id, ended| !ended.is_over(cards.get(id)));
        for ended in self.0.values_mut() {
            ended.late |= ended.turns_late(now);
        }
    }
}

impl Ended {
    fn is_over(&self, card: Option<&Card>) -> bool {
        card.and_then(Asked::of).as_ref() != Some(&self.asked)
    }

    fn turns_late(&self, now: Instant) -> bool {
        self.how == CardEnding::Saved
            && !self.late
            && now.saturating_duration_since(self.at) >= CHECK_FOR
    }
}

#[cfg(test)]
mod tests;
