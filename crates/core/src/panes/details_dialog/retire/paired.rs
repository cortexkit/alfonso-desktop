//! Retire on an Alfonso a paired computer holds. Its open work is previewed
//! on that computer before a hold can start; the retirement itself is this
//! computer's own registry change, which needs no approval key; and what is
//! still being cancelled afterwards is read back on the computer it was
//! retired from, whoever holds it by then. A reply only proves the work is
//! clear when it succeeds with a total of 0 and an empty list: a refusal
//! (such as `agent_not_found`, which a holder gives once the Alfonso's row
//! is gone), a lost answer or a tally that lists more items than its total
//! says nothing, and is never shown as zero.

use super::*;
use crate::panes::details_dialog::remote_actions::{Done, Outcome, Pair};
use crate::panes::details_dialog::remote_archive;
use crate::panes::details_dialog::shown_source::ComputerLink;
use crate::wire::archive::Targets;

/// What the confirmation says under its first paragraph when a paired
/// computer holds the Alfonso.
pub fn confirm_here(name: &str, holder: &str) -> String {
    format!(
        "This computer asks you to verify it\u{2019}s you. {name}’s chat and work will stop on {holder}."
    )
}

/// What retiring an Alfonso a paired computer holds deletes there, in place
/// of [`WHAT_GOES`].
pub fn goes_on(holder: &str) -> String {
    format!(
        "Its messages, summaries and notes are deleted on {holder}. The project memories and smart notes it wrote stay with the project."
    )
}

/// How much open work a paired computer's reply counts: its total, when
/// the total covers every item it lists. A reply that lists more items than
/// its total contradicts itself and counts nothing.
pub fn tally(work: &OpenWork) -> Option<usize> {
    (work.open_work.len() <= work.total).then_some(work.total)
}

/// The lines of what is still open, as [`open_lines`] gives them, for a
/// paired holder's preview: while it is being read its line says so rather
/// than that it can't be read.
pub fn open_lines_there(
    work: &Reading<OpenWork>,
    asks: Option<usize>,
    chat: bool,
) -> Vec<OpenLine> {
    let mut lines = open_lines(work, asks, chat);
    if matches!(work, Reading::Queued | Reading::InFlight)
        && let Some(first) = lines.first_mut()
    {
        // The work's own line comes first whenever it isn't a count.
        first.words = CHECKING.into();
    }
    lines
}

impl Retirement {
    /// The paired holder's open work, once its preview answered with a
    /// tally that agrees with itself. Nothing else lets a hold start.
    pub fn preview(&self) -> Option<&OpenWork> {
        match &self.work {
            Reading::Read(work) if tally(work).is_some() => Some(work),
            _ => None,
        }
    }

    /// Whether the open work, and the protection, were last asked of a
    /// paired holder.
    pub fn there(&self) -> bool {
        self.there
    }

    /// Starts the preview of the open work, asked of a paired holder when
    /// `there`, of this computer otherwise, when it is due.
    pub fn start_preview(&mut self, there: bool) -> bool {
        if !self.work.start() {
            return false;
        }
        self.there = there;
        true
    }

    /// The paired holder's preview of the open work. A refusal, a lost
    /// answer or a tally that contradicts itself leaves it failed.
    pub fn finish_preview(&mut self, result: Result<OpenWork, Failure>) {
        if self.work == Reading::InFlight {
            let read = result.ok().filter(|work| tally(work).is_some());
            self.work.finish(read.ok_or(()));
        }
    }

    /// Check again under a failed preview reads the holder again.
    pub fn preview_again(&mut self) -> bool {
        if self.work != Reading::Failed {
            return false;
        }
        self.work = Reading::Queued;
        true
    }

    /// How the paired holder would protect an archive of `agent`, from its
    /// list of computers; one about another Alfonso says nothing.
    pub fn finish_protection<E>(&mut self, agent: &str, result: Result<Targets, E>) {
        if self.protection == Reading::InFlight {
            let read = result
                .ok()
                .and_then(|targets| remote_archive::protection(&targets, agent));
            self.protection.finish(read.ok_or(()));
        }
    }

    /// The protection the holder said, once read.
    pub fn read_protection(&self) -> Option<TargetProtection> {
        match self.protection {
            Reading::Read(protection) => Some(protection),
            _ => None,
        }
    }

    /// The reads no longer stand for where the Alfonso is shown from now:
    /// they were made through a binding since replaced, or of another
    /// computer. Unless a retirement is on its way or done, the preview and
    /// the protection are read again before a hold can start; one on its way
    /// has them read again if it comes back without retiring the Alfonso.
    pub fn reread(&mut self) {
        match self.result {
            RetireResult::Retired(_) => {}
            RetireResult::Sending => self.lapsed = true,
            _ => {
                self.work = Reading::Queued;
                self.protection = Reading::Queued;
            }
        }
    }

    /// Whether a retirement of an Alfonso the paired computer `holder`
    /// holds may be sent: as on this computer, only after a valid preview,
    /// and, while an earlier sending's answer is lost or awaited, only to
    /// the pairing that one was sent for.
    pub fn can_send_paired(&self, holder: &Pair) -> bool {
        self.preview().is_some()
            && self.can_send(true)
            && self
                .pinned()
                .is_none_or(|origin| origin.link.pair == *holder)
    }

    /// The request a hold on the confirmation of the paired computer
    /// `holder` authorizes: fixed before the hold, and kept through a retry
    /// of one whose answer was lost.
    pub fn paired_request(
        &self,
        agent: &str,
        holder: &Pair,
        key: impl FnOnce() -> String,
    ) -> Option<(Operation, Request)> {
        self.can_send_paired(holder).then(|| self.next(agent, key))
    }

    /// The paired computer a retirement on its way, or one whose answer was
    /// lost, was sent for. Until that answer resolves, its request key goes
    /// nowhere else: not to another holder, not through this computer's
    /// own page, and not over a new pairing with the same computer.
    pub fn pinned(&self) -> Option<&Origin> {
        match self.result {
            RetireResult::Sending | RetireResult::Failed(Failure::Unanswered) => {
                self.origin.as_ref()
            }
            _ => None,
        }
    }

    /// The request key of the retirement whose answer was lost, which a
    /// retry sends again.
    pub fn unanswered_key(&self) -> Option<&str> {
        match (&self.result, &self.attempt) {
            (RetireResult::Failed(Failure::Unanswered), Some(was)) => {
                was.params()["request_key"].as_str()
            }
            _ => None,
        }
    }

    /// The retirement goes to this computer's registry; its cleanup is read
    /// at `origin`, the paired computer that holds the Alfonso now. A retry
    /// of one whose answer was lost goes only for that same pairing, over
    /// whichever of its links it was reviewed on now. Returns whether it
    /// started.
    pub fn start_there(&mut self, request: Request, origin: Origin) -> bool {
        let retry = matches!(self.result, RetireResult::Failed(Failure::Unanswered));
        let origin = match (retry, self.pinned()) {
            (true, Some(was)) if was.link.pair != origin.link.pair => return false,
            (true, Some(was)) => Origin {
                link: ComputerLink {
                    pair: was.link.pair.clone(),
                    generation: origin.link.generation,
                },
                name: was.name.clone(),
            },
            _ => origin,
        };
        self.start(request);
        self.retry = retry;
        self.origin = Some(origin);
        true
    }

    /// The paired computer the cleanup is read at, once sent there.
    pub fn origin(&self) -> Option<&Origin> {
        self.origin.as_ref()
    }

    /// How the retirement `req` sent for a paired holder ended. One never
    /// sent goes back to the confirmation as it was before the press: never
    /// a refusal, never retired.
    pub fn finish_there(&mut self, req: &Request, outcome: Outcome<Done>, now: Instant) -> bool {
        let result = match outcome {
            Outcome::Unsent(_) => return self.unsent(req),
            Outcome::Done(Done::Disposed(disposed)) => Ok(disposed),
            Outcome::Refused(refusal) => Err(Failure::Refused(refusal.code)),
            Outcome::Done(_) | Outcome::Uncertain => Err(Failure::Unanswered),
        };
        let finished = self.finish(req, result, now);
        if finished {
            self.retry = false;
            if std::mem::take(&mut self.lapsed) {
                self.reread();
            }
        }
        finished
    }

    fn unsent(&mut self, req: &Request) -> bool {
        if self.result != RetireResult::Sending || self.attempt.as_ref() != Some(req) {
            return false;
        }
        if self.retry {
            self.result = RetireResult::Failed(Failure::Unanswered);
        } else {
            self.result = RetireResult::Ready;
            self.sent = false;
            self.attempt = None;
            self.origin = None;
        }
        self.retry = false;
        self.lapsed = false;
        // What stopped it may have been the reads themselves: the next hold
        // waits for a fresh preview.
        self.reread();
        true
    }

    /// The computer the Alfonso was retired from has a new link of the same
    /// pairing, of `generation`: a cleanup read on its way over the old one
    /// never lands, so it is asked again over the new one.
    pub fn relink(&mut self, generation: u64) -> bool {
        let Some(origin) = &mut self.origin else {
            return false;
        };
        if origin.link.generation == generation {
            return false;
        }
        origin.link.generation = generation;
        if let RetireResult::Retired(Cleanup::Check(check)) = &mut self.result {
            check.requeue();
        }
        true
    }

    /// The cleanup read at the computer the Alfonso was retired from, over
    /// `link`. Only a reply over that computer's current link counts, and
    /// only a tally that agrees with itself is a count.
    pub fn finish_check_there(
        &mut self,
        link: &ComputerLink,
        result: Result<OpenWork, Failure>,
    ) -> bool {
        if self
            .origin
            .as_ref()
            .is_none_or(|origin| origin.link != *link)
        {
            return false;
        }
        let RetireResult::Retired(Cleanup::Check(check @ Reading::InFlight)) = &mut self.result
        else {
            return false;
        };
        check.finish(result.ok().and_then(|work| tally(&work)).ok_or(()));
        true
    }
}
