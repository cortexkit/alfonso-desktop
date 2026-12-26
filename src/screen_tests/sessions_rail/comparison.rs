//! An independent check of the Sessions list against the app around it,
//! through the app's own poll and change channel:
//!
//! - `ledger`: every request each link carried, with the list closed and open over
//!   the same links and windows, and what the difference is; - `empty`: when the
//!   list says there are no sessions, and when it must not; - `local`: a paired
//!   computer's sessions never fall back to this computer when its link goes; -
//!   `cost`: what a steady window, a new title and a new order cost on a list three
//!   pages long on each computer; - `fonsos`: the Fonso rail, its menus and its
//!   keys, as they were; - `design`: the list's boxes, written for
//!   `crates/design-check`; - `parity`: a quick session's Chat beside a Fonso's
//!   with the same messages, part by part; - `opens`: what every press in the two
//!   opens; - `bounds`: a session's window at three
//!   window sizes, in each state it can stand in: no gap, nothing cut, one line for
//!   a running turn.

use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_core::wire::conn::PairedLink;

use super::*;
use crate::screen_tests::paired_reads::{self, Paired, SHED, SHED_BOX, WORKSHOP, WORKSHOP_BOX};
use crate::shown::{Shown, ShownBy};
use crate::source::quick_sessions::Rail;
use crate::source::quick_sessions::tests::HERE;
use crate::source::reach::fake::Recorder as Ledger;

mod bounds;
mod cost;
mod design;
mod empty;
mod fonsos;
mod ledger;
mod local;
mod opens;
mod parity;
mod quick_change;
mod quick_chat;
mod quick_delete;
mod quick_form;
mod quick_panes;
mod quick_personas;
mod quick_replace;

/// A request body as the links carry it.
pub(super) fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// A paired computer that records every request it is asked, whatever
/// reader asks it, and answers the Sessions list's: each watch opens with
/// its first notice and stays open, each list read gives `rows` on one
/// page, and a persona read gives the recorded starter choices.
pub(super) fn ledger_computer(rows: &[Value]) -> Arc<Ledger> {
    let link = Ledger::new();
    let opening = crate::source::quick_sessions::recorders::opening_notice();
    let page = crate::source::quick_sessions::recorders::page(rows, None);
    let personas = crate::source::quick_sessions::recorders::personas_reply();
    link.events("session.watch", vec![bytes(&opening)])
        .reply("session.list", bytes(&page))
        .reply("session.personas", bytes(&personas));
    link
}

/// One pairing handed to the account lookup: its fingerprint, the box id
/// its record names, and its link.
pub(super) type Pairing<'a> = (&'static str, Option<&'static str>, Option<&'a Arc<Ledger>>);

/// Hands the app's account lookup `entries`, each a fingerprint, the box id
/// its pairing records and its link, as the account does between two polls.
pub(super) fn pair_ledgers(rig: &mut Rig, entries: &[Pairing<'_>]) {
    let paired: Vec<(&'static str, Option<&'static str>)> = entries
        .iter()
        .map(|(fingerprint, machine, _)| (*fingerprint, *machine))
        .collect();
    let links: Vec<(String, Option<Arc<dyn PairedLink>>)> = entries
        .iter()
        .map(|(fingerprint, _, link)| ((*fingerprint).to_owned(), link.map(|link| link.link())))
        .collect();
    rig.rt
        .update(move |s, _| s.data.links.stand_in_entries(&paired, links));
}

/// Every request `link` carried, as `method` with `watch` or `write` after
/// it when it was one.
fn asked(link: &Ledger) -> Vec<String> {
    link.asked()
        .into_iter()
        .map(|asked| {
            let mut line = asked.method;
            if asked.watch {
                line.push_str(" watch");
            }
            if asked.write {
                line.push_str(" write");
            }
            line
        })
        .collect()
}

/// A connected window on the design sample's fleet, made as the paired
/// reads' tests make it, so its rail lists the sample's Fonsos; with the
/// paired Workshop and Shed, each holding one session and recording all
/// it is asked, and a directory that names this computer.
struct Connected {
    window: Paired,
    workshop: Arc<Ledger>,
    shed: Arc<Ledger>,
    /// How many times the directory was read.
    directory_reads: Arc<AtomicUsize>,
}

impl Connected {
    /// The window, offering Sessions if `offered`, with the focused Fonso
    /// held on Workshop if `elsewhere`, read there by the readers the app
    /// already has.
    fn new(offered: bool, elsewhere: bool) -> Self {
        let agent = paired_reads::focus_agent();
        let workshop = paired_reads::computer(&[&agent]);
        let shed = paired_reads::computer(&[]);
        for (link, owner, name) in [
            (&workshop, WORKSHOP_BOX, "Workshop"),
            (&shed, SHED_BOX, "Shed"),
        ] {
            let rows = [row(owner, name, "s1")];
            let opening = crate::source::quick_sessions::recorders::opening_notice();
            let page = crate::source::quick_sessions::recorders::page(&rows, None);
            link.events("session.watch", vec![bytes(&opening)])
                .reply("session.list", bytes(&page));
        }
        let directory_reads = Arc::new(AtomicUsize::new(0));
        let counted = directory_reads.clone();
        let mut window = paired_reads::window_with(|s, agent| {
            let computers = [
                (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
                (SHED, SHED_BOX, Some(&shed)),
            ];
            if elsewhere {
                paired_reads::place_elsewhere(s, agent, &computers, (WORKSHOP_BOX, "Workshop"));
            } else {
                let paired = [(WORKSHOP, WORKSHOP_BOX), (SHED, SHED_BOX)];
                let links = computers.iter().map(|&(fingerprint, _, link)| {
                    (fingerprint.to_owned(), link.map(|link| link.link()))
                });
                s.data.links.stand_in(&paired, links);
            }
            // The directory names this computer, as a test link answers it.
            Shown::quiet(&mut s.data.project_computers).calls = Some(Arc::new(move |_| {
                counted.fetch_add(1, Ordering::SeqCst);
                Ok(serde_json::to_vec(&json!({"result": {
                    "generation": 1,
                    "projects": [],
                    "workspaces": [],
                    "thisComputer": HERE,
                }}))
                .unwrap())
            }));
            if offered {
                *s.windows.first_mut().quick_sessions = WindowChoice::offered();
            }
        });
        settle(&mut window.rt, 2);
        Self {
            window,
            workshop,
            shed,
            directory_reads,
        }
    }

    fn directory_reads(&self) -> usize {
        self.directory_reads.load(Ordering::SeqCst)
    }

    /// What window `number`'s Sessions list holds.
    fn rail(&self, number: u64) -> Option<Rail> {
        rail_of(&self.window.rt, number)
    }

    /// Whether window `number` holds a finished read of both paired
    /// computers.
    fn read(&self, number: u64) -> bool {
        read_in(&self.window.rt, number)
    }
}

/// What window `number`'s Sessions list holds.
fn rail_of(rt: &Runtime<App>, number: u64) -> Option<Rail> {
    ShownBy::peek(&rt.state.data.quick_session_rails)
        .get(&number)
        .cloned()
}

/// Whether window `number` holds a finished read of both of a
/// [`Connected`] window's paired computers.
fn read_in(rt: &Runtime<App>, number: u64) -> bool {
    rail_of(rt, number).is_some_and(|rail| {
        [WORKSHOP_BOX, SHED_BOX].iter().all(|id| {
            rail.owners
                .get(&crate::source::quick_sessions::tests::key(id))
                .is_some_and(|held| {
                    held.status == Some(alfonso_core::panes::quick_sessions::ScopeStatus::Complete)
                })
        })
    })
}
