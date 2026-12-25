//! A person's Stop of an Alfonso's running turn: which run can be stopped,
//! under which request a stop goes and goes again, what its answer means,
//! and what the message box says meanwhile and after. A front end runs the
//! hold and the call and draws what this says, so every front end stops a
//! turn by the same rules.

use std::time::{Duration, Instant};

use crate::gate::{Operation, Press};

use super::outbox;
use super::transcript::{Key, StopFailed, Stopped, Transcript};

/// A long enough hold that a slip does not end the running turn, and
/// short enough that stopping a reply going the wrong way is quick.
pub const STOP_HOLD: Duration = crate::hold::DURATION;
/// How long a key set to Interrupt is held before it stops the running
/// turn and sends the message: as long as Stop's hold, since it ends the
/// turn as Stop does.
pub const INTERRUPT_HOLD: Duration = STOP_HOLD;
/// How long the hint shows after Stop is let go too soon.
pub const HOLD_HINT: Duration = Duration::from_millis(1500);
const HOLD_WORDS: &str = "Hold to stop";
/// What Stop says of itself when pointed at.
pub const STOP_TOOLTIP: &str = "Hold to stop the reply";
/// What the message box's last control is called while a key set to
/// Interrupt is held: it shows Stop's hold in Send's place.
pub const INTERRUPT_LABEL: &str = "Hold to interrupt";

/// The stop of `run` in `session`, as the input gate records it: a press
/// authorizes this stop and no other.
pub fn operation(session: &str, run: &str) -> Operation {
    Operation {
        kind: "session.stop",
        target: session.to_string(),
        choice: run.to_string(),
    }
}

/// One press of a key set to Interrupt, as the input gate records it: it
/// stops `run` and sends the message `send` names as the next turn, so it
/// names both changes. An authorization for only the message, or only
/// the stop, cannot do both.
pub fn interrupt_operation(run: &str, send: Operation) -> Operation {
    debug_assert_eq!(send.kind, "session.enqueue_user_message");
    Operation {
        kind: "session.stop+session.enqueue_user_message",
        target: send.target,
        choice: serde_json::json!([run, send.choice]).to_string(),
    }
}

/// The name of the hold on Stop for `run` of the chat `key`, so the hold's
/// progress is shown on that chat's Stop and on no other.
pub fn hold_key(key: &Key, run: &str) -> String {
    format!("stop:{}/{}/{run}", key.0, key.1)
}

/// The name of the hold of a key set to Interrupt on `run` of the chat
/// `key`, told apart from a hold on Stop itself.
pub fn interrupt_hold_key(key: &Key, run: &str) -> String {
    format!("interrupt:{}/{}/{run}", key.0, key.1)
}

/// A read-only transcript (such as a worker's) cannot stop the host's run.
pub fn stoppable_run(writable: bool, transcript: Option<&Transcript>) -> Option<&str> {
    if !writable {
        return None;
    }
    transcript?.stoppable()
}

/// A draft brings Send back so the person can still message a working Alfonso.
pub fn shows_stop(stoppable: bool, drafted: bool, stopped: bool) -> bool {
    stoppable && !drafted && !stopped
}

/// How Stop shows while it stands in Send's place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopControl {
    /// It can be held.
    Ready,
    /// A stop is on its way, so another press would do nothing.
    Stopping,
}

impl StopControl {
    pub fn accepts_press(self) -> bool {
        self == Self::Ready
    }

    /// Its words, which are also what a screen reader says of it.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ready => HOLD_WORDS,
            Self::Stopping => "Stopping",
        }
    }
}

/// One chat's Stop: the newest stop the person asked for and how far it
/// got, and the hint shown after Stop, or a key set to Interrupt, was let
/// go too soon.
#[derive(Default)]
pub struct Stop {
    attempt: Option<Attempt>,
    hint: Option<Hint>,
}

/// A hint after a hold let go too soon, and until when it shows.
struct Hint {
    until: Instant,
    words: &'static str,
    /// Whether it was Stop that was let go, so the hint stands beside
    /// Stop; otherwise a key set to Interrupt was, and the hint stands
    /// beside Send, which shows while the message box holds a message.
    beside_stop: bool,
}

struct Attempt {
    run: String,
    request_id: String,
    state: StopState,
}

/// How far a stop got.
pub enum StopState {
    /// Sent, and not answered yet.
    Stopping,
    /// Occipital answered that the run has ended or was not active. Stop
    /// stays away for that run.
    Done,
    Failed(StopFailed),
}

impl Stop {
    fn for_run(&self, run: &str) -> Option<&Attempt> {
        self.attempt.as_ref().filter(|attempt| attempt.run == run)
    }

    /// Whether `press` on Stop may start a hold for `run`: not while a stop
    /// of that run is on its way, and not once one was answered.
    pub fn may_press(&self, run: &str, press: Press) -> bool {
        press != Press::Refused
            && self
                .for_run(run)
                .is_none_or(|attempt| matches!(attempt.state, StopState::Failed(_)))
    }

    /// Once the hold finishes, keep an uncertain request's id so Occipital
    /// answers that request rather than taking a second one.
    pub fn begin(&mut self, run: &str) -> String {
        let request_id = match self.for_run(run) {
            Some(Attempt {
                request_id,
                state:
                    StopState::Failed(StopFailed {
                        maybe_sent: true, ..
                    }),
                ..
            }) => request_id.clone(),
            _ => outbox::new_id(),
        };
        self.attempt = Some(Attempt {
            run: run.to_string(),
            request_id: request_id.clone(),
            state: StopState::Stopping,
        });
        request_id
    }

    /// None is a reply to a superseded request. Otherwise return whether to
    /// refresh facts: `not_active` means the session's picture of its run is old.
    pub fn answer(
        &mut self,
        request_id: &str,
        result: Result<Stopped, StopFailed>,
    ) -> Option<bool> {
        let attempt = self
            .attempt
            .as_mut()
            .filter(|a| a.request_id == request_id)?;
        let refresh = result == Ok(Stopped::NotActive);
        attempt.state = match result {
            Ok(_) => StopState::Done,
            Err(failed) => StopState::Failed(failed),
        };
        Some(refresh)
    }

    /// How Stop shows for the chat whose stoppable run is `run`, or none
    /// when Send shows instead: no run to stop, a draft in the message box
    /// (`drafted`), or a stop of that run already answered.
    pub fn control(&self, run: Option<&str>, drafted: bool) -> Option<StopControl> {
        let state = run.and_then(|run| self.for_run(run)).map(|a| &a.state);
        if !shows_stop(
            run.is_some(),
            drafted,
            matches!(state, Some(StopState::Done)),
        ) {
            return None;
        }
        Some(if matches!(state, Some(StopState::Stopping)) {
            StopControl::Stopping
        } else {
            StopControl::Ready
        })
    }

    /// What to tell the person about a stop of `run` that failed. A stop
    /// that may have arrived asks for another press, which sends the same
    /// request again.
    pub fn failure_words(&self, run: Option<&str>) -> Option<String> {
        match &self.for_run(run?)?.state {
            StopState::Failed(StopFailed {
                reason,
                maybe_sent: true,
            }) => Some(format!(
                "The stop may not have arrived: {reason}. Press Stop to try again."
            )),
            StopState::Failed(StopFailed { reason, .. }) if super::busy_write(reason) => {
                Some(reason.clone())
            }
            StopState::Failed(StopFailed { reason, .. }) => Some(format!("Not stopped: {reason}.")),
            _ => None,
        }
    }

    /// Only releasing a matching hold before completion offers the hint.
    pub fn show_release_hint(&mut self, progress: Option<f32>, now: Instant) -> Option<Instant> {
        self.show_hint(progress, HOLD_WORDS, true, now)
    }

    /// After a key set to Interrupt was let go before its hold ran its
    /// course, says for a moment how it is used: `words` name the key.
    pub fn show_interrupt_hint(
        &mut self,
        progress: Option<f32>,
        words: &'static str,
        now: Instant,
    ) -> Option<Instant> {
        self.show_hint(progress, words, false, now)
    }

    fn show_hint(
        &mut self,
        progress: Option<f32>,
        words: &'static str,
        beside_stop: bool,
        now: Instant,
    ) -> Option<Instant> {
        let until = progress.filter(|p| *p < 1.).map(|_| now + HOLD_HINT)?;
        self.hint = Some(Hint {
            until,
            words,
            beside_stop,
        });
        Some(until)
    }

    /// The hint's words while it shows, and until its time is up: Stop's
    /// only beside Stop (`control_shown`), and a held key's only beside
    /// Send, where the message it would have sent still waits.
    pub fn hint(&self, control_shown: bool, now: Instant) -> Option<&'static str> {
        self.hint
            .as_ref()
            .filter(|hint| hint.beside_stop == control_shown && now < hint.until)
            .map(|hint| hint.words)
    }

    /// An older timer must not clear a hint from a more recent release.
    pub fn expire_hint(&mut self, until: Instant) -> bool {
        if self.hint.as_ref().is_some_and(|hint| hint.until == until) {
            self.hint = None;
            true
        } else {
            false
        }
    }

    #[cfg(feature = "test-support")]
    pub fn attempt(&self) -> Option<(&str, &StopState)> {
        self.attempt
            .as_ref()
            .map(|a| (a.request_id.as_str(), &a.state))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::transcript::LastRun;

    fn failed(maybe_sent: bool) -> Result<Stopped, StopFailed> {
        Err(StopFailed {
            reason: "no answer".into(),
            maybe_sent,
        })
    }

    #[test]
    fn stop_operation_names_the_session_and_run() {
        assert_eq!(
            operation("session", "run"),
            Operation {
                kind: "session.stop",
                target: "session".into(),
                choice: "run".into(),
            }
        );
        assert_eq!(
            hold_key(&("host".into(), "session".into()), "run"),
            "stop:host/session/run"
        );
    }

    #[test]
    fn stop_needs_a_writable_chat_with_a_stoppable_run() {
        assert_eq!(stoppable_run(true, None), None);
        let mut transcript = Transcript::default();
        assert_eq!(stoppable_run(true, Some(&transcript)), None);
        transcript.last_run = Some(LastRun {
            run_id: "run".into(),
            state: "active".into(),
            ..Default::default()
        });
        assert_eq!(stoppable_run(true, Some(&transcript)), None);
        transcript.sender.interrupt = true;
        assert_eq!(stoppable_run(true, Some(&transcript)), Some("run"));
        assert_eq!(stoppable_run(false, Some(&transcript)), None);
    }

    #[test]
    fn stop_button_respects_the_draft() {
        let stop = Stop::default();
        assert_eq!(stop.control(None, false), None);
        assert_eq!(stop.control(Some("run"), true), None);
        let control = stop.control(Some("run"), false).unwrap();
        assert!(control.accepts_press());
        assert_eq!(control.label(), "Hold to stop");
        assert_eq!(STOP_TOOLTIP, "Hold to stop the reply");
    }

    #[test]
    fn stop_blocks_a_refused_press_or_a_second_press_on_the_same_pending_run() {
        let mut stop = Stop::default();
        assert!(!stop.may_press("run", Press::Refused));
        assert!(stop.may_press("run", Press::Direct));
        assert!(stop.may_press("run", Press::Assistive));
        stop.begin("run");
        assert!(!stop.may_press("run", Press::Direct));
        assert!(stop.may_press("next", Press::Direct));
        let control = stop.control(Some("run"), false).unwrap();
        assert!(!control.accepts_press());
        assert_eq!(control.label(), "Stopping");
        assert_eq!(stop.control(Some("next"), false), Some(StopControl::Ready));
        assert_eq!(stop.failure_words(Some("run")), None);
    }

    #[test]
    fn stop_retry_uses_a_new_id_after_a_definitely_unsent_request() {
        let mut stop = Stop::default();
        let first = stop.begin("run");
        assert_eq!(stop.answer(&first, failed(false)), Some(false));
        assert!(stop.may_press("run", Press::Direct));
        assert_eq!(
            stop.failure_words(Some("run")).as_deref(),
            Some("Not stopped: no answer.")
        );
        assert_ne!(stop.begin("run"), first);
    }

    #[test]
    fn stop_retry_keeps_the_id_only_for_the_run_that_may_have_been_stopped() {
        let mut stop = Stop::default();
        let first = stop.begin("run");
        assert_eq!(stop.answer(&first, failed(true)), Some(false));
        assert_eq!(stop.control(Some("run"), false), Some(StopControl::Ready));
        assert_eq!(
            stop.failure_words(Some("run")).as_deref(),
            Some("The stop may not have arrived: no answer. Press Stop to try again.")
        );
        assert_eq!(stop.failure_words(Some("next")), None);
        assert_eq!(stop.failure_words(None), None);
        assert_eq!(stop.begin("run"), first);
        assert_eq!(stop.answer(&first, failed(true)), Some(false));
        assert_ne!(stop.begin("next"), first);
    }

    #[test]
    fn stop_ignores_an_answer_to_a_superseded_request() {
        let mut stop = Stop::default();
        assert_eq!(stop.answer("unknown", Ok(Stopped::NotActive)), None);
        let old = stop.begin("old");
        let new = stop.begin("new");
        assert_eq!(stop.answer(&old, Ok(Stopped::NotActive)), None);
        assert_eq!(
            stop.control(Some("new"), false),
            Some(StopControl::Stopping)
        );
        assert_eq!(stop.answer(&new, failed(false)), Some(false));
    }

    #[test]
    fn stop_success_hides_stop_for_that_run_and_not_active_also_refreshes_facts() {
        for (result, refresh) in [(Stopped::Stopped, false), (Stopped::NotActive, true)] {
            let mut stop = Stop::default();
            let request = stop.begin("run");
            assert_eq!(stop.answer(&request, Ok(result)), Some(refresh));
            assert!(!stop.may_press("run", Press::Direct));
            assert_eq!(stop.control(Some("run"), false), None);
            assert_eq!(stop.failure_words(Some("run")), None);
            assert!(stop.may_press("next", Press::Direct));
            assert_eq!(stop.control(Some("next"), false), Some(StopControl::Ready));
        }
    }

    #[test]
    fn stop_hint_shows_briefly_only_after_early_release_and_with_the_control() {
        let mut stop = Stop::default();
        let now = Instant::now();
        assert_eq!(STOP_HOLD, Duration::from_millis(1500));
        assert_eq!(INTERRUPT_HOLD, Duration::from_millis(1500));
        assert_eq!(stop.show_release_hint(None, now), None);
        assert_eq!(stop.show_release_hint(Some(1.), now), None);
        assert_eq!(stop.hint(true, now), None);
        let first = stop.show_release_hint(Some(0.5), now).unwrap();
        assert_eq!(first - now, Duration::from_millis(1500));
        assert_eq!(stop.hint(false, now), None);
        assert_eq!(stop.hint(true, now), Some("Hold to stop"));
        assert_eq!(stop.hint(true, first), None);

        let second = stop
            .show_release_hint(Some(0.), now + Duration::from_secs(1))
            .unwrap();
        assert!(!stop.expire_hint(first));
        assert_eq!(stop.hint(true, first), Some("Hold to stop"));
        assert!(stop.expire_hint(second));
        assert_eq!(stop.hint(true, second), None);
    }

    #[test]
    fn an_interrupt_hint_shows_beside_send_and_names_the_key() {
        let mut stop = Stop::default();
        let now = Instant::now();
        let words = "Hold \u{2325}Return to interrupt";
        assert_eq!(stop.show_interrupt_hint(None, words, now), None);
        assert_eq!(stop.show_interrupt_hint(Some(1.), words, now), None);
        let until = stop.show_interrupt_hint(Some(0.4), words, now).unwrap();
        assert_eq!(until - now, HOLD_HINT);
        assert_eq!(stop.hint(false, now), Some(words));
        assert_eq!(stop.hint(true, now), None, "not beside Stop");
        assert_eq!(stop.hint(false, until), None);
        // A later early release of Stop takes the hint's place.
        let stopped = stop.show_release_hint(Some(0.2), now).unwrap();
        assert_eq!(stop.hint(false, now), None);
        assert_eq!(stop.hint(true, now), Some("Hold to stop"));
        assert!(stop.expire_hint(stopped));
    }
}
