//! What Stop everything explains, shows and sends. A hold decides which run it
//! stops. After a lost reply a new hold asks for that very stop again, never for
//! whatever runs by then; once the app sees that its run is over, only a new
//! stop is offered.

use crate::gate::Operation;
use crate::model::{Model, Source};
use crate::wire::outbox;
use crate::wire::stop_all::{StopAllFailed, StoppedAll, Tone};
use crate::wire::transcript::{Key, Sender};

/// The width Stop everything asks for before the window limits it.
pub const WIDTH: f32 = 520.;
/// The request covers the chat, not just the items visible under a Work filter.
pub const EXPLANATION: &str = "Ends the reply and stops what this chat started: workers, sidekicks, reviews, campaigns and running commands.";
/// Older Chat Views didn't name this operation. Only then does the program's
/// name decide. A chat must still let the person interrupt it.
pub fn takes(harness: &str, sender: Option<&Sender>) -> bool {
    sender.is_some_and(|s| s.interrupt && s.stop_all.unwrap_or(harness != "broca"))
}

/// What the question says for the named Fonso where its runner takes no such stop.
pub fn cannot(name: &str, harness: &str, sender: Option<&Sender>) -> String {
    let Some(sender) = sender else {
        return "This chat hasn’t said whether you can stop its work.".into();
    };
    if !sender.interrupt {
        return "This chat doesn’t allow you to stop its work.".into();
    }
    if harness != "broca" {
        return "Stop in the chat ends only the reply. Tools can keep running.".into();
    }
    format!(
        "{} can\u{2019}t stop its tools\u{2019} work yet. The shell commands, builds and \
         workers that {name} started go on. To stop one of its workers, ask {name} to cancel it. \
         Stop in the chat ends only the reply.",
        crate::module_names::BROCA
    )
}

/// The hint when the button can take a key held down as well as a pointer.
pub const KEY_HINT: &str = "Hold to stop";

/// The question about stopping the work started by the named Alfonso.
pub fn title(name: &str) -> String {
    format!("Stop everything {name} started?")
}

/// The command to stop the work started by the focused Alfonso.
pub fn command(model: &Model, agent: &str) -> Option<String> {
    if model.source != Source::Live {
        return None;
    }
    Some(command_words(&model.agent(agent)?.name))
}

/// The words for opening this dialog for the named Alfonso.
pub fn command_words(name: &str) -> String {
    format!("Stop everything {name} started…")
}

/// Whether the key is one the button can be held with.
pub fn hold_key(key: &str) -> bool {
    matches!(key, "enter" | "space")
}

/// The stop never left because the app has no link to Subconscious.
pub fn disconnected() -> StopAllFailed {
    StopAllFailed {
        reason: concat!(crate::no_link!(), " Nothing was sent.").into(),
        maybe_sent: false,
        unsupported: false,
    }
}

/// The task ended without an answer, so the stop may have arrived.
pub fn task_stopped(error: impl std::fmt::Display) -> StopAllFailed {
    StopAllFailed {
        reason: format!("The request stopped: {error}"),
        maybe_sent: true,
        unsupported: false,
    }
}

/// What the dialog says in place of the offer to ask a stop again, once its run
/// is over: asked now, it could stop what began since.
pub const ENDED: &str = "What this stop was for has ended.";

/// The newest turn of a chat, as the app saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    /// The runner's name for it.
    pub run: String,
    /// It runs, or is paused and can go on.
    pub goes_on: bool,
}

/// What a hold stops, as it stood when the hold began.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Aim {
    /// The run the stop names, where this app may stop one.
    run: Option<String>,
    /// The turn the chat was in, or its last one; none while the app hasn't
    /// read the chat.
    turn: Option<Turn>,
}

impl Aim {
    /// Whether the app sees that the turn this was for is over, or that another
    /// one came after it.
    fn has_ended(&self, now: Option<&Turn>) -> bool {
        (self.turn.as_ref().zip(now))
            .is_some_and(|(then, now)| then.run != now.run || (then.goes_on && !now.goes_on))
    }
}

/// One stop to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub id: String,
    /// The run it names, if any.
    pub run: Option<String>,
}

/// The stop button and the result of the last request in the dialog.
#[derive(Default)]
pub struct Stop {
    request_id: Option<String>,
    /// What the last request was for.
    aim: Aim,
    /// What a new stop is for whose button is being held; none while a hold
    /// asks the last request again.
    held: Option<Aim>,
    state: State,
}

#[derive(Default)]
enum State {
    #[default]
    Ready,
    Stopping,
    Done(StoppedAll),
    Failed(StopAllFailed),
}

/// The heading and lines after a stop answered, or why it didn't.
pub enum ResultLine {
    /// A stop answered with what stopped, paused or may still be running.
    Answer {
        /// The heading above the listed outcomes.
        heading: &'static str,
        /// What the runner and its providers said happened, in display order.
        lines: Vec<(Tone, String)>,
    },
    /// Why there was no answer, with a hint when a second hold is safe.
    Failure(String),
    /// The stop that got no answer can't be asked again ([`ENDED`]).
    Ended(&'static str),
}

impl Stop {
    /// The name of this session's button in the app's one hold.
    pub fn hold_id(key: &Key) -> String {
        format!("stop-all:{}/{}", key.0, key.1)
    }

    /// Begins a press of the button and says what it names to the gate, if it
    /// can be held: this session and the run to stop. That is the last
    /// request's own while it can be asked again, and otherwise `run`, the one
    /// that can be stopped now. `turn` is the chat's newest turn.
    pub fn press(
        &mut self,
        key: &Key,
        run: Option<String>,
        turn: Option<Turn>,
    ) -> Option<Operation> {
        if !self.ready() {
            return None;
        }
        self.held = (!self.asks_again(turn.as_ref())).then_some(Aim { run, turn });
        let aim = self.held.as_ref().unwrap_or(&self.aim);
        Some(Operation {
            kind: "session.stop_all",
            target: key.1.clone(),
            choice: aim.run.clone().unwrap_or_default(),
        })
    }

    /// Whether the last request may have arrived, with no answer.
    fn is_unanswered(&self) -> bool {
        matches!(&self.state, State::Failed(failed) if failed.maybe_sent)
    }

    /// Whether a hold asks the last request again, with its id and its run.
    fn asks_again(&self, now: Option<&Turn>) -> bool {
        self.is_unanswered() && !self.aim.has_ended(now)
    }

    /// Whether a first hold or a retry is available.
    pub fn ready(&self) -> bool {
        match &self.state {
            State::Ready => true,
            State::Failed(failed) => failed.maybe_sent || !failed.unsupported,
            _ => false,
        }
    }

    /// What the button reads and what a screen reader calls it, with the chat's
    /// newest turn `now`.
    pub fn button(&self, progress: Option<f32>, now: Option<&Turn>) -> &'static str {
        match (&self.state, progress) {
            (State::Stopping, _) => "Stopping…",
            (_, Some(_)) => "Keep holding…",
            _ if self.asks_again(now) => "Hold to ask again",
            _ => "Hold to stop everything",
        }
    }

    /// The id of the last stop sent, if any.
    pub fn request_id(&self) -> Option<&str> {
        self.request_id.as_deref()
    }

    /// Why the last stop did not succeed.
    pub fn failure(&self) -> Option<&StopAllFailed> {
        match &self.state {
            State::Failed(failed) => Some(failed),
            _ => None,
        }
    }

    /// Starts a send only after the hold completed and used its authorization:
    /// a new stop of what the press found, or the last one again as it was.
    /// None when the last one's turn ended during the hold, since the hold
    /// allowed that stop and no other.
    pub fn start(&mut self, now: Option<&Turn>) -> Option<Request> {
        self.start_using(now, outbox::new_id)
    }

    fn start_using(
        &mut self,
        now: Option<&Turn>,
        new_id: impl FnOnce() -> String,
    ) -> Option<Request> {
        let id = match self.held.take() {
            Some(aim) => {
                self.aim = aim;
                new_id()
            }
            None if self.asks_again(now) => self.request_id.clone()?,
            None => return None,
        };
        self.request_id = Some(id.clone());
        self.state = State::Stopping;
        Some(Request {
            id,
            run: self.aim.run.clone(),
        })
    }

    /// Takes the answer for the current request, ignoring any older one.
    pub fn finish(&mut self, request_id: &str, result: Result<StoppedAll, StopAllFailed>) -> bool {
        if self.request_id() != Some(request_id) {
            return false;
        }
        self.state = match result {
            Ok(stopped) => State::Done(stopped),
            Err(failed) => State::Failed(failed),
        };
        true
    }

    /// The heading and toned lines under the button once the request finishes,
    /// with the chat's newest turn `now`.
    pub fn result(&self, now: Option<&Turn>) -> Option<ResultLine> {
        match &self.state {
            State::Failed(_) if self.is_unanswered() && !self.asks_again(now) => {
                Some(ResultLine::Ended(ENDED))
            }
            State::Done(stopped) => {
                let lines = stopped.lines();
                let heading = if lines.is_empty() {
                    "Its reply ended. Nothing else was running."
                } else if stopped.complete() {
                    "Everything it started has stopped or paused."
                } else {
                    "Some of it may still be running."
                };
                Some(ResultLine::Answer { heading, lines })
            }
            State::Failed(failed) => Some(ResultLine::Failure(if failed.maybe_sent {
                format!(
                    "{} It may have been stopped. Asking again is safe: it asks the same stop.",
                    failed.reason
                )
            } else {
                failed.reason.clone()
            })),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_all_needs_permission_and_follows_the_chat_before_the_program_name() {
        for (harness, legacy) in [("broca", false), ("opencode2", true)] {
            assert!(!takes(harness, None));
            for stop_all in [None, Some(false), Some(true)] {
                let mut sender = Sender {
                    stop_all,
                    ..Sender::default()
                };
                assert!(!takes(harness, Some(&sender)));
                sender.interrupt = true;
                assert_eq!(takes(harness, Some(&sender)), stop_all.unwrap_or(legacy));
            }
        }
    }

    fn key() -> Key {
        ("opencode2".into(), "head-session".into())
    }

    fn turn(run: &str, goes_on: bool) -> Option<Turn> {
        Some(Turn {
            run: run.into(),
            goes_on,
        })
    }

    /// Holds the button to its end while the chat stands as `turn` says, and
    /// says what goes.
    fn hold(stop: &mut Stop, turn: Option<Turn>, id: &str) -> Option<Request> {
        let run = (turn.as_ref().filter(|turn| turn.goes_on)).map(|turn| turn.run.clone());
        let operation = stop.press(&key(), run, turn.clone())?;
        let request = stop.start_using(turn.as_ref(), || id.into());
        if let Some(request) = &request {
            assert_eq!(operation.choice, request.run.clone().unwrap_or_default());
        }
        request
    }

    fn lose(stop: &mut Stop, id: &str) {
        assert!(stop.finish(id, Err(task_stopped("gone"))));
    }

    fn sent(id: &str, run: Option<&str>) -> Option<Request> {
        Some(Request {
            id: id.into(),
            run: run.map(str::to_owned),
        })
    }

    /// The first hold decides the run, and a hold after a lost answer asks for
    /// exactly that, also while the app can't see how the chat stands.
    #[test]
    fn asking_again_names_the_run_of_the_first_hold() {
        for (first, run) in [
            (turn("run-1", true), Some("run-1")),
            (turn("run-1", false), None),
            (None, None),
        ] {
            for later in [first.clone(), None] {
                let mut stop = Stop::default();
                assert_eq!(hold(&mut stop, first.clone(), "one"), sent("one", run));
                lose(&mut stop, "one");
                assert_eq!(stop.button(None, later.as_ref()), "Hold to ask again");
                assert!(matches!(
                    stop.result(later.as_ref()),
                    Some(ResultLine::Failure(_))
                ));
                assert_eq!(hold(&mut stop, later, "two"), sent("one", run));
            }
        }
    }

    /// Once its turn is over, or another one began, the stop can't be asked
    /// again: a hold is a new stop, of what runs by then.
    #[test]
    fn a_stop_whose_turn_ended_gives_way_to_a_new_one() {
        for (first, later, run) in [
            (turn("run-1", true), turn("run-1", false), None),
            (turn("run-1", true), turn("run-2", true), Some("run-2")),
            (turn("run-1", false), turn("run-2", true), Some("run-2")),
        ] {
            let mut stop = Stop::default();
            hold(&mut stop, first, "one").expect("the first stop");
            lose(&mut stop, "one");
            assert_eq!(stop.button(None, later.as_ref()), "Hold to stop everything");
            assert!(matches!(
                stop.result(later.as_ref()),
                Some(ResultLine::Ended(ENDED))
            ));
            assert_eq!(hold(&mut stop, later, "two"), sent("two", run));
        }
    }

    /// A hold that began as the old stop never becomes a new one.
    #[test]
    fn a_turn_that_ends_during_the_hold_sends_nothing() {
        let (running, ended) = (turn("run-1", true), turn("run-1", false));
        let mut stop = Stop::default();
        hold(&mut stop, running.clone(), "one").expect("the first stop");
        lose(&mut stop, "one");
        let again = stop.press(&key(), Some("run-1".into()), running).unwrap();
        assert_eq!(again.choice, "run-1");
        assert_eq!(stop.start(ended.as_ref()), None);
        assert!(matches!(
            stop.result(ended.as_ref()),
            Some(ResultLine::Ended(_))
        ));
    }
}
