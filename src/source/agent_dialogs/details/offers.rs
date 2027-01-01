//! The operations each paired computer shares with the details dialog,
//! observed on that computer's own link while a dialog needs it.
//!
//! The observation reads the catalog the link already holds: it asks the
//! other computer nothing. It stops when no dialog needs the computer, and
//! starts again on a new link, whose offers are unknown until it says.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use alfonso_core::panes::details_dialog::remote_actions::Offer;
use alfonso_core::wire::Op;
use alfonso_core::wire::bindings::Binding;
use alfonso_core::wire::conn::{
    CancelWrite, CatalogOp, DetailsCatalog, PairedCatalogView, PairedCatalogWatch, PairedError,
    PairedFailure, PairedFuture, PairedLink, PairedStream,
};
use tokio::task::AbortHandle;

use crate::shown::Shown;
use crate::source::{Data, Live};

#[derive(Default)]
pub(crate) struct Offers {
    /// The latest catalog each computer gave and its receipt number here.
    by_computer: HashMap<String, (u64, DetailsCatalog)>,
    received: u64,
    watching: HashMap<String, Observation>,
}

struct Observation {
    binding: u64,
    // Closing and reopening Details can replace the observation without
    // replacing its link. A late result must belong to both.
    identity: Arc<()>,
    task: AbortHandle,
}

impl Offers {
    fn record(&mut self, computer: String, catalog: DetailsCatalog) {
        self.received += 1;
        self.by_computer.insert(computer, (self.received, catalog));
    }

    /// A press belongs to one observation. The peer's own generation can
    /// start at one again when a new session opens on the same link.
    pub(crate) fn receipt(&self, computer: &str, link: &Binding) -> Option<u64> {
        let (receipt, catalog) = self.by_computer.get(computer)?;
        (catalog.binding_number() == link.number).then_some(*receipt)
    }

    /// The catalog `computer` gave over `link`, its link now; none while it
    /// hasn't said, or when it came over an earlier link.
    pub(crate) fn catalog(&self, computer: &str, link: &Binding) -> Option<&DetailsCatalog> {
        self.by_computer
            .get(computer)
            .map(|(_, catalog)| catalog)
            .filter(|catalog| catalog.binding_number() == link.number)
    }

    /// Whether `computer` shares `op` over `link`: unknown while it hasn't
    /// said, has no link, or said it over another one.
    pub(crate) fn offer(&self, computer: &str, link: Option<&Binding>, op: Op) -> Offer {
        match link.and_then(|link| Some((link, self.catalog(computer, link)?))) {
            Some((link, catalog)) => catalog.offer(link, op),
            None => Offer::Unknown,
        }
    }
}

#[cfg(test)]
impl Offers {
    /// The computers observed now.
    pub(crate) fn watched(&self) -> BTreeSet<String> {
        self.watching.keys().cloned().collect()
    }
}

impl Live {
    /// Observes each computer in `needed` on its current computer link, and
    /// stops observing every other one. Returns whether the offers a dialog
    /// draws from changed.
    pub(crate) fn observe_offers(&self, data: &mut Data, needed: &BTreeSet<String>) -> bool {
        let links = Shown::peek(&data.computer_bindings);
        let offers = &Shown::peek(&data.details_actions).offers;
        let wanted: Vec<(String, Binding)> = needed
            .iter()
            .filter_map(|computer| Some((computer.clone(), links.get(computer)?.clone())))
            .collect();
        let stale: Vec<String> = offers
            .watching
            .iter()
            .filter(|(computer, watch)| {
                !wanted
                    .iter()
                    .any(|(wanted, link)| wanted == *computer && link.number == watch.binding)
            })
            .map(|(computer, _)| computer.clone())
            .collect();
        let start: Vec<(String, Binding)> = wanted
            .into_iter()
            .filter(|(computer, _)| {
                stale.contains(computer) || !offers.watching.contains_key(computer)
            })
            .collect();
        if stale.is_empty() && start.is_empty() {
            return false;
        }
        let mut changed = false;
        for computer in &stale {
            let held = Shown::quiet(&mut data.details_actions);
            if let Some(watch) = held.offers.watching.remove(computer) {
                watch.task.abort();
            }
            if held.offers.by_computer.contains_key(computer) {
                Shown::apply(&mut data.details_actions, |held| {
                    held.offers.by_computer.remove(computer).is_some()
                });
                changed = true;
            }
        }
        for (computer, link) in start {
            let watch = self.watch_offers(computer.clone(), link);
            Shown::quiet(&mut data.details_actions)
                .offers
                .watching
                .insert(computer, watch);
        }
        changed
    }

    fn watch_offers(&self, computer: String, link: Binding) -> Observation {
        let out = self.out.clone();
        let binding = link.number;
        let identity = Arc::new(());
        let active = identity.clone();
        let task = self
            .runtime
            .spawn(async move {
                let mut watch = link.details_catalog();
                loop {
                    let catalog = watch.next().await;
                    let computer = computer.clone();
                    let active = active.clone();
                    if !out.change(move |data| keep(data, computer, &active, catalog)) {
                        break;
                    }
                }
            })
            .abort_handle();
        Observation {
            binding,
            identity,
            task,
        }
    }
}

/// Only the current observation on the current link can update the controls.
fn keep(data: &mut Data, computer: String, active: &Arc<()>, catalog: DetailsCatalog) {
    let number = catalog.binding_number();
    let observed = Shown::peek(&data.details_actions)
        .offers
        .watching
        .get(&computer)
        .is_some_and(|watch| watch.binding == number && Arc::ptr_eq(&watch.identity, active));
    if !observed || !Shown::peek(&data.computer_bindings).is_current(&computer, number) {
        return;
    }
    // Each catalog the observation gives is a change, even with the same
    // generation number: a new session numbers its catalogs afresh.
    Shown::apply(&mut data.details_actions, |held| {
        held.offers.record(computer, catalog);
        true
    });
}

/// For a picture: gives the paired computer `computer` a link of its own
/// that shares every operation the details dialog uses, and keeps that
/// link's offers as if it had said them, so a scene shows a holder's
/// actions as they look once its catalog is known. The link answers no
/// read and sends no change: a scene has no connection, and nothing it
/// shows can reach another computer.
pub(crate) fn scene(data: &mut Data, computer: &str) {
    let link = scene_link();
    attach(data, computer, link);
}

/// A proposal filed before the computer could list its own chat programs.
pub(crate) fn earlier_hire(data: &mut Data, computer: &str) {
    attach(data, computer, scene_link_without(Op::CoreChatHosts));
}

fn attach(data: &mut Data, computer: &str, link: Arc<dyn PairedLink>) {
    Shown::apply(&mut data.computer_bindings, |held| {
        !held.resolve([(computer.to_owned(), link)]).is_empty()
    });
    scene_catalog(data, computer);
}

pub(in crate::source) fn scene_link() -> Arc<dyn PairedLink> {
    Arc::new(SceneLink { lacks: None })
}

/// The same, on a computer whose catalog lacks `op`.
pub(in crate::source) fn scene_link_without(op: Op) -> Arc<dyn PairedLink> {
    Arc::new(SceneLink {
        lacks: Some(op.name()),
    })
}

/// A Projects picture can have more than one computer. Record the catalog
/// after binding them together so one does not replace another.
pub(in crate::source) fn scene_catalog(data: &mut Data, computer: &str) {
    let Some(binding) = data.computer_bindings.get(computer).cloned() else {
        return;
    };
    let mut watch = binding.details_catalog();
    // The scene link's first catalog is ready at once, so one poll takes it.
    let next = std::pin::pin!(watch.next());
    let Poll::Ready(catalog) = next.poll(&mut Context::from_waker(Waker::noop())) else {
        return;
    };
    Shown::apply(&mut data.details_actions, |held| {
        held.offers.record(computer.to_owned(), catalog);
        true
    });
}

/// The link a picture's paired computer is reached through: its catalog
/// shares every operation but the one it `lacks`, and every call through it
/// fails as not sent.
struct SceneLink {
    lacks: Option<&'static str>,
}

impl PairedLink for SceneLink {
    fn details_catalog(&self) -> Option<Box<dyn PairedCatalogWatch>> {
        Some(Box::new(SceneCatalog {
            given: false,
            lacks: self.lacks,
        }))
    }

    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async { Err(not_sent()) })
    }

    fn watch(
        &self,
        _: &'static str,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async { Err(not_sent()) })
    }
}

/// The scene link's catalog: one view, given once, that never changes.
struct SceneCatalog {
    given: bool,
    lacks: Option<&'static str>,
}

impl PairedCatalogWatch for SceneCatalog {
    fn next(&mut self) -> PairedFuture<'_, Option<Arc<dyn PairedCatalogView>>> {
        if std::mem::replace(&mut self.given, true) {
            return Box::pin(std::future::pending());
        }
        let lacks = self.lacks;
        Box::pin(async move {
            Some(Arc::new(SceneView::AllExcept(lacks)) as Arc<dyn PairedCatalogView>)
        })
    }
}

/// A picture can hold a current folder list, but every call, watch and
/// change still fails as not sent.
enum SceneView {
    AllExcept(Option<&'static str>),
    // Recording a session does not also share the computer's folders.
    #[cfg(test)]
    SessionsOnly,
    #[cfg(test)]
    SessionsWithRename,
}

/// A session test registers each recording link itself. Reading every
/// connected computer's catalog here could mark an unregistered link ready.
#[cfg(test)]
pub(crate) fn earlier_programs(data: &mut Data, computer: &str) {
    session_test_programs(data, computer, SceneView::SessionsOnly);
}

#[cfg(test)]
pub(crate) fn renaming_programs(data: &mut Data, computer: &str) {
    session_test_programs(data, computer, SceneView::SessionsWithRename);
}

#[cfg(test)]
fn session_test_programs(data: &mut Data, computer: &str, view: SceneView) {
    let binding = data
        .computer_bindings
        .get(computer)
        .expect("a bound recording link")
        .clone();
    let catalog = DetailsCatalog::seen(binding, Some(Arc::new(view)));
    data.details_actions
        .offers
        .record(computer.to_owned(), catalog);
}

impl PairedCatalogView for SceneView {
    fn generation(&self) -> u64 {
        1
    }

    fn offers(&self, op: CatalogOp) -> bool {
        match self {
            Self::AllExcept(lacks) => *lacks != Some(op.method),
            #[cfg(test)]
            Self::SessionsOnly | Self::SessionsWithRename => {
                crate::source::quick_sessions::readiness::NEEDS
                    .iter()
                    .any(|needed| needed.name() == op.method)
                    || matches!(self, Self::SessionsWithRename)
                        && op.method == Op::CoreSessionRename.name()
            }
        }
    }

    #[cfg(test)]
    fn provides(&self, module: &str, capability: &str) -> bool {
        matches!(self, Self::SessionsWithRename)
            && module == "prefrontal"
            && capability == alfonso_core::wire::quick_sessions::RENAME_CAPABILITY
    }

    fn recheck(&self, required: &[CatalogOp]) -> Result<(), PairedError> {
        match required {
            [op] if op.method == Op::ProjectsEnumerate.name() => Ok(()),
            _ => Err(not_sent()),
        }
    }

    fn call(
        &self,
        _: CatalogOp,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        Box::pin(async { Err(not_sent()) })
    }

    fn watch(
        &self,
        _: CatalogOp,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        Box::pin(async { Err(not_sent()) })
    }

    fn change<'a>(
        &'a self,
        _: CatalogOp,
        _: &'a [CatalogOp],
        _: Vec<u8>,
        _: Duration,
        _: &'a CancelWrite,
    ) -> PairedFuture<'a, Result<Vec<u8>, PairedError>> {
        Box::pin(async { Err(not_sent()) })
    }
}

fn not_sent() -> PairedError {
    PairedError::NotSent(PairedFailure::CannotBeReached)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{connection::testing::LinkControl, reach::fake::Recorder};
    use alfonso_core::wire::Link;

    #[test]
    fn a_retired_observation_cannot_hide_move_after_reopening_on_the_same_link() {
        let (live, _control) = LinkControl::start();
        let mut data = Data::new(Link::Connecting);
        let peer = Recorder::new();
        let needed = BTreeSet::from(["Workshop".to_owned()]);
        data.computer_bindings
            .resolve([("Workshop".into(), peer.link())]);
        let link = data.computer_bindings.get("Workshop").unwrap().clone();
        let next = || live.changes.recv_timeout(Duration::from_secs(5)).unwrap();
        let check = |data: &Data| {
            data.details_actions
                .offers
                .offer("Workshop", Some(&link), Op::AgentMove)
        };

        // A task being aborted can still publish its last result. Deliver it
        // after the new task, without depending on which runtime thread won.
        peer.offer(&[]);
        live.observe_offers(&mut data, &needed);
        (next().apply)(&mut data, 0);
        let old = next();
        live.observe_offers(&mut data, &BTreeSet::new());
        peer.offer(&[Op::AgentMove, Op::ProjectRemoveRoot]);
        live.observe_offers(&mut data, &needed);
        // The retiring task may have queued another update before it stopped.
        while data
            .details_actions
            .offers
            .catalog("Workshop", &link)
            .and_then(DetailsCatalog::generation)
            != Some(2)
        {
            (next().apply)(&mut data, 0);
        }
        assert_eq!(check(&data), Offer::Shared);
        let held = data
            .details_actions
            .offers
            .receipt("Workshop", &link)
            .unwrap();
        (old.apply)(&mut data, 0);
        assert_eq!(check(&data), Offer::Shared);
        assert_eq!(
            data.details_actions.offers.receipt("Workshop", &link),
            Some(held)
        );
        assert_eq!(
            data.details_actions
                .offers
                .offer("Workshop", Some(&link), Op::ProjectRemoveRoot),
            Offer::Shared
        );

        // Genuine withdrawals on the new observation must still hide Move.
        peer.offer(&[Op::ProjectRemoveRoot]);
        (next().apply)(&mut data, 0);
        assert_eq!(check(&data), Offer::Absent);
        assert!(peer.asked().is_empty());
    }
}
