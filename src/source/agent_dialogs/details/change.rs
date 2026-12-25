//! The last step before a confirmed change to an Alfonso on a paired
//! computer leaves this computer.
//!
//! Whatever the change, the same checks run in the same order: the dialog
//! still shows what the person reviewed; the reads the change depends on
//! still hold for that binding; no other attempt holds its conflict key;
//! and the reviewed computer's session still shares every operation the
//! action needs. Any failed check ends the change unsent. Until the change
//! is sent, the window's poll checks its review and reads again whenever
//! the app changes, and stops it when either lapses. The paired transport
//! checks the offers and that stop once more just before the request reaches
//! the other computer's coordinator, and a local `agent.dispose` checks
//! both just before it goes. A success is read once, by its operation's
//! decoder, and the conflict key is settled by that reading, wherever the
//! change's dialog has gone.

use std::sync::{Arc, OnceLock, Weak};

use alfonso_core::panes::details_dialog::remote_actions::{
    Action, Conflict, ConflictKey, Done, InFlight, LockResult, Outcome, Review, Unsent,
};
use alfonso_core::panes::details_dialog::shown_source::{ComputerLink, ShownSource};
use alfonso_core::wire::bindings::Binding;
use alfonso_core::wire::conn::{CancelWrite, DetailsCatalog, DetailsUnavailable, Write};
use alfonso_core::wire::{Op, agent_move};
use subc_client_rs::{CallError, CallOptions};

use super::Answer;
use super::offers::Offers;
use crate::shown::Shown;
use crate::source::agent_dialogs;
use crate::state::{App, WindowId};

/// What every window shares of the paired details actions.
#[derive(Default)]
pub(crate) struct Actions {
    /// The changes in flight, by conflict key.
    pub(crate) in_flight: InFlight,
    pub(crate) offers: Offers,
    /// The changes past their first checks that haven't been sent. Never
    /// drawn.
    pending: Vec<Pending>,
    /// Where each operation this app started is followed: the Alfonso, and
    /// the computer and link it started on, whoever holds the Alfonso now.
    origins: Vec<(String, ComputerLink)>,
    /// The sent changes whose press waits for the paired computer's
    /// presence request, until each change comes back. Never drawn.
    awaiting: Vec<Awaited>,
    /// The last number a press waiting for a presence request was given.
    presses: u64,
    /// The moves this app asked a paired computer to start, from the moment
    /// each was sent until it is refused, never sent, or read as ended: an
    /// opening of its details, now or later, follows it on that computer.
    /// Nothing is read or observed for one while no window shows its
    /// Alfonso and its start has answered. Never drawn.
    moves: Vec<MoveStart>,
    /// The stops and tries this app sent to the computer a move leaves,
    /// whoever started the move, from the moment each is sent until its
    /// answer, or a read that shows how it went, settles it. Never drawn.
    aborts: Vec<MoveAbort>,
}

/// A move this app asked a paired computer to start: the computer it
/// started on is where it is followed, whoever holds the Alfonso later.
#[derive(Clone, Debug)]
pub(crate) struct MoveStart {
    pub(crate) agent: String,
    /// The holder it was sent to, with its computer link generation then.
    pub(crate) origin: ComputerLink,
    /// That computer's name as shown.
    pub(crate) name: Option<String>,
    pub(crate) request_key: String,
    /// The computer it goes to, by member id, and by name as its tile said.
    pub(crate) to: String,
    pub(crate) to_name: String,
    /// The move's id, once the start's answer, or that computer's own
    /// record of the start, named it.
    pub(crate) cut: Option<String>,
    /// The start hasn't answered yet.
    pub(crate) in_flight: bool,
    /// A sending of the start went unanswered, and no record of it has been
    /// found since: it may have started the move.
    pub(crate) lost: bool,
}

/// Stop the move or Try again, sent to the computer the move leaves: that
/// computer, with the link it went over, the move, and the request key.
/// Kept while its answer is on its way, and after one that was lost until
/// a read shows how it went, so an opening of the details now or later can
/// follow the move there and settle it.
#[derive(Clone, Debug)]
pub(crate) struct MoveAbort {
    pub(crate) agent: String,
    pub(crate) origin: ComputerLink,
    /// That computer's name as shown.
    pub(crate) name: Option<String>,
    pub(crate) cut: String,
    pub(crate) request_key: String,
    /// It was Try again under a stop that got stuck.
    pub(crate) retry: bool,
    /// Its answer hasn't come yet.
    pub(crate) in_flight: bool,
    /// A sending of it went unanswered, and nothing has settled it since.
    pub(crate) lost: bool,
}

/// A status read can settle only the request as it stood when the read
/// began. A retry reuses the request key but has a new sending number.
#[derive(Clone, Debug)]
pub(crate) struct Proof {
    pub(crate) key: ConflictKey,
    pub(crate) attempt: String,
    pub(crate) sending: u64,
}

impl Proof {
    /// The proof for a read asked now about `attempt`, which holds `key`:
    /// only once its last sending has ended unanswered.
    pub(crate) fn of(actions: &Actions, key: ConflictKey, attempt: &str) -> Option<Self> {
        let in_flight = &actions.in_flight;
        if in_flight.conflict(&key, Some(attempt)) != Conflict::SameUnansweredRequest {
            return None;
        }
        let sending = in_flight.sending(&key, attempt)?;
        Some(Self {
            key,
            attempt: attempt.to_owned(),
            sending,
        })
    }

    /// The same, for the stop or try `attempt` of a move of `agent`: only
    /// once its last sending has ended unanswered, and is kept.
    pub(crate) fn of_abort(
        actions: &Actions,
        key: ConflictKey,
        agent: &str,
        attempt: &str,
    ) -> Option<Self> {
        actions.aborts.iter().find(|abort| {
            abort.agent == agent && abort.request_key == attempt && abort.lost && !abort.in_flight
        })?;
        Self::of(actions, key, attempt)
    }

    /// The read showed how the attempt went: its key is released, if that
    /// sending is still its last.
    pub(crate) fn settle(&self, actions: &mut Actions) {
        actions
            .in_flight
            .reconciled(&self.key, &self.attempt, self.sending);
    }

    /// A late read cannot release the key or erase a more recent retry.
    pub(crate) fn current(&self, actions: &Actions) -> bool {
        actions
            .in_flight
            .settles(&self.key, &self.attempt, self.sending)
    }
}

/// A sent change whose press, numbered `number`, waits for a presence
/// request, with the dialog as the person saw it then.
struct Awaited {
    number: u64,
    review: Review<WindowId>,
    /// The change's answer couldn't be read: it may have landed, and the
    /// paired computer may still ask about it. Its press lets no request
    /// through, but counts as unanswered while this conflict key stays
    /// held for this attempt, until a read settles it.
    uncertain: Option<(ConflictKey, String)>,
}

/// A change waiting to be sent, and what stops it.
struct Pending {
    review: Review<WindowId>,
    reads: fn(&App, &Review<WindowId>) -> bool,
    cancel: Weak<CancelWrite>,
    /// Why the poll stopped it, for its outcome.
    why: Arc<OnceLock<Unsent>>,
}

impl Actions {
    /// Follows an operation `agent`'s details started at `origin`: its
    /// offers are observed there while it is followed, wherever the Alfonso
    /// goes. Returns whether this is new.
    pub(crate) fn follow_origin(&mut self, agent: &str, origin: ComputerLink) -> bool {
        let followed = (agent.to_owned(), origin);
        if self.origins.contains(&followed) {
            return false;
        }
        self.origins.push(followed);
        true
    }

    /// Stops following the operation at `origin`. Returns whether it was
    /// followed.
    pub(crate) fn forget_origin(&mut self, agent: &str, origin: &ComputerLink) -> bool {
        let before = self.origins.len();
        self.origins
            .retain(|(held, link)| held != agent || link != origin);
        self.origins.len() != before
    }

    /// The computers the followed operations started on. A move start, or a
    /// stop of a move, is among them only while it is on its way; a window
    /// that shows its move names its computer itself.
    pub(crate) fn origins(&self) -> impl Iterator<Item = &ComputerLink> {
        self.origins
            .iter()
            .map(|(_, origin)| origin)
            .chain(
                self.moves
                    .iter()
                    .filter(|start| start.in_flight)
                    .map(|start| &start.origin),
            )
            .chain(
                self.aborts
                    .iter()
                    .filter(|abort| abort.in_flight)
                    .map(|abort| &abort.origin),
            )
    }

    /// Keeps `start`, sent now, in place of an earlier sending of the same
    /// start.
    pub(crate) fn start_move(&mut self, mut start: MoveStart) {
        if let Some(at) = self
            .moves
            .iter()
            .position(|held| held.agent == start.agent && held.request_key == start.request_key)
        {
            start.lost |= self.moves.remove(at).lost;
        }
        self.moves.push(start);
    }

    /// The latest move this app asked to start for `agent`.
    pub(crate) fn move_start(&self, agent: &str) -> Option<&MoveStart> {
        self.moves.iter().rev().find(|start| start.agent == agent)
    }

    /// The lost start of `agent` sent as `request_key` was found started as
    /// the move `cut`.
    pub(crate) fn found_move(&mut self, agent: &str, request_key: &str, cut: &str) {
        for start in &mut self.moves {
            if start.agent == agent && start.request_key == request_key {
                start.cut = Some(cut.to_owned());
                start.lost = false;
            }
        }
    }

    /// The move `cut` of `agent` was read as ended: its start is no longer
    /// kept. A stop or a try of it is kept until it is itself settled.
    pub(crate) fn retire_move(&mut self, agent: &str, cut: &str) {
        self.moves
            .retain(|start| start.agent != agent || start.cut.as_deref() != Some(cut));
    }

    /// Keeps `abort`, sent now, in place of an earlier sending of the same
    /// stop or try.
    pub(crate) fn abort_move(&mut self, mut abort: MoveAbort) {
        if let Some(at) = self
            .aborts
            .iter()
            .position(|held| held.agent == abort.agent && held.request_key == abort.request_key)
        {
            abort.lost |= self.aborts.remove(at).lost;
        }
        self.aborts.push(abort);
    }

    /// The latest stop or try of a move of `agent` not yet settled.
    pub(crate) fn move_abort(&self, agent: &str) -> Option<&MoveAbort> {
        self.aborts.iter().rev().find(|abort| abort.agent == agent)
    }

    /// A read showed how the lost stop or try `request_key` of `agent`
    /// went: it is no longer kept.
    pub(crate) fn abort_settled(&mut self, agent: &str, request_key: &str) {
        self.aborts
            .retain(|abort| abort.agent != agent || abort.request_key != request_key);
    }

    /// What `outcome` says of the stop or try `attempt` of `agent`: kept
    /// when its answer was lost; gone with a verdict, or never sent unless
    /// an earlier sending of it went unanswered.
    fn settle_abort(&mut self, agent: &str, attempt: &str, outcome: &Outcome<Done>) {
        let Some(at) = self
            .aborts
            .iter()
            .position(|abort| abort.agent == agent && abort.request_key == attempt)
        else {
            return;
        };
        let abort = &mut self.aborts[at];
        abort.in_flight = false;
        match outcome {
            Outcome::Uncertain => abort.lost = true,
            Outcome::Unsent(_) if abort.lost => {}
            Outcome::Done(_) | Outcome::Refused(_) | Outcome::Unsent(_) => {
                self.aborts.remove(at);
            }
        }
    }

    /// What `outcome` says of the move start sent as `attempt`: its move's
    /// id once it started; kept, with no id, when its answer was lost; gone
    /// when it was refused or never sent, unless an earlier sending of it
    /// went unanswered.
    fn settle_move(&mut self, agent: &str, attempt: &str, outcome: &Outcome<Done>) {
        let Some(at) = self
            .moves
            .iter()
            .position(|start| start.agent == agent && start.request_key == attempt)
        else {
            return;
        };
        let start = &mut self.moves[at];
        start.in_flight = false;
        match outcome {
            Outcome::Done(Done::Moved(started)) => start.cut = Some(started.cut_id.clone()),
            Outcome::Uncertain => start.lost = true,
            Outcome::Unsent(_) if start.lost => {}
            Outcome::Done(_) | Outcome::Refused(_) | Outcome::Unsent(_) => {
                self.moves.remove(at);
            }
        }
    }

    /// The number for a press that will wait for a presence request.
    pub(crate) fn next_press(&mut self) -> u64 {
        self.presses += 1;
        self.presses
    }

    /// Whether the change pressed as `number` was sent and hasn't come back,
    /// or came back unreadable and no read has settled it since, so its
    /// presence request may still come.
    pub(crate) fn awaits(&self, number: u64) -> bool {
        self.awaiting
            .iter()
            .any(|held| held.number == number && self.unsettled(held))
    }

    /// Whether `held` still waits: no answer yet, or an unreadable one that
    /// still holds its attempt's conflict key.
    fn unsettled(&self, held: &Awaited) -> bool {
        held.uncertain
            .as_ref()
            .is_none_or(|(key, attempt)| self.in_flight.sending(key, attempt).is_some())
    }

    /// How many changes wait to be sent that nothing has stopped.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.pending
            .iter()
            .filter(|pending| {
                pending
                    .cancel
                    .upgrade()
                    .is_some_and(|cancel| !cancel.cancelled())
            })
            .count()
    }
}

/// Where a confirmed change goes.
pub(crate) enum Destination {
    /// The holder the dialog reviewed, over the Alfonso's connection.
    Holder,
    /// The computer the operation started on, over the link it was
    /// captured on, wherever the Alfonso is now.
    Origin(ComputerLink),
    /// This computer's own registry: retiring an Alfonso a paired computer
    /// holds, which still depends on that computer's offers.
    Here,
}

/// A press the input gate let through for a paired action, with what it
/// was reviewed on.
#[derive(Clone)]
pub(crate) struct Pressed {
    pub(crate) review: Review<WindowId>,
    pub(crate) action: Action,
    /// The offers the person saw, from the session that gave them. Sending
    /// rechecks this same session, never a later one that offers the same.
    pub(crate) catalog: DetailsCatalog,
    /// The number the press was given when it waits for the paired
    /// computer's presence request; none when it waits for none.
    pub(crate) presence: Option<u64>,
}

/// A confirmed change, ready for the last checks.
pub(crate) struct Change {
    pub(crate) pressed: Pressed,
    pub(crate) destination: Destination,
    /// One of the confirmed changes, whose success has a reader
    /// ([`Outcome::read`]); any other operation's success is uncertain.
    pub(crate) op: Op,
    pub(crate) params: serde_json::Value,
    pub(crate) options: CallOptions,
    /// The key no other attempt may hold while this one is in flight.
    pub(crate) key: ConflictKey,
    /// This attempt's request key, or a fresh id for a change without one.
    pub(crate) attempt: String,
    /// Whether the reads the change depends on still hold for the reviewed
    /// binding, asked before sending and again at every poll until it is
    /// sent. The dialog keeps its page until then.
    pub(crate) reads: fn(&App, &Review<WindowId>) -> bool,
}

/// How a confirmed change ended, for the dialog that reviewed it.
pub(crate) struct Changed {
    pub(crate) review: Review<WindowId>,
    pub(crate) action: Action,
    pub(crate) attempt: String,
    pub(crate) outcome: Outcome<Done>,
}

impl Change {
    pub(super) fn unsent(self, why: Unsent) -> Changed {
        Changed {
            review: self.pressed.review,
            action: self.pressed.action,
            attempt: self.attempt,
            outcome: Outcome::Unsent(why),
        }
    }
}

/// A test's stand-in for this computer's registry, which records each
/// local change after its last checks.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct HereWrites {
    pub(crate) record: HereRecord,
    /// While false, a local change waits before its last checks, as one
    /// held up on the way would.
    pub(crate) open: tokio::sync::watch::Receiver<bool>,
}

/// What the stand-in answers for each local change it is asked.
#[cfg(test)]
pub(crate) type HereRecord =
    Arc<dyn Fn(Op, &serde_json::Value) -> Result<Vec<u8>, CallError> + Send + Sync>;

/// Runs the last checks on `change` and sends it, or ends it unsent.
pub(super) fn send(
    s: &mut App,
    change: Change,
    reply: impl FnOnce(Answer) -> agent_dialogs::Reply + Send + 'static,
) {
    let review = &change.pressed.review;
    let now = crate::dialog::details::remote::review(s, review.window);
    if review.lapse(now.as_ref()).is_some() {
        return end(s, change, Unsent::Lapsed, reply);
    }
    if !(change.reads)(s, review) {
        return end(s, change, Unsent::Reads, reply);
    }
    let cancel = Arc::<CancelWrite>::default();
    let Some((link, write)) = destination(s, &change, &cancel) else {
        return end(s, change, Unsent::NoLink, reply);
    };
    let action = change.pressed.action;
    let mut locked = Err(Conflict::Clear);
    Shown::apply(&mut s.data.details_actions, |held| {
        locked = held
            .in_flight
            .lock(change.key.clone(), &change.attempt, action);
        locked.is_ok()
    });
    let lock = match locked {
        Ok(lock) => lock,
        Err(conflict) => return end(s, change, Unsent::Conflict(conflict), reply),
    };
    if let Err(why) = rechecked(change.pressed.catalog.recheck(&link, action)) {
        Shown::apply(&mut s.data.details_actions, |held| {
            held.in_flight.settle(lock, LockResult::Unsent);
            true
        });
        return end(s, change, why, reply);
    }
    let why = Arc::new(OnceLock::new());
    let actions = Shown::quiet(&mut s.data.details_actions);
    actions.pending.push(Pending {
        review: change.pressed.review.clone(),
        reads: change.reads,
        cancel: Arc::downgrade(&cancel),
        why: why.clone(),
    });
    // From here until the change comes back, the paired computer may ask
    // the person here to confirm it.
    if let Some(number) = change.pressed.presence {
        actions.awaiting.push(Awaited {
            number,
            review: change.pressed.review.clone(),
            uncertain: None,
        });
    }
    let Some(live) = s.live.as_ref() else {
        unreachable!("a destination needs the app's connection");
    };
    let out = live.out.clone();
    #[cfg(test)]
    let here_writes = s.data.agent_dialogs.here_writes.clone();
    let Change {
        pressed,
        destination,
        op,
        params,
        options,
        attempt,
        ..
    } = change;
    live.runtime.spawn(async move {
        let Pressed {
            review,
            catalog,
            presence,
            ..
        } = pressed;
        let stopped = || Outcome::Unsent(why.get().copied().unwrap_or(Unsent::Detached));
        let outcome = match destination {
            // The holder's offers and the stop are checked once more right
            // before this computer's registry is asked.
            Destination::Here => {
                #[cfg(test)]
                if let Some(stand_in) = &here_writes {
                    let _ = stand_in.open.clone().wait_for(|open| *open).await;
                }
                if cancel.cancelled() {
                    stopped()
                } else if let Err(why) = rechecked(catalog.recheck(&link, action)) {
                    Outcome::Unsent(why)
                } else {
                    #[cfg(test)]
                    let recorded = here_writes.map(|stand_in| (stand_in.record)(op, &params));
                    #[cfg(not(test))]
                    let recorded = None;
                    Outcome::local(match recorded {
                        Some(result) => result,
                        None => write.call(op, &params, options).await,
                    })
                }
            }
            Destination::Holder | Destination::Origin(_) => {
                let body = serde_json::to_vec(&serde_json::json!({
                    "method": op.name(),
                    "params": params,
                }))
                .expect("a request encodes");
                Outcome::paired(
                    write
                        .send_details(&link, &catalog, action, (op, body), options)
                        .await,
                )
            }
        };
        // A change the poll stopped before it left says why it stopped.
        let outcome = match outcome {
            Outcome::Unsent(Unsent::NotSent) if cancel.cancelled() => stopped(),
            outcome => outcome,
        };
        let outcome = match outcome.read(op, &params) {
            // A stop's answer is the move as the computer it leaves holds
            // it: one of another Alfonso, or of the receiving side, isn't.
            Outcome::Done(Done::Stopped(record))
                if record.agent_id != review.agent || record.side != agent_move::SOURCE =>
            {
                Outcome::Uncertain
            }
            outcome => outcome,
        };
        let result = outcome.lock();
        let key = lock.key().clone();
        let followed = attempt.clone();
        out.change(move |data| {
            Shown::apply(&mut data.details_actions, |held| {
                held.in_flight.settle(lock, result);
                match action {
                    Action::ConfirmMove => held.settle_move(&review.agent, &attempt, &outcome),
                    Action::Stop | Action::TryAgain => {
                        held.settle_abort(&review.agent, &attempt, &outcome);
                    }
                    _ => {}
                }
                if let Some(number) = presence {
                    if result == LockResult::Uncertain {
                        // An unreadable answer isn't the change's last
                        // word: it may have landed, and the paired
                        // computer may still ask about it.
                        for awaited in &mut held.awaiting {
                            if awaited.number == number {
                                awaited.uncertain = Some((key, followed));
                                break;
                            }
                        }
                    } else {
                        held.awaiting.retain(|awaited| awaited.number != number);
                    }
                }
                true
            });
            // An archive's start and Cancel belong to the archive, which
            // is kept whether or not its dialog is still open.
            crate::source::archive::changed(data, &review.agent, action, &attempt, &outcome);
            let changed = Changed {
                review,
                action,
                attempt,
                outcome,
            };
            queue(data, reply(Answer::Changed(Box::new(changed))));
        });
    });
}

/// Stops every change not yet sent whose review or reads no longer hold,
/// as the app now shows them. The window's poll runs this after whatever
/// changed; it waits for nothing of its own.
pub(crate) fn sweep(s: &mut App) {
    let pending = &Shown::peek(&s.data.details_actions).pending;
    if pending.is_empty() {
        return;
    }
    let stops: Vec<(usize, Unsent)> = pending
        .iter()
        .enumerate()
        .filter(|(_, pending)| pending.cancel.strong_count() > 0)
        .filter_map(|(at, pending)| {
            let now = crate::dialog::details::remote::review(s, pending.review.window);
            if pending.review.lapse(now.as_ref()).is_some() {
                Some((at, Unsent::Lapsed))
            } else if !(pending.reads)(s, &pending.review) {
                Some((at, Unsent::Reads))
            } else {
                None
            }
        })
        .collect();
    let held = &mut Shown::quiet(&mut s.data.details_actions).pending;
    for (at, why) in stops {
        let _ = held[at].why.set(why);
        if let Some(cancel) = held[at].cancel.upgrade() {
            cancel.cancel();
        }
    }
    held.retain(|pending| {
        pending
            .cancel
            .upgrade()
            .is_some_and(|cancel| !cancel.cancelled())
    });
}

/// The sent changes whose press waits for a presence request but may no
/// longer let one through, each by its window and number: their dialog no
/// longer shows the page, Alfonso, holder or project the press was made
/// on, or their answer couldn't be read. Only windows still open are
/// named.
pub(crate) fn closed_waits(s: &App) -> Vec<(WindowId, u64)> {
    Shown::peek(&s.data.details_actions)
        .awaiting
        .iter()
        .filter(|held| s.windows.has(held.review.window))
        .filter(|held| {
            let now = crate::dialog::details::remote::review(s, held.review.window);
            held.uncertain.is_some() || held.review.lapse(now.as_ref()).is_some()
        })
        .map(|held| (held.review.window, held.number))
        .collect()
}

/// Forgets the changes whose unreadable answer a read has since settled:
/// their attempt no longer holds its conflict key.
pub(crate) fn settle_awaited(s: &mut App) {
    let held = Shown::peek(&s.data.details_actions);
    if held.awaiting.iter().all(|awaited| held.unsettled(awaited)) {
        return;
    }
    let actions = Shown::quiet(&mut s.data.details_actions);
    let settled: Vec<u64> = actions
        .awaiting
        .iter()
        .filter(|awaited| !actions.unsettled(awaited))
        .map(|awaited| awaited.number)
        .collect();
    actions
        .awaiting
        .retain(|awaited| !settled.contains(&awaited.number));
}

/// What a recheck of the reviewed offers found: an operation no longer
/// shared, or a session or link that is no longer the reviewed one.
fn rechecked(result: Result<(), CallError>) -> Result<(), Unsent> {
    match result {
        Ok(()) => Ok(()),
        Err(CallError::NotSent(source)) if source.is::<DetailsUnavailable>() => {
            Err(Unsent::NotShared)
        }
        Err(_) => Err(Unsent::Detached),
    }
}

/// Queues a change's reply for its dialog, or for a test that holds the
/// details' replies to read them.
fn queue(data: &mut crate::source::Data, reply: agent_dialogs::Reply) {
    let inbox = &mut *data.agent_dialogs;
    #[cfg(test)]
    if let Some(held) = &mut inbox.held_details_replies {
        held.push(reply);
        return;
    }
    inbox.replies.push(reply);
}

/// Ends `change` unsent, for the dialog that reviewed it.
fn end(
    s: &mut App,
    change: Change,
    why: Unsent,
    reply: impl FnOnce(Answer) -> agent_dialogs::Reply,
) {
    alfonso_core::log_line!(
        "details of {}: {} was not sent: {why:?}",
        change.pressed.review.agent,
        change.op.name()
    );
    let actions = Shown::quiet(&mut s.data.details_actions);
    let (agent, attempt) = (&change.pressed.review.agent, &change.attempt);
    match change.pressed.action {
        Action::ConfirmMove => actions.settle_move(agent, attempt, &Outcome::Unsent(why)),
        Action::Stop | Action::TryAgain => {
            actions.settle_abort(agent, attempt, &Outcome::Unsent(why));
        }
        _ => {}
    }
    let (agent, attempt) = (&change.pressed.review.agent, &change.attempt);
    let action = change.pressed.action;
    crate::source::archive::changed(&mut s.data, agent, action, attempt, &Outcome::Unsent(why));
    let answer = Answer::Changed(Box::new(change.unsent(why)));
    queue(&mut s.data, reply(answer));
}

/// The computer link the reviewed offers must still come over, and the
/// write that goes there, which `cancel` stops; none when the destination
/// has no such link now. A change to the holder, or this computer's
/// registry for an Alfonso a paired computer holds, needs a holder it can
/// name; one sent to an operation's starting computer doesn't.
fn destination(
    s: &mut App,
    change: &Change,
    cancel: &Arc<CancelWrite>,
) -> Option<(Binding, Write)> {
    let live = s.live.as_ref()?;
    let review = &change.pressed.review;
    let holder = match &review.source {
        ShownSource::Paired(holder) => Some(holder),
        ShownSource::Local | ShownSource::Unavailable(_) => None,
    };
    let link_of = |s: &App, computer: &str| {
        Shown::peek(&s.data.computer_bindings)
            .get(computer)
            .cloned()
    };
    match &change.destination {
        Destination::Holder => {
            let holder = holder?;
            let link = link_of(s, &holder.fingerprint)?;
            let write = live.write_to_cancelled_by(&mut s.data, &review.agent, cancel)?;
            (write.conn().paired_fingerprint() == Some(holder.fingerprint.as_str()))
                .then_some((link, write))
        }
        Destination::Origin(origin) => {
            let computer = &origin.pair.fingerprint;
            let write = live.write_to_computer(&mut s.data, computer, origin.generation, cancel)?;
            Some((link_of(s, computer)?, write))
        }
        Destination::Here => {
            let link = link_of(s, &holder?.fingerprint)?;
            let write = Write::new(live.here_conn()?, cancel.clone());
            s.data.cancel_on_rebind(&review.agent, cancel);
            Some((link, write))
        }
    }
}
