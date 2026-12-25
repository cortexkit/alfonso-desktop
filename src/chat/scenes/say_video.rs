//! Pictures of the videos an Alfonso sends with `say`, from Occipital's say
//! video samples: an H.264 clip whose still fills its tile, an AV1 clip that
//! has no still, and a WebM clip and a PDF that draw as files.

use std::time::Instant;

use alfonso_core::wire::{media, transcript};
use subc_client_rs::CallError;

use crate::{chat::levels::Level, state::App};

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../fixtures/phone-reader-say-video-v1/",
            $name
        ))
    };
}

/// The recorded chat, a Broca session.
pub(crate) fn key() -> transcript::Key {
    ("broca".into(), "alfonso:head".into())
}

/// The recorded chat's newest page: two `say` messages, the first sending
/// the two MP4 clips with their facts and the second the WebM clip and the
/// PDF without.
pub(crate) fn page() -> transcript::Page {
    transcript::page(recording!("01-newest-page.json")).unwrap()
}

/// One recorded read of a still: the request and Occipital's reply. The
/// samples' WebM clip and PDF carry no facts, so the chat never reads a
/// still for them.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Still {
    H264,
    Av1,
    /// The H.264 clip asked for with a message that doesn't send it.
    #[cfg(test)]
    OtherMessage,
}

impl Still {
    pub(crate) fn reply(self) -> Result<Vec<u8>, CallError> {
        match self {
            Self::H264 => Ok(recording!("02-thumb-h264.json").to_vec()),
            Self::Av1 => Ok(recording!("03-thumb-no-decoder.json").to_vec()),
            #[cfg(test)]
            Self::OtherMessage => Err(CallError::Module(
                serde_json::from_slice(recording!("06-thumb-other-message-refused.json")).unwrap(),
            )),
        }
    }

    pub(crate) fn request(self) -> serde_json::Value {
        serde_json::from_slice(match self {
            Self::H264 => &recording!("02-thumb-h264.request.json")[..],
            Self::Av1 => &recording!("03-thumb-no-decoder.request.json")[..],
            #[cfg(test)]
            Self::OtherMessage => &recording!("06-thumb-other-message-refused.request.json")[..],
        })
        .unwrap()
    }

    /// The artifact whose still the read asks for.
    pub(crate) fn artifact(self) -> String {
        self.request()["params"]["artifact"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

/// Shows `page` as the chat of the Alfonso first in the sample's rail, read
/// from the recorded chat, and returns that Alfonso's id.
pub(crate) fn show(s: &mut App, page: transcript::Page) -> Option<String> {
    let agent = super::show(s)?;
    let key = key();
    s.data.residences.rows.insert(
        agent.clone(),
        serde_json::from_value(serde_json::json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": key.0, "session": key.1, "state": "active"},
        }))
        .unwrap(),
    );
    s.data
        .runners
        .answered(key.clone(), Ok(Some("broca".into())), None, Instant::now());
    s.data.transcripts.acquire(&key, false);
    s.data
        .transcripts
        .apply_update(&key, 0, transcript::Update::Page(page));
    s.data.transcripts.apply_update(
        &key,
        0,
        transcript::Update::Readable(transcript::Readable::Ready),
    );
    s.chat_pick(crate::state::SCENE, &agent, Level::Conversation);
    s.project_recorded_chat();
    Some(agent)
}

/// The say video pictures, listed with the app's other named scenes.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("chat-say-video", landed),
    ("chat-say-video-waiting", waiting),
    ("chat-say-video-long-names", long_names),
];

/// Both stills read: the H.264 clip's fills its tile, and the AV1 clip's
/// tile has none.
pub(crate) fn landed(s: &mut App) {
    if show(s, page()).is_some() {
        stills(s);
    }
}

/// Before the stills are read: each clip's tile at its final size, empty.
pub(crate) fn waiting(s: &mut App) {
    show(s, page());
}

/// Every file named with long words, so a name that gives way is seen to.
pub(crate) fn long_names(s: &mut App) {
    let long = "ObservatoryCalibrationAndMeasurementReferencesForTheFarNorthernRidge";
    let mut page = page();
    for said in page
        .messages
        .iter_mut()
        .flat_map(|message| &mut message.parts)
        .filter_map(|part| match part {
            transcript::Part::Message(said) => Some(said),
            _ => None,
        })
    {
        for item in &mut said.media {
            item.name = item.name.as_ref().map(|name| format!("{long}{name}"));
        }
    }
    if show(s, page).is_some() {
        stills(s);
    }
}

/// Holds the two clips' stills as their reads answer them.
fn stills(s: &mut App) {
    for still in [Still::H264, Still::Av1] {
        let artifact = still.artifact();
        let thumbnail = still
            .reply()
            .map_err(media::failed)
            .and_then(|bytes| media::decode_thumb(&bytes).map_err(media::Failed::Retry));
        if let Some(frame) = thumbnail.as_ref().ok().and_then(media::Thumbnail::frame) {
            crate::chat::files::scene_stored_picture(s, &artifact, frame.bytes.clone());
        }
        s.data
            .chat_thumbs
            .landed(&artifact, thumbnail, Instant::now());
    }
}
