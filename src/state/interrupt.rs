//! A key set to Interrupt in a chat's message box. Held for
//! [`stop::INTERRUPT_HOLD`], it sends the message to wait for the running
//! turn to end, and then stops that turn, so the message starts the next
//! one. The press authorizes both changes as one operation at the input
//! gate ([`stop::interrupt_operation`]), used once when the hold has run
//! its course. The stop goes only after Occipital has taken the message:
//! if the message was refused, or its answer was lost, the running turn
//! goes on, and the message shows how far it got as any send does.

use alfonso_core::gate::Press;
use alfonso_core::hold::TICK;
use alfonso_core::input::SendKey;
use alfonso_core::panes::chat_files::{send_operation, send_with_wake};
use alfonso_core::wire::outbox::SendState;
use alfonso_core::wire::stop;
use alfonso_core::wire::transcript::Key;
use rune::Tx;

use super::{App, HeldFor, Holding, TurnTarget};
use crate::source::reach::ChatAt;

/// A key set to Interrupt while it is held: what it would stop and what it
/// would send.
pub(super) struct Held {
    turn: TurnTarget,
    /// The pane whose message box has the keyboard.
    pane: u64,
    /// The key held, which the hint after an early release names.
    send_key: SendKey,
    /// The draft's revision when the key went down: the message the press
    /// authorized. Any change to the message ends the hold.
    revision: u64,
    /// Whether the message box said that sending wakes the Alfonso.
    wake_shown: bool,
    shown: ChatAt,
}

/// An interrupt whose message went out. Its stop waits until Occipital
/// has taken the message.
pub(super) struct Pending {
    sent: String,
    agent: String,
    key: Key,
    run: String,
}

impl App {
    /// The chat and the run a key set to Interrupt would stop in `agent`'s
    /// chat: its running turn, where the runner that holds the chat lets
    /// this app stop it and no stop of it is on its way or answered. None means the key
    /// queues the message instead.
    pub(crate) fn interruptible(&self, agent: &str) -> Option<(Key, String)> {
        if self.data.waiting_to_write(agent) {
            return None;
        }
        let key = self.data.chat_of(agent)?;
        let run = stop::stoppable_run(true, self.data.transcripts.of(&key))?.to_owned();
        self.data
            .stops
            .get(&key)
            .is_none_or(|stop| stop.may_press(&run, Press::Direct))
            .then_some((key, run))
    }

    /// `send_key`, set to Interrupt, went down in the message box of
    /// `agent`'s chat in pane `pane`. Starts the hold that interrupts the
    /// running turn with the message, if the press passes the input gate:
    /// it stops a turn and sends a message for the person. Nothing is sent
    /// or stopped before the hold has run its course.
    pub(crate) fn begin_interrupt(
        &mut self,
        pane: u64,
        agent: &str,
        send_key: SendKey,
        (wake_shown, shown): (bool, &ChatAt),
        tx: &mut Tx,
    ) {
        if self.data.chat_at(agent) != *shown
            || !self.can_send_draft(agent, shown)
            || self.person_sleeping(agent) != wake_shown
        {
            return;
        }
        let Some((key, run)) = self.interruptible(agent) else {
            return;
        };
        let Some(chat) = self.composer(agent) else {
            return;
        };
        if !chat.files.can_send(!chat.draft.message().is_empty()) {
            return;
        }
        // Only what this window showed its person goes, as with any send.
        if !self.showed_chat_draft(tx.window_key(), agent) {
            tx.instant();
            return;
        }
        let Some(chat) = self.composer(agent) else {
            return;
        };
        let revision = chat.draft.revision();
        let send = send_operation(&key.1, &chat.draft.message(), &chat.files.staged);
        let mut operation = shown.operation(stop::interrupt_operation(&run, send));
        if wake_shown {
            operation = send_with_wake(operation, agent);
        }
        #[cfg(test)]
        let passed = operation.clone();
        let place = self.data.write_place(agent);
        let press = self.key_press(tx);
        let now = crate::gate::now(self);
        let window = self.windows.get_mut(tx.window_key());
        let Some(number) = window.holds.start(
            &stop::interrupt_hold_key(&key, &run),
            operation,
            press,
            stop::INTERRUPT_HOLD,
            &mut window.gate,
            now,
        ) else {
            return;
        };
        #[cfg(test)]
        crate::gate::passed(passed);
        let next = tx.clock() + TICK.as_secs_f64();
        *self.windows.get_mut(tx.window_key()).holding = Some(Holding {
            number,
            next,
            action: HeldFor::Interrupt(Held {
                turn: TurnTarget {
                    key,
                    run,
                    agent: agent.to_owned(),
                    place,
                },
                pane,
                send_key,
                revision,
                wake_shown,
                shown: shown.clone(),
            }),
        });
        tx.wake_at(next);
    }

    /// Whether what the held key would do still stands: the same chat on
    /// the same computer, the same run still running and stoppable, the
    /// message unchanged, and the keyboard still in that message box (any
    /// of its fields).
    pub(super) fn interrupt_still_held(&self, held: &Held, tx: &Tx) -> bool {
        let agent = held.turn.agent.as_str();
        self.data.chat_at(agent) == held.shown
            && self.can_send_draft(agent, &held.shown)
            && self.data.write_place(agent) == held.turn.place
            && self
                .interruptible(agent)
                .is_some_and(|(key, run)| key == held.turn.key && run == held.turn.run)
            && self.person_sleeping(agent) == held.wake_shown
            && self
                .composer(agent)
                .is_some_and(|chat| chat.draft.revision() == held.revision)
            && tx.focus_within(&crate::chat::pane::prompt_key(held.pane))
    }

    /// The hold ran its course and the input gate let its press through:
    /// sends the message to wait for the running turn, whose stop goes once
    /// Occipital has taken it ([`App::poll_interrupts`]).
    pub(super) fn finish_interrupt(&mut self, held: Held, tx: &mut Tx) {
        if !self.interrupt_still_held(&held, tx) {
            return;
        }
        let Held {
            turn,
            pane,
            revision,
            wake_shown,
            ..
        } = held;
        let Some(chat) = self.composer(&turn.agent) else {
            return;
        };
        let text = chat.draft.message();
        let wake = self.wake_until(wake_shown);
        // Queued, not steered: the message is the next turn, which the stop
        // lets start.
        let Some(Some(sent)) = self.send_draft(
            &turn.agent,
            revision,
            (text, false, wake),
            &format!("chat-{pane}"),
            tx,
        ) else {
            return;
        };
        self.interrupts.push(Pending {
            sent,
            agent: turn.agent,
            key: turn.key,
            run: turn.run,
        });
    }

    /// Sends the stop of each interrupt whose message Occipital has taken.
    /// One whose message was refused, whose answer was lost, or that is no
    /// longer waiting is let go, and its turn goes on. Returns whether
    /// anything changed.
    pub(super) fn poll_interrupts(&mut self) -> bool {
        if self.interrupts.is_empty() {
            return false;
        }
        let mut changed = false;
        for pending in std::mem::take(&mut self.interrupts) {
            let state = self
                .data
                .outbox
                .sent
                .iter()
                .find(|sent| sent.id == pending.sent)
                .map(|sent| sent.state.clone());
            match state {
                // Still on its way, or waiting for its chat to settle on a
                // computer after a move.
                Some(SendState::Sending | SendState::DeferredByMove) => {
                    self.interrupts.push(pending);
                }
                Some(SendState::Taken | SendState::Held) => {
                    // The person may have stopped the run meanwhile, or it
                    // may have ended: then there is nothing left to stop.
                    let stoppable =
                        stop::stoppable_run(true, self.data.transcripts.of(&pending.key))
                            == Some(pending.run.as_str());
                    let free = self
                        .data
                        .stops
                        .get(&pending.key)
                        .is_none_or(|stop| stop.may_press(&pending.run, Press::Direct));
                    if stoppable && free {
                        self.send_turn_stop(Some(&pending.agent), &pending.key, &pending.run);
                        changed = true;
                    }
                }
                _ => alfonso_core::log_line!(
                    "interrupt: message {} was not taken, so the running turn goes on",
                    pending.sent
                ),
            }
        }
        changed
    }

    /// The key held to interrupt came up. Let go before the hold ran its
    /// course, it stops and sends nothing, and the message box says for a
    /// moment how the key is used. Returns whether an interrupt was held.
    pub(crate) fn release_interrupt_key(&mut self, tx: &mut Tx) -> bool {
        let Some(HeldFor::Interrupt(held)) = self
            .windows
            .get(tx.window_key())
            .holding
            .as_ref()
            .map(|holding| &holding.action)
        else {
            return false;
        };
        let key = held.turn.key.clone();
        let words = held.send_key.interrupt_hint(cfg!(target_os = "macos"));
        let progress = self
            .windows
            .get(tx.window_key())
            .holds
            .progress(&stop::interrupt_hold_key(&key, &held.turn.run));
        self.windows.get_mut(tx.window_key()).holds.let_go();
        *self.windows.get_mut(tx.window_key()).holding = None;
        let now = crate::gate::now(self);
        if let Some(until) = self
            .data
            .stops
            .entry(key.clone())
            .or_default()
            .show_interrupt_hint(progress, words, now)
        {
            // The poll lets the hint go when its time is up, and the chat
            // is drawn again without it.
            let due = tx.clock() + stop::HOLD_HINT.as_secs_f64();
            self.windows
                .get_mut(tx.window_key())
                .hint_due
                .push((due, key, until));
            tx.wake_at(due);
        }
        true
    }
}
