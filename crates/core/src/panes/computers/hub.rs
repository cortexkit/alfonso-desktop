//! The cards at the top of the Computers place about the hub: the one
//! computer through which a person's computers share rooms, Alfonso moves
//! and memories, which people read as their main computer. Callosum's
//! devices reply names two faults with it:
//!
//! - A paired computer's row carries `hub_conflict`: that computer uses a
//!   different hub than this one. One card stands for each differing hub,
//!   shared by every computer that names it, and offers the two commands
//!   that settle it, one run on each side: `ck hub join` shows what joining
//!   changes and asks the person to confirm. Until this computer's daemon
//!   says that command is installed ([`HUB_COMMANDS`]), the card says
//!   joining isn't in this version yet. Where the app settles it itself
//!   ([`super::main_computer`]), its card stands in this one's place.
//! - The reply carries `unpaired_hub`: the other computers use a hub this
//!   one isn't paired with. Its card offers the ordinary pairing with that
//!   computer, the same one its row in the list offers.
//!
//! The pairing card comes first, because a computer can only join a hub it
//! is paired with.
//!
//! [`HUB_COMMANDS`]: crate::wire::settings::lifecycle::HUB_COMMANDS

use crate::wire::computers::{Candidate, Candidates, Computers, Device, Inventory};
use crate::wire::pairing::{Pairing, Step};

use super::pairing::{listed, session};

/// The pairing card's title.
pub const UNPAIRED_TITLE: &str = "This computer isn't paired with your main computer";
/// Said beside the pairing card's button: how pairing goes.
pub const CODE_NOTE: &str =
    "Both computers show a 6-digit code. You confirm on each that they match.";
/// What a main computer is for, the first sentence of each card about two.
pub const WHAT_A_HUB_DOES: &str =
    "Your computers share rooms, Fonso moves and memories through one main computer.";
/// Said under the two commands: what running one does.
pub const CLOSING: &str = "The command lists the Fonsos and projects that come along and \
                           asks you to confirm. Nothing is deleted. Rooms made on a computer \
                           before it joins stay on that computer.";
/// Said in place of the commands while this computer's daemon doesn't list
/// the capability that says `ck hub join` is installed.
pub const NOT_YET: &str = "Choosing one main computer isn't in this version of CortexKit yet. \
                           Both computers keep working on their own.";
/// The cursor's stop on the pairing card's button, before the list's rows.
pub const PAIR_STOP: &str = "hub-pair";

/// The card that says this computer isn't paired with the hub the others use.
#[derive(Debug, PartialEq, Eq)]
pub struct Unpaired {
    /// The hub's fingerprint, which identifies its row in the account list.
    pub hub: String,
    /// What the missing pairing costs.
    pub words: String,
    /// The button that starts the pairing, while the account list has a row
    /// for the hub to pair with.
    pub pair: Option<Pair>,
    /// The quiet line beside the button, or in its place.
    pub note: String,
}

/// The pairing card's button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    /// Its words, which also label it for a screen reader.
    pub label: String,
    /// A pairing with the hub is under way, or has paired and the reply
    /// hasn't caught up yet: the button rests, and a press does nothing.
    pub resting: bool,
}

/// The hub's row in the account list, when the list offers pairing with it.
pub fn pairable<'a>(held: &'a Computers, hub: &str) -> Option<&'a Candidate> {
    held.read
        .as_ref()?
        .as_ref()
        .ok()?
        .devices
        .iter()
        .find(|computer| computer.fingerprint == hub && super::pairing::available(computer))
}

/// The pairing card, while Callosum's reply names a hub this computer
/// isn't paired with. `pairing` is the computer pairing under way or last
/// ended, which the button follows.
pub fn unpaired(held: &Computers, pairing: &Pairing) -> Option<Unpaired> {
    let inventory = held.inventory.as_ref()?;
    let hub = inventory.unpaired_hub.as_ref()?;
    let list = held.read.as_ref().and_then(|read| read.as_ref().ok());
    // Callosum gives the account's name, or the fingerprint when it knows
    // none; the account list may know the name the person sees in its row.
    let name = name_of(&hub.fingerprint, inventory, list).unwrap_or(hub.name.as_str());
    let name = super::names::shown(held, name);
    let pair = pair_with(held, pairing, &hub.fingerprint, name);
    let note = if pair.is_some() {
        CODE_NOTE.into()
    } else {
        pair_needs(name)
    };
    Some(Unpaired {
        hub: hub.fingerprint.clone(),
        words: format!(
            "Your other computers use {name} as their main computer. Until this computer is \
             paired with {name}, it shares no rooms, Fonso moves or memories with them."
        ),
        pair,
        note,
    })
}

/// The button that pairs with the hub `hub`, called `name`, while the account
/// list has a row for it to pair with.
pub(super) fn pair_with(
    held: &Computers,
    pairing: &Pairing,
    hub: &str,
    name: &str,
) -> Option<Pair> {
    let resting = session(pairing, hub).is_some_and(|session| {
        !session.step.ended() || matches!(session.step, Step::Paired { .. })
    });
    if resting {
        return Some(Pair {
            label: format!("Pairing with {name}\u{2026}"),
            resting: true,
        });
    }
    pairable(held, hub).map(|_| Pair {
        label: format!("Pair with {name}"),
        resting: false,
    })
}

/// Said where there is no button to pair with the computer `name`.
pub(super) fn pair_needs(name: &str) -> String {
    format!("Pairing with {name} needs it to be on and reachable from this computer.")
}

/// The cursor's stop on the pairing card, while it has a button.
pub fn pair_stop(card: Option<&Unpaired>) -> Option<&'static str> {
    card?.pair.as_ref().map(|_| PAIR_STOP)
}

/// A card about computers that use a different hub than this one.
#[derive(Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The other hub's fingerprint, which tells the cards apart.
    pub hub: String,
    pub title: String,
    /// What a hub is for and what using two costs.
    pub words: String,
    pub next: Next,
}

/// What a card about two hubs offers under its words.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// This computer's daemon hasn't said yet whether it has the command.
    Unknown,
    /// The command isn't installed here: [`NOT_YET`].
    NotYet,
    /// Keep this computer's hub, or use the other one; then [`CLOSING`].
    Ways([Way; 2]),
}

/// One way to settle on one hub: which hub stays, where to run what.
#[derive(Debug, PartialEq, Eq)]
pub struct Way {
    pub head: String,
    /// On which computer the command runs, and what comes first.
    pub place: String,
    /// The command whole, as typed in a terminal there.
    pub command: String,
}

/// One card for each hub that paired computers name in place of this
/// computer's, in the order the reply first names each. `commands` is
/// whether this computer's daemon lists the capability that says
/// `ck hub join` is installed, none until it has answered.
pub fn conflicts(held: &Computers, commands: Option<bool>) -> Vec<Conflict> {
    let Some(inventory) = held.inventory.as_ref() else {
        return Vec::new();
    };
    groups(inventory)
        .iter()
        .map(|group| conflict(held, inventory, group, commands))
        .collect()
}

/// A hub that paired computers use in place of this computer's, with those
/// computers.
pub(super) struct Group<'a> {
    /// The hub's fingerprint.
    pub(super) hub: &'a str,
    /// Its name, as the reply gives it.
    pub(super) name: Option<&'a str>,
    pub(super) members: Vec<&'a Device>,
}

/// The hubs in conflict with this computer's, in the order the reply first
/// names each.
pub(super) fn groups(inventory: &Inventory) -> Vec<Group<'_>> {
    let mut groups: Vec<Group<'_>> = Vec::new();
    for device in &inventory.devices {
        let Some(conflict) = &device.hub_conflict else {
            continue;
        };
        let hub = conflict.their_hub_fingerprint.as_str();
        let name = conflict.their_hub_name.as_deref();
        match groups.iter_mut().find(|group| group.hub == hub) {
            Some(group) => {
                group.members.push(device);
                group.name = group.name.or(name);
            }
            None => groups.push(Group {
                hub,
                name,
                members: vec![device],
            }),
        }
    }
    groups
}

impl<'a> Group<'a> {
    /// What the person knows the hub by, as short as names are shown.
    pub(super) fn name(&self, held: &'a Computers) -> Option<&'a str> {
        self.whole_name(held)
            .map(|name| super::names::shown(held, name))
    }

    /// The hub's name as it is given, which a command needs.
    fn whole_name(&self, held: &'a Computers) -> Option<&'a str> {
        self.name.or_else(|| known_name(self.hub, held))
    }

    /// What the person knows its computers by.
    pub(super) fn member_names(&self, held: &Computers) -> Vec<String> {
        self.members
            .iter()
            .map(|device| {
                let name = known_name(&device.fingerprint, held);
                super::names::shown(held, name.unwrap_or("Unnamed computer")).to_owned()
            })
            .collect()
    }
}

fn known_name<'a>(fingerprint: &str, held: &'a Computers) -> Option<&'a str> {
    let list = held.read.as_ref().and_then(|read| read.as_ref().ok());
    name_of(fingerprint, held.inventory.as_ref()?, list)
}

fn conflict(
    held: &Computers,
    inventory: &Inventory,
    group: &Group<'_>,
    commands: Option<bool>,
) -> Conflict {
    let (hub, members) = (group.hub, group.members.as_slice());
    let names = group.member_names(held);
    let others = listed(&names);
    let hub_name = group.whole_name(held);
    let hub_label = group.name(held);
    let here = inventory
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let cost = match (members, hub_label) {
        ([only], _) if only.fingerprint == hub => {
            "These two each use their own, so what one shares doesn't reach the other.".to_owned()
        }
        _ => {
            let uses = if members.len() == 1 { "uses" } else { "use" };
            let whom = hub_label.unwrap_or("another computer");
            format!(
                "{others} {uses} {whom} as the main computer, so what one shares doesn't reach \
                 the other."
            )
        }
    };
    // A computer can only join a hub it is paired with, so a hub this one
    // isn't paired with is paired with first.
    let paired = inventory
        .devices
        .iter()
        .any(|device| device.fingerprint == hub);
    let here_argument = here.or(inventory.fingerprint.as_deref()).map(argument);
    let next = match (commands, here_argument) {
        (Some(true), Some(here_argument)) => Next::Ways([
            Way {
                head: "Keep this computer as the main computer".into(),
                place: format!("On {others}, run:"),
                command: format!("ck hub join {here_argument}"),
            },
            Way {
                head: match hub_label {
                    Some(name) => format!("Use {name} as the main computer"),
                    None => "Use another computer as the main computer".into(),
                },
                place: match (paired, hub_label) {
                    (true, _) => "On this computer, run:".into(),
                    (false, Some(name)) => {
                        format!(
                            "Pair this computer with {name} first. Then, on this computer, run:"
                        )
                    }
                    (false, None) => "Pair this computer with that computer first. Then, on this \
                                      computer, run:"
                        .into(),
                },
                command: format!(
                    "ck hub join {}",
                    hub_name.map_or_else(|| hub.to_owned(), argument)
                ),
            },
        ]),
        (Some(_), _) => Next::NotYet,
        (None, _) => Next::Unknown,
    };
    Conflict {
        hub: hub.to_owned(),
        title: format!(
            "Choose one main computer for {}",
            listed(
                &std::iter::once(
                    super::names::shown(held, here.unwrap_or("this computer")).to_owned()
                )
                .chain(names)
                .collect::<Vec<_>>()
            )
        ),
        words: format!("{WHAT_A_HUB_DOES} {cost}"),
        next,
    }
}

/// The name the person knows the computer `fingerprint` by: its row in the
/// account list, else its entry among the paired devices. None when neither
/// names it; a fingerprint is never a name.
fn name_of<'a>(
    fingerprint: &str,
    inventory: &'a Inventory,
    list: Option<&'a Candidates>,
) -> Option<&'a str> {
    let in_list = list
        .into_iter()
        .flat_map(|list| &list.devices)
        .filter(|computer| computer.fingerprint == fingerprint)
        .map(|computer| computer.name.as_str());
    let paired = inventory
        .devices
        .iter()
        .filter(|device| device.fingerprint == fingerprint)
        .filter_map(|device| device.name.as_deref());
    in_list
        .chain(paired)
        .map(str::trim)
        .find(|name| !name.is_empty() && *name != fingerprint)
}

/// A computer's name as one argument of a command typed in a terminal:
/// bare when it is plain letters, digits, dots, dashes and underscores,
/// otherwise in double quotes with the characters a shell reads inside them
/// escaped.
pub(crate) fn argument(name: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    if !name.is_empty() && name.chars().all(plain) {
        return name.to_owned();
    }
    let mut quoted = String::with_capacity(name.len() + 2);
    quoted.push('"');
    for c in name.chars() {
        if matches!(c, '"' | '\\' | '$' | '`') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests;
