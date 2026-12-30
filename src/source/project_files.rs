//! Bringing a project's files from its folder on one computer to its folder
//! on another: the reads and the two writes engram serves for it, each sent
//! to exactly the computer the Projects place names, and their answers.
//!
//! This computer is reached over the app's own connection. A paired
//! computer is reached only over the app's link to it, with the catalog
//! observed on that link: its reads go through `Conn::call_details`, and
//! its writes through `DetailsCatalog::send_project_files`, which sends
//! nothing unless that computer still offers the write itself. Right
//! before a write is handed over, on either kind of computer, the task asks
//! the Projects place whether it may still go ([`Event::MaySend`]): only
//! the place knows whether the review it was pressed in still stands. A
//! write that place holds back never leaves, and nothing here sends a
//! write again by itself.
//!
//! What to send, and what an answer means, the place decides by the rules
//! in `alfonso_core::panes::project_transfer`. The records of the writes,
//! the withdrawal marks and the saved pairs read are kept here, in memory
//! only, shared by every window.

use std::collections::BTreeMap;
use std::sync::Arc;

use alfonso_core::panes::project_transfer::{Attempt, Class, Marks, Records};
use alfonso_core::wire::backup::{Request, checked_options};
use alfonso_core::wire::bindings::{Binding, Computer};
use alfonso_core::wire::conn::{CancelWrite, DetailsUnavailable};
use alfonso_core::wire::project_files::{self, SavedPair};
use alfonso_core::wire::{call_options, request};
use subc_client_rs::CallError;
use tokio::sync::oneshot;

use crate::shown::Shown;
use crate::source::Data;
use crate::source::projects::paired::Destination;
use crate::state::App;

#[cfg(test)]
tests_in! { source: mod tests; }

/// Where one request goes.
pub(crate) enum To {
    /// This computer, over the app's own connection.
    Here,
    /// A paired computer, over its current link and the catalog observed on
    /// that link.
    Paired(Destination),
}

/// A paired computer's link and session as the app observes them now: the
/// link's binding, and the number of the latest catalog the computer gave
/// over it, which a new session on the same link moves on.
pub(crate) type LinkSession = (u64, Option<u64>);

/// The link and session of the paired computer `binding` reaches.
pub(crate) fn link_of(data: &Data, binding: &Binding) -> LinkSession {
    let receipt = match &binding.computer {
        Computer::Paired { fingerprint, .. } => {
            data.details_actions.offers.receipt(fingerprint, binding)
        }
        Computer::Here => None,
    };
    (binding.number, receipt)
}

impl To {
    /// The link and session a paired computer's request goes over; none
    /// for this computer.
    fn link(&self, data: &Data) -> Option<LinkSession> {
        match self {
            Self::Here => None,
            Self::Paired(to) => Some(link_of(data, &to.binding)),
        }
    }
}

/// Which read an answer is to, so that it reaches only what asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// The pairs the computer `machine` has brought `project`'s files
    /// through, by the read's number.
    Sources {
        machine: String,
        project: String,
        read: u64,
    },
    /// A read of one window's review: the window's number, the review's
    /// id, the review's own number for the read, and its step.
    Review {
        window: u64,
        review: u64,
        read: u64,
        step: Step,
    },
    /// The roster read that starts a Try again of a lost write.
    Roster(Attempt),
}

/// What a review's read is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The roster read when the review's folders were chosen, which gates
    /// the backup press.
    Selection,
    /// The roster read a Preview press makes before its preview.
    Roster,
    Preview,
    /// A further page of one of the preview's lists.
    Page,
}

pub(crate) enum Event {
    Read(Asked, Result<Vec<u8>, CallError>),
    /// How the write of an attempt ended, as the transport handed it back.
    Written(Attempt, Result<Vec<u8>, CallError>),
    /// The write of an attempt asks whether it may be handed over now; the
    /// answer goes back on the channel.
    MaySend(Attempt, oneshot::Sender<bool>),
}

/// What a computer's saved pairs are read over: its session, as the app
/// observes it when it asks. An answer to a read asked over another session
/// says nothing of the computer now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Session {
    /// A paired computer's link binding and the number of the catalog
    /// received over it: a new link, or a new session on the same link,
    /// gives a new catalog. None for this computer.
    pub(crate) link: Option<(u64, u64)>,
    /// Whether the account could give links then: signing out, or in,
    /// changes what every computer's pairs belong to.
    pub(crate) account: bool,
}

/// One saved-pairs read: its number, the session it was asked over, and
/// the poll it was asked in ([`Held::tick`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourcesRead {
    pub(crate) number: u64,
    pub(crate) session: Session,
    asked: u64,
}

/// The latest `project_files.sources` read of one computer for one
/// project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Saved {
    /// The latest read sent: only its answer is kept, and one sent before
    /// it never replaces what it answers.
    latest: Option<SourcesRead>,
    /// Whether that read is still on its way.
    out: bool,
    /// The pairs the last good read gave or, while none was good, the kind of
    /// the latest one's failure. `None` until one answered.
    answer: Option<Result<Vec<SavedPair>, Class>>,
    /// A read asked before this poll can't stand for the pairs now: a write
    /// into one of the computer's folders settled since, or the person
    /// asked to read them again.
    stale_before: u64,
}

impl Saved {
    /// The pairs the last good read gave. A later read that fails leaves
    /// them: it doesn't say that they changed.
    pub(crate) fn pairs(&self) -> Option<&[SavedPair]> {
        match &self.answer {
            Some(Ok(pairs)) => Some(pairs),
            _ => None,
        }
    }

    /// Why the latest answered read failed, while none was good.
    pub(crate) fn failed(&self) -> Option<Class> {
        match &self.answer {
            Some(Err(class)) => Some(*class),
            _ => None,
        }
    }

    pub(crate) fn out(&self) -> bool {
        self.out
    }

    /// The latest read sent.
    pub(crate) fn latest(&self) -> Option<SourcesRead> {
        self.latest
    }
}

/// What the app observed of one paired computer's pairing over time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pairing {
    /// The newest binding seen for the computer, kept after its link drops.
    pub(crate) last_binding: Option<u64>,
    /// The binding the computer's current pairing id was read over, as last
    /// seen while it had a link.
    pub(crate) status_binding: Option<u64>,
}

/// What the place last observed, as the versions of everything the rules
/// read: while none of them moves, holding the records, marks and reviews
/// to it again would find nothing new, so an idle poll skips that work.
pub(crate) type Stamp = [u64; 8];

/// Everything the app holds for bringing files, app-wide and in memory.
#[derive(Default)]
pub(crate) struct Held {
    /// The latest saved-pairs read of each computer, by machine id and
    /// project id.
    saved: BTreeMap<(String, String), Saved>,
    /// Numbers every saved-pairs read, so an earlier read's answer is never
    /// taken for the latest's.
    reads: u64,
    /// Counts the polls that asked for saved pairs, so a page shown again
    /// can tell a read asked for it from one asked before.
    clock: u64,
    /// The two writes, one record per target they are held against.
    pub(crate) records: Records,
    /// The withdrawals of paired computers' folders the app observed.
    pub(crate) marks: Marks,
    /// What the app observed of each paired computer's pairing, by
    /// fingerprint.
    pub(crate) pairings: BTreeMap<String, Pairing>,
    /// What the records, marks and reviews were last held to.
    pub(crate) observed: Option<Stamp>,
    /// Each write handed to a task and not yet answered: its attempt, the
    /// link and session it was handed over for (`None` for this computer),
    /// which the last check before it leaves compares with the computer's
    /// then, and the cancel the link consults until it hands the write
    /// over, which the poll pulls once that computer withdraws what the
    /// write needs.
    sent: Vec<(Attempt, Option<LinkSession>, Arc<CancelWrite>)>,
    events: Vec<Event>,
}

impl Held {
    /// The latest saved-pairs read of `machine` for `project`.
    pub(crate) fn saved(&self, machine: &str, project: &str) -> Option<&Saved> {
        self.saved.get(&(machine.to_owned(), project.to_owned()))
    }

    /// A new poll that may ask for saved pairs; returns its number.
    pub(crate) fn tick(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }
    /// Whether `machine`'s saved pairs of `project` were asked for over
    /// `session` in the poll `since` or a later one, and none asked before
    /// that can stand: such a read, answered or still on its way, serves
    /// every window that asks in that poll or before.
    pub(crate) fn asked_since(
        &self,
        machine: &str,
        project: &str,
        session: Session,
        since: u64,
    ) -> bool {
        self.saved(machine, project).is_some_and(|saved| {
            saved.latest.is_some_and(|read| {
                read.session == session && read.asked >= since.max(saved.stale_before)
            })
        })
    }

    /// The saved pairs read so far of `machine` for `project` no longer
    /// stand for it: the next poll that wants them reads them again, and a
    /// read on its way now is replaced.
    pub(crate) fn stale(&mut self, machine: &str, project: &str) {
        let clock = self.clock;
        self.saved
            .entry((machine.to_owned(), project.to_owned()))
            .or_default()
            .stale_before = clock + 1;
    }

    /// The link the write of `attempt` was handed over for: `Some(None)`
    /// for this computer, `None` when no such write is out.
    pub(crate) fn sent_over(&self, attempt: Attempt) -> Option<Option<LinkSession>> {
        self.sent
            .iter()
            .find(|(sent, ..)| *sent == attempt)
            .map(|(_, link, _)| *link)
    }

    /// The writes handed to a paired computer's link and not yet answered.
    pub(crate) fn paired_out(&self) -> impl Iterator<Item = Attempt> + '_ {
        self.sent
            .iter()
            .filter(|(_, link, _)| link.is_some())
            .map(|(attempt, ..)| *attempt)
    }

    /// Holds back the write of `attempt` for good, unless its link has
    /// already handed it over: what it went out for no longer stands.
    pub(crate) fn hold_back(&self, attempt: Attempt) {
        if let Some((.., cancel)) = self.sent.iter().find(|(sent, ..)| *sent == attempt) {
            cancel.cancel();
        }
    }

    /// Each project and folder that a saved pair read from any computer
    /// names as coming from the computer `machine`, once each.
    pub(crate) fn sources_from(&self, machine: &str) -> Vec<(String, String)> {
        let mut named: Vec<(String, String)> = Vec::new();
        for ((_, project), saved) in &self.saved {
            for pair in saved.pairs().unwrap_or_default() {
                if pair.from.machine.as_deref() == Some(machine)
                    && !named
                        .iter()
                        .any(|(of, path)| of == project && *path == pair.from.path)
                {
                    named.push((project.clone(), pair.from.path.clone()));
                }
            }
        }
        named
    }

    /// Takes the answers that came since the last poll.
    pub(crate) fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// The answer to saved-pairs read `read` of `machine` for `project`.
    /// Only the latest read's answer counts; an earlier one's, a failure
    /// included, never replaces what a later one gives. When `keep` is
    /// false the computer can no longer be asked as it was then, so the
    /// answer is dropped and the next want reads afresh. Returns whether
    /// what the place shows changed.
    pub(crate) fn sources_answered(
        &mut self,
        (machine, project): (&str, &str),
        read: u64,
        result: Result<Vec<u8>, CallError>,
        keep: bool,
    ) -> bool {
        let Some(saved) = self
            .saved
            .get_mut(&(machine.to_owned(), project.to_owned()))
            .filter(|saved| saved.latest.is_some_and(|latest| latest.number == read))
        else {
            return false;
        };
        saved.out = false;
        if !keep {
            saved.latest = None;
            return true;
        }
        let answer = project_files::pairs(result).map_err(|failure| Class::of(&failure));
        if answer.is_ok() || saved.pairs().is_none() {
            saved.answer = Some(answer);
        }
        true
    }

    /// The write of `attempt` came back: it is no longer out.
    pub(crate) fn written(&mut self, attempt: Attempt) {
        self.sent.retain(|(sent, ..)| *sent != attempt);
    }
}

fn push(data: &mut Data, event: Event) {
    Shown::quiet(&mut data.project_files).events.push(event);
}

/// An answer that says the request never left this app.
fn not_sent() -> CallError {
    CallError::NotSent(Box::new(DetailsUnavailable))
}

/// Reads `project`'s saved pairs from the computer `machine`, reached as
/// `to` over `session`, in place of any read of them still on its way: that
/// read's answer is never taken once this one is asked. The caller has
/// found that no read asked recently enough serves it
/// ([`Held::asked_since`]).
pub(crate) fn read_sources(
    s: &mut App,
    to: Option<To>,
    (machine, project): (&str, &str),
    session: Session,
) {
    // A changed draw: the computer's pairs are being read now.
    let held = &mut *s.data.project_files;
    held.reads += 1;
    let read = SourcesRead {
        number: held.reads,
        session,
        asked: held.clock,
    };
    let saved = held
        .saved
        .entry((machine.to_owned(), project.to_owned()))
        .or_default();
    saved.latest = Some(read);
    saved.out = true;
    let asked = Asked::Sources {
        machine: machine.to_owned(),
        project: project.to_owned(),
        read: read.number,
    };
    self::read(s, to, project_files::sources(project), asked);
}

/// Sends the read `(op, params)` to `to`, with the default wait. Its answer
/// comes back as [`Event::Read`] with `asked`; with no way to reach the
/// computer (`to` is `None` when the place has none), at once as not sent.
pub(crate) fn read(s: &mut App, to: Option<To>, (op, params): Request, asked: Asked) {
    let conn = match &to {
        Some(To::Here) => s.live.as_ref().and_then(|live| live.here_conn()),
        Some(To::Paired(to)) => super::computer_lists::paired_conn(&s.data, &to.binding),
        None => None,
    };
    let (Some(to), Some(conn), Some(live)) = (to, conn, s.live.as_ref()) else {
        push(&mut s.data, Event::Read(asked, Err(not_sent())));
        s.wake_for_poll();
        return;
    };
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let result = match &to {
            To::Here => conn.call(op, &params, call_options()).await,
            To::Paired(to) => {
                conn.call_details(&to.binding, &to.catalog, op, &params, call_options())
                    .await
            }
        };
        out.change(move |data| push(data, Event::Read(asked, result)));
    });
}

/// Sends the write of `attempt`, `(op, params)`, to `to`, once. Right
/// before it is handed over, the task asks the poll whether it may still go
/// ([`Event::MaySend`]); an app that doesn't answer holds it back. Until a
/// paired computer's link hands it over, the poll can still hold it back
/// ([`Held::hold_back`]). It waits
/// for engram's answer as long as engram's own wait for the receiving
/// computer's confirmation allows. How it ended comes back as
/// [`Event::Written`]; with no way to reach the computer (`to` is `None`
/// when the place has none), at once as not sent.
pub(crate) fn send(s: &mut App, to: Option<To>, attempt: Attempt, (op, params): Request) {
    let Some(to) = to.filter(|_| s.live.is_some()) else {
        push(&mut s.data, Event::Written(attempt, Err(not_sent())));
        s.wake_for_poll();
        return;
    };
    let link = to.link(&s.data);
    // The poll keeps the cancel, so it can hold the write back for as long
    // as the link hasn't handed it over.
    let cancel = Arc::new(CancelWrite::default());
    Shown::quiet(&mut s.data.project_files)
        .sent
        .push((attempt, link, cancel.clone()));
    let live = s.live.as_ref().expect("checked the connection");
    let here = live.here_conn();
    let out = live.out.clone();
    live.runtime.spawn(async move {
        let asks = out.clone();
        let may_send = move || {
            let (answer, answered) = oneshot::channel();
            asks.change(move |data| push(data, Event::MaySend(attempt, answer)));
            async move { answered.await.unwrap_or(false) }
        };
        let result = match to {
            To::Here => match here {
                Some(conn) if may_send().await && !cancel.cancelled() => {
                    conn.call(
                        op,
                        &params,
                        alfonso_core::wire::operation_options(op, checked_options(), None),
                    )
                    .await
                }
                _ => Err(not_sent()),
            },
            To::Paired(to) => {
                let (_, _, body) = request(op, &params);
                to.catalog
                    .send_project_files(&to.binding, (op, body), may_send, &cancel)
                    .await
            }
        };
        out.change(move |data| push(data, Event::Written(attempt, result)));
    });
}
