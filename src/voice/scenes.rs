//! Pictures of voice input in a message box: at rest with its microphone,
//! recording, stopped at ten minutes, turning into text, and each way it
//! can end without text, in the design sample's chat. A picture's computer
//! records and recognizes speech whatever the system it is drawn on, and
//! nothing records or transcribes: the recording is only shown.

use std::time::Duration;

use alfonso_core::voice::engine::Recognizer;
use alfonso_core::voice::{End, Phase, Session, System};

use super::{Here, Spot, VoiceBox};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("voice-rest", |s| chat(s, None)),
    ("voice-recording", |s| chat(s, Some(recording()))),
    ("voice-stopped", |s| {
        chat(
            s,
            Some(Session {
                phase: Phase::Stopped,
                heard: alfonso_core::voice::LONGEST,
                levels: Vec::new(),
            }),
        )
    }),
    ("voice-transcribing", |s| {
        chat(s, Some(phase(Phase::Transcribing)))
    }),
    ("voice-failed", |s| {
        chat(s, Some(phase(Phase::Ended(End::Failed))))
    }),
    ("voice-no-engine", |s| {
        chat(s, Some(phase(Phase::Ended(End::NoEngine))))
    }),
    ("voice-no-speech", |s| {
        chat(s, Some(phase(Phase::Ended(End::NoSpeech))))
    }),
    ("voice-microphone-off", |s| {
        chat(s, Some(Session::refused(End::MicrophoneOff)));
        s.voice.system = Some(System::Mac);
    }),
    ("voice-microphone-off-windows", |s| {
        chat(s, Some(Session::refused(End::MicrophoneOff)));
        s.voice.system = Some(System::Windows);
    }),
    ("voice-speech-off", |s| {
        chat(s, Some(Session::refused(End::SpeechOff)));
        s.voice.system = Some(System::Mac);
    }),
    ("voice-room", |s| room(s, None)),
    ("voice-room-recording", |s| room(s, Some(recording()))),
];

/// The levels of a recording shown in these scenes, as bar heights.
const DESIGN_BARS: [f32; 20] = [
    6., 12., 18., 10., 22., 14., 8., 16., 20., 12., 6., 10., 18., 24., 12., 8., 14., 10., 6., 4.,
];

/// Twelve seconds into a recording, at those levels.
pub(crate) fn recording() -> Session {
    let mut session = Session::recording();
    let levels: Vec<f32> = DESIGN_BARS
        .iter()
        .map(|height| (height - 4.) / 20.)
        .collect();
    session.heard(Duration::from_secs(12), &levels);
    session
}

fn phase(phase: Phase) -> Session {
    Session {
        phase,
        ..recording()
    }
}

/// A computer that records and recognizes speech on its own, for pictures
/// and tests.
pub(crate) fn here() -> Here {
    Here {
        records: true,
        recognizer: Recognizer::Ready,
    }
}

/// Shows `session` in `spot`'s box, or the box at rest with its
/// microphone, on a computer that records and recognizes speech.
pub(crate) fn show(s: &mut App, spot: Spot, session: Option<Session>) {
    s.voice.here = Some(here());
    if let Some(session) = session {
        let window = s.windows.first_id();
        s.voice.show(spot, window, session);
    }
}

/// The first pane of `component` in the scene's window.
fn pane_of(s: &App, component: crate::views::Component) -> Option<u64> {
    s.view_of(s.windows.first_id())
        .root
        .panes()
        .into_iter()
        .find_map(|(id, part)| (part == component).then_some(id))
}

/// The recorded room alone, its message box holding `session`, or at rest
/// with the microphone: this computer's recognizer serves a room.
pub(crate) fn room(s: &mut App, session: Option<Session>) {
    crate::live_room_posts_readings(s);
    crate::pane_alone(s, crate::views::Component::Room);
    let (Some(room), Some(pane)) = (
        crate::panes::room_posts::scene_room_id(s),
        pane_of(s, crate::views::Component::Room),
    ) else {
        return;
    };
    let spot = Spot {
        at: VoiceBox::Room { room: room.clone() },
        alfonso: super::room_alfonso(&room),
        prefix: format!("room-{pane}"),
        field: crate::panes::room_posts::words_key(pane, &room),
    };
    show(s, spot, session);
}

/// The design sample's first Alfonso alone, its chat's message box holding
/// `session`, or at rest with the microphone.
pub(crate) fn chat(s: &mut App, session: Option<Session>) {
    if !s.sample() {
        return;
    }
    let Some(agent) = crate::rail::order(&s.model, None)
        .first()
        .map(|agent| agent.id.clone())
    else {
        return;
    };
    s.show_alone(agent.clone());
    let Some(pane) = pane_of(s, crate::views::Component::Chat) else {
        return;
    };
    let spot = Spot {
        at: VoiceBox::Chat {
            agent: agent.clone(),
        },
        alfonso: Some(agent.clone()),
        prefix: format!("chat-{pane}"),
        field: crate::chat::composer::words_key(pane, &agent),
    };
    show(s, spot, session);
}
