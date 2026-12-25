//! What Stop everything explains, shows and sends. After a lost reply a new
//! hold asks for the same stop, so nothing started since is stopped by it.

use crate::gate::Operation;
use crate::model::{Model, Source};
use crate::wire::outbox;
use crate::wire::stop_all::{StopAllFailed, StoppedAll, Tone};
use crate::wire::transcript::Key;

/// The width Stop everything asks for before the window limits it.
pub const WIDTH: f32 = 520.;
/// The two sentences explaining what ends and what pauses.
pub const EXPLANATION: &str = "Ends its reply and stops its shell commands and builds. Its workers \
    and consults pause, and can be resumed later.";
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

/// The stop button and the result of the last request in the dialog.
#[derive(Default)]
pub struct Stop {
    request_id: Option<String>,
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
}

impl Stop {
    /// The name of this session's button in the app's one hold.
    pub fn hold_id(key: &Key) -> String {
        format!("stop-all:{}/{}", key.0, key.1)
    }

    /// What the press of the button names to the gate, if it can be held.
    pub fn operation(&self, key: &Key) -> Option<Operation> {
        self.ready().then(|| Operation {
            kind: "session.stop_all",
            target: key.1.clone(),
            choice: String::new(),
        })
    }

    /// Whether a first hold or a retry is available.
    pub fn ready(&self) -> bool {
        match &self.state {
            State::Ready => true,
            State::Failed(failed) => failed.maybe_sent || !failed.unsupported,
            _ => false,
        }
    }

    /// What the button reads and what a screen reader calls it.
    pub fn button(&self, progress: Option<f32>) -> &'static str {
        match (&self.state, progress) {
            (State::Stopping, _) => "Stopping…",
            (_, Some(_)) => "Keep holding…",
            (
                State::Failed(StopAllFailed {
                    maybe_sent: true, ..
                }),
                None,
            ) => "Hold to ask again",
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

    /// Starts a send only after the hold completed and used its authorization.
    /// A stop that might already have arrived keeps its id across the retry.
    pub fn start(&mut self) -> String {
        self.start_using(outbox::new_id)
    }

    /// Starts a stop with `new_id` supplying the id if no earlier id is kept.
    pub fn start_using(&mut self, new_id: impl FnOnce() -> String) -> String {
        let request_id = match (&self.state, &self.request_id) {
            (
                State::Failed(StopAllFailed {
                    maybe_sent: true, ..
                }),
                Some(id),
            ) => id.clone(),
            _ => new_id(),
        };
        self.request_id = Some(request_id.clone());
        self.state = State::Stopping;
        request_id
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

    /// The heading and toned lines under the button once the request finishes.
    pub fn result(&self) -> Option<ResultLine> {
        match &self.state {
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
