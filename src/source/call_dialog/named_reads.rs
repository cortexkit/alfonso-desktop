//! The named reads of the provider page a window's View shows: what the
//! call's view declares by name for Chat Views to read now
//! (`session.view_read`), such as the latest output of a command still
//! running in the background. When each read is asked, and what a reply
//! means, is [`Opening`]'s to decide; this module only decides when an
//! opening may exist, sends what it hands out over the chat's link, and
//! gives it what comes back.
//!
//! An opening lasts one visit of the page. The visit holds while the
//! window is on screen with the call's dialog uncovered on top, showing a
//! call its chat holds stored with no step to another call pending, on a
//! tab other than Raw and Tool, in a chat that can be read and not from a
//! recording, over the link the visit began on, and while the view and
//! template of the stored call are the ones the opening was made for
//! ([`ToolDisplay::page_read_identity`]). When any of that ends, the
//! opening goes with every read on its way and every answer it holds, and
//! a later visit starts again from nothing. Nothing of it is kept for the
//! chat's rows or the call cache.
//!
//! Nothing is sent until the dialog has drawn the page itself as the
//! View's body, with the opening's answers in it ([`NamedReads::show`]):
//! a template that fails, a page a built-in view stands in front of, or
//! one still waiting for its first reads asks for nothing.
//!
//! [`ToolDisplay::page_read_identity`]: alfonso_core::wire::tool_display::ToolDisplay::page_read_identity

use std::cell::Cell;
use std::time::Instant;

use alfonso_core::panes::call_dialog::Tab;
use alfonso_core::wire::call_options;
use alfonso_core::wire::tool_display::LiveFrame;
use alfonso_core::wire::tool_display::page_reads::{Identity, Opening, Request as Sent, Ticket};
use subc_client_rs::CallError;

use super::driver::Driver;
use super::*;
use crate::shown::{Shown, ShownBy};

/// The named reads of one visit of the page.
pub(crate) struct NamedReads {
    opening: Opening,
    /// The reads handed out whose replies have not come.
    flights: Vec<Flight>,
    /// The link the visit began on.
    route: Route,
    /// The window's count of page changes and dialogs opened over it when
    /// the visit began (its `departures`): a dialog that covered the call
    /// since ended the visit, even one that closed again before this
    /// window's next poll.
    departures: u64,
    /// Whether the dialog last drew this opening's page as the View's
    /// body. Written by the draw, read by the poll.
    shown: Cell<bool>,
}

struct Flight {
    ticket: Ticket,
    job: Job,
}

/// A request on its way; dropping it stops its task.
struct Job {
    reply: mpsc::Receiver<Result<Vec<u8>, CallError>>,
    task: Option<tokio::task::JoinHandle<()>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl NamedReads {
    pub(crate) fn opening(&self) -> &Opening {
        &self.opening
    }

    /// The draw says whether the View shows this opening's page now. True
    /// when that changed, so the poll is woken to send or hold its reads.
    pub(crate) fn show(&self, shown: bool) -> bool {
        self.shown.replace(shown) != shown
    }

    pub(super) fn observe(&mut self, chat: &Key, frame: &LiveFrame) {
        self.opening.observe(chat, frame, now());
    }

    /// A notice naming the call can still ask for one of the page's reads,
    /// while the page is drawn.
    fn listening(&self) -> bool {
        self.shown.get() && self.opening.listening()
    }
}

impl Reads {
    pub(crate) fn named_reads_listening(&self) -> bool {
        self.named.as_ref().is_some_and(NamedReads::listening)
    }
}

/// The visit window's View may hold now, if any.
pub(super) struct Target {
    identity: Identity,
    departures: u64,
}

/// What a poll does with a window's named reads: keep or start the visit
/// `target` names, or end the one held when there is none.
#[derive(Default)]
pub(crate) struct Plan {
    target: Option<Target>,
    /// The visit held began on a link since replaced.
    stale: bool,
}

/// Works out window `which`'s [`Plan`] from what it shows now. Nothing here
/// evaluates the page: whether it is drawn is what the draw last said.
pub(super) fn plan(s: &App, which: impl Which, reached: Option<&Reached>) -> Plan {
    let window = s.windows.get(which);
    let Some(Dialog::Call(opened)) = Shown::peek(&window.dialog) else {
        return Plan::default();
    };
    Plan {
        target: window
            .on_screen
            .then(|| target(s, opened, reached))
            .flatten()
            .map(|identity| Target {
                identity,
                departures: window.departures,
            }),
        stale: opened
            .reads
            .named
            .as_ref()
            .is_some_and(|named| !named.route.current(&s.data)),
    }
}

fn target(s: &App, opened: &call::Opened, reached: Option<&Reached>) -> Option<Identity> {
    if opened.pending_step.is_some()
        || opened.reads.offline
        || matches!(opened.chosen_tab(), Some(Tab::Raw | Tab::Tool))
        || !can_send(s, reached)
    {
        return None;
    }
    let chat = opened.chat.as_ref()?;
    let transcripts = ShownBy::peek(&s.data.transcripts);
    if transcripts.is_not_readable(chat) || s.data.chat_refused(chat) {
        return None;
    }
    // The stored message, never the one streaming in nor a whole read of
    // it: the ids the reads name are the ones the chat stores.
    let (_, message, part) = opened.stored(transcripts.of(chat)?)?;
    opened.reads.display.page_read_identity(chat, message, part)
}

/// Whether there is a link to send over: the chat's own, or in a test the
/// recorder that stands in for it.
fn can_send(s: &App, reached: Option<&Reached>) -> bool {
    #[cfg(test)]
    if s.data.call_dialog_calls.is_some() {
        return true;
    }
    #[cfg(not(test))]
    let _ = s;
    reached.is_some()
}

/// A window off screen, and a call with another dialog over it, hold no
/// named reads: their visit ends at once, so no reply sent for them can
/// land later. Every window is looked at, whichever window's poll runs,
/// as a hidden window may run none of its own.
pub(super) fn release_out_of_sight(s: &mut App) {
    for which in s.windows.ids() {
        let window = s.windows.get_mut(which);
        let holds = |dialog: &Dialog| matches!(dialog, Dialog::Call(opened) if opened.reads.named.is_some());
        // Nothing draws a covered dialog or a hidden window, so this
        // changes nothing in sight.
        if !window.on_screen
            && Shown::peek(&window.dialog).as_ref().is_some_and(holds)
            && let Some(Dialog::Call(opened)) = Shown::quiet(&mut window.dialog)
        {
            opened.reads.named = None;
        }
        if Shown::peek(&window.covered_dialogs)
            .iter()
            .any(|(dialog, _)| holds(dialog))
        {
            for (dialog, _) in Shown::quiet(&mut window.covered_dialogs) {
                if let Dialog::Call(opened) = dialog {
                    opened.reads.named = None;
                }
            }
        }
    }
}

impl Driver<'_> {
    /// Keeps the named reads of the page `reads` shows to `plan`: ends a
    /// visit that is over and starts the one now due, lands the replies
    /// that came, and, while the dialog draws the page, sends each read
    /// the opening hands out and wakes the window when the next is due.
    /// True when what the page shows changed.
    pub(super) fn named_reads(&mut self, reads: &mut Reads, plan: Plan, tx: &mut Tx) -> bool {
        let now = now();
        let mut changed = false;
        let same = |named: &NamedReads, target: &Target| {
            named.opening.identity() == &target.identity
                && named.departures == target.departures
                && named.route.same_as(&self.route)
        };
        let keep = !plan.stale
            && matches!((&reads.named, &plan.target), (Some(named), Some(target)) if same(named, target));
        if !keep {
            changed |= reads.named.take().is_some();
            if let Some(Target {
                identity,
                departures,
            }) = plan.target
            {
                // Its reads wait for the page to be drawn with them pending.
                reads.named = Some(NamedReads {
                    opening: Opening::new(identity, now),
                    flights: Vec::new(),
                    route: self.route.clone(),
                    departures,
                    shown: Cell::new(false),
                });
                changed = true;
            }
        }
        let Some(named) = &mut reads.named else {
            return changed;
        };
        for flight in std::mem::take(&mut named.flights) {
            let reply = match flight.job.reply.try_recv() {
                Ok(reply) => reply,
                Err(mpsc::TryRecvError::Empty) => {
                    named.flights.push(flight);
                    continue;
                }
                // Its task ended with no reply: the read went unanswered.
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(CallError::NotSent("The read stopped.".into()))
                }
            };
            let Flight { ticket, job } = flight;
            drop(job);
            changed |= named.opening.landed(ticket, reply, now);
        }
        if !named.shown.get() {
            return changed;
        }
        for request in named.opening.due(now) {
            let flight = self.send_named(request);
            named.flights.push(flight);
        }
        // Each read that waits, after a reply that said it can't be read
        // yet, is asked again when its time comes, by this wake alone.
        if let Some(due) = named.opening.next_due() {
            tx.wake_after(due.saturating_duration_since(now));
        }
        changed
    }

    fn send_named(&mut self, request: Sent) -> Flight {
        let Sent { op, params, ticket } = request;
        let (send, reply) = mpsc::channel();
        #[cfg(test)]
        if let Some(calls) = self.calls.as_deref_mut() {
            calls.push(Recorded::Named(super::Request::Named(op, params), send));
            return Flight {
                ticket,
                job: Job { reply, task: None },
            };
        }
        let task = match (self.live, self.reached) {
            (Some(live), Some(reached)) => {
                let conn = reached.conn.clone();
                let wake = live.poll_waker();
                Some(live.runtime.spawn(async move {
                    let answer = conn.call(op, &params, call_options()).await;
                    if send.send(answer).is_ok() {
                        wake();
                    }
                }))
            }
            // Never sent: it lands as a read that did not answer, and is
            // asked again later as one.
            _ => {
                let _ = send.send(Err(alfonso_core::wire::no_link()));
                None
            }
        };
        Flight {
            ticket,
            job: Job { reply, task },
        }
    }
}

/// The monotonic time the named reads are scheduled by.
fn now() -> Instant {
    let now = Instant::now();
    #[cfg(test)]
    let now = now + AHEAD.get();
    now
}

#[cfg(test)]
thread_local! {
    static AHEAD: Cell<std::time::Duration> = const { Cell::new(std::time::Duration::ZERO) };
}

/// Moves the named reads' clock on by `time` for the rest of this thread's
/// test, so a retry falls due without waiting for it.
#[cfg(test)]
pub(crate) fn pass(time: std::time::Duration) {
    AHEAD.set(AHEAD.get() + time);
}
