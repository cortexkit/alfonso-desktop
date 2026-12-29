//! Reaches the computers that keep the logins of which this one has copies:
//! says how each can be reached now, and runs the calls to their vaults. What
//! a call is for and what its answer means is core's
//! (`crates/catalog/src/sign_ins/state/at_home.rs`).
//!
//! Every call goes over exactly the link it was made for, or not at all. Its
//! answer comes back through an inbox of its own. The inbox for the answers of
//! this computer's own vault is emptied when the connection to it changes,
//! which says nothing of a call to another computer.

pub(super) mod draw;

use std::collections::{BTreeSet, HashMap};

use alfonso_core::sign_ins::state::{HomeCall, HomeLink, Reach, WriteId};
use alfonso_core::wire::bindings::Binding;
use alfonso_core::wire::conn::{CancelWrite, DetailsCatalog, PairedError, PairedFailure};
use rune::Tx;
use tokio::sync::mpsc;

use super::actions;
use crate::{shown::Shown, state::App};

type Reply = Result<Vec<u8>, PairedError>;

enum Arrival {
    Read(HomeLink, String, u64, Reply),
    Change(WriteId, Reply),
}

#[derive(Default)]
pub(super) struct Driver {
    inbox: Option<(
        mpsc::UnboundedSender<Arrival>,
        mpsc::UnboundedReceiver<Arrival>,
    )>,
}

/// The computers whose links the page needs now.
fn homes(s: &App) -> BTreeSet<String> {
    let view = Shown::peek(&s.panes.sign_ins);
    let shown = !view.secrets.selected && !super::windows_showing(s).is_empty();
    view.vault.homes(shown)
}

/// The paired computers, by fingerprint, whose offers the page needs observed.
/// The observation reads what a link already holds and asks the computer
/// nothing.
pub(crate) fn offers_needed(s: &App) -> BTreeSet<String> {
    if Shown::peek(&s.panes.sign_ins).preview.is_some() {
        return BTreeSet::new();
    }
    homes(s)
}

/// The link to `computer` and the catalog it last gave.
fn way(s: &App, computer: &str) -> Option<(Binding, DetailsCatalog)> {
    let binding = Shown::peek(&s.data.computer_bindings).get(computer)?;
    let catalog = Shown::peek(&s.data.details_actions)
        .offers
        .catalog(computer, binding)?;
    Some((binding.clone(), catalog.clone()))
}

fn reach(s: &App, computer: &str) -> Reach {
    let data = &s.data;
    if !data.links.paired_computers().contains(computer) {
        return Reach::Unoffered;
    }
    let linked = Shown::peek(&data.computer_bindings).get(computer).is_some();
    if !linked || !crate::source::permission_reads::elsewhere::connected(data, computer) {
        return Reach::Away;
    }
    match way(s, computer) {
        Some((binding, catalog))
            if catalog
                .paired_logins(&binding)
                .is_some_and(|logins| logins.shared()) =>
        {
            Reach::Offered(binding.number)
        }
        _ => Reach::Unoffered,
    }
}

/// Takes the answers in, and starts the reads that are due. True when the
/// page shows something else.
pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let view = Shown::peek(&s.panes.sign_ins);
    if view.preview.is_some() {
        return false;
    }
    let mut changed = false;
    let mut effects = Vec::new();
    while let Some(arrival) = Shown::quiet(&mut s.panes.sign_ins)
        .homes
        .inbox
        .as_mut()
        .and_then(|(_, inbox)| inbox.try_recv().ok())
    {
        let vault = &mut s.panes.sign_ins.vault;
        match arrival {
            Arrival::Read(to, id, read, reply) => {
                vault.home_read_reply(&to, &id, read, reply.as_deref());
            }
            Arrival::Change(write, reply) => {
                effects.extend(vault.home_change_reply(write, reply.as_deref()));
            }
        }
        changed = true;
    }
    // Without a connection to this computer's own services nothing runs a
    // call, so none is made; the reads stay due.
    if Shown::peek(&s.panes.sign_ins).run_effect.is_some() {
        let reach: HashMap<_, _> = homes(s)
            .into_iter()
            .map(|computer| {
                let reach = reach(s, &computer);
                (computer, reach)
            })
            .collect();
        Shown::apply(&mut s.panes.sign_ins, |state| {
            let (moved, due) = state.vault.follow_homes(reach);
            effects.extend(due);
            moved
        });
    }
    changed |= !effects.is_empty();
    for effect in effects {
        actions::emit(s, Some(effect), tx);
    }
    changed
}

/// Makes `call` once, over the link `to` names. When that link is gone,
/// nothing is sent, and the answer says so.
pub(super) fn run(s: &mut App, to: HomeLink, call: HomeCall) {
    let way = way(s, &to.computer).filter(|(binding, _)| binding.number == to.link);
    let Some(live) = s.live.as_ref() else {
        return;
    };
    let wake = live.poll_waker();
    let send = Shown::quiet(&mut s.panes.sign_ins)
        .homes
        .inbox
        .get_or_insert_with(mpsc::unbounded_channel)
        .0
        .clone();
    live.launch(async move {
        let logins = way
            .as_ref()
            .and_then(|(binding, catalog)| catalog.paired_logins(binding));
        let gone = || Err(PairedError::NotSent(PairedFailure::CannotBeReached));
        let arrival = match call {
            HomeCall::Read { id, read } => {
                let reply = match &logins {
                    Some(logins) => logins.list().await,
                    None => gone(),
                };
                Arrival::Read(to, id, read, reply)
            }
            HomeCall::Change { write, order } => {
                let reply = match &logins {
                    Some(logins) => logins.change(&order, &CancelWrite::default()).await,
                    None => gone(),
                };
                Arrival::Change(write, reply)
            }
        };
        if send.send(arrival).is_ok() {
            wake();
        }
    });
}
