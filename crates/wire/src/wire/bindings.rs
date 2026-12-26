//! Which computer each Alfonso is read through.
//!
//! An Alfonso lives on one of the person's computers. Its chat, board,
//! details and context are read from the computer that holds it: this one,
//! or a paired one over that computer's link. An Alfonso can move, and a
//! link can end and come back, so the answer changes while the app runs.
//!
//! The rule that keeps one computer's data from showing as another's: an
//! Alfonso is read through one binding at a time, and every binding has a
//! number that is never used again. A caller tags each read, watch event
//! and watch end with the number it was started on, and drops what arrives
//! when [`Bindings::is_current`] says that number is no longer the
//! Alfonso's. When a binding to another computer replaces it, the caller
//! forgets what it keeps for that Alfonso before it reads through the new
//! one. A new link to the same computer changes only the number.
//!
//! Nothing here starts a read or holds any of an Alfonso's data.

use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use super::conn::{Conn, PairedLink};

/// The computer an Alfonso is read from.
#[derive(Clone)]
pub enum Computer {
    /// This computer, through the app's own connection to its daemon.
    Here,
    /// A paired computer, named by its fingerprint, through one link to it.
    /// A computer that comes back after its link ended gives a new link, and
    /// that is a different connection: what was asked on the old link will
    /// never be answered on the new one.
    Paired {
        fingerprint: String,
        link: Arc<dyn PairedLink>,
    },
}

impl Computer {
    fn same_connection(&self, next: &Self) -> bool {
        match (self, next) {
            // The app keeps one local consumer for its run; it reconnects internally.
            (Self::Here, Self::Here) => true,
            (
                Self::Paired { fingerprint, link },
                Self::Paired {
                    fingerprint: next_fingerprint,
                    link: next_link,
                },
            ) => fingerprint == next_fingerprint && Arc::ptr_eq(link, next_link),
            _ => false,
        }
    }
}

/// One stay of an Alfonso's reads on one connection.
#[derive(Clone)]
pub struct Binding {
    pub computer: Computer,
    /// Identifies this stay among all bindings of all Alfonsos in this run.
    /// An Alfonso that returns to a computer it was read from before gets a
    /// new number, so a late answer from the earlier stay is still dropped.
    pub number: u64,
}

impl Binding {
    /// `here` is the app's connection to this computer.
    pub fn connection(&self, here: &Conn, name: Option<&str>) -> Conn {
        match &self.computer {
            Computer::Here => here.clone(),
            Computer::Paired { fingerprint, link } => Conn::Paired {
                fingerprint: fingerprint.clone(),
                link: link.clone(),
                name: name.map(str::to_owned),
            },
        }
    }
}

pub enum BindingState {
    /// Nothing has been decided for this Alfonso yet.
    Undecided,
    /// A paired computer holds the Alfonso and its link has not answered
    /// yet. Nothing about the Alfonso may be read from either computer
    /// meanwhile: this computer's answer would be about an Alfonso it does
    /// not hold.
    Waiting {
        fingerprint: String,
    },
    Bound(Binding),
}

impl BindingState {
    fn number(&self) -> Option<u64> {
        match self {
            Self::Bound(binding) => Some(binding.number),
            Self::Waiting { .. } | Self::Undecided => None,
        }
    }
}

/// What the app says when asked for the link to a paired computer.
pub enum LinkAnswer {
    Ready(Arc<dyn PairedLink>),
    /// There will be no link to that computer: it is not one the app may
    /// read from, the build has no pairing, or reading from other computers
    /// is switched off. The Alfonso is then read from this computer, which
    /// answers for an Alfonso held elsewhere as it always has.
    NoLink,
    /// A link is being made. Ask again when the app's links change.
    NotYet,
}

/// What a decision changed. The app runs the decision whenever an Alfonso's
/// place, the account or the paired computers change, and most runs change
/// nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Unchanged,
    /// The caller closes the Alfonso's reads and watches, and forgets what it
    /// keeps for it if another computer holds it now; with a `new` number it
    /// then opens them on that binding.
    /// `old` is absent when the Alfonso was undecided or waiting, and `new`
    /// when it is waiting now. Waiting on a different computer than before
    /// is a replacement with neither.
    Replaced {
        old: Option<u64>,
        new: Option<u64>,
    },
}

#[derive(Default)]
pub struct Bindings {
    by_agent: HashMap<String, BindingState>,
    last_number: u64,
}

impl Bindings {
    /// Decides where the Alfonso is read from. `holder` is the fingerprint
    /// of the paired computer that holds it, or none when this computer
    /// holds it, nobody does, or the holder is not a paired computer
    /// (`places::holder_fingerprint`). `link_for` is asked only when there
    /// is a holder.
    pub fn resolve(
        &mut self,
        agent: &str,
        holder: Option<&str>,
        link_for: impl FnOnce(&str) -> LinkAnswer,
    ) -> Decision {
        let computer = match holder.map(|fingerprint| (fingerprint, link_for(fingerprint))) {
            None | Some((_, LinkAnswer::NoLink)) => Computer::Here,
            Some((fingerprint, LinkAnswer::Ready(link))) => Computer::Paired {
                fingerprint: fingerprint.to_owned(),
                link,
            },
            Some((fingerprint, LinkAnswer::NotYet)) => {
                if matches!(self.binding(agent), BindingState::Waiting { fingerprint: held } if held == fingerprint)
                {
                    return Decision::Unchanged;
                }
                return self.replace(
                    agent,
                    BindingState::Waiting {
                        fingerprint: fingerprint.to_owned(),
                    },
                );
            }
        };
        if let BindingState::Bound(held) = self.binding(agent)
            && held.computer.same_connection(&computer)
        {
            return Decision::Unchanged;
        }

        self.last_number = self
            .last_number
            .checked_add(1)
            .expect("binding numbers exhausted");
        let binding = Binding {
            computer,
            number: self.last_number,
        };
        self.replace(agent, BindingState::Bound(binding))
    }

    pub fn binding(&self, agent: &str) -> &BindingState {
        self.by_agent.get(agent).unwrap_or(&BindingState::Undecided)
    }

    /// Whether an answer tagged with `number` may still be shown for the
    /// Alfonso. False while it is waiting or undecided.
    pub fn is_current(&self, agent: &str, number: u64) -> bool {
        self.binding(agent).number() == Some(number)
    }

    /// For an Alfonso that left the fleet. Its numbers are not given out
    /// again.
    pub fn forget(&mut self, agent: &str) {
        self.by_agent.remove(agent);
    }

    fn replace(&mut self, agent: &str, next: BindingState) -> Decision {
        let new = next.number();
        let old = self
            .by_agent
            .insert(agent.to_owned(), next)
            .and_then(|held| held.number());
        Decision::Replaced { old, new }
    }
}

/// The paired computers whose own lists the app reads beside this
/// computer's, such as the asks waiting on the person there: each read
/// through one link at a time. Each stay on a link has a number, drawn as
/// an Alfonso's bindings are and never used again, so what was asked over a
/// link since replaced is dropped when it lands.
#[derive(Default)]
pub struct ComputerBindings {
    by_computer: HashMap<String, Binding>,
    last_number: u64,
}

/// What [`ComputerBindings::resolve`] changed for one computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerChange {
    pub fingerprint: String,
    /// The number its reads were made under, when it had a link.
    pub old: Option<u64>,
    /// The number its reads are made under now, when it has a link.
    pub new: Option<u64>,
}

impl ComputerBindings {
    /// Binds each computer in `ready` to its link, and unbinds every other.
    /// A computer whose link is the one it held keeps its number. Returns
    /// what changed, in fingerprint order.
    pub fn resolve(
        &mut self,
        ready: impl IntoIterator<Item = (String, Arc<dyn PairedLink>)>,
    ) -> Vec<ComputerChange> {
        let ready: BTreeMap<String, Arc<dyn PairedLink>> = ready.into_iter().collect();
        let mut changes = Vec::new();
        self.by_computer.retain(|fingerprint, held| {
            let keep = ready.get(fingerprint).is_some_and(|link| {
                matches!(&held.computer, Computer::Paired { link: held, .. } if Arc::ptr_eq(held, link))
            });
            if !keep {
                changes.push(ComputerChange {
                    fingerprint: fingerprint.clone(),
                    old: Some(held.number),
                    new: None,
                });
            }
            keep
        });
        for (fingerprint, link) in ready {
            if self.by_computer.contains_key(&fingerprint) {
                continue;
            }
            self.last_number = self
                .last_number
                .checked_add(1)
                .expect("binding numbers exhausted");
            let old = changes
                .iter()
                .position(|change| change.fingerprint == fingerprint)
                .map(|at| changes.remove(at).old)
                .unwrap_or(None);
            changes.push(ComputerChange {
                fingerprint: fingerprint.clone(),
                old,
                new: Some(self.last_number),
            });
            self.by_computer.insert(
                fingerprint.clone(),
                Binding {
                    computer: Computer::Paired { fingerprint, link },
                    number: self.last_number,
                },
            );
        }
        changes.sort_by(|a, b| a.fingerprint.cmp(&b.fingerprint));
        changes
    }

    /// The binding a paired computer's own lists are read through now.
    pub fn get(&self, fingerprint: &str) -> Option<&Binding> {
        self.by_computer.get(fingerprint)
    }

    /// Every paired computer read now, with its binding.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Binding)> {
        self.by_computer
            .iter()
            .map(|(fingerprint, binding)| (fingerprint.as_str(), binding))
    }

    /// Whether an answer asked under `number` may still be kept for the
    /// computer.
    pub fn is_current(&self, fingerprint: &str, number: u64) -> bool {
        self.get(fingerprint)
            .is_some_and(|binding| binding.number == number)
    }
}

/// The line under the message box of an Alfonso held on another computer,
/// read from there once that computer's link answers. What would act on it
/// (Stop, Send now, a model change, a command, Stop everything) would go to
/// this computer, so none is offered, whether it is read yet or not.
pub fn read_elsewhere_line(name: &str, computer: Option<&str>) -> String {
    let computer = computer.unwrap_or("another computer");
    format!("{name} is on {computer}. This app reads it there and can't act on it yet.")
}

#[cfg(test)]
mod tests;
