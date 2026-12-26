//! Resumes authorized chat sends against the current fleet and session readers.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use alfonso_core::wire::outbox::{MoveDestination, MovingSends, Outbox};
use rune::Tx;

use super::{App, Which};
use crate::shared_clock;
use crate::shown::Shown;
use crate::snapshot_writer::Saves;

pub(crate) const FILE: &str = "moving-sends.json";

pub(super) struct Moves {
    file: Option<PathBuf>,
    held: Arc<MovingSends>,
    save_at: Option<f64>,
    retry_wake: Option<f64>,
}

impl Moves {
    pub(super) fn open(config: Option<&Path>, outbox: &mut Outbox) -> Self {
        let file = config.map(|dir| dir.join(FILE));
        let held = file.as_deref().map_or_else(MovingSends::default, |file| {
            MovingSends::read(file).unwrap_or_else(|error| {
                alfonso_core::log_line!("{} could not be read: {error}", file.display());
                MovingSends::default()
            })
        });
        held.restore(outbox);
        Self {
            file,
            held: held.into(),
            save_at: None,
            retry_wake: None,
        }
    }

    fn observe(&mut self, outbox: &Outbox) -> bool {
        if self.file.is_none() {
            return false;
        }
        let held = MovingSends::from_outbox(outbox);
        if held == *self.held {
            return false;
        }
        self.held = held.into();
        true
    }

    fn save(&mut self, saves: &Saves) {
        self.save_at = None;
        if let Some(file) = &self.file {
            let (held, to) = (self.held.clone(), file.clone());
            saves.queue(file, move || held.write(&to));
        }
    }
}

impl App {
    pub(super) fn poll_chat_moves(&mut self, tx: &mut Tx) -> bool {
        if self.windows.get(tx.window_key()).gate.looks_only() {
            return false;
        }
        // Messages Occipital couldn't take for now go again by themselves,
        // under their first ids, through the advance below.
        let retried = self.due_chat_retries(tx);
        let clock = shared_clock::now(self, tx);
        let now = clock.seconds();
        let moves = &mut self.chat_moves;
        if moves.save_at.is_some_and(|at| at <= now) {
            moves.observe(&self.data.outbox);
            moves.save(&self.saves);
        }
        if moves.retry_wake.is_some_and(|at| at <= now) {
            moves.retry_wake = None;
        }
        let agents: BTreeSet<_> = self
            .data
            .outbox
            .pending_agents()
            .map(str::to_owned)
            .collect();
        let connected = self
            .live
            .as_ref()
            .is_some_and(|live| live.here_conn().is_some());
        #[cfg(test)]
        let connected = connected || self.chat_sends.is_some();
        let mut changed = retried;
        for agent in agents {
            let moving = self.data.outbox.has_move_queue(&agent);
            if moving {
                if !connected {
                    // A restored queue cannot leave before the daemon connects.
                    continue;
                }
                if let Some(live) = self.live.as_ref() {
                    live.follow_moving_sessions(&mut self.data, &agent);
                }
            }
            loop {
                let readers = self.data.moving_readers(&agent);
                // Looked up first: the outbox is in the same data.
                let to = match &readers.destination {
                    MoveDestination::Local { key, .. } => self
                        .data
                        .chat_stands(&agent, key)
                        .map(|stands| (key.clone(), stands)),
                    _ => None,
                };
                let mut next = None;
                Shown::apply(&mut self.data.outbox, |held| {
                    let step = held.advance(&agent, now, readers, |key| {
                        to.as_ref()
                            .filter(|(chat, _)| chat == key)
                            .map(|(_, stands)| *stands)
                    });
                    let changed = step.changed;
                    next = Some(step);
                    changed
                });
                let next = next.expect("advancement was checked");
                if next.refresh_holder {
                    self.data.refresh_holder(&agent);
                }
                if let Some(at) = next.wake
                    && self.chat_moves.retry_wake.is_none_or(|wake| at < wake)
                {
                    self.chat_moves.retry_wake = Some(at);
                    tx.wake_at(clock.wake(at));
                }
                changed |= next.changed;
                let Some(id) = next.send else { break };
                self.dispatch_chat(&id);
                changed = true;
                if moving {
                    break;
                }
            }
        }
        let moves = &mut self.chat_moves;
        if moves.observe(&self.data.outbox) && moves.save_at.is_none() {
            let at = now + alfonso_core::drafts::SAVE_AFTER.as_secs_f64();
            moves.save_at = Some(at);
            tx.wake_at(clock.wake(at));
        }
        // The drafts file follows every message Occipital hasn't taken.
        self.keep_chat_sent();
        changed && self.show_sent()
    }

    pub(crate) fn flush_chat_moves(&mut self, which: impl Which) {
        if !self.windows.get(which).gate.looks_only() {
            let changed = self.chat_moves.observe(&self.data.outbox);
            if changed || self.chat_moves.save_at.is_some() {
                self.chat_moves.save(&self.saves);
            }
        }
    }
}
