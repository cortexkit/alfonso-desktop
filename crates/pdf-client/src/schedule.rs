//! Which request runs next, and the room each viewer has set aside.
//!
//! Nothing here starts a program or a thread, so the rules can be tested on
//! their own: the service asks [`Scheduler::next`] for the next request to
//! run and reports how it ended with [`Scheduler::finish`].

use crate::{Demand, MAX_CHILDREN, MAX_PAGES, Outcome, Page, Pending, Refused, VIEWER_PIXELS};
use alfonso_pdf_wire::{Measure, Render, RenderExpect};
use std::sync::Arc;

/// Names a viewer for as long as it lives.
pub(crate) type ViewerId = u64;

/// Names one run of the renderer.
pub(crate) type JobId = u64;

/// What one run asks the renderer for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Work {
    Measure,
    Render { count: u32, page: Page },
}

impl Work {
    /// The pixels set aside before the request may run.
    fn reservation(&self) -> u64 {
        match self {
            Self::Measure => 0,
            Self::Render { page, .. } => page.reservation(),
        }
    }

    /// What a render reply must be to answer this request.
    pub(crate) fn expect(&self) -> Option<RenderExpect> {
        match self {
            Self::Measure => None,
            Self::Render { count, page } => Some(RenderExpect {
                count: *count,
                page: page.page,
                width: page.width,
                heights: page.heights(),
            }),
        }
    }

    fn pending(&self) -> Option<Pending> {
        match self {
            Self::Measure => None,
            Self::Render { page, .. } => Some(Pending {
                page: page.page,
                width: page.width,
                rows: page.rows(),
            }),
        }
    }

    /// How a run of this request that started but failed is reported.
    fn failure(&self) -> Outcome {
        match self {
            Self::Measure => Outcome::FileFailed,
            Self::Render { page, .. } => Outcome::PageFailed {
                page: page.page,
                width: page.width,
            },
        }
    }
}

/// A checked reply.
#[derive(Debug)]
pub(crate) enum Reply {
    Measure(Measure),
    Render(Render),
}

/// How one run ended.
#[derive(Debug)]
pub(crate) enum Ended {
    /// The renderer answered, the reply passed every check and the renderer
    /// exited with status 0.
    Answered(Reply),
    /// The renderer couldn't be found or started.
    NotStarted,
    /// The renderer started, then exited without a valid reply, was killed,
    /// ran past the deadline or wrote a reply that failed a check.
    Failed,
    /// The request was cancelled and its renderer killed and reaped.
    Cancelled,
}

/// One request a viewer wants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub(crate) work: Work,
    /// Read ahead of what the viewer shows: it runs only when nothing a
    /// viewer shows is waiting.
    pub(crate) ahead: bool,
}

/// The requests `demand` asks for, in the order they are needed, without
/// repeats.
pub(crate) fn wanted(demand: &Demand) -> Result<Vec<Wanted>, Refused> {
    match demand {
        Demand::Measure => Ok(vec![Wanted {
            work: Work::Measure,
            ahead: false,
        }]),
        Demand::Pages {
            count,
            visible,
            ahead,
        } => {
            if !(1..=MAX_PAGES).contains(count) {
                return Err(Refused::Count(*count));
            }
            let mut wanted: Vec<Wanted> = Vec::with_capacity(visible.len() + 1);
            let pages = visible.iter().map(|page| (page, false));
            for (page, ahead) in pages.chain(ahead.iter().map(|page| (page, true))) {
                page.check(*count)?;
                let work = Work::Render {
                    count: *count,
                    page: *page,
                };
                if !wanted.iter().any(|w| w.work == work) {
                    wanted.push(Wanted { work, ahead });
                }
            }
            Ok(wanted)
        }
    }
}

/// A request admitted to run.
#[derive(Debug)]
pub(crate) struct Admitted {
    pub(crate) id: JobId,
    pub(crate) document: Arc<Vec<u8>>,
    pub(crate) work: Work,
}

struct Document {
    bytes: Arc<Vec<u8>>,
    /// Tells this document apart from an earlier one the viewer showed,
    /// even one whose bytes were since freed and their address reused.
    generation: u64,
}

struct Done {
    work: Work,
    outcome: Outcome,
}

impl Done {
    /// Rows stay set aside for an image until the app takes it.
    fn reservation(&self) -> u64 {
        match self.outcome {
            Outcome::Rendered(_) => self.work.reservation(),
            _ => 0,
        }
    }
}

struct Viewer {
    id: ViewerId,
    document: Option<Document>,
    /// Wanted and not yet admitted, in the order they are needed.
    queue: Vec<Wanted>,
    /// Finished and not yet taken.
    done: Vec<Done>,
    /// The renderer couldn't be started for the open document. That ends
    /// the document's work: nothing more is asked for or handed over until
    /// the viewer is cleared or shown another document.
    unavailable: bool,
}

struct Running {
    id: JobId,
    viewer: ViewerId,
    generation: u64,
    work: Work,
    ahead: bool,
    /// No longer wanted; its renderer is being stopped. Its rows stay set
    /// aside, and it keeps its place among the running, until it ends.
    cancelled: bool,
}

#[derive(Default)]
pub(crate) struct Scheduler {
    /// In the order they were made, which is the order they take turns.
    viewers: Vec<Viewer>,
    running: Vec<Running>,
    /// Where the next search for a request to run starts, counting
    /// through the viewers in order and round again: the position after the
    /// viewer served last. It may be past the end of the list.
    turn: usize,
    next_id: u64,
    /// Running requests cancelled here rather than by a caller, whose
    /// renderers the service has yet to be told to stop.
    stops: Vec<JobId>,
}

impl Scheduler {
    fn fresh_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub(crate) fn add_viewer(&mut self) -> ViewerId {
        let id = self.fresh_id();
        self.viewers.push(Viewer {
            id,
            document: None,
            queue: Vec::new(),
            done: Vec::new(),
            unavailable: false,
        });
        id
    }

    /// Forgets a viewer and cancels its running requests, whose ids are
    /// returned so their renderers can be stopped.
    pub(crate) fn remove_viewer(&mut self, viewer: ViewerId) -> Vec<JobId> {
        let cancelled = self.clear(viewer);
        if let Some(at) = self.viewers.iter().position(|v| v.id == viewer) {
            self.viewers.remove(at);
            if self.turn > at {
                self.turn -= 1;
            }
        }
        cancelled
    }

    /// Drops everything `viewer` asked for and its document. Returns the
    /// running requests cancelled.
    pub(crate) fn clear(&mut self, viewer: ViewerId) -> Vec<JobId> {
        let Some(state) = self.viewers.iter_mut().find(|v| v.id == viewer) else {
            return Vec::new();
        };
        state.document = None;
        state.queue.clear();
        state.done.clear();
        state.unavailable = false;
        self.cancel_where(|r| r.viewer == viewer)
    }

    /// Running requests cancelled when another ended, which the caller
    /// must stop as it stops those [`Self::demand`] and [`Self::clear`]
    /// return.
    pub(crate) fn stops(&mut self) -> Vec<JobId> {
        std::mem::take(&mut self.stops)
    }

    /// Cancels every request, as when the service closes.
    pub(crate) fn clear_all(&mut self) -> Vec<JobId> {
        let viewers: Vec<ViewerId> = self.viewers.iter().map(|v| v.id).collect();
        viewers.into_iter().flat_map(|v| self.clear(v)).collect()
    }

    fn cancel_where(&mut self, mut unwanted: impl FnMut(&Running) -> bool) -> Vec<JobId> {
        let mut cancelled = Vec::new();
        for running in self.running.iter_mut().filter(|r| !r.cancelled) {
            if unwanted(running) {
                running.cancelled = true;
                cancelled.push(running.id);
            }
        }
        cancelled
    }

    /// Makes `wanted`, for `document`, all that `viewer` wants. Running
    /// requests it no longer wants are cancelled and their ids returned;
    /// results it no longer wants are dropped. A different document, even
    /// with the same bytes, starts afresh. For a document the renderer
    /// couldn't be started for, nothing is asked for again.
    pub(crate) fn demand(
        &mut self,
        viewer: ViewerId,
        document: &Arc<Vec<u8>>,
        wanted: Vec<Wanted>,
    ) -> Vec<JobId> {
        let Some(at) = self.viewers.iter().position(|v| v.id == viewer) else {
            return Vec::new();
        };
        let same = self.viewers[at]
            .document
            .as_ref()
            .is_some_and(|d| Arc::ptr_eq(&d.bytes, document));
        if !same {
            let generation = self.fresh_id();
            let state = &mut self.viewers[at];
            state.document = Some(Document {
                bytes: document.clone(),
                generation,
            });
            state.done.clear();
            state.unavailable = false;
        }
        let state = &mut self.viewers[at];
        let generation = state.document.as_ref().map_or(0, |d| d.generation);
        // A redraw of a document whose renderer wouldn't start asks again
        // for nothing; its only result, already handed over or waiting, is
        // that previews are unavailable.
        let wanted = if state.unavailable {
            Vec::new()
        } else {
            wanted
        };
        let mut cancelled = Vec::new();
        for running in self
            .running
            .iter_mut()
            .filter(|r| r.viewer == viewer && !r.cancelled)
        {
            let still = (running.generation == generation)
                .then(|| wanted.iter().find(|w| w.work == running.work))
                .flatten();
            match still {
                Some(w) => running.ahead = w.ahead,
                None => {
                    running.cancelled = true;
                    cancelled.push(running.id);
                }
            }
        }
        state.done.retain(|done| {
            matches!(done.outcome, Outcome::Unavailable)
                || wanted.iter().any(|w| w.work == done.work)
        });
        let running = &self.running;
        state.queue = wanted
            .into_iter()
            .filter(|w| {
                !state.done.iter().any(|done| done.work == w.work)
                    && !running.iter().any(|r| {
                        r.viewer == viewer
                            && !r.cancelled
                            && r.generation == generation
                            && r.work == w.work
                    })
            })
            .collect();
        cancelled
    }

    /// The pixels `viewer` has set aside: for requests running, including
    /// those cancelled and not yet stopped, and for images not yet taken.
    fn reserved(&self, viewer: &Viewer) -> u64 {
        let running: u64 = self
            .running
            .iter()
            .filter(|r| r.viewer == viewer.id)
            .map(|r| r.work.reservation())
            .sum();
        let done: u64 = viewer.done.iter().map(Done::reservation).sum();
        running + done
    }

    /// The next request to run, if a place is free and some viewer has a
    /// request whose room fits within its limit. Viewers take turns. A page
    /// read ahead runs only when no viewer has a page count or a page in
    /// sight that could run, and only one runs at a time, so the other
    /// place stays free for what the person is looking at.
    pub(crate) fn next(&mut self) -> Option<Admitted> {
        if self.running.len() >= MAX_CHILDREN || self.viewers.is_empty() {
            return None;
        }
        if let Some(admitted) = self.next_of(false) {
            return Some(admitted);
        }
        if self.running.iter().any(|r| r.ahead) {
            return None;
        }
        self.next_of(true)
    }

    fn next_of(&mut self, ahead: bool) -> Option<Admitted> {
        let count = self.viewers.len();
        for offset in 0..count {
            let at = (self.turn + offset) % count;
            let viewer = &self.viewers[at];
            let Some(document) = &viewer.document else {
                continue;
            };
            // The first such request in the order the viewer needs them;
            // a later, smaller one doesn't jump ahead of it.
            let Some(index) = viewer.queue.iter().position(|w| w.ahead == ahead) else {
                continue;
            };
            let wanted = viewer.queue[index];
            if self.reserved(viewer) + wanted.work.reservation() > VIEWER_PIXELS {
                continue;
            }
            let (viewer_id, bytes, generation) =
                (viewer.id, document.bytes.clone(), document.generation);
            self.viewers[at].queue.remove(index);
            // The viewer served last goes to the back of the line: the
            // position after it is the next to be offered a place. It is
            // kept past the end of the list on purpose, so a viewer added
            // next is offered the next place before the others come round.
            self.turn = at + 1;
            let id = self.fresh_id();
            self.running.push(Running {
                id,
                viewer: viewer_id,
                generation,
                work: wanted.work,
                ahead,
                cancelled: false,
            });
            return Some(Admitted {
                id,
                document: bytes,
                work: wanted.work,
            });
        }
        None
    }

    /// Records how request `id` ended and frees its place. Returns the
    /// viewer to wake: when it has a result waiting that it had none of,
    /// or when the last page it cancelled for its open document has let go
    /// of its rows and nothing else on its way will wake it. That second
    /// wake hands over nothing; it tells the viewer it may plan its pages
    /// again with the rows freed.
    ///
    /// A request the renderer couldn't be started for ends the open
    /// document's work: its other running requests are cancelled (see
    /// [`Self::stops`]), results not yet taken are dropped, and the
    /// viewer is handed [`Outcome::Unavailable`] alone.
    pub(crate) fn finish(&mut self, id: JobId, ended: Ended) -> Option<ViewerId> {
        let at = self.running.iter().position(|r| r.id == id)?;
        let running = self.running.remove(at);
        let others: Vec<&Running> = self
            .running
            .iter()
            .filter(|r| r.viewer == running.viewer && r.generation == running.generation)
            .collect();
        // Another request still running will wake the viewer when it ends,
        // with its result or as the last cancelled page.
        let more_to_come = others
            .iter()
            .any(|r| !r.cancelled || matches!(r.work, Work::Render { .. }));
        let viewer = self.viewers.iter_mut().find(|v| v.id == running.viewer)?;
        if viewer.document.as_ref().map(|d| d.generation) != Some(running.generation) {
            // Cleared, dropped or shown another document since: nothing of
            // this request matters to it now.
            return None;
        }
        if running.cancelled || viewer.unavailable {
            let freed = matches!(running.work, Work::Render { .. });
            let quiet = viewer.queue.is_empty() && viewer.done.is_empty() && !more_to_come;
            return (freed && quiet && !viewer.unavailable).then_some(viewer.id);
        }
        let outcome = match ended {
            Ended::Answered(Reply::Measure(measure)) => Outcome::Measured(measure),
            Ended::Answered(Reply::Render(render)) => Outcome::Rendered(render),
            Ended::Failed => running.work.failure(),
            Ended::NotStarted => {
                // Nothing else for this document could start either.
                viewer.unavailable = true;
                viewer.queue.clear();
                // Results still waiting were announced with a wake the app
                // hasn't answered yet; it takes this one in their place.
                let was_empty = viewer.done.is_empty();
                viewer.done.clear();
                viewer.done.push(Done {
                    work: running.work,
                    outcome: Outcome::Unavailable,
                });
                let (viewer, generation) = (viewer.id, running.generation);
                let stops = self.cancel_where(|r| r.viewer == viewer && r.generation == generation);
                self.stops.extend(stops);
                return was_empty.then_some(viewer);
            }
            Ended::Cancelled => return None,
        };
        let was_empty = viewer.done.is_empty();
        viewer.done.push(Done {
            work: running.work,
            outcome,
        });
        was_empty.then_some(viewer.id)
    }

    /// Hands over `viewer`'s results, letting go of their rows.
    pub(crate) fn take(&mut self, viewer: ViewerId) -> Vec<Outcome> {
        self.viewers
            .iter_mut()
            .find(|v| v.id == viewer)
            .map(|v| v.done.drain(..).map(|done| done.outcome).collect())
            .unwrap_or_default()
    }

    /// Every page request `viewer` has asked for, for its current
    /// document, that it hasn't taken or that is still being stopped.
    pub(crate) fn pending(&self, viewer: ViewerId) -> Vec<Pending> {
        let Some(state) = self.viewers.iter().find(|v| v.id == viewer) else {
            return Vec::new();
        };
        let Some(generation) = state.document.as_ref().map(|d| d.generation) else {
            return Vec::new();
        };
        let running = self
            .running
            .iter()
            .filter(|r| r.viewer == viewer && r.generation == generation)
            .map(|r| r.work);
        let done = state
            .done
            .iter()
            .filter(|done| matches!(done.outcome, Outcome::Rendered(_)))
            .map(|done| done.work);
        let queued = state.queue.iter().map(|w| w.work);
        running
            .chain(done)
            .chain(queued)
            .filter_map(|work| work.pending())
            .collect()
    }
}

#[cfg(test)]
mod tests;
