//! The page reads of the call a window shows, or is about to show, as one
//! opening of the call decides them ([`Opening`]): its first reads, the
//! replies landing, what changes on the call's entry in the chat's list, and each
//! read that asks for. Nothing here decides whether to read; it only
//! sends what the opening hands out, over the chat's link, and lands what
//! comes back while that link is still the chat's.

use alfonso_core::panes::call_dialog::{Tab, page::refresh::Dispatch};

use super::driver::Driver;
use super::*;
use crate::shown::Shown;
use crate::source::Data;

/// A read the opening handed out, on its way.
pub(super) struct Flight {
    dispatch: Dispatch,
    job: Pending<Vec<u8>>,
}

impl Flight {
    /// Whether it is one of the page's first reads, which the dialog waits
    /// for before it draws.
    pub(super) fn first(&self) -> bool {
        !self.dispatch.refresh
    }
}

/// This computer's connection, numbered by every change of it, which a paired
/// computer's fingerprint or this computer's address can't show, as both stay the
/// same across a reconnect.
#[derive(Default)]
pub(crate) struct CallLink(u64);

impl CallLink {
    /// The number that the reads started now belong to.
    pub(crate) fn generation(&self) -> u64 {
        self.0
    }

    /// The connection dropped or came back: every read in flight belongs to the
    /// link before.
    pub(crate) fn relink(&mut self) {
        self.0 += 1;
    }
}

/// The link a read went over: this computer's connection, numbered by
/// every change of it, and the binding of the chat's Alfonso when it has
/// one.
#[derive(Clone)]
pub(crate) struct Route {
    link: u64,
    reached: Option<Reached>,
}

impl Route {
    pub(super) fn now(data: &Data, reached: Option<&Reached>) -> Self {
        Self {
            link: data.call_link.generation(),
            reached: reached.cloned(),
        }
    }

    /// Whether a reply that comes over it may still land.
    pub(super) fn current(&self, data: &Data) -> bool {
        self.link == data.call_link.generation()
            && self
                .reached
                .as_ref()
                .is_none_or(|reached| reached.current(data))
    }

    /// Whether `other` goes over the same link, for the same Alfonso.
    pub(super) fn same_as(&self, other: &Self) -> bool {
        self.link == other.link
            && match (&self.reached, &other.reached) {
                (Some(one), Some(other)) => one.same_way(other),
                (one, other) => one.is_none() && other.is_none(),
            }
    }
}

/// What a page open on a quick session's call was last read over. A session
/// can stop being the only one listed with its id, and be it again, between
/// two polls. What was asked for before then no longer counts.
#[derive(Default)]
pub(crate) enum Over {
    #[default]
    NotYet,
    Link(Route),
    Away,
}

impl Over {
    pub(super) fn now(route: &Route) -> Self {
        match route.reached {
            Some(_) => Self::Link(route.clone()),
            None => Self::Away,
        }
    }

    /// Whether the reads are to start over, now that the chat is read over
    /// `route`: what they went out over no longer holds, or there is a way
    /// again after they failed for want of one.
    pub(super) fn replaced(&self, data: &Data, route: &Route) -> bool {
        match self {
            Self::NotYet => false,
            Self::Link(over) => !over.current(data),
            Self::Away => route.reached.is_some(),
        }
    }
}

/// Whether the call's page was in sight at the last poll, and whether it went out of
/// sight since while it could still change.
#[derive(Default)]
pub(super) struct Following {
    in_sight: bool,
    left: bool,
}

/// Whether window `which` shows the page of its open call, and that page can still
/// change.
///
/// Only a View in sight, never one behind another dialog or in a hidden
/// window, of a call its chat holds, with a pinned view whose page
/// template is held. A tab the person has not picked yet is View only by those same
/// checks; Raw and Tool never are. Nothing here evaluates the page.
pub(super) fn page_in_sight(s: &App, which: impl Which) -> bool {
    let window = s.windows.get(which);
    let Some(Dialog::Call(opened)) = Shown::peek(&window.dialog) else {
        return false;
    };
    if !window.on_screen
        || opened.pending_step.is_some()
        || opened.reads.offline
        || matches!(opened.chosen_tab(), Some(Tab::Raw | Tab::Tool))
    {
        return false;
    }
    let held = opened.told(&s.data).and_then(|told| opened.held(told));
    let call = held.and_then(|held| tool_display::Call::of(held.part));
    let (Some(call), Some(opening)) = (call, &opened.reads.opening) else {
        return false;
    };
    let can_change =
        opening.can_change(&opened.reads.display) || opened.reads.named_reads_can_change();
    same_call(opening.call(), &call) && can_change
}

/// Whether `held` and `call` are the same call under the same pin: an
/// opening reads for the one call it was made for.
pub(super) fn same_call(held: &tool_display::Call, call: &tool_display::Call) -> bool {
    held.key == call.key && held.pin == call.pin
}

impl Reads {
    /// Whether the reads on their way went over a link that is no longer
    /// the chat's.
    pub(super) fn on_old_link(&self, data: &Data) -> bool {
        self.route
            .as_ref()
            .is_some_and(|route| !route.current(data))
    }

    /// The link the reads on their way went over was replaced. They are
    /// dropped, so no reply to one of them can land, and the opening asks
    /// for each again on the new link with all it was sent to do.
    pub(super) fn relink(&mut self) {
        if let Some(opening) = &mut self.opening {
            opening.relinked();
        }
        self.flights.clear();
        self.route = None;
    }

    /// The way these reads of a quick session's call went no longer holds.
    /// Those still out are dropped, so nothing they bring can land, and they
    /// and the ones that failed are asked for again. What was read whole
    /// before stays.
    pub(super) fn start_over(&mut self) {
        self.exact_job = None;
        if !matches!(self.exact, Some(ExactRead::Answer(Ok(_)))) {
            self.exact = None;
        }
        self.asked_when = None;
        if !matches!(self.context, Pending::Answer(Ok(_))) {
            self.context = Pending::Queued;
        }
        self.opening = None;
        self.flights.clear();
        self.route = None;
        self.pages.clear();
        self.attempted.clear();
        self.errors.clear();
        self.named = None;
    }

    /// The page is in sight now, or isn't. One that went out of sight while it
    /// could still change (for another tab, a hidden window or a dialog over it)
    /// checks its view again when it comes back, past any cached answer: nobody
    /// says that a view has a newer revision.
    fn follow(&mut self, in_sight: bool) {
        let Some(opening) = &mut self.opening else {
            return;
        };
        if in_sight {
            if std::mem::take(&mut self.following.left) {
                opening.reentered();
            }
            self.following.in_sight = true;
        } else if std::mem::take(&mut self.following.in_sight) && opening.can_change(&self.display)
        {
            self.following.left = true;
        }
    }

    pub(super) fn land_opened(
        &mut self,
        cache: &mut Cache,
        chat: &Key,
        dispatch: &Dispatch,
        answer: Answer<Arc<[u8]>>,
    ) {
        let Some(opening) = &mut self.opening else {
            return;
        };
        let errors = opening.landed(
            &mut self.display,
            &dispatch.read,
            dispatch.token,
            answer.as_deref().map_err(Clone::clone),
        );
        self.after_landing(
            cache,
            chat,
            &dispatch.read,
            answer,
            errors,
            !dispatch.refresh,
        );
    }
}

impl Driver<'_> {
    /// The page of `call`, the call `reads` shows or is about to: lands
    /// what came, and sends what the opening hands
    /// out. A first read answered by the call cache lands at once; a
    /// refresh, or a check past the cache, goes to Chat Views.
    pub(super) fn opened_page(
        &mut self,
        cache: &mut Cache,
        chat: &Key,
        call: tool_display::Call,
        reads: &mut Reads,
        shown: bool,
    ) -> bool {
        let mut changed = false;
        if !reads
            .opening
            .as_ref()
            .is_some_and(|opening| same_call(opening.call(), &call))
        {
            reads.flights.clear();
            reads.route = None;
            reads.following = Following::default();
            let mut opening = Opening::new(chat.clone(), call);
            for read in &reads.attempted {
                opening.read_before(&reads.display, read.clone());
            }
            if std::mem::take(&mut reads.reenter) {
                opening.reentered();
            }
            reads.opening = Some(opening);
        }
        let mut landed = Vec::new();
        for mut flight in std::mem::take(&mut reads.flights) {
            match flight.job.take(self.now) {
                Some((_, cost)) => landed.push((flight, cost)),
                None => reads.flights.push(flight),
            }
        }
        for (flight, cost) in landed {
            let Pending::Answer(answer) = flight.job else {
                continue;
            };
            // A refresh is not part of the visit the person waited for.
            if !flight.dispatch.refresh {
                reads.measurements.page(&flight.dispatch.read, cost);
            }
            reads.land_opened(cache, chat, &flight.dispatch, answer.map(Arc::from));
            changed = true;
        }
        if shown {
            reads.follow(self.in_sight);
        }
        // Reads started while the call was read ahead finish first, so no
        // two reads of a kind are on their way at once.
        if !reads.pages.is_empty() {
            return changed;
        }
        // A cached answer can bring the next reads due, as a views answer
        // brings its template's; those are looked for at once too.
        for _ in 0..4 {
            let Some(opening) = &mut reads.opening else {
                break;
            };
            let due = opening.due(&mut reads.display);
            if due.is_empty() {
                break;
            }
            changed = true;
            let mut cached = false;
            for dispatch in due {
                let read = dispatch.read.clone();
                if !dispatch.refresh {
                    reads.attempted.insert(read.clone());
                }
                if !dispatch.refresh
                    && !dispatch.uncached
                    && let Some(bytes) = cache.page(chat, &read)
                {
                    reads.measurements.page(&read, Cost::Cache);
                    reads.land_opened(cache, chat, &dispatch, Ok(bytes));
                    cached = true;
                    continue;
                }
                match self.page(&read, None) {
                    // A missing connection answers at once, with no waker.
                    Pending::Answer(answer) => {
                        if !dispatch.refresh {
                            reads.measurements.page(&read, Cost::Read(0.));
                        }
                        reads.land_opened(cache, chat, &dispatch, answer.map(Arc::from));
                    }
                    job => {
                        if !dispatch.refresh {
                            reads.measurements.page(&read, Cost::Pending);
                        }
                        reads.route = Some(self.route.clone());
                        reads.flights.push(Flight { dispatch, job });
                    }
                }
            }
            if !cached {
                break;
            }
        }
        changed
    }
}
