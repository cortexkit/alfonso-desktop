//! Which computer the details dialog shows an Alfonso from, as one rule that
//! every paired action reads.
//!
//! Two numbers are kept apart here. The **agent binding** is the number of
//! the connection the dialog reads the displayed Alfonso through
//! (`wire::bindings::Bindings`); it changes whenever the Alfonso is read
//! through another connection. The **computer link generation** is the
//! number of one paired computer's own link (`ComputerBindings`); an
//! operation's starting computer is captured with it, so the operation's
//! later reads still go to that link after the Alfonso has moved on.
//!
//! A computer is known by its member id (the box id of its daemon, which a
//! move names as its destination) together with its paired fingerprint
//! (which selects the connection). A name is only for showing.

use crate::model::Place;
use crate::wire::bindings::{BindingState, Computer};

use super::remote_actions::Pair;

/// The place status of an Alfonso that another computer holds.
const HELD_ELSEWHERE: &str = "held_elsewhere";

/// The paired computer the dialog shows an Alfonso from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    /// The holder's daemon box id, from the Alfonso's place.
    pub member: String,
    /// The paired fingerprint that selects the connection to it.
    pub fingerprint: String,
    /// The pairing's registration id, when Connected Devices has said it.
    /// Pairing the same computer again gives a new one.
    pub pairing_id: Option<String>,
    /// The agent binding the dialog reads the Alfonso through.
    pub agent_binding: u64,
    /// The holder's name as shown, when it has one.
    pub name: Option<String>,
}

impl Holder {
    /// The enduring identity of the pair, without the agent binding or name.
    pub fn pair(&self) -> Pair {
        Pair {
            member: self.member.clone(),
            fingerprint: self.fingerprint.clone(),
            pairing_id: self.pairing_id.clone(),
        }
    }
}

/// Where the dialog's Alfonso is shown from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShownSource {
    /// This computer holds it: the local workflow applies.
    Local,
    /// A paired computer holds it, through a connection that matches its
    /// place.
    Paired(Holder),
    /// Another computer holds it, but no matching connection can be named.
    /// This is never this computer, so nothing local stands in for it.
    Unavailable(Unavailable),
}

/// Why an Alfonso held on another computer has no usable holder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    /// The holder's link has not answered yet.
    Waiting,
    /// The place names no single paired computer: no box id, a malformed
    /// one, none of the paired computers, or more than one of them.
    Unmatched,
    /// This computer has not confirmed the place recently, or the
    /// connection was chosen for an earlier place.
    Stale,
    /// The holder is a paired computer, but there is no link to it.
    Disconnected,
}

/// What the rule reads for one Alfonso.
pub struct Facts<'a> {
    /// The Alfonso's place, as Entorhinal last said.
    pub place: Option<&'a Place>,
    /// The paired computer whose box id the place names, when exactly one
    /// paired computer carries it (`wire::places::holder_fingerprint`).
    pub holder: Option<&'a str>,
    /// The agent binding the Alfonso is read through now.
    pub binding: &'a BindingState,
    /// The registration id of the pairing with a paired computer, by
    /// fingerprint, when known.
    pub pairing_id: &'a dyn Fn(&str) -> Option<String>,
    /// The name the paired computer is listed under, by fingerprint, for a
    /// place that names none.
    pub computer_name: &'a dyn Fn(&str) -> Option<String>,
}

/// The one rule for where the dialog shows an Alfonso from. An Alfonso held
/// on another computer is local only when its place says so: an unmatched,
/// stale, waiting or disconnected holder is unavailable.
pub fn shown_source(facts: &Facts<'_>) -> ShownSource {
    let elsewhere = facts.place.filter(|place| place.status == HELD_ELSEWHERE);
    let Some(place) = elsewhere else {
        // The connection follows the place on the next decision; until then
        // a paired connection belongs to a place that no longer holds it.
        return match facts.binding {
            BindingState::Undecided => ShownSource::Local,
            BindingState::Bound(binding) if matches!(binding.computer, Computer::Here) => {
                ShownSource::Local
            }
            _ => ShownSource::Unavailable(Unavailable::Stale),
        };
    };
    if place.stale {
        return ShownSource::Unavailable(Unavailable::Stale);
    }
    let (Some(member), Some(holder)) = (place.holder_box.as_deref(), facts.holder) else {
        return ShownSource::Unavailable(Unavailable::Unmatched);
    };
    match facts.binding {
        BindingState::Waiting { fingerprint } if fingerprint == holder => {
            ShownSource::Unavailable(Unavailable::Waiting)
        }
        BindingState::Bound(binding) => match &binding.computer {
            Computer::Paired { fingerprint, .. } if fingerprint == holder => {
                ShownSource::Paired(Holder {
                    member: member.to_owned(),
                    fingerprint: fingerprint.clone(),
                    pairing_id: (facts.pairing_id)(fingerprint),
                    agent_binding: binding.number,
                    name: place
                        .holder_name
                        .clone()
                        .filter(|name| !name.trim().is_empty())
                        .or_else(|| (facts.computer_name)(fingerprint)),
                })
            }
            Computer::Paired { .. } => ShownSource::Unavailable(Unavailable::Stale),
            // The account gives no link to that computer, so the Alfonso is
            // read here; that is not this computer holding it.
            Computer::Here => ShownSource::Unavailable(Unavailable::Disconnected),
        },
        BindingState::Waiting { .. } => ShownSource::Unavailable(Unavailable::Stale),
        BindingState::Undecided => ShownSource::Unavailable(Unavailable::Disconnected),
    }
}

/// One paired computer's own link, as an operation's starting computer is
/// captured: the pair and the computer link generation it was captured on.
/// This is not the agent binding, which follows the Alfonso.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputerLink {
    pub pair: Pair,
    pub generation: u64,
}

#[cfg(test)]
mod tests;
