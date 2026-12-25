//! Whether each paired computer that lists a question offers the checked
//! Dismiss, which dismisses a question only at the revision the person saw.
//! A computer that predates it can't check the revision, so the dialog
//! shows Dismiss turned off there and sends nothing.
//!
//! The observation reads the catalog the computer's link already holds: it
//! asks the other computer nothing. It runs only while that computer lists a
//! question still waiting, and starts again on a new link. Until the link's
//! catalog has been applied the answer is unknown, and Dismiss stays offered:
//! an older computer's refusal then says why nothing was dismissed. This
//! computer's own daemon is never checked here.

use std::collections::{BTreeSet, HashMap};

use alfonso_core::wire::bindings::{Binding, Computer};
use alfonso_core::wire::conn::CatalogOp;
use tokio::task::AbortHandle;

use crate::shown::Shown;
use crate::source::{Data, Live};

#[derive(Default)]
pub(crate) struct DismissOffers {
    /// What each computer's catalog last said, with the number of the
    /// computer link it said it over: offered or not, or none while that
    /// link has no catalog applied.
    by_computer: HashMap<String, (u64, Option<bool>)>,
    /// The observation of each computer, with the link number it watches.
    /// Never drawn.
    watching: HashMap<String, (u64, AbortHandle)>,
}

impl DismissOffers {
    /// Whether `computer` offers the checked Dismiss over `link`, its link
    /// now: None while unknown, or when said over an earlier link.
    pub(crate) fn offered(&self, computer: &str, link: &Binding) -> Option<bool> {
        self.by_computer
            .get(computer)
            .filter(|(number, _)| *number == link.number)
            .and_then(|(_, offered)| *offered)
    }
}

impl Data {
    /// Whether paired computer `computer` offers the checked Dismiss over
    /// its current link: None while unknown.
    pub(crate) fn offers_checked_dismiss(&self, computer: &str) -> Option<bool> {
        let link = self.computer_bindings.get(computer)?;
        self.dismiss_offers.offered(computer, link)
    }
}

/// For a picture: paired computer `computer`'s catalog said, over its link
/// now, that it lacks the checked Dismiss. A scene has no connection, so
/// nothing observes or changes it after.
pub(crate) fn scene_lacks(data: &mut Data, computer: &str) {
    let Some(number) = data.computer_bindings.get(computer).map(|link| link.number) else {
        return;
    };
    Shown::apply(&mut data.dismiss_offers, |held| {
        held.by_computer
            .insert(computer.to_owned(), (number, Some(false)));
        true
    });
}

impl Live {
    /// Observes each paired computer that lists a waiting question on its
    /// current link, and stops observing every other one. Returns whether
    /// what Dismiss draws from changed.
    pub(crate) fn observe_dismiss_offers(&self, data: &mut Data) -> bool {
        let needed: BTreeSet<String> = data.asks.paired_with_waiting().map(str::to_owned).collect();
        let links = Shown::peek(&data.computer_bindings);
        let held = Shown::peek(&data.dismiss_offers);
        let wanted: Vec<(String, Binding)> = needed
            .iter()
            .filter_map(|computer| Some((computer.clone(), links.get(computer)?.clone())))
            .collect();
        let stale: Vec<String> = held
            .watching
            .iter()
            .filter(|(computer, (number, _))| {
                !wanted
                    .iter()
                    .any(|(wanted, link)| wanted == *computer && link.number == *number)
            })
            .map(|(computer, _)| computer.clone())
            .collect();
        let start: Vec<(String, Binding)> = wanted
            .into_iter()
            .filter(|(computer, _)| {
                stale.contains(computer) || !held.watching.contains_key(computer)
            })
            .collect();
        if stale.is_empty() && start.is_empty() {
            return false;
        }
        let mut changed = false;
        for computer in &stale {
            let held = Shown::quiet(&mut data.dismiss_offers);
            if let Some((_, task)) = held.watching.remove(computer) {
                task.abort();
            }
            if held.by_computer.contains_key(computer) {
                Shown::apply(&mut data.dismiss_offers, |held| {
                    held.by_computer.remove(computer).is_some()
                });
                changed = true;
            }
        }
        for (computer, link) in start {
            let number = link.number;
            if let Some(task) = self.watch_dismiss_offer(computer.clone(), link) {
                Shown::quiet(&mut data.dismiss_offers)
                    .watching
                    .insert(computer, (number, task));
            }
        }
        changed
    }

    /// Follows what `computer`'s catalog says of the checked Dismiss over
    /// `link`. None for a link with no catalog evidence, which leaves the
    /// answer unknown.
    fn watch_dismiss_offer(&self, computer: String, link: Binding) -> Option<AbortHandle> {
        let Computer::Paired { link: paired, .. } = &link.computer else {
            return None;
        };
        let mut watch = paired.question_catalog()?;
        let number = link.number;
        let out = self.out.clone();
        let task = self.runtime.spawn(async move {
            loop {
                let offered = watch
                    .next()
                    .await
                    .map(|view| view.offers(CatalogOp::checked_dismiss()));
                let computer = computer.clone();
                out.change(move |data| keep(data, computer, number, offered));
            }
        });
        Some(task.abort_handle())
    }
}

/// Keeps what `computer` said over link `number`, when it is still observed
/// on that link and that link is still its own.
fn keep(data: &mut Data, computer: String, number: u64, offered: Option<bool>) {
    let observed = Shown::peek(&data.dismiss_offers)
        .watching
        .get(&computer)
        .is_some_and(|(watched, _)| *watched == number);
    if !observed || !Shown::peek(&data.computer_bindings).is_current(&computer, number) {
        return;
    }
    Shown::apply(&mut data.dismiss_offers, |held| {
        held.by_computer.insert(computer, (number, offered)) != Some((number, offered))
    });
}
