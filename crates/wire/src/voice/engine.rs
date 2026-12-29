//! Which engine turns a recording into text, and whether a box shows the
//! microphone at all.
//!
//! Routing (`route.select`) picks the engine, with this computer's own
//! recognizer offered as a candidate where the system has one. Voice &
//! Media (Colliculus) takes a recording only under routing's decision, and
//! only when the Alfonso's privacy lets audio leave the computer. While
//! routing doesn't take the desktop's requests, or can't be reached, this
//! computer's recognizer is used where there is one.

use std::time::Duration;

use super::End;

/// Whether an Alfonso's recordings may leave this computer, from the
/// privacy Colliculus answers for it (`privacy.transcribe.media`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Audio {
    MayLeave,
    StaysHere,
}

impl Audio {
    /// Anything but `remote_allowed` keeps audio here, so a value newer
    /// than this build never sends audio away.
    pub fn from_wire(media: &str) -> Self {
        if media == "remote_allowed" {
            Self::MayLeave
        } else {
            Self::StaysHere
        }
    }

    pub fn wire(self) -> &'static str {
        match self {
            Self::MayLeave => "remote_allowed",
            Self::StaysHere => "local_only",
        }
    }
}

/// This computer's own speech recognizer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recognizer {
    /// The system has none the app can use.
    Absent,
    /// Present, and the system lets the app use it, or will ask the person
    /// the first time.
    Ready,
    /// Present, but turned off for the app in the system's settings.
    Refused,
}

/// What a box knows when it decides whether to show the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Whether the app can record on this system.
    pub records: bool,
    pub recognizer: Recognizer,
    /// The privacy of the box's Alfonso, once Colliculus has answered for
    /// it. A room's box names no Alfonso and has none.
    pub audio: Option<Audio>,
    /// When routing last refused the desktop, in milliseconds on the app's
    /// model clock, which the window moves once a minute.
    pub routing_refused_at: Option<i64>,
    /// The model's clock now (ms).
    pub now: i64,
}

/// Whether a box shows the microphone: only where the app records and an
/// engine could turn a recording into text. A recognizer the person turned
/// off still counts, so a press can say how to turn it on.
pub fn offered(offer: &Offer) -> bool {
    offer.records && (offer.recognizer != Recognizer::Absent || may_go_remote(offer))
}

/// Whether Voice & Media could take a recording from the box: the
/// Alfonso's privacy lets audio leave, and routing hasn't refused the
/// desktop within [`ROUTING_REFUSAL_HIDES`](super::ROUTING_REFUSAL_HIDES).
pub fn may_go_remote(offer: &Offer) -> bool {
    let refused = offer.routing_refused_at.is_some_and(|at| {
        offer.now.saturating_sub(at) < super::ROUTING_REFUSAL_HIDES.as_millis() as i64
    });
    offer.audio == Some(Audio::MayLeave) && !refused
}

/// What a press of the microphone does before recording: a recognizer the
/// person turned off, with nothing else to turn the recording into text,
/// is said at once rather than after the person has spoken.
pub fn before_recording(offer: &Offer) -> Option<End> {
    (offer.recognizer == Recognizer::Refused && !may_go_remote(offer)).then_some(End::SpeechOff)
}

/// Routing's pick of a remote engine for one recording. Voice & Media takes
/// the recording under `decision_id`, for `model`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub decision_id: String,
    pub model: String,
    /// The module that serves the engine, when routing names one.
    pub module: Option<String>,
    /// How routing names the engine when it is a speech model that runs on
    /// this computer; none for one the recording is sent out to.
    pub runs_here: Option<String>,
}

impl Decision {
    /// The engine to leave out when routing is asked once more after
    /// `outcome`. A speech model on this computer costs nothing and sends
    /// nothing anywhere, so when it couldn't do the recording, the next engine
    /// the person allows gets it without a press. After any other engine the
    /// person decides, and a recording nobody spoke in is no failure.
    pub fn next_without(&self, outcome: &super::Outcome) -> Option<&str> {
        use super::{End, Outcome};
        let failed = matches!(outcome, Outcome::Ended(End::Failed | End::NoEngine));
        self.runs_here.as_deref().filter(|_| failed)
    }
}

/// What routing answered for one recording.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Routed {
    /// This computer's recognizer.
    Local,
    /// A remote engine.
    Remote(Decision),
    /// Routing doesn't take the desktop's requests (`consumer_not_owned`),
    /// or no module provides routing.
    NotOwned,
    /// No engine can take this recording (`no_route`).
    NoRoute,
    /// Routing wasn't asked: a room's box, which only this computer's
    /// recognizer serves.
    NotAsked,
    /// Routing couldn't be reached or answered something else.
    Unreachable,
}

/// The engine that turns a recording into text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Engine {
    Local,
    Remote(Decision),
}

/// The engine for a recording, or why there is none.
pub fn choose(routed: Routed, recognizer: Recognizer) -> Result<Engine, End> {
    let local = |none: End| match recognizer {
        Recognizer::Ready => Ok(Engine::Local),
        Recognizer::Refused => Err(End::SpeechOff),
        Recognizer::Absent => Err(none),
    };
    match routed {
        Routed::Remote(decision) => Ok(Engine::Remote(decision)),
        Routed::Local | Routed::NotOwned | Routed::NotAsked => local(End::NoEngine),
        Routed::Unreachable => local(End::Failed),
        Routed::NoRoute => match recognizer {
            Recognizer::Refused => Err(End::SpeechOff),
            _ => Err(End::NoEngine),
        },
    }
}

/// Whether a box asks routing at all: only one that names an Alfonso,
/// whose privacy routing weighs.
pub fn asks_routing(alfonso: bool) -> bool {
    alfonso
}

/// Whether routing's answer is the refusal that hides the microphone for a
/// while where nothing but Voice & Media could transcribe.
pub fn refuses_desktop(routed: &Routed) -> bool {
    *routed == Routed::NotOwned
}

/// How often a Voice & Media job's state is read while it runs.
pub const JOB_POLL: Duration = Duration::from_secs(1);

/// How long a Voice & Media job may run before the recording is taken as
/// failed: twice the longest recording.
pub const JOB_LIMIT: Duration = Duration::from_secs(1200);
