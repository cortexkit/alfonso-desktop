//! The histories of answers the History tab of Permissions shows: this
//! computer's and each paired computer's own, read over its link.
//!
//! Nothing is read, and no computer's catalog watched, unless a window shows
//! the tab. What to read next, and what the answers mean together, is decided
//! in `alfonso_core::wire::answer_history::held`; this file says which lists
//! are in sight and what is known of each computer, sends the reads, and has
//! a computer read again once something was answered or removed there. No
//! module says when a history changed, so that is told from the lists the app
//! follows anyway: a request that left its computer's list of requests, and a
//! change of this computer's list of permissions.
//!
//! A deletion goes once, after its press passed the input gate, to the one
//! computer the question named. Whatever came of it, that computer's history
//! is then read again.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_core::wire::Op;
use alfonso_core::wire::answer_history::held::{At, Histories, Standing, Start};
use alfonso_core::wire::answer_history::{self as history, Deletion, Failure, Page, Query};
use alfonso_core::wire::bindings::{Binding, Computer, LinkAnswer};
use alfonso_core::wire::conn::{CancelWrite, CatalogOp, Conn, Write};
use tokio::task::AbortHandle;

use super::{Data, Live, computer_lists};
use crate::shown::Shown;
use crate::state::App;

/// How long a paired computer may take to connect and to say whether it
/// keeps a history. Until then the tab says that its answers are being read,
/// and after that that it can't be reached.
const GRACE: Duration = Duration::from_secs(5);

/// What the tab draws.
#[derive(Default)]
pub(crate) struct Held {
    pub(crate) lists: Histories,
    /// Each computer's name, this one's included.
    pub(crate) computers: BTreeMap<At, String>,
    /// This app's fingerprint as a device paired with other computers.
    pub(crate) this_device: Option<String>,
    /// The computers whose history can be deleted now, over which link.
    pub(crate) offered: BTreeMap<At, u64>,
    /// The last deletion asked of each computer.
    deletions: BTreeMap<At, Asked>,
}

/// One deletion: the opening of the question it was pressed in, and what it
/// came to, once that is known.
struct Asked {
    opening: u64,
    ended: Option<Deletion>,
}

impl Held {
    /// Whether a deletion sent to `at` hasn't been answered yet.
    pub(crate) fn deleting(&self, at: &At) -> bool {
        self.deletions
            .get(at)
            .is_some_and(|asked| asked.ended.is_none())
    }

    /// What the deletion pressed in the question's opening `opening` came to.
    pub(crate) fn deletion(&self, at: &At, opening: u64) -> Option<&Deletion> {
        let asked = self.deletions.get(at)?;
        asked.ended.as_ref().filter(|_| asked.opening == opening)
    }
}

/// The poll's bookkeeping, which no draw reads.
#[derive(Default)]
pub(crate) struct Reads {
    /// What each paired computer's catalog last said, over its link of the
    /// number beside it.
    catalogs: HashMap<String, Catalog>,
    /// Since when a paired computer has neither a link nor an answer from its
    /// catalog.
    waiting: HashMap<String, Instant>,
    /// The state of the app's lists when a history last followed them.
    followed: Option<Followed>,
    /// When the app is woken for a read that failed.
    retry: Option<Instant>,
}

struct Catalog {
    link: u64,
    offered: Option<bool>,
    watch: Option<AbortHandle>,
}

impl Drop for Catalog {
    fn drop(&mut self) {
        if let Some(watch) = &self.watch {
            watch.abort();
        }
    }
}

struct Followed {
    approvals: u64,
    permissions: u64,
    /// The requests each computer lists as waiting.
    pending: BTreeMap<At, BTreeSet<String>>,
}

/// The lists the windows show now, and those whose end is near.
#[derive(Default)]
pub(crate) struct Sight {
    pub(crate) lists: BTreeSet<Query>,
    pub(crate) older: BTreeSet<Query>,
}

fn pending(data: &Data) -> BTreeMap<At, BTreeSet<String>> {
    let approvals = Shown::peek(&data.approvals);
    let mut pending = BTreeMap::<At, BTreeSet<String>>::new();
    for id in approvals.cards.keys() {
        let at = approvals.computer_of(id).map(str::to_owned);
        pending.entry(at).or_default().insert(id.clone());
    }
    pending
}

impl Reads {
    /// The computers on which something was answered or removed since the
    /// last call. The first call after the tab came into sight finds none:
    /// everything is read then anyway.
    fn answered(&mut self, data: &Data) -> Vec<At> {
        let now = (
            Shown::version(&data.approvals),
            Shown::version(&data.permissions),
        );
        if let Some(was) = &self.followed
            && (was.approvals, was.permissions) == now
        {
            return Vec::new();
        }
        let pending = pending(data);
        let mut changed = Vec::new();
        if let Some(was) = &self.followed {
            for (at, requests) in &was.pending {
                let left = pending.get(at);
                if requests
                    .iter()
                    .any(|id| !left.is_some_and(|left| left.contains(id)))
                {
                    changed.push(at.clone());
                }
            }
            if was.permissions != now.1 && !changed.contains(&None) {
                changed.push(None);
            }
        }
        self.followed = Some(Followed {
            approvals: now.0,
            permissions: now.1,
            pending,
        });
        changed
    }
}

impl Data {
    /// Whether the computer `at` is reached over the link `link` now.
    pub(crate) fn history_link_is(&self, at: &At, link: u64) -> bool {
        match at {
            None => !self.permission_reads.down() && self.permission_reads.link() == link,
            Some(computer) => Shown::peek(&self.computer_bindings).is_current(computer, link),
        }
    }

    /// Takes what the read `start` came to.
    fn answer_history_landed(&mut self, start: &Start, read: Result<Page, Failure>) {
        let now = Instant::now();
        Shown::apply(&mut self.answer_history, |held| {
            held.lists.landed(start, read, now)
        });
    }

    /// Takes what the deletion on `at`, pressed in the question's opening
    /// `opening`, came to, and has that history read again.
    fn answer_history_deleted(&mut self, at: &At, opening: u64, outcome: Deletion) {
        Shown::apply(&mut self.answer_history, |held| {
            held.lists.refresh(at);
            let Some(asked) = held.deletions.get_mut(at) else {
                return false;
            };
            if asked.opening == opening {
                asked.ended = Some(outcome);
            }
            true
        });
    }
}

impl Live {
    /// Follows what the catalog of `computer` says over `link`, and starts
    /// again on a new link. Reading a catalog asks the computer nothing.
    fn follow_history_catalog(&self, data: &mut Data, computer: &str, link: &Binding) {
        let catalogs = &mut data.answer_history_reads.catalogs;
        let number = link.number;
        if catalogs
            .get(computer)
            .is_some_and(|held| held.link == number)
        {
            return;
        }
        let watch = match &link.computer {
            Computer::Paired { link, .. } => link.history_catalog(),
            Computer::Here => None,
        };
        let watch = watch.map(|mut watch| {
            let (out, computer) = (self.out.clone(), computer.to_owned());
            self.runtime
                .spawn(async move {
                    loop {
                        let view = watch.next().await;
                        let offered =
                            view.map(|view| CatalogOp::answer_history().map(|op| view.offers(op)));
                        // Without the deletion it is a history all the same.
                        let offered = offered.map(|[read, _]| read);
                        let computer = computer.clone();
                        out.change(move |data| {
                            let held = data.answer_history_reads.catalogs.get_mut(&computer);
                            if let Some(held) = held.filter(|held| held.link == number) {
                                held.offered = offered;
                            }
                        });
                    }
                })
                .abort_handle()
        });
        catalogs.insert(
            computer.to_owned(),
            Catalog {
                link: number,
                offered: None,
                watch,
            },
        );
    }

    /// What is known of the paired computer `computer` at `now`.
    fn history_standing(&self, data: &mut Data, computer: &str, now: Instant) -> Standing {
        if let Some(link) = Shown::peek(&data.computer_bindings).get(computer).cloned() {
            self.follow_history_catalog(data, computer, &link);
            match data.answer_history_reads.catalogs[computer].offered {
                Some(true) => {
                    data.answer_history_reads.waiting.remove(computer);
                    return Standing::Offered(link.number);
                }
                Some(false) => {
                    data.answer_history_reads.waiting.remove(computer);
                    return Standing::Absent;
                }
                None => {}
            }
        } else {
            data.answer_history_reads.catalogs.remove(computer);
            if matches!(data.links.link_for(computer), LinkAnswer::NoLink) {
                return Standing::Unreachable;
            }
        }
        let waiting = &mut data.answer_history_reads.waiting;
        let since = *waiting.entry(computer.to_owned()).or_insert_with(|| {
            self.wake_in(GRACE);
            now
        });
        if now.duration_since(since) < GRACE {
            Standing::Unknown
        } else {
            Standing::Unreachable
        }
    }

    /// The connection to the computer `at` over its link now.
    fn history_conn(&self, data: &Data, at: &At) -> Option<Conn> {
        match at {
            None => self.here_conn(),
            Some(computer) => {
                computer_lists::paired_conn(data, data.computer_bindings.get(computer)?)
            }
        }
    }

    /// Reads what the lists in `sight` lack.
    fn read_answer_histories(&self, data: &mut Data, sight: Sight, now: Instant) -> bool {
        let before = Shown::version(&data.answer_history);
        if sight.lists.is_empty() {
            // Nothing is watched or read for a tab nobody sees.
            data.answer_history_reads = Reads::default();
            Shown::apply(&mut data.answer_history, |held| {
                held.lists.demand(BTreeSet::new(), &BTreeMap::new())
            });
            return Shown::version(&data.answer_history) != before;
        }
        let here = if data.permission_reads.down() {
            Standing::Unreachable
        } else if self.here_conn().is_none() || data.module_names.relisting() {
            Standing::Unknown
        } else {
            Standing::Offered(data.permission_reads.link())
        };
        let mut standings = BTreeMap::from([(None, here)]);
        let own = data.this_label().unwrap_or("This computer").to_owned();
        let mut computers = BTreeMap::from([(None, own)]);
        let mut paired: Vec<String> = data.links.paired_computers().into_iter().collect();
        paired.sort();
        let reads = &mut data.answer_history_reads;
        reads
            .catalogs
            .retain(|computer, _| paired.contains(computer));
        reads
            .waiting
            .retain(|computer, _| paired.contains(computer));
        for computer in &paired {
            let standing = self.history_standing(data, computer, now);
            standings.insert(Some(computer.clone()), standing);
            computers.insert(
                Some(computer.clone()),
                data.approval_computer_name(computer),
            );
        }
        // Every pairing gives this app the same fingerprint, which it makes
        // from the app's own account key.
        let this_device = paired.iter().find_map(|computer| {
            let identity = data.approval_keys.registration.pairing_identity(computer)?;
            Some(identity.device_fingerprint().to_owned())
        });
        let offered: BTreeMap<At, u64> = standings
            .iter()
            .filter_map(|(at, standing)| match standing {
                Standing::Offered(link) => Some((at.clone(), *link)),
                _ => None,
            })
            .collect();
        let mut reads = std::mem::take(&mut data.answer_history_reads);
        let answered = reads.answered(data);
        Shown::apply(&mut data.answer_history, |held| {
            let mut changed = held.lists.demand(sight.lists, &standings);
            for at in &answered {
                held.lists.refresh(at);
            }
            changed |= std::mem::replace(&mut held.computers, computers.clone()) != computers;
            changed |= std::mem::replace(&mut held.this_device, this_device.clone()) != this_device;
            changed |= std::mem::replace(&mut held.offered, offered.clone()) != offered;
            changed
        });
        let starts = Shown::quiet(&mut data.answer_history)
            .lists
            .starts(&sight.older, now);
        if starts.iter().any(|start| start.before.is_some()) {
            // The line that older answers are being read appears.
            Shown::apply(&mut data.answer_history, |_| true);
        }
        for start in starts {
            self.read_answer_history(data, start);
        }
        // One wake for the read that may go again first.
        match Shown::peek(&data.answer_history).lists.next_retry(now) {
            Some(wait) if reads.retry.is_none_or(|at| at <= now || at > now + wait) => {
                reads.retry = Some(now + wait);
                self.wake_in(wait);
            }
            Some(_) => {}
            None => reads.retry = None,
        }
        data.answer_history_reads = reads;
        Shown::version(&data.answer_history) != before
    }

    fn read_answer_history(&self, data: &Data, start: Start) {
        // Only a computer with a connection was offered.
        let Some(conn) = self.history_conn(data, &start.at) else {
            return;
        };
        let declarations = data.approval_declarations();
        let out = self.out.clone();
        self.runtime.spawn(async move {
            let read =
                history::read(&conn, &start.query, start.before.as_deref(), declarations).await;
            out.change(move |data| data.answer_history_landed(&start, read));
        });
    }
}

/// Reads what the History tabs in sight lack. Returns whether anything they
/// draw changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let sight = crate::panes::permissions::history::in_sight(s);
    let Some(live) = Shown::quiet(&mut s.live).as_ref() else {
        return false;
    };
    live.read_answer_histories(&mut s.data, sight, Instant::now())
}

impl App {
    /// Whether the history on `at` can be deleted over the link `link`: the
    /// computer keeps one, it is reached over that very link, and no other
    /// deletion there waits for its answer.
    pub(crate) fn can_delete_history(&self, at: &At, link: u64) -> bool {
        let held = Shown::peek(&self.data.answer_history);
        held.offered.get(at) == Some(&link)
            && self.data.history_link_is(at, link)
            && !held.deleting(at)
    }

    /// Deletes the whole history on the computer `at`, once, for the press in
    /// the question's opening `opening` that has passed the input gate. False
    /// when nothing went.
    pub(crate) fn delete_answer_history(&mut self, at: &At, link: u64, opening: u64) -> bool {
        if !self.can_delete_history(at, link) {
            return false;
        }
        let Some(live) = self.live.as_ref() else {
            return false;
        };
        let cancel = Arc::<CancelWrite>::default();
        let write = match at {
            None => live.here_conn().map(|conn| Write::new(conn, cancel)),
            Some(computer) => live.write_to_computer(&mut self.data, computer, link, &cancel),
        };
        let Some(write) = write else {
            return false;
        };
        Shown::apply(&mut self.data.answer_history, |held| {
            held.deletions.insert(
                at.clone(),
                Asked {
                    opening,
                    ended: None,
                },
            );
            true
        });
        let (out, at) = (live.out.clone(), at.clone());
        live.runtime.spawn(async move {
            let params = history::delete_params();
            let reply = write
                .call(Op::ConsentHistoryDelete, &params, history::delete_options())
                .await;
            let outcome = history::deletion(reply);
            out.change(move |data| data.answer_history_deleted(&at, opening, outcome));
        });
        true
    }
}

/// For a picture: what the computers `computers` gave of the list `query`,
/// each with its name, whether it is reached and its pages. A picture has no
/// connection, so nothing is read or changed after it.
pub(crate) fn scene(
    data: &mut Data,
    query: &Query,
    computers: Vec<(At, &str, Standing, Vec<Page>)>,
) {
    let now = Instant::now();
    let mut held = Held::default();
    let standings = computers
        .iter()
        .map(|(at, _, standing, _)| (at.clone(), *standing))
        .collect();
    held.lists.demand([query.clone()].into(), &standings);
    let mut pages = BTreeMap::new();
    for (at, name, standing, given) in computers {
        held.computers.insert(at.clone(), name.to_owned());
        if let Standing::Offered(link) = standing {
            held.offered.insert(at.clone(), link);
        }
        pages.insert(at, given.into_iter());
    }
    loop {
        let starts = held.lists.starts(&[query.clone()].into(), now);
        let landed = starts.iter().filter(|start| {
            let page = pages.get_mut(&start.at).and_then(Iterator::next);
            page.is_some_and(|page| held.lists.landed(start, Ok(page), now))
        });
        if landed.count() == 0 {
            break;
        }
    }
    *data.answer_history = held;
}

#[cfg(test)]
mod tests;
