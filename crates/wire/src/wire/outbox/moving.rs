//! Orders authorized sends while Occipital is moving an Alfonso.

use super::{Key, Outbox, Readable, SendState, Sent, Stands};
use crate::wire::{residence, sessions};

pub(super) mod file;
pub use file::MovingSends;

#[cfg(test)]
mod tests;

const TRY_AFTER: f64 = 5.;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MoveDestination {
    #[default]
    Unknown,
    Local {
        key: Key,
        runner: Option<String>,
        ready: bool,
    },
    Elsewhere,
    /// The new holder has a link but needs a fresh press before a send.
    Paired,
    Archived,
}

/// Only the readings for this Alfonso can advance its next try.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoveReaders {
    pub residence: Option<residence::Session>,
    pub sessions: Option<sessions::OpenRows>,
    pub place: Option<crate::model::Place>,
    pub destination: MoveDestination,
    /// Prefrontal's fleet row lists an open move to another harness, stuck
    /// included. The old chat refuses every send until that move ends, and
    /// the row changes when it does, so a waiting message waits for that
    /// change instead of trying the old chat on a timer.
    pub switching: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Wait {
    last: Option<MoveReaders>,
    due: Option<f64>,
    /// The local chat that named a different computer as its holder.
    refused: Option<Key>,
    refresh_holder: bool,
}

#[derive(Default)]
pub struct Advance {
    pub send: Option<String>,
    pub wake: Option<f64>,
    pub changed: bool,
    pub refresh_holder: bool,
}

impl Sent {
    /// Whether this message is part of an authorized queue waiting on a move.
    pub fn waits_on_move(&self) -> bool {
        self.state == SendState::DeferredByMove || self.sending_after_move()
    }

    /// A retry on the wire may be taken; its words cannot safely be edited then.
    pub fn sending_after_move(&self) -> bool {
        self.movement.is_some() && self.state == SendState::Sending
    }
}

impl Outbox {
    pub fn enqueue(&mut self, mut sent: Sent) {
        if self.has_move_queue(&sent.agent) {
            sent.movement = Some(Wait::default());
            sent.state = SendState::DeferredByMove;
        }
        self.sent.push(sent);
    }

    pub fn has_move_queue(&self, agent: &str) -> bool {
        self.for_agent(agent).any(|sent| sent.movement.is_some())
    }

    pub fn pending_agents(&self) -> impl Iterator<Item = &str> {
        self.sent.iter().filter_map(|sent| {
            (sent.ready || sent.movement.is_some()).then_some(sent.agent.as_str())
        })
    }

    /// The press has been admitted and any request to wake the Alfonso has
    /// finished. A press made during a move joins the waiting queue, and one
    /// in a chat where an earlier message waits goes after that one.
    pub fn ready(&mut self, id: &str) -> bool {
        if let Some(index) = self.sent.iter().position(|sent| sent.id == id) {
            let moving = self.has_move_queue(&self.sent[index].agent);
            let sent = &mut self.sent[index];
            if !matches!(sent.state, SendState::Sending | SendState::DeferredByMove)
                || sent.attempted.is_some()
            {
                return false;
            }
            sent.ready = true;
            if moving && sent.replacement.is_some() {
                sent.ready = false;
                sent.state = SendState::Unknown(super::MOVED_SINCE.into());
                return true;
            }
            // A press on Send again that picks up a refused placement goes
            // only to the chat it was made for, never into or behind a
            // move's queue: it is taken back instead.
            if moving && sent.resuming_placement() {
                return self.abort_resume(id);
            }
            if moving && sent.state == SendState::Sending && sent.computer.is_none() {
                sent.state = SendState::DeferredByMove;
                sent.movement = Some(Wait::default());
                return true;
            }
            if !moving && !self.sent[index].resuming_placement() {
                return self.stand_behind(index, super::now_ms());
            }
        }
        false
    }

    pub(super) fn finish_attempt(&mut self, index: usize, holder_changed: bool) {
        let (head, later) = self.sent[index..]
            .split_first_mut()
            .expect("message is held");
        let attempted = head.attempted.take();
        if head.state == SendState::Moving && attempted.is_some() && head.computer.is_none() {
            head.state = SendState::DeferredByMove;
            head.movement = Some(Wait {
                last: attempted,
                ..Wait::default()
            });
            head.ready = true;
            let agent = head.agent.clone();
            for next in self.sent.iter_mut().filter(|next| {
                next.agent == agent
                    && next.state == SendState::Sending
                    && next.attempted.is_none()
                    && next.replacement.is_none()
                    && next.computer.is_none()
            }) {
                next.state = SendState::DeferredByMove;
                next.movement = Some(Wait::default());
            }
        } else if head.state == SendState::Elsewhere && holder_changed && head.movement.is_some() {
            // Re-resolve once against the current readers. The old local chat
            // cannot take this message, even if the readers still name it.
            head.state = SendState::DeferredByMove;
            head.ready = true;
            head.movement = Some(Wait {
                refused: Some((head.harness.clone(), head.session.clone())),
                refresh_holder: true,
                ..Wait::default()
            });
        } else if head.movement.take().is_some() && head.state == SendState::Archived {
            for next in later.iter_mut().filter(|next| next.agent == head.agent) {
                if next.movement.take().is_some() {
                    next.state = SendState::Archived;
                    next.ready = false;
                }
            }
        }
    }

    /// Starts a ready ordinary send, or advances the oldest send deferred by
    /// a move. Earlier enqueues already on the wire get their own answer
    /// first, so a refusal that arrives out of order cannot reorder the queue.
    /// `stands` says how a chat stands, if the app knows that.
    pub fn advance(
        &mut self,
        agent: &str,
        now: f64,
        readers: MoveReaders,
        stands: impl Fn(&Key) -> Option<Stands>,
    ) -> Advance {
        let mut next = Advance::default();
        let moving = self.has_move_queue(agent);
        if moving && self.for_agent(agent).any(|sent| sent.attempted.is_some()) {
            return next;
        }
        let Some(index) = self.sent.iter().position(|sent| {
            sent.agent == agent
                && if moving {
                    sent.state == SendState::DeferredByMove && sent.movement.is_some()
                } else {
                    sent.state == SendState::Sending && sent.ready
                }
        }) else {
            return next;
        };
        let sent = &mut self.sent[index];
        if !sent.ready {
            return next;
        }
        if let Some(wait) = &mut sent.movement {
            if readers.switching {
                wait.last = Some(readers);
                wait.due = None;
                return next;
            }
            let later_chat = wait.due.is_none()
                && matches!(&readers.destination, MoveDestination::Local { key, .. }
                    if (&sent.harness, &sent.session) != (&key.0, &key.1));
            if let Some(last) = &wait.last
                && *last == readers
                && !later_chat
            {
                let due = *wait.due.get_or_insert(now + TRY_AFTER);
                if now < due {
                    next.wake = Some(due);
                    return next;
                }
            }
            next.refresh_holder = std::mem::take(&mut wait.refresh_holder);
            match &readers.destination {
                MoveDestination::Local {
                    key,
                    runner,
                    ready: true,
                } if wait.refused.as_ref() != Some(key) => {
                    if (&sent.harness, &sent.session) != (&key.0, &key.1) {
                        (sent.harness, sent.session) = key.clone();
                        let chat = stands(key);
                        sent.into_turn = sent.steer && chat.is_some_and(|chat| chat.in_turn);
                    }
                    sent.runner.clone_from(runner);
                    sent.readable = Readable::Ready;
                }
                destination
                    if match destination {
                        MoveDestination::Unknown => wait.refused.is_none(),
                        MoveDestination::Local {
                            key, ready: false, ..
                        } => wait.refused.as_ref() != Some(key),
                        _ => false,
                    } =>
                {
                    wait.last = Some(readers);
                    wait.due = Some(now + TRY_AFTER);
                    next.wake = wait.due;
                    return next;
                }
                destination => {
                    let state = match destination {
                        MoveDestination::Archived => SendState::Archived,
                        MoveDestination::Paired => SendState::Moving,
                        _ => SendState::Elsewhere,
                    };
                    for sent in &mut self.sent[index..] {
                        if sent.agent == agent && sent.movement.take().is_some() {
                            sent.state = state.clone();
                            sent.ready = false;
                        }
                    }
                    next.changed = true;
                    return next;
                }
            }
            let id = sent.id.clone();
            if self.retry(&id).is_none() {
                return next;
            }
            next.changed = true;
        }
        let sent = &mut self.sent[index];
        sent.attempted = Some(readers);
        sent.ready = false;
        next.send = Some(sent.id.clone());
        next
    }
}
