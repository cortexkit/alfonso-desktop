//! The one press that removes the project, and its answer. Remove is
//! offered only while the removal built from the matched preview waits
//! for its press. A press counts only when it was drawn for this opening
//! and the current revision, nothing covers the review, and the app's
//! input gate lets it through for exactly the operation the removal
//! names; then exactly one request leaves.
//!
//! From the first send on, the removal may have happened, so nothing can
//! be chosen again. Its answer is taken even if the review expired or the
//! registration disappeared meanwhile, since the send was made while the
//! review was current. Only an unknown outcome offers Try removal again,
//! which repeats the same bytes and request key over the same connection
//! before the review expires, and only on a new press. Nothing is sent
//! again on its own.

use subc_client_rs::CallError;

use super::{Choices, Computer, Editor, Link, Phase, Refusal, Shown, follow::Follow};
use crate::{
    gate::Operation,
    wire::projects::{
        Request,
        removal::selection::{
            confirmation::{self, Attempt, Completion, Stage},
            progress::Progress,
        },
    },
};

/// Shown, with Remove disabled, while the registry previews the choices.
pub const CHECKING_CHANGES: &str = "Checking what will change…";
/// Shown whenever the removal may or may not have happened.
pub const UNKNOWN: &str = "The removal could not be confirmed.";
/// The button that sends the same removal again after an unknown outcome.
pub const RETRY: &str = "Try removal again";

/// A press on Remove, or on Try removal again. `revision` is the revision
/// of the draw the press began on, when the pointer or key went down: a
/// press whose release lands on a later draw still carries the earlier
/// revision, and is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Confirm {
    pub opening: u64,
    pub revision: u64,
}

/// The one write a press let through, to send to `computer` over the
/// review's connection. Its answer comes back with `ticket` through
/// [`Editor::complete`].
pub struct Write {
    pub computer: String,
    pub request: Request,
    pub ticket: SendTicket,
}

/// Identifies one send. It cannot be copied, so one send is answered at
/// most once, and only in the opening and over the connection it left on.
pub struct SendTicket {
    opening: u64,
    link: Link,
    ticket: confirmation::Ticket,
}

/// What handing back a send's answer did.
#[derive(Debug, PartialEq, Eq)]
pub enum Completed {
    /// Not this opening's current send. Nothing changed.
    Stale,
    /// The registry removed the registration and named this removal.
    Removed,
    /// The registry refused the removal. This is final.
    Refused,
    /// The removal may or may not have happened.
    Unknown,
}

/// A removal from its first send on.
pub(super) struct Sent {
    attempt: Attempt,
    /// The connection changed after the send. An answer still on its way
    /// over the old one is no longer taken, and no retry is offered.
    pub(super) link_lost: bool,
    /// The membership changed after the send, so no retry is offered.
    pub(super) roster_changed: bool,
    /// The latest time passed in since the send, from which the status
    /// reads' turns start.
    clock: u64,
    /// The status reads of the confirmed removal and what each service did
    /// with the checked groups.
    follow: Option<Follow>,
    refusal_prompt: Option<crate::wire::settings::lifecycle::OperatorPrompt>,
}

impl Sent {
    fn retryable(&self, now_ms: u64) -> bool {
        matches!(self.attempt.stage(), Stage::Unknown(_))
            && !self.link_lost
            && !self.roster_changed
            && !self.attempt.expired(now_ms)
    }

    pub(super) fn follow(&self) -> Option<&Follow> {
        self.follow.as_ref()
    }

    pub(super) fn follow_mut(&mut self) -> Option<&mut Follow> {
        self.follow.as_mut()
    }

    pub(super) fn tick(&mut self, now_ms: u64, shown: bool) {
        self.clock = self.clock.max(now_ms);
        if let Some(follow) = &mut self.follow {
            follow.tick(now_ms, shown);
        }
    }

    pub(super) fn pause(&mut self) {
        if let Some(follow) = &mut self.follow {
            follow.pause();
        }
    }

    pub(super) fn resume(&mut self) {
        if let Some(follow) = &mut self.follow {
            follow.resume();
        }
    }

    pub(super) fn abandon(&mut self) {
        if let Some(follow) = &mut self.follow {
            follow.abandon();
        }
    }

    pub(super) fn shown(&self, now_ms: u64, project: &str, computers: &[Computer]) -> Shown {
        match self.attempt.stage() {
            // The answer can no longer arrive over the connection it left on.
            Stage::Unsent | Stage::Sending if self.link_lost => Shown::Unknown {
                text: UNKNOWN,
                retry: None,
            },
            Stage::Unsent | Stage::Sending => Shown::Sending,
            Stage::Unknown(_) => Shown::Unknown {
                text: UNKNOWN,
                retry: self.retryable(now_ms).then_some(RETRY),
            },
            Stage::Refused(failure) => Shown::Refused {
                text: super::super::problem_with_prompt(
                    &failure,
                    true,
                    self.refusal_prompt.as_ref(),
                ),
                cannot_ask: matches!(failure, crate::wire::projects::removal::Failure::CannotAsk),
            },
            Stage::Removed(_) => match &self.follow {
                Some(follow) => {
                    Shown::Removed(follow.results(self.attempt.selection(), project, computers))
                }
                // The receipt and its reading are taken together, so this
                // never happens; without the reading nothing is claimed.
                None => Shown::Unknown {
                    text: UNKNOWN,
                    retry: None,
                },
            },
        }
    }
}

impl Editor {
    /// A press on Remove, or on Try removal again. `allow` is the app's
    /// input gate: it is asked, once, only for a press the review would
    /// act on, and it must spend that press on exactly the operation it is
    /// handed. A press it refuses sends nothing.
    pub fn confirm(
        &mut self,
        press: Confirm,
        allow: impl FnOnce(&Operation) -> bool,
        now_ms: u64,
    ) -> Result<Write, Refusal> {
        if press.opening != self.id || press.revision != self.revision {
            return Err(Refusal::Stale);
        }
        if self.covered {
            return Err(Refusal::Covered);
        }
        self.tick(now_ms);
        let attempt = match &mut self.phase {
            Phase::Review {
                choices: Choices::Ready(attempt),
                ..
            } => attempt,
            Phase::Sent(sent) if sent.retryable(now_ms) => {
                sent.clock = sent.clock.max(now_ms);
                &mut sent.attempt
            }
            Phase::Sent(sent) if sent.attempt.expired(now_ms) => {
                return Err(Refusal::Held(confirmation::Held::Expired));
            }
            Phase::Review { .. } | Phase::Sent(_) => return Err(Refusal::NotReady),
            Phase::Reading { .. } | Phase::Stopped(_) => return Err(Refusal::NoReview),
        };
        if !allow(attempt.operation()) {
            return Err(Refusal::Gate);
        }
        let revision = attempt.press_revision();
        let (request, ticket) = attempt
            .dispatch(&self.link.computer, self.id, revision, now_ms)
            .map_err(Refusal::Held)?;
        if matches!(self.phase, Phase::Review { .. })
            && let Phase::Review {
                choices: Choices::Ready(attempt),
                ..
            } = std::mem::replace(&mut self.phase, Phase::Stopped(super::Stop::Incomplete))
        {
            self.phase = Phase::Sent(Box::new(Sent {
                refusal_prompt: None,
                attempt: *attempt,
                link_lost: false,
                roster_changed: false,
                clock: now_ms,
                follow: None,
            }));
        }
        self.revision += 1;
        Ok(Write {
            computer: self.link.computer.clone(),
            request,
            ticket: SendTicket {
                opening: self.id,
                link: self.link.clone(),
                ticket,
            },
        })
    }

    /// Hands back the answer to one send. It is taken under a covering
    /// dialog too, and leaves that dialog as it is.
    pub fn complete(
        &mut self,
        ticket: SendTicket,
        result: Result<Vec<u8>, CallError>,
    ) -> Completed {
        self.complete_with_prompt(ticket, result, None)
    }

    pub fn complete_with_prompt(
        &mut self,
        ticket: SendTicket,
        result: Result<Vec<u8>, CallError>,
        prompt: Option<crate::wire::settings::lifecycle::OperatorPrompt>,
    ) -> Completed {
        if ticket.opening != self.id || ticket.link != self.link {
            return Completed::Stale;
        }
        let shown = self.shown();
        let Phase::Sent(sent) = &mut self.phase else {
            return Completed::Stale;
        };
        if sent.link_lost {
            return Completed::Stale;
        }
        let completed = match sent.attempt.complete(ticket.ticket, result) {
            Completion::Stale => return Completed::Stale,
            Completion::Removed(progress) => {
                // Results start only here, with every first read due now,
                // unless the membership changed while the send was out:
                // then no read goes out and whatever hasn't settled shows
                // as not confirmed, even if the membership changed back.
                let mut follow = Follow::new(progress, sent.clock);
                if sent.roster_changed {
                    follow.abandon();
                } else if shown {
                    follow.resume();
                }
                sent.follow = Some(follow);
                Completed::Removed
            }
            Completion::Failed(_) => match sent.attempt.stage() {
                Stage::Refused(_) => {
                    sent.refusal_prompt = prompt;
                    Completed::Refused
                }
                _ => Completed::Unknown,
            },
        };
        self.revision += 1;
        completed
    }

    /// The refusal is known to have stopped the removal. Keep its choices
    /// but ask the registry to preview them again, never reusing the request.
    pub fn after_operator_setup(&mut self, list: Option<&super::Listing>, now_ms: u64) -> bool {
        use crate::wire::projects::removal::Failure;
        let Phase::Sent(sent) = &self.phase else {
            return false;
        };
        if sent.attempt.stage() != Stage::Refused(Failure::CannotAsk) {
            return false;
        }
        let stop = if sent.link_lost || sent.roster_changed {
            Some(super::Stop::Roster)
        } else if sent.attempt.expired(now_ms) {
            Some(super::Stop::Expired)
        } else if !list.is_some_and(|list| super::agrees(&self.plan, list)) {
            Some(super::Stop::Changed)
        } else {
            None
        };
        self.revision += 1;
        let Phase::Sent(sent) = std::mem::replace(
            &mut self.phase,
            Phase::Stopped(stop.clone().unwrap_or(super::Stop::Incomplete)),
        ) else {
            unreachable!("only a refusal moves back to a review");
        };
        if stop.is_none()
            && let Ok(selection) = sent.attempt.choices_after_setup()
        {
            self.phase = Phase::Review {
                choices: Choices::Counting(selection),
                counts: Default::default(),
            };
            self.preview_due(now_ms);
        }
        true
    }

    /// What each service did with the checked groups, from the receipt of a
    /// confirmed removal on.
    pub fn progress(&self) -> Option<&Progress> {
        match &self.phase {
            Phase::Sent(sent) => sent.follow().map(Follow::progress),
            _ => None,
        }
    }
}
