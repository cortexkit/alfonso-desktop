//! The live window's timed look at the computer and reports to Cingulate.

use std::{
    sync::mpsc::{Receiver, TryRecvError},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use alfonso_core::{
    presence_system,
    wire::presence::{Failure, LOOK_EVERY, Presence, Report, Seen, State},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, error, unbounded_channel};

use crate::shown::Shown;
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

#[derive(Clone, Copy, Default)]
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

    fn seen(self, frontmost: bool, chats: Vec<String>) -> Seen {
        Seen {
            locked: self.locked,
            idle_for: self.idle_for,
            frontmost,
            chats,
            inline: INLINE.to_vec(),
        }
    }

    /// All that a report takes from the computer: whether the person is at
    /// it, away, or has locked it.
    fn state(self) -> State {
        Report::of(&self.seen(true, Vec::new())).state
    }
}

/// When the next report is due though nothing changes, shared with the task
/// that looks at the computer.
type Due = Arc<Mutex<Option<Instant>>>;

fn hold(due: &Due) -> std::sync::MutexGuard<'_, Option<Instant>> {
    due.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Looks at the computer again and again, away from the window's thread: on
/// a Mac one look asks for the windows of every program. The app is woken
/// for the first look, for each that finds another state than the one
/// before, and once when the report `due` names has come, never for a look
/// that changes nothing. It ends when nobody takes the looks anymore.
async fn watch<R>(
    every: Duration,
    read: R,
    looks: UnboundedSender<Computer>,
    due: Due,
    wake: impl Fn(),
) where
    R: Fn() -> Computer + Clone + Send + 'static,
{
    let mut last = None;
    loop {
        let Ok(look) = tokio::task::spawn_blocking(read.clone()).await else {
            return;
        };
        let differs = last != Some(look.state());
        if differs {
            last = Some(look.state());
            if looks.send(look).is_err() {
                return;
            }
        } else if looks.is_closed() {
            return;
        }
        let now = Instant::now();
        let is_due = hold(&due).take_if(|due| *due <= now).is_some();
        if differs || is_due {
            wake();
        }
        tokio::time::sleep(every).await;
    }
}

/// The window's side of [`watch`].
struct Watch {
    looks: UnboundedReceiver<Computer>,
    due: Due,
}

struct InFlight {
    report: Report,
    at: Instant,
    answer: SendReport,
}

#[derive(Default)]
pub(crate) struct Look {
    watch: Option<Watch>,
    /// The last look, and none before the first: a report made without one
    /// could say the person is here while the screen is locked.
    computer: Option<Computer>,
    presence: Presence,
    sending: Option<InFlight>,
}

impl Look {
    /// Takes the looks that came, and reports when that is due. `start` has
    /// the computer watched from the first call on.
    fn poll(
        &mut self,
        at: Instant,
        window_active: bool,
        chats: Vec<String>,
        start: impl FnOnce(UnboundedSender<Computer>, Due),
        send: impl FnOnce(Report) -> Option<SendReport>,
    ) {
        self.finish_send();
        if self.presence.stopped() {
            self.watch = None;
            return;
        }
        let watch = self.watch.get_or_insert_with(|| {
            let (send, looks) = unbounded_channel();
            let due = Due::default();
            start(send, due.clone());
            Watch { looks, due }
        });
        let ended = loop {
            match watch.looks.try_recv() {
                Ok(look) => self.computer = Some(look),
                Err(error::TryRecvError::Empty) => break false,
                Err(error::TryRecvError::Disconnected) => break true,
            }
        };
        if let Some(computer) = self.computer {
            let report = Report::of(&computer.seen(window_active, chats));
            if self.presence.due(&report, at)
                && let Some(answer) = send(report.clone())
            {
                self.presence.begin();
                self.sending = Some(InFlight { report, at, answer });
            }
        }
        // A report that is due and couldn't leave goes when the connection
        // is back, which wakes the app by itself.
        *hold(&watch.due) = self.presence.due_again().filter(|due| *due > at);
        if ended {
            self.watch = None;
        }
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
    pub(crate) fn poll_presence(&mut self) {
        if self.presence.is_none() {
            return;
        }
        let chats = self.in_sight(|window| self.presence_chats(window, &self.shown_chats(window)));
        let frontmost = self.windows.iter().any(|window| *window.window_active);
        // Nothing drawn reads it.
        let look = Shown::quiet(&mut self.presence);
        let (Some(look), Some(live)) = (look, &*self.live) else {
            return;
        };
        look.poll(
            Instant::now(),
            frontmost,
            chats,
            |looks, due| {
                let wake = live.poll_waker();
                live.launch(watch(LOOK_EVERY, Computer::read, looks, due, move || {
                    wake()
                }));
            },
            |report| live.report_presence(report),
        );
    }

    /// The chats in `shown` that window `which` shows, while it is the active
    /// window and its panes are not hidden by a page or a
    /// notice in their place.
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
        if *self.windows.get(which).window_active && !crate::module_health::hides_panes(self, which)
        {
            shown
                .iter()
                .filter(|(subject, _)| Some(subject.key()) != only_a_call.as_deref())
                .filter_map(|(subject, _)| match subject {
                    Subject::Alfonso(id)
                        if self.model.agent(id).is_some() && self.holds_chat(id) =>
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

/// Keeps macOS from putting the app to sleep while nobody sees its windows,
/// as behind a locked screen ("App Nap"). Asleep, its window's thread gets so
/// little time that it stood for 5 to 15 seconds in the middle of a step, and
/// a question for the person, or an answer from another computer, waited as
/// long. The computer itself may still go to sleep.
#[cfg(target_os = "macos")]
pub(crate) fn stay_awake() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let held = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("Shows questions as soon as they come"),
    );
    // For as long as the app runs.
    std::mem::forget(held);
}

#[cfg(test)]
mod tests;
