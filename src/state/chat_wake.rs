//! A single message press can first clear the person's sleep claim. The
//! message is allowed through even if that clear fails or takes too long.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use alfonso_core::dnd::HoldKind;
use alfonso_core::gate::Operation;
use alfonso_core::wire::dnd::{Change, Failure};
use alfonso_core::wire::outbox;

use super::App;
use crate::source::dnd_writes::{WakeReply, wake_for_send};

const WAKE_WAIT: Duration = Duration::from_secs(3);

pub(super) enum ChatWrite {
    Send(String),
    Promote {
        sent: Box<outbox::Sent>,
        press: String,
        operation: Operation,
    },
}

pub(super) struct Waiting {
    agent: String,
    from: Option<String>,
    until: Instant,
    reply: Receiver<WakeReply>,
    message: ChatWrite,
}

impl App {
    pub(crate) fn person_sleeping(&self, agent: &str) -> bool {
        self.agent(agent)
            .is_some_and(|agent| HoldKind::Sleep.personal(&agent.dnd))
    }

    /// How long a send that first wakes its Alfonso (`wake_shown`) waits
    /// for the wake's answer before it goes anyway.
    pub(super) fn wake_until(&self, wake_shown: bool) -> Option<Instant> {
        wake_shown.then(|| crate::gate::now(self) + WAKE_WAIT)
    }

    pub(super) fn dispatch_after_wake(
        &mut self,
        agent: &str,
        until: Option<Instant>,
        message: ChatWrite,
    ) {
        if let Some(until) = until {
            let from = self.data.write_place(agent).computer().map(str::to_owned);
            if let Some(reply) = wake_for_send(self, agent, until) {
                self.chat_wakes.push(Waiting {
                    agent: agent.into(),
                    from,
                    until,
                    reply,
                    message,
                });
                return;
            }
            self.data
                .finish_dnd_from(agent, Change::Wake, from, Err(Failure::Unanswered));
        }
        self.dispatch_chat_write(message);
    }

    pub(super) fn poll_chat_wakes(&mut self) -> bool {
        if self.chat_wakes.is_empty() {
            return false;
        }
        let now = crate::gate::now(self);
        let mut changed = false;
        let mut at = 0;
        while let Some(waiting) = self.chat_wakes.get(at) {
            let answer = match waiting.reply.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) if now < waiting.until => {
                    at += 1;
                    continue;
                }
                Err(_) => Err(Failure::Unanswered),
            };
            let waiting = self.chat_wakes.remove(at);
            self.data
                .finish_dnd_from(&waiting.agent, Change::Wake, waiting.from, answer);
            self.dispatch_chat_write(waiting.message);
            changed = true;
        }
        changed
    }

    fn dispatch_chat_write(&mut self, message: ChatWrite) {
        match message {
            ChatWrite::Send(id) => {
                let mut deferred = false;
                crate::shown::Shown::apply(&mut self.data.outbox, |held| {
                    deferred = held.ready(&id);
                    deferred
                });
                if deferred {
                    self.show_sent();
                }
            }
            ChatWrite::Promote {
                sent,
                press,
                operation: _operation,
            } => {
                #[cfg(test)]
                if let Some(calls) = &mut self.chat_promotions {
                    calls.push((_operation, press));
                    return;
                }
                if let Some(live) = &*self.live {
                    live.send_now(&mut self.data, *sent, press);
                }
            }
        }
    }
}
