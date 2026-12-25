//! The page reads of the call a window shows, or is about to show, as one
//! opening of the call decides them ([`Opening`]): its first reads, the
//! replies landing, what the chat's live watch says of the call, and each
//! read that asks for again. Nothing here decides whether to read; it only
//! sends what the opening hands out, over the chat's link, and lands what
//! comes back while that link is still the chat's.

use alfonso_core::panes::call_dialog::page::refresh::Dispatch;

use super::driver::Driver;
use super::*;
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

/// The link a read went over: this computer's connection, numbered by
/// every change of it, and the binding of the chat's Alfonso when it has
/// one.
#[derive(Clone)]
pub(super) struct Route {
    link: u64,
    reached: Option<Reached>,
}

impl Route {
    pub(super) fn now(data: &Data, reached: Option<&Reached>) -> Self {
        Self {
            link: data.call_live.link(),
            reached: reached.cloned(),
        }
    }

    /// Whether a reply that comes over it may still land.
    pub(super) fn current(&self, data: &Data) -> bool {
        self.link == data.call_live.link()
            && self
                .reached
                .as_ref()
                .is_none_or(|reached| reached.current(data))
    }

    /// Whether `other` goes over the same link, for the same Alfonso.
    pub(super) fn same_as(&self, other: &Self) -> bool {
        self.link == other.link
            && self.reached.as_ref().map(Reached::agent)
                == other.reached.as_ref().map(Reached::agent)
    }
}

/// Whether the selection asked for a live watch at the last poll, and
/// whether it left its View since while its page still listened.
#[derive(Default)]
pub(super) struct Following {
    asked: bool,
    left: bool,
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

    /// The selection asks for a live watch now, or doesn't. One that asked
    /// before and then left its View while its page still listened (for
    /// another tab, a hidden window or a dialog over it) checks what it
    /// holds again when it comes back, past any cached answer: it may have
    /// missed what changed meanwhile.
    fn follow(&mut self, asked: bool) {
        let Some(opening) = &mut self.opening else {
            return;
        };
        if asked {
            if std::mem::take(&mut self.following.left) {
                opening.reentered();
            }
            self.following.asked = true;
        } else if std::mem::take(&mut self.following.asked) && opening.listening(&self.display) {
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
    /// what came, takes what the chat's live watch said of the call (only
    /// for the call the window shows), and sends what the opening hands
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
            .is_some_and(|opening| live::same_call(opening.call(), &call))
        {
            reads.flights.clear();
            reads.route = None;
            reads.following = Following::default();
            let mut opening = Opening::new(chat.clone(), call);
            for read in &reads.attempted {
                opening.read_before(read.clone());
            }
            if std::mem::take(&mut reads.reenter) {
                opening.reentered();
            }
            reads.opening = Some(opening);
            reads.selection = self.watches.select();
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
                reads.measurements.set(flight.dispatch.read.op(), cost);
            }
            reads.land_opened(cache, chat, &flight.dispatch, answer.map(Arc::from));
            changed = true;
        }
        if shown {
            reads.follow(self.asked);
        }
        for frame in self.watches.take(chat, reads.selection) {
            if let Some(opening) = &mut reads.opening {
                opening.notice(&reads.display, &frame);
            }
            // The same notices, for the page's named reads: only one that
            // names the call asks for them again.
            if let Some(named) = &mut reads.named {
                named.observe(chat, &frame);
            }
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
                    reads.measurements.set(read.op(), Cost::Cache);
                    reads.land_opened(cache, chat, &dispatch, Ok(bytes));
                    cached = true;
                    continue;
                }
                match self.page(&read, None) {
                    // A missing connection answers at once, with no waker.
                    Pending::Answer(answer) => {
                        if !dispatch.refresh {
                            reads.measurements.set(read.op(), Cost::Read(0.));
                        }
                        reads.land_opened(cache, chat, &dispatch, answer.map(Arc::from));
                    }
                    job => {
                        if !dispatch.refresh {
                            reads.measurements.set(read.op(), Cost::Pending);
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
