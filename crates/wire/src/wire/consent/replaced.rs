//! A card that was filed in place of another one (`replaces`), and the cards
//! their requester withdrew.
//!
//! When a waiting request grows, its requester files a new card and withdraws
//! the old one. The watch tells the withdrawal first, so for a moment the list
//! holds neither. What was withdrawn is remembered here, so an open page can
//! wait for the new card instead of saying that the request is over.

use std::collections::VecDeque;

use serde_json::Value;

use super::{Approvals, Card};

#[cfg(test)]
mod tests;

/// How many withdrawn cards are remembered: far more than there are pages
/// open at once.
const KEPT: usize = 64;

/// The cards last held that their requester withdrew, by id and the paired
/// computer whose list held them (none for this computer), the newest last.
#[derive(Default)]
pub(super) struct Withdrawn(VecDeque<(String, Option<String>)>);

impl Withdrawn {
    pub(super) fn add(&mut self, id: String, computer: Option<&str>) {
        if self.0.len() == KEPT {
            self.0.pop_front();
        }
        self.0.push_back((id, computer.map(str::to_owned)));
    }

    /// Forgets the cards that `listed` says wait on a list again.
    pub(super) fn listed(&mut self, listed: impl Fn(&String) -> bool) {
        self.0.retain(|(id, _)| !listed(id));
    }
}

/// The ids of the cards that the card `id`, served as `value`, replaces.
/// None when the list is missing or any of it can't be read: the card then
/// stands for itself alone. A card never replaces itself.
pub(super) fn replaces(value: &Value, id: &str) -> Vec<String> {
    value
        .get("replaces")
        .and_then(Value::as_array)
        .and_then(|ids| {
            ids.iter()
                .map(|id| id.as_str().filter(|id| !id.trim().is_empty()))
                .collect::<Option<Vec<_>>>()
        })
        .into_iter()
        .flatten()
        .filter(|replaced| *replaced != id)
        .map(str::to_owned)
        .collect()
}

impl Approvals {
    /// Whether the list of `computer` (none for this computer) no longer
    /// holds card `id` because its requester withdrew it before anybody
    /// answered it.
    pub fn was_withdrawn(&self, id: &str, computer: Option<&str>) -> bool {
        let mut withdrawn = self.withdrawn.0.iter();
        withdrawn.any(|(held, on)| held == id && on.as_deref() == computer)
    }

    /// The card waiting on the list of `computer` (none for this computer)
    /// that was filed in place of card `id`. A card another computer's list
    /// holds never counts, whatever it names: two computers can give two
    /// cards the same id. Of several, it is the one no other of them
    /// replaces, and of those the newest.
    pub fn replacement(&self, id: &str, computer: Option<&str>) -> Option<&Card> {
        let named: Vec<&Card> = self
            .cards
            .values()
            .filter(|card| card.replaces.iter().any(|replaced| replaced == id))
            .filter(|card| self.computer_of(&card.id) == computer)
            .collect();
        named
            .iter()
            .filter(|card| !named.iter().any(|other| other.replaces.contains(&card.id)))
            .max_by_key(|card| (card.created_at, &card.id))
            .copied()
    }
}
