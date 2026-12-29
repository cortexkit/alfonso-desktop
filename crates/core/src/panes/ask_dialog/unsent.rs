//! A question about an ask that Agent Coordination hasn't taken. It keeps
//! its place at the end of the thread, and one line under it says why and
//! what a press can do.
//!
//! One that certainly wasn't taken for now goes again by itself, by the
//! same rule and after the same waits as a room's post
//! ([`crate::wire::unsent`]). Once an answer to it was lost it may be in the
//! thread already, and Agent Coordination can put a second one beside it, so
//! from then on only a press sends it again.

use crate::wire::asks::Refused;
use crate::wire::outbox::Tone;
use crate::wire::unsent::{Wait, resend_wait};

pub use crate::panes::room::shared::EDIT;
pub use crate::wire::unsent::TRY_NOW;
pub use kept::{Restored, SavedQuestion};

mod kept;

/// What a press on a refused question's first button does.
pub const TRY_AGAIN: &str = "Try again";
/// What a press on the first button does when the question may have been
/// sent.
pub const SEND_AGAIN: &str = "Send again";

/// The line of a question whose answer was lost.
pub const MAY_HAVE_BEEN_SENT: &str = "No answer came back, so it may have been sent.";

/// What the small line under the question box says while a question above it
/// waits, in place of what the box is for.
pub const NOT_SENT_ABOVE: &str = "Your question above hasn\u{2019}t been sent yet.";
/// What that small line says instead when the question went out and no answer
/// came back, so that it may have arrived.
pub const UNCLEAR_ABOVE: &str = "It isn\u{2019}t clear whether your question above was sent.";

/// Why a question can't leave: the app has no connection to this computer's
/// services at all.
pub const NO_CONNECTION: &str = "Alfonso has no connection to CortexKit.";

/// Why the last try didn't go through.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Why {
    /// Nothing was taken, and it can go through later.
    Waits(Wait),
    /// It was refused, or can't leave as it is.
    Refused(String),
    /// A try's answer was lost, so the question may have arrived.
    MayHaveArrived,
}

/// Who sent the try on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum By {
    Press,
    Itself,
}

/// How a question stands that isn't recorded yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Unsent {
    /// Why the last try didn't go through; none before its first answer.
    why: Option<Why>,
    /// The try on its way, if one is.
    trying: Option<By>,
    /// When a question that waits goes again by itself, in seconds on the
    /// clock [`Self::due`] is given.
    retry_at: Option<f64>,
}

/// When a question goes again by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Due {
    Now,
    /// At this time, in seconds on the clock given.
    At(f64),
    /// Only on a press, or its answer is still awaited.
    Never,
}

/// The line under the question's bubble.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    /// The words of the button that sends the question now.
    pub send: &'static str,
    /// Whether it is drawn as a warning or as a failure.
    pub tone: Tone,
}

impl Unsent {
    /// A question that leaves for the first time, on the person's press.
    pub fn sent() -> Self {
        Self {
            why: None,
            trying: Some(By::Press),
            retry_at: None,
        }
    }

    /// The person's press sends it again.
    pub fn pressed(&mut self) {
        self.trying = Some(By::Press);
        self.retry_at = None;
    }

    /// The app sends it again by itself, after [`Self::due`] said so.
    pub fn goes_by_itself(&mut self) {
        self.trying = Some(By::Itself);
        self.retry_at = None;
    }

    /// Whether a try is on its way.
    pub fn trying(&self) -> bool {
        self.trying.is_some()
    }

    /// Whether the try on its way is the person's press rather than the
    /// app's own.
    pub fn trying_on_a_press(&self) -> bool {
        self.trying == Some(By::Press)
    }

    /// What the small line under the box says of it. None until a try came
    /// back without it being taken; from then on it waits above the box,
    /// also while another try is on its way.
    pub fn above(&self) -> Option<&'static str> {
        self.why.as_ref().map(|_| {
            if self.certainly_not_taken() {
                NOT_SENT_ABOVE
            } else {
                UNCLEAR_ABOVE
            }
        })
    }

    /// Whether every try so far certainly took nothing.
    pub fn certainly_not_taken(&self) -> bool {
        self.why != Some(Why::MayHaveArrived)
    }

    /// The try on its way came back with `refused`. A try that never left,
    /// or that was put off, can't settle an earlier one whose answer was
    /// lost; a refusal does.
    pub fn failed(&mut self, refused: &Refused) {
        let uncertain = !self.certainly_not_taken();
        let settles = refused.answered && refused.wait.is_none();
        self.why = Some(if refused.maybe_sent || (uncertain && !settles) {
            Why::MayHaveArrived
        } else if let Some(wait) = &refused.wait {
            Why::Waits(wait.clone())
        } else {
            Why::Refused(refused.reason.clone())
        });
        self.trying = None;
        self.retry_at = None;
    }

    /// Whether it goes again by itself at `now`, in seconds on a clock that
    /// only moves forward, the same at every call. The first call after a
    /// try starts its wait.
    pub fn due(&mut self, now: f64) -> Due {
        let (Some(Why::Waits(wait)), None) = (&self.why, self.trying) else {
            return Due::Never;
        };
        let pause = resend_wait(wait.retry_after).as_secs_f64();
        let at = *self.retry_at.get_or_insert(now + pause);
        if at <= now { Due::Now } else { Due::At(at) }
    }

    /// Ends the wait of one that goes again by itself: the link came back,
    /// or the person came back to a window.
    pub fn go_now(&mut self) {
        if matches!(self.why, Some(Why::Waits(_))) && self.trying.is_none() {
            self.retry_at = Some(f64::NEG_INFINITY);
        }
    }

    /// The line under the bubble, once a try came back. A later try leaves
    /// it as it is until its own answer. `computer` is the paired computer
    /// the question goes to, by the name the person knows; none for this
    /// one.
    pub fn line(&self, computer: Option<&str>) -> Option<Line> {
        Some(match self.why.as_ref()? {
            Why::Waits(wait) => Line {
                words: format!(
                    "Not sent yet: {} It goes out as soon as it can.",
                    put_off(wait, computer)
                ),
                send: TRY_NOW,
                tone: Tone::Warn,
            },
            Why::Refused(reason) => Line {
                words: format!("Not sent: {reason}"),
                send: TRY_AGAIN,
                tone: Tone::Danger,
            },
            Why::MayHaveArrived => Line {
                words: MAY_HAVE_BEEN_SENT.into(),
                send: SEND_AGAIN,
                tone: Tone::Warn,
            },
        })
    }
}

/// Why nothing was taken for now, as a sentence.
fn put_off(wait: &Wait, computer: Option<&str>) -> String {
    match computer {
        Some(computer) if wait.unreachable => format!("{computer} can\u{2019}t be reached."),
        _ if crate::wire::busy_write(&wait.reason) => {
            concat!(crate::module_name!(PREFRONTAL), " is starting or busy.").into()
        }
        _ => wait.reason.clone(),
    }
}

/// What a try comes to that found no connection to leave by.
pub fn no_connection() -> Refused {
    Refused {
        wait: Some(Wait {
            reason: NO_CONNECTION.into(),
            unreachable: true,
            retry_after: None,
        }),
        ..Refused::new(NO_CONNECTION)
    }
}

#[cfg(test)]
mod tests;
