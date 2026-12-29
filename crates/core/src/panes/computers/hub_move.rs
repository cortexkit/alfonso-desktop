//! The card that has the person choose a new main computer. When the old one
//! was removed from the account, Connected Devices names it as the hub these
//! computers knew and says so (`unpaired_hub` with the reason `removed`).
//! Nothing brings that one back by pairing with it, so another computer has
//! to take its place: this one, or one that is paired with it.
//!
//! One press runs `ck hub move <computer> --json` once
//! ([`crate::setup::hub_move`]). Connected Devices asks the person "Verify
//! it's you", and names the new hub as soon as they have confirmed, minutes
//! before the program has seen every computer follow. So the card that asks
//! goes with the old hub, and a move that this app started keeps its card
//! until it has ended and the person has put it away.
//!
//! These rules run nothing. There is one move for the whole app, whichever
//! windows show it.

use crate::computer_labels::Called;
use crate::gate::Operation;
use crate::phrases::and_list;
use crate::setup::hub_move::{End, Offline};
use crate::wire::computers::{Computers, Inventory, UnpairedHub};

pub const TITLE: &str = "Choose a new main computer";
pub const MAKE_MAIN: &str = "Make it the main one";
pub const DONE: &str = "Done";
/// What stands in a button's place on a computer that can't take over now.
pub const NOT_CONNECTED: &str = "Not connected";
/// Beside this computer's name.
pub const THIS_COMPUTER: &str = "This computer";
pub const TAKES_A_WHILE: &str = "This can take a few minutes. You can go on working.";
pub const GOES_ON: &str = "It isn\u{2019}t finished yet and goes on by itself.";
pub const NOTHING_CHANGED: &str = "It didn\u{2019}t work. Nothing has changed.";
/// Said when the answer got lost. The hub may be the new one by then, and the
/// card goes with the next reply that names it.
pub const NOT_KNOWN: &str = "Nobody knows yet whether it worked. If it did, this card goes away \
                             by itself. Otherwise try again.";

/// A computer that can take over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub fingerprint: String,
    pub name: String,
    pub here: bool,
    /// It can take over now. This computer always can.
    pub connected: bool,
}

/// Why the last try came to nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub words: &'static str,
    /// The reason, as the program or the app gives it.
    pub why: Option<String>,
}

/// What stands under the card's title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    Choose {
        words: String,
        failure: Option<Failure>,
        rows: Vec<Row>,
    },
    /// The move is at work.
    Running,
    /// It ended, with the computers that still have to follow, if any.
    Ended(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum At {
    Running,
    /// The program couldn't be started, so nothing changed.
    NotStarted(&'static str),
    Ended(End),
}

#[derive(Debug)]
struct Run {
    number: u64,
    /// What the card calls the new main computer.
    name: String,
    /// The fingerprint of the main computer it takes the place of.
    old: String,
    at: At,
}

/// The move this app started, if any.
#[derive(Debug, Default)]
pub struct Held {
    run: Option<Run>,
    /// How many there were, which numbers the next.
    runs: u64,
}

/// The main computer that is no longer in the account, while no other one has
/// taken its place.
pub fn removed(inventory: &Inventory) -> Option<&UnpairedHub> {
    let hub = inventory.unpaired_hub.as_ref();
    hub.filter(|hub| hub.reason.as_deref() == Some("removed") && inventory.hub.is_none())
}

/// The computers that can take over: this one first, then the paired ones by
/// name.
fn rows(held: &Computers, inventory: &Inventory, old: &str) -> Vec<Row> {
    let here = inventory.fingerprint.as_ref().map(|fingerprint| Row {
        fingerprint: fingerprint.clone(),
        name: held
            .names()
            .here()
            .map_or(THIS_COMPUTER, Called::label)
            .to_owned(),
        here: true,
        connected: true,
    });
    let mut paired: Vec<Row> = inventory
        .devices
        .iter()
        .filter(|device| {
            device.class == "computer"
                && device.trust.as_deref() == Some("verified")
                && device.fingerprint != old
        })
        .map(|device| Row {
            fingerprint: device.fingerprint.clone(),
            name: super::called(held, &device.fingerprint).to_owned(),
            here: false,
            connected: super::connected(Some(device)),
        })
        .collect();
    paired.sort_by_cached_key(|row| (row.name.to_lowercase(), row.fingerprint.clone()));
    here.into_iter().chain(paired).collect()
}

fn words(held: &Computers, old: &UnpairedHub) -> String {
    let name = held.names().or_sent(&old.fingerprint, Some(&old.name));
    let gone = match &name {
        Some(name) => format!(
            "{} was your main computer and is no longer in your account.",
            name.label()
        ),
        None => "Your main computer is no longer in your account.".into(),
    };
    format!(
        "{gone} Your computers keep working, but they share no rooms, Fonso moves or memories \
         until another one takes its place. Choose one that is usually on."
    )
}

/// The computers that were off while the others followed.
fn will_follow(held: &Computers, offline: &[Offline]) -> Option<String> {
    let names: Vec<_> = offline
        .iter()
        .map(|computer| {
            held.names()
                .or_sent(&computer.fingerprint, computer.name.as_deref())
                .map_or_else(|| super::UNNAMED.to_owned(), Called::into_label)
        })
        .collect();
    let back = match names.len() {
        0 => return None,
        1 => "it\u{2019}s",
        _ => "they\u{2019}re",
    };
    Some(format!(
        "{} will follow when {back} back.",
        and_list(&names)
    ))
}

impl Held {
    /// The card, while there is a new main computer to choose, and for as
    /// long as a move that this app started has something to say.
    pub fn card(&self, held: &Computers) -> Option<Card> {
        let ended = |title: String, offline: &[Offline]| {
            Some(Card {
                title,
                body: Body::Ended(will_follow(held, offline)),
            })
        };
        if let Some(run) = &self.run {
            let name = &run.name;
            match &run.at {
                At::Running => {
                    return Some(Card {
                        title: format!("Making {name} your main computer\u{2026}"),
                        body: Body::Running,
                    });
                }
                At::Ended(End::Done { offline }) => {
                    return ended(format!("{name} is your main computer."), offline);
                }
                At::Ended(End::GoesOn { offline }) => return ended(GOES_ON.into(), offline),
                At::Ended(End::Declined | End::Failed { .. } | End::Unknown)
                | At::NotStarted(_) => {}
            }
        }
        let inventory = held.inventory.as_ref()?;
        let old = removed(inventory)?;
        Some(Card {
            title: TITLE.into(),
            body: Body::Choose {
                words: words(held, old),
                failure: self.failure(old),
                rows: rows(held, inventory, &old.fingerprint),
            },
        })
    }

    /// Why the last try about the main computer `old` came to nothing. A "no"
    /// to the computer's question is no failure.
    fn failure(&self, old: &UnpairedHub) -> Option<Failure> {
        let run = self.run.as_ref().filter(|run| run.old == old.fingerprint)?;
        let (words, why) = match &run.at {
            At::NotStarted(why) => (NOTHING_CHANGED, Some((*why).to_owned())),
            At::Ended(End::Failed { why }) => (NOTHING_CHANGED, why.clone()),
            At::Ended(End::Unknown) => (NOT_KNOWN, None),
            At::Running | At::Ended(_) => return None,
        };
        Some(Failure { words, why })
    }

    pub fn running(&self) -> bool {
        self.run.as_ref().is_some_and(|run| run.at == At::Running)
    }

    /// The operation that a press on the button of the computer `to` stands
    /// for, over the daemon connection `link`; none while the card doesn't
    /// offer that. It names the old main computer too, so that a press drawn
    /// for another choice does nothing.
    pub fn operation(&self, held: &Computers, to: &str, link: Option<u64>) -> Option<Operation> {
        let Body::Choose { rows, .. } = self.card(held)?.body else {
            return None;
        };
        rows.iter()
            .find(|row| row.fingerprint == to && row.connected)?;
        let old = removed(held.inventory.as_ref()?)?;
        let choice = serde_json::json!({ "in_place_of": old.fingerprint, "link": link });
        Some(Operation {
            kind: "hub.move",
            target: to.to_owned(),
            choice: choice.to_string(),
        })
    }

    /// Notes that the move to the computer `to` starts, after a press that
    /// the input gate has admitted. Returns its number; none while the card
    /// doesn't offer that.
    pub fn start(&mut self, held: &Computers, to: &str) -> Option<u64> {
        self.operation(held, to, None)?;
        let inventory = held.inventory.as_ref()?;
        let old = removed(inventory)?.fingerprint.clone();
        let name = rows(held, inventory, &old)
            .into_iter()
            .find(|row| row.fingerprint == to)?
            .name;
        self.runs += 1;
        self.run = Some(Run {
            number: self.runs,
            name,
            old,
            at: At::Running,
        });
        Some(self.runs)
    }

    /// The program of the move `number` has ended. Returns whether that
    /// changed anything.
    pub fn ended(&mut self, number: u64, end: End) -> bool {
        self.set(number, At::Ended(end))
    }

    /// The program of the move `number` couldn't be started, for the reason
    /// in `words`.
    pub fn not_started(&mut self, number: u64, words: &'static str) -> bool {
        self.set(number, At::NotStarted(words))
    }

    fn set(&mut self, number: u64, at: At) -> bool {
        let run = self
            .run
            .as_mut()
            .filter(|run| run.number == number && run.at == At::Running);
        let Some(run) = run else {
            return false;
        };
        run.at = at;
        true
    }

    /// Puts the end of a move away.
    pub fn put_away(&mut self) {
        if !self.running() {
            self.run = None;
        }
    }
}

#[cfg(test)]
mod tests;
