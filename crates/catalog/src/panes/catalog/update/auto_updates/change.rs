//! How a person's change of the automatic updates switch is turned into one
//! request, and how its answer is taken back.
//!
//! A change is based on a token: the value shown, with its fleet, read over
//! the current connection. Preparing it checks everything and reserves
//! nothing, so a prepared change that is never sent needs no cancelling.
//! Consuming it checks again against facts sampled at that moment and, if
//! they still hold, gives the one request to send and takes the app's single
//! slot for a change in flight. Two windows racing to send therefore get one
//! request between them. The request names the position and the fleet the
//! token was read for, so the service refuses it if either moved.
//!
//! Every request sent is answered exactly once, by whoever sends it, even when
//! it could not be sent at all. The first answer frees the slot and asks for
//! one inventory read. Until a read sent after that answer is accepted, no new
//! change may start: the value held may still predate the change. Only a
//! recorded change or a refusal that names the current value of the same
//! fleet moves a mark, and only when it came back over the connection the
//! request left on. Every other answer leaves the switch unknown until that
//! read. The app never flips the value itself and never sends a change again.

use super::{AutoUpdates, Issue, RouteFacts, Token};
use crate::gate::Operation;
use crate::wire::projects::Request;
use crate::wire::projects::automatic::{Answer, Setting};

/// A change checked against the state, ready to be consumed once. It holds
/// the facts it was checked under, so consuming it can tell whether anything
/// moved since. Dropping it needs no cancel: it reserved nothing.
#[derive(Debug)]
pub struct Prepared {
    key: String,
    route: RouteFacts,
    token: Token,
}

impl Prepared {
    /// What the person's press authorises: the request this change would
    /// send, exactly, to this computer.
    pub fn operation(&self) -> Operation {
        let request = self.token.setting.toggle(&self.key);
        Operation {
            kind: request.op().name(),
            target: format!("local:{}", self.route.connection),
            choice: request.params().to_string(),
        }
    }
}

/// Names one sent change, so its answer can be matched to it: the reply
/// itself carries no key. It also records the connection the request left
/// on, because an answer that comes back after the link was replaced says
/// nothing reliable about the switch the new link reaches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttemptId {
    key: String,
    connection: u64,
    epoch: u64,
}

/// The one request a consumed change sends, and the id its answer is
/// reported under. Not `Clone`: it is sent once.
#[derive(Debug, PartialEq, Eq)]
pub struct Command {
    pub request: Request,
    pub attempt: AttemptId,
    /// The value the change was based on, whose `answer` reads the reply.
    pub based_on: Setting,
}

/// Why no change was prepared or sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// No value may be shown, so none may be changed.
    Unavailable,
    /// The token was drawn before something withdrew it.
    Stale,
    /// The token was read over another link than the current one.
    OtherLink,
    /// The service's watch is down, so a change by another computer could
    /// go unnoticed.
    WatchGap,
    /// The watch reported something the app has not read yet.
    NoticePending,
    /// A change is already in flight.
    Busy,
    /// A change was answered, and no read sent since has come back.
    Verifying,
    /// The connection, the service or the notices handled changed between
    /// preparing the change and sending it.
    Moved,
}

/// An answer asks for one inventory read, the only way the app learns what
/// a change did.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadDemand;

/// The change in the slot, with the value it was based on, so its answer can
/// be judged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Attempt {
    id: AttemptId,
    based_on: Setting,
}

impl AutoUpdates {
    /// Prepares the change from `token` to its opposite, under facts sampled
    /// just now. `keys` gives the request key, and is called only when the
    /// change is prepared.
    pub fn prepare(
        &self,
        token: &Token,
        route: &RouteFacts,
        keys: &mut dyn FnMut() -> String,
    ) -> Result<Prepared, Refusal> {
        self.allows(token, route)?;
        Ok(Prepared {
            key: keys(),
            route: route.clone(),
            token: token.clone(),
        })
    }

    /// Turns `prepared` into the one request to send, under facts sampled
    /// just now, and takes the slot. Refuses when anything that allowed the
    /// change no longer holds, or when the facts moved since it was
    /// prepared: a notice handled in between may have changed the switch
    /// even though nothing is pending any more.
    pub fn consume(&mut self, prepared: Prepared, route: &RouteFacts) -> Result<Command, Refusal> {
        self.allows(&prepared.token, route)?;
        // Both samples passed the pending-notice check, so they can only
        // differ in the link, the service or the notices handled.
        if prepared.route != *route {
            return Err(Refusal::Moved);
        }
        let attempt = AttemptId {
            key: prepared.key,
            connection: route.connection,
            epoch: route.epoch,
        };
        let based_on = prepared.token.setting;
        self.sent = Some(Attempt {
            id: attempt.clone(),
            based_on: based_on.clone(),
        });
        Ok(Command {
            request: based_on.toggle(&attempt.key),
            attempt,
            based_on,
        })
    }

    /// The answer to the change sent as `attempt`, with the facts sampled
    /// when it arrived (None when there is no live link). The first answer
    /// frees the slot and asks for one read; any later answer for the same
    /// change, or one for a change that is not in the slot, does nothing.
    ///
    /// Only a recorded change, or a refusal naming the current value of the
    /// same fleet, moves that fleet's mark. A refusal by the person or the
    /// computer, a confirmation that timed out, a service still catching up,
    /// a reused key, a request that never left and an answer that can't be
    /// read all leave the switch unknown until the read.
    pub fn outcome(
        &mut self,
        attempt: &AttemptId,
        answer: &Answer,
        route: Option<&RouteFacts>,
    ) -> Option<ReadDemand> {
        if self.sent.as_ref().is_none_or(|sent| sent.id != *attempt) {
            return None;
        }
        let based_on = self.sent.take()?.based_on;
        // Reads sent until now may predate the change.
        self.verify_after = Some(Issue(self.issued));
        self.awaiting_after = Some(Issue(self.issued));
        let same_link = route.is_some_and(|route| {
            route.connection == attempt.connection && route.epoch == attempt.epoch
        });
        if same_link {
            match answer {
                Answer::Recorded(after)
                    if after.fleet() == based_on.fleet()
                        && after.on() != based_on.on()
                        && after.position() > based_on.position() =>
                {
                    self.receipt(after);
                }
                Answer::Changed(Some(current)) if current.fleet() == based_on.fleet() => {
                    self.receipt(current);
                    // The service says the value the change was based on is
                    // no longer current, whatever position it reports.
                    self.withdraw_fleet(based_on.fleet());
                }
                // Anything else leaves the switch unknown until the read.
                _ => {}
            }
        }
        Some(ReadDemand)
    }

    /// Everything that must hold, both when a change is prepared and when
    /// it is sent.
    fn allows(&self, token: &Token, route: &RouteFacts) -> Result<(), Refusal> {
        if self.sent.is_some() {
            return Err(Refusal::Busy);
        }
        if self.verify_after.is_some() {
            return Err(Refusal::Verifying);
        }
        if route.service.is_none() {
            return Err(Refusal::WatchGap);
        }
        if route.notice_pending {
            return Err(Refusal::NoticePending);
        }
        if token.connection != route.connection || token.epoch != route.epoch {
            return Err(Refusal::OtherLink);
        }
        match self.token(route) {
            None => Err(Refusal::Unavailable),
            Some(current) if current != *token => Err(Refusal::Stale),
            Some(_) => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests;
