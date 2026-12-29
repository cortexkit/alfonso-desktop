//! Archives of Alfonsos that a paired computer holds. The start goes to
//! that computer as one paired change (`agent_dialogs::details::change`),
//! and its answer comes back here whatever has happened to the dialog since.
//! The archive is then followed on the computer it started on, over that
//! computer's own link: its status, its watch and its Cancel go there,
//! whoever holds the Alfonso later. Its file stays on that computer, so
//! nothing here looks for it or offers a copy of it.

use alfonso_core::panes::details_dialog::elsewhere::ANOTHER_COMPUTER;
use alfonso_core::panes::details_dialog::remote_actions::{
    Action as Paired, ConflictKey, Done, Outcome,
};
use alfonso_core::panes::details_dialog::shown_source::{ComputerLink, ShownSource};
use alfonso_core::wire::bindings::Binding;
use alfonso_core::wire::conn::DetailsCatalog;

use super::*;
use crate::source::agent_dialogs::details::change::Proof;

/// How many times a status read is asked over a newer link to an archive's
/// starting computer before its watch may open there; after that, nothing
/// more is asked over that link and catalog.
const RESUME_TRIES: u32 = 3;

/// Where a paired archive started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Origin {
    /// The computer, and the link to it that its last status came over.
    pub(crate) link: ComputerLink,
    /// Its name as shown when the start was pressed.
    pub(crate) name: Option<String>,
}

impl Origin {
    /// The computer's name, for words.
    pub(crate) fn computer(&self) -> &str {
        self.name.as_deref().unwrap_or(ANOTHER_COMPUTER)
    }

    /// Whether `source` shows the Alfonso from this same pairing.
    fn shows(&self, source: &ShownSource) -> bool {
        matches!(source, ShownSource::Paired(holder) if holder.pair() == self.link.pair)
    }
}

/// How the link to an archive's starting computer stands now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OriginLink {
    /// The link the last status came over, with its offers known.
    Same,
    /// A newer link to the same pairing, with its offers known: a status
    /// read over it must come first.
    New,
    /// A link whose offers aren't known yet.
    Waiting,
    /// No link to that computer, or it was paired again since: it can't be
    /// reached, and no other computer stands in for it.
    Gone,
}

pub(crate) fn origin_link(data: &Data, origin: &Origin) -> OriginLink {
    let computer = origin.link.pair.fingerprint.as_str();
    let Some(link) = data.computer_bindings.get(computer) else {
        return OriginLink::Gone;
    };
    let repaired = origin.link.pair.pairing_id.is_some()
        && data.approval_keys.pairing_id(computer) != origin.link.pair.pairing_id.as_deref();
    if repaired {
        return OriginLink::Gone;
    }
    let known = Shown::peek(&data.details_actions)
        .offers
        .catalog(computer, link)
        .is_some();
    if !known {
        OriginLink::Waiting
    } else if link.number == origin.link.generation {
        OriginLink::Same
    } else {
        OriginLink::New
    }
}

/// The task that follows a paired archive, and the link and catalog it
/// follows over. Dropping it stops the task.
pub(super) struct Following {
    link: u64,
    catalog: Option<u64>,
    task: tokio::task::AbortHandle,
}

impl Drop for Following {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Where the archive of `agent` started, when a paired computer holds it.
pub(super) fn origin_of<'a>(archives: &'a Archives, agent: &str) -> Option<&'a Origin> {
    archives.0.get(agent)?.origin.as_ref()
}

/// Keeps a start of `agent` pressed for the paired computer `origin`, sent
/// as `request`, from the press on: its answer, and an explicit retry of
/// it, find it here whatever happens to the dialog.
pub(crate) fn start_paired(s: &mut App, agent: Agent, origin: Origin, request: String) {
    let computer = origin.computer().to_owned();
    // A start pressed again under its own key leaves nothing of it aside.
    s.data
        .archives
        .1
        .retain(|kept| kept.agent.id != agent.id || kept.request != request);
    s.data.archives.0.insert(
        agent.id.clone(),
        Entry {
            agent,
            computer,
            request,
            state: State::Starting,
            origin: Some(origin),
        },
    );
}

/// A press on Cancel under the paired archive `cut` of `agent`: the
/// Cancel's request key, the same for an explicit retry of it. None when
/// the archive can't be cancelled now.
pub(crate) fn cancel_paired(s: &mut App, agent: &str, cut: &str) -> Option<String> {
    origin_of(&s.data.archives, agent)?;
    let held = accepted(&mut s.data.archives, agent, cut).filter(|held| held.can_cancel())?;
    held.cancel = Cancel::Pending;
    Some(held.cancel_key.get_or_insert_with(outbox::new_id).clone())
}

/// How a paired start or Cancel sent as `attempt` ended, from the paired
/// change's own outcome, including one never sent. Only the attempt it was
/// sent as changes: a later start or Cancel is not this one.
pub(crate) fn changed(
    data: &mut Data,
    agent: &str,
    action: Paired,
    attempt: &str,
    outcome: &Outcome<Done>,
) {
    match action {
        Paired::ConfirmArchive => started(data, agent, attempt, outcome),
        Paired::Cancel => cancelled(data, agent, attempt, outcome),
        _ => {}
    }
}

fn started(data: &mut Data, agent: &str, attempt: &str, outcome: &Outcome<Done>) {
    let Some(origin) = data
        .archives
        .0
        .get(agent)
        .filter(|entry| entry.request == attempt && matches!(entry.state, State::Starting))
        .and_then(|entry| entry.origin.clone())
    else {
        return;
    };
    // A sending that never left keeps an earlier unanswered sending's key:
    // that one may have started the archive, so its retry stays.
    let unresolved = Paired::ConfirmArchive
        .conflict_key(&origin.link.pair, agent, None)
        .is_some_and(|key| {
            Shown::peek(&data.details_actions)
                .in_flight
                .sending(&key, attempt)
                .is_some()
        });
    let state = match outcome {
        Outcome::Done(Done::Archiving(started)) => State::Accepted(Box::new(Accepted::new(
            started.cut_id.clone(),
            agent.to_owned(),
        ))),
        Outcome::Refused(refusal) => State::Rejected(Rejected {
            error: Error::Refused(wire::Refusal {
                code: refusal.code.clone(),
                detail: refusal.detail.clone(),
            }),
            retry: None,
        }),
        // It may have started the archive: only an explicit retry under
        // the same key may ask again, and only that computer.
        Outcome::Uncertain | Outcome::Done(_) => State::Rejected(Rejected {
            error: Error::Unanswered { maybe_sent: true },
            retry: Some(Protection::AccountKeys),
        }),
        Outcome::Unsent(_) => State::Rejected(Rejected {
            error: disconnected(),
            retry: unresolved.then_some(Protection::AccountKeys),
        }),
    };
    let follows = matches!(state, State::Accepted(_));
    Shown::apply(&mut data.archives, |entries| {
        let entry = entries.0.get_mut(agent).expect("the start found above");
        entry.state = state;
        true
    });
    if follows {
        Shown::quiet(&mut data.details_actions).follow_origin(agent, origin.link);
    }
}

fn cancelled(data: &mut Data, agent: &str, attempt: &str, outcome: &Outcome<Done>) {
    Shown::apply(&mut data.archives, |entries| {
        let Some(entry) = entries
            .0
            .get_mut(agent)
            .filter(|entry| entry.origin.is_some())
        else {
            return false;
        };
        let State::Accepted(held) = &mut entry.state else {
            return false;
        };
        if held.cancel_key.as_deref() != Some(attempt) || !matches!(held.cancel, Cancel::Pending) {
            return false;
        }
        held.cancel = match outcome {
            Outcome::Done(Done::Cancelling(reply)) => {
                held.advance(|progress| progress.apply_cancel(reply.clone()));
                Cancel::Idle
            }
            Outcome::Refused(refusal) => {
                let refusal = wire::Refusal {
                    code: refusal.code.clone(),
                    detail: refusal.detail.clone(),
                };
                held.progress.apply_cancel_refusal(&refusal);
                held.status_due = true;
                Cancel::Failed(Error::Refused(refusal))
            }
            // It may have reached that computer: its status says how the
            // archive stands, and only an explicit press sends it again.
            Outcome::Uncertain | Outcome::Done(_) => {
                held.status_due = true;
                Cancel::Failed(Error::Unanswered { maybe_sent: true })
            }
            Outcome::Unsent(_) => Cancel::Failed(disconnected()),
        };
        true
    });
    release_ended(data, agent);
}

/// Stops observing the starting computer's offers for an archive of
/// `agent` that has ended, once no Cancel of it still holds its conflict
/// key: a Cancel whose answer was lost is settled by a status read there.
fn release_ended(data: &mut Data, agent: &str) {
    let Some(entry) = data.archives.0.get(agent) else {
        return;
    };
    let (Some(origin), State::Accepted(held)) = (&entry.origin, &entry.state) else {
        return;
    };
    if held.active() || cancel_held(data, agent, origin, held) {
        return;
    }
    let link = origin.link.clone();
    Shown::quiet(&mut data.details_actions).forget_origin(agent, &link);
}

/// The conflict key a Cancel of the archive of `agent` at `origin` takes.
fn cancel_key(origin: &Origin, agent: &str) -> Option<ConflictKey> {
    Paired::Cancel.conflict_key(&origin.link.pair, agent, None)
}

/// Whether the Cancel last pressed under `held` still holds its conflict
/// key: on its way, or its answer lost and nothing has settled it since.
pub(super) fn cancel_held(data: &Data, agent: &str, origin: &Origin, held: &Accepted) -> bool {
    let (Some(attempt), Some(key)) = (held.cancel_key.as_deref(), cancel_key(origin, agent)) else {
        return false;
    };
    Shown::peek(&data.details_actions)
        .in_flight
        .sending(&key, attempt)
        .is_some()
}

/// The proof a status read asked now carries for the Cancel last pressed
/// under `held`: only once that Cancel's last sending has ended unanswered.
fn cancel_proof(data: &Data, agent: &str, origin: &Origin, held: &Accepted) -> Option<Proof> {
    let attempt = held.cancel_key.as_deref()?;
    Proof::of(
        Shown::peek(&data.details_actions),
        cancel_key(origin, agent)?,
        attempt,
    )
}

/// A status showing the archive of `agent` cancelling or ended settles
/// the Cancel last pressed under it whose answer was lost: nothing that
/// Cancel did or didn't do can change the archive any more. A status read
/// settles it only with the proof taken when the read was asked
/// (`issued`), so never a later sending of that Cancel; any other status
/// only once that Cancel's last sending has ended, as its proof says.
fn settle_cancel(data: &mut Data, agent: &str, issued: Option<Option<Proof>>) {
    let proof = match issued {
        Some(proof) => proof,
        None => data.archives.0.get(agent).and_then(|entry| {
            let State::Accepted(held) = &entry.state else {
                return None;
            };
            cancel_proof(data, agent, entry.origin.as_ref()?, held)
        }),
    };
    let Some(proof) = proof else {
        return;
    };
    Shown::apply(&mut data.details_actions, |actions| {
        if !proof.current(actions) {
            return false;
        }
        proof.settle(actions);
        true
    });
}

/// Keeps every start and its retry with the computer it was meant for. A
/// retry of this computer's own start, and the ticket it carries, no longer
/// applies once the Alfonso is shown from anywhere else, and is dropped. A
/// paired start whose answer was lost is set aside while the Alfonso is
/// shown from anywhere but that pairing, and comes back for an explicit
/// retry when that pairing shows it again, over whatever link. Each retry
/// then needs a fresh press after fresh reads.
pub(super) fn keep_with_origin(s: &mut App) {
    let archives = &s.data.archives;
    let mut dropped = Vec::new();
    let mut aside = Vec::new();
    for (id, entry) in &archives.0 {
        let State::Rejected(rejection) = &entry.state else {
            continue;
        };
        if rejection.retry.is_none() {
            continue;
        }
        let source = s.data.shown_source(id);
        match &entry.origin {
            None if source != ShownSource::Local => dropped.push(id.clone()),
            Some(origin) if !origin.shows(&source) => aside.push(id.clone()),
            _ => {}
        }
    }
    let back: Vec<usize> = archives
        .1
        .iter()
        .enumerate()
        .filter(|(_, kept)| {
            let source = s.data.shown_source(&kept.agent.id);
            kept.origin
                .as_ref()
                .is_some_and(|origin| origin.shows(&source))
                && archives
                    .0
                    .get(&kept.agent.id)
                    .is_none_or(|entry| !holds(entry))
        })
        .map(|(at, _)| at)
        .collect();
    if dropped.is_empty() && aside.is_empty() && back.is_empty() {
        return;
    }
    Shown::apply(&mut s.data.archives, |entries| {
        for id in dropped {
            if let Some(State::Rejected(rejection)) =
                entries.0.get_mut(&id).map(|entry| &mut entry.state)
            {
                rejection.retry = None;
            }
        }
        // Taken out before any is set aside, so one set aside now never
        // comes straight back.
        let returning: Vec<Entry> = back
            .into_iter()
            .rev()
            .map(|at| entries.1.remove(at))
            .collect();
        for id in aside {
            if let Some(entry) = entries.0.remove(&id) {
                entries.1.push(entry);
            }
        }
        for entry in returning {
            entries.0.insert(entry.agent.id.clone(), entry);
        }
        true
    });
}

/// Whether `entry` must stay where it is: a start on its way, an archive
/// under way, or a retry still to press.
fn holds(entry: &Entry) -> bool {
    match &entry.state {
        State::Starting => true,
        State::Accepted(held) => held.active(),
        State::Rejected(rejection) => rejection.retry.is_some(),
    }
}

/// Follows each paired archive under way on the computer it started on,
/// over that computer's current link once its offers are known. A follow
/// over an older link or catalog stops and starts again over the new one;
/// over a newer link than the archive's last status came by, a status read
/// must answer before its watch opens. One whose computer can't be reached
/// stops, and nothing else is asked in its place. A status read is also
/// made once after a Cancel whose answer was lost or refused, even after
/// the archive ended, while that Cancel still holds its conflict key.
pub(super) fn follow(s: &mut App) {
    let plans: Vec<(String, String, Origin, bool, Option<Proof>)> = s
        .data
        .archives
        .0
        .iter()
        .filter_map(|(id, entry)| {
            let origin = entry.origin.as_ref()?;
            let State::Accepted(held) = &entry.state else {
                return None;
            };
            let settling = held.status_due && cancel_held(&s.data, id, origin, held);
            (held.active() || settling).then(|| {
                let proof = cancel_proof(&s.data, id, origin, held);
                let cut = held.progress.cut_id.clone();
                (id.clone(), cut, origin.clone(), held.active(), proof)
            })
        })
        .collect();
    for (agent, cut, origin, active, proof) in plans {
        let computer = origin.link.pair.fingerprint.clone();
        let link = match origin_link(&s.data, &origin) {
            OriginLink::Same | OriginLink::New => s.data.computer_bindings.get(&computer).cloned(),
            OriginLink::Waiting | OriginLink::Gone => None,
        };
        let found = link.and_then(|link| {
            let catalog = Shown::peek(&s.data.details_actions)
                .offers
                .catalog(&computer, &link)
                .cloned()?;
            let conn = crate::source::computer_lists::paired_conn(&s.data, &link)?;
            Some((link, catalog, conn))
        });
        let Some(live) = s.live.as_ref() else {
            return;
        };
        let Some(held) = accepted(Shown::quiet(&mut s.data.archives), &agent, &cut) else {
            continue;
        };
        let Some((link, catalog, conn)) = found else {
            held.following = None;
            continue;
        };
        let current = held.following.as_ref().is_some_and(|following| {
            following.link == link.number && following.catalog == catalog.generation()
        });
        let task = Task {
            agent: agent.clone(),
            cut: cut.clone(),
            computer: computer.clone(),
            resume: link.number != origin.link.generation,
            link,
            catalog,
            conn,
        };
        if !active {
            // An ended archive is only read once more, for its Cancel.
            held.following = None;
            held.status_due = false;
            task.read_once(live, held.heard, proof);
        } else if !current {
            held.following = Some(task.follow(live));
            if held.status_due {
                // The follow starts with a status read of its own.
                held.status_due = false;
            }
        } else if held.status_due {
            held.status_due = false;
            task.read_once(live, held.heard, proof);
        }
    }
}

/// What a follow or a status read of one paired archive goes over.
struct Task {
    agent: String,
    cut: String,
    computer: String,
    /// The link is newer than the one the archive's last status came by.
    resume: bool,
    link: Binding,
    catalog: DetailsCatalog,
    conn: Conn,
}

impl Task {
    fn follow(self, live: &Live) -> Following {
        let out = live.out.clone();
        let (link, catalog) = (self.link.number, self.catalog.generation());
        let task = live.runtime.spawn(async move {
            let Self {
                agent,
                cut,
                computer,
                resume,
                link,
                catalog,
                conn,
            } = &self;
            let hear = |status: Status, heard: Heard| {
                let (agent, cut, computer) = (agent.clone(), cut.clone(), computer.clone());
                let generation = link.number;
                out.change(move |data| {
                    frame(data, &agent, &cut, &computer, generation, status, heard);
                });
            };
            let status = || wire::status_at(conn, link, catalog, cut);
            let watch = || wire::watch_at(conn, link, catalog, cut);
            if *resume {
                wire::resume(
                    agent,
                    cut,
                    RESUME_TRIES,
                    status,
                    watch,
                    |status| hear(status, Heard::read(None, None)),
                    |status| hear(status, Heard::followed()),
                )
                .await;
            } else {
                wire::follow(agent, cut, status, watch, |status| {
                    hear(status, Heard::followed());
                })
                .await;
            }
        });
        Following {
            link,
            catalog,
            task: task.abort_handle(),
        }
    }

    /// One status read, which changes what is shown only if no status
    /// changed it since `heard`, and settles a lost Cancel only with
    /// `proof`, taken as it is asked.
    fn read_once(self, live: &Live, heard: u64, proof: Option<Proof>) {
        let out = live.out.clone();
        live.runtime.spawn(async move {
            let result = wire::status_at(&self.conn, &self.link, &self.catalog, &self.cut).await;
            if let Ok(status) = result {
                let generation = self.link.number;
                out.change(move |data| {
                    let heard = Heard::read(Some(heard), Some(proof));
                    frame(
                        data,
                        &self.agent,
                        &self.cut,
                        &self.computer,
                        generation,
                        status,
                        heard,
                    );
                });
            }
        });
    }
}

/// Where a status of a paired archive came from, which decides what it may
/// change.
struct Heard {
    /// A status read: the first one of the archive over a newer link of the
    /// same pairing resumes the archive there. A watch frame never does.
    resumes: bool,
    /// For a read asked to check on a Cancel: how many statuses had changed
    /// what is shown when it was asked.
    asked: Option<u64>,
    /// For that read: the proof for a lost Cancel taken as it was asked,
    /// the only one it may settle that Cancel with.
    issued: Option<Option<Proof>>,
}

impl Heard {
    fn followed() -> Self {
        Self {
            resumes: false,
            asked: None,
            issued: None,
        }
    }

    fn read(asked: Option<u64>, issued: Option<Option<Proof>>) -> Self {
        Self {
            resumes: true,
            asked,
            issued,
        }
    }
}

/// A status of the paired archive `cut` of `agent`, from `computer` over
/// its link `generation`. One over a link since replaced, or from a
/// computer paired again since, is never the archive's. Over a newer link
/// of the same pairing, only a status read resumes the archive, and a
/// frame before it is dropped. A read asked before a later status changed
/// what is shown doesn't change it again. A status showing the archive
/// cancelling or ended settles a Cancel whose answer was lost.
fn frame(
    data: &mut Data,
    agent: &str,
    cut: &str,
    computer: &str,
    generation: u64,
    status: Status,
    heard: Heard,
) {
    if !Shown::peek(&data.computer_bindings).is_current(computer, generation)
        || status.agent_id != agent
        || status.cut_id != cut
    {
        return;
    }
    let Some(before) = origin_of(&data.archives, agent)
        .filter(|origin| {
            origin.link.pair.fingerprint == computer
                && origin_link(data, origin) != OriginLink::Gone
        })
        .map(|origin| origin.link.clone())
    else {
        return;
    };
    let resumes = before.generation != generation;
    if resumes && !heard.resumes {
        return;
    }
    let settles = matches!(
        status.state,
        Stage::Cancelling | Stage::Done | Stage::Failed { .. }
    );
    let mut seen = false;
    Shown::apply(&mut data.archives, |entries| {
        let Some(entry) = entries.0.get_mut(agent) else {
            return false;
        };
        let (Some(origin), State::Accepted(held)) = (&mut entry.origin, &mut entry.state) else {
            return false;
        };
        if held.progress.cut_id != cut {
            return false;
        }
        seen = true;
        if resumes {
            origin.link.generation = generation;
        }
        if heard.asked.is_some_and(|asked| asked != held.heard) {
            return resumes;
        }
        let applied = held.apply(status);
        if applied {
            held.heard += 1;
        }
        applied || resumes
    });
    if !seen {
        return;
    }
    if resumes {
        let actions = Shown::quiet(&mut data.details_actions);
        actions.forget_origin(agent, &before);
        let mut now = before;
        now.generation = generation;
        actions.follow_origin(agent, now);
    }
    if settles {
        settle_cancel(data, agent, heard.issued);
    }
    release_ended(data, agent);
}
