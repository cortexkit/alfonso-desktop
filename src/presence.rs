//! The live window's timed look at the computer and reports to Cingulate.

use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

use alfonso_core::{
    presence_system,
    wire::presence::{Failure, LOOK_EVERY, Presence, Report, Seen},
};
use rune::Tx;

use crate::state::Which;
use crate::{chat::subject::Subject, state::App};

/// The kinds of item this app's chats draw inline, as the presence report
/// names them: none. A report that names a kind says the person already sees
/// such items in the open chat, and prefrontal then sends no alert for them.
/// This app's chat doesn't draw every waiting ask, and draws no approval
/// cards over its message box, so naming either kind would leave the person
/// with no alert for an item they can't see.
const INLINE: &[&str] = &[];

type Outcome = Result<(), Failure>;
type SendReport = Receiver<Outcome>;

#[derive(Default)]
struct Computer {
    locked: Option<bool>,
    idle_for: Option<Duration>,
}

impl Computer {
    fn read() -> Self {
        Self {
            locked: presence_system::screen_locked(),
            idle_for: presence_system::idle_for(),
        }
    }
}

struct InFlight {
    report: Report,
    at: Instant,
    answer: SendReport,
}

#[derive(Default)]
pub(crate) struct Look {
    next: Option<f64>,
    computer: Computer,
    presence: Presence,
    sending: Option<InFlight>,
}

impl Look {
    fn poll(
        &mut self,
        clock: f64,
        at: Instant,
        window_active: bool,
        chats: Vec<String>,
        read: impl FnOnce() -> Computer,
        send: impl FnOnce(Report) -> Option<SendReport>,
    ) -> Option<f64> {
        let wake = if self.next.is_none_or(|next| clock >= next) {
            self.computer = read();
            let next = clock + LOOK_EVERY.as_secs_f64();
            self.next = Some(next);
            Some(next)
        } else {
            None
        };
        self.finish_send();
        let report = Report::of(&Seen {
            locked: self.computer.locked,
            idle_for: self.computer.idle_for,
            frontmost: window_active,
            chats,
            inline: INLINE.to_vec(),
        });
        if self.presence.due(&report, at)
            && let Some(answer) = send(report.clone())
        {
            self.presence.begin();
            self.sending = Some(InFlight { report, at, answer });
        }
        wake
    }

    fn finish_send(&mut self) {
        let Some(sending) = &self.sending else { return };
        let result = match sending.answer.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err(Failure::Again("The presence report stopped.".into()))
            }
        };
        let sending = self.sending.take().unwrap();
        self.presence.apply(sending.report, sending.at, result);
    }
}

impl App {
    /// Reports what the person can see to Cingulate: the chats every
    /// active window shows, and whether any window is in front.
    pub(crate) fn poll_presence(&mut self, tx: &mut Tx) {
        if self.presence.is_none() {
            return;
        }
        let chats = self.in_sight(|window| self.presence_chats(window, &self.shown_chats(window)));
        let frontmost = self.windows.iter().any(|window| *window.window_active);
        let (Some(look), Some(live)) = (&mut *self.presence, &*self.live) else {
            return;
        };
        if let Some(wake) = look.poll(
            tx.clock(),
            Instant::now(),
            frontmost,
            chats,
            Computer::read,
            |report| live.report_presence(report),
        ) {
            tx.wake_at(wake);
        }
    }

    /// The chats in `shown` that window `which` shows, while it is the active
    /// window and its page is not replaced by a missing link.
    fn presence_chats(
        &self,
        which: impl Which,
        shown: &[(Subject, alfonso_core::wire::transcript::Key)],
    ) -> Vec<String> {
        // A chat that only an open call shows is not reported as open. The
        // call dialog shows one call, not the chat's new messages, and the
        // module that sends the person alerts (Prefrontal) may hold back an
        // alert for a chat reported open, which the person would then miss.
        let only_a_call = self
            .chat_only_a_call_shows(which)
            .map(|(subject, _)| subject.key().to_owned());
        if *self.windows.get(which).window_active
            && !crate::module_health::unlinked(self)
                .is_some_and(|link| link.replaces_view(self.view_of(which).works_alone()))
        {
            shown
                .iter()
                .filter(|(subject, _)| Some(subject.key()) != only_a_call.as_deref())
                .filter_map(|(subject, _)| match subject {
                    Subject::Alfonso(id)
                        if self.model.agent(id).is_some() && self.chats.contains_key(id) =>
                    {
                        Some(id.clone())
                    }
                    _ => None,
                })
                .collect()
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests;
