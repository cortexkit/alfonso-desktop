//! Handing a started answer to the connection, and bringing back what
//! became of it.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use alfonso_core::grant_approval::{
    AnswerOutcome, AnswerRequest, Continuation, Filing, Handoff, Rules, SendContext,
};
use alfonso_core::wire::conn::Conn;

use super::{Completion, Live, Staged};
use crate::source::Out;

impl Live {
    /// Binds `request` to `conn`, the route its card's answer goes over, and
    /// polls the write once with the live owners still borrowed. What became
    /// of the write when that settles it at once, or nothing while it runs on:
    /// the rest of it then runs on this connection's runtime, and its result
    /// comes back to the app through the inbox like any other arrival.
    ///
    /// `clock` reads the app's clock as it is at each call. The rules read
    /// it once as they bind the answer and again as they start it, so an
    /// answer whose deadline passes before either step is never started.
    pub(super) fn send_grant_answer(
        &self,
        context: &SendContext<'_, alfonso_core::clock::Zone>,
        rules: &mut Rules,
        conn: Option<Conn>,
        request: AnswerRequest,
        attempt: u64,
        clock: &dyn Fn() -> i64,
    ) -> Option<Completion> {
        let filing = request.filing();
        let Some(conn) = conn else {
            // Dropping the request releases its reservation unsent.
            drop(request);
            return Some(Completion::Answered(AnswerOutcome::NotSent, filing));
        };
        let pending = match rules.dispatch(context, clock, conn, request) {
            Ok(pending) => pending,
            Err(outcome) => return Some(Completion::Answered(outcome, filing)),
        };
        // The first poll reaches the transport, which may start tasks of
        // its own on this runtime; the poll itself never waits.
        let _entered = self.runtime.enter();
        let mut cx = Context::from_waker(Waker::noop());
        let handoff = rules.handoff(context, clock, pending, &mut cx);
        self.follow_grant_answer(handoff, filing, attempt)
    }

    /// Sends the unfinished delivery in `slot` once more over `conn`, with the
    /// same bytes. None when there is none any more, or its card changed.
    pub(super) fn resend_grant_answer(
        &self,
        context: &SendContext<'_, alfonso_core::clock::Zone>,
        rules: &mut Rules,
        conn: Conn,
        slot: &super::recover::Slot,
        attempt: u64,
        clock: &dyn Fn() -> i64,
    ) -> Option<Option<Completion>> {
        let _entered = self.runtime.enter();
        let mut cx = Context::from_waker(Waker::noop());
        let (filing, handoff) = rules.resend(context, clock, conn, (&slot.0, &slot.1), &mut cx)?;
        Some(self.follow_grant_answer(handoff, filing, attempt))
    }

    fn follow_grant_answer(
        &self,
        handoff: Handoff,
        filing: Filing,
        attempt: u64,
    ) -> Option<Completion> {
        match handoff {
            Handoff::Complete(outcome) => Some(Completion::Answered(outcome, filing)),
            Handoff::Pending(continuation) => {
                // Spawning polls it again at once, now with the task's own
                // waker, so nothing the first poll was woken for is missed.
                self.runtime.spawn(Reporting::new(
                    continuation,
                    filing,
                    self.out.clone(),
                    attempt,
                ));
                None
            }
        }
    }
}

/// A write under way, and the promise to tell the app how it ended. The
/// promise is made before the write is handed to the runtime, so however
/// the task ends (it finishes, is aborted before or after its first poll,
/// or panics) the app hears of it once, named by its attempt.
struct Reporting {
    write: Option<Continuation>,
    report: Option<(Report, Filing)>,
}

/// The promise to hand the app one completion of the attempt `attempt`,
/// kept for the driver's next poll.
pub(super) struct Report {
    out: Out,
    attempt: u64,
}

impl Report {
    pub(super) fn new(out: Out, attempt: u64) -> Self {
        Self { out, attempt }
    }

    pub(super) fn send(self, completion: Completion) {
        let attempt = self.attempt;
        self.out.change_at(move |data, _| {
            data.approval_keys.grant.staged.push(Staged {
                attempt,
                completion,
            });
        });
    }
}

impl Reporting {
    fn new(write: Continuation, filing: Filing, out: Out, attempt: u64) -> Self {
        Self {
            write: Some(write),
            report: Some((Report::new(out, attempt), filing)),
        }
    }
}

impl Future for Reporting {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let Some(write) = self.write.as_mut() else {
            return Poll::Ready(());
        };
        let Poll::Ready(outcome) = Pin::new(write).poll(cx) else {
            return Poll::Pending;
        };
        self.write = None;
        if let Some((report, filing)) = self.report.take() {
            report.send(Completion::Answered(outcome, filing));
        }
        Poll::Ready(())
    }
}

impl Drop for Reporting {
    fn drop(&mut self) {
        // The unfinished write goes first: dropping it marks the card's
        // answer uncertain in the rules, which the report then finds.
        drop(self.write.take());
        if let Some((report, _)) = self.report.take() {
            report.send(Completion::Dropped);
        }
    }
}
