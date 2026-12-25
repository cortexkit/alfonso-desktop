use std::time::Instant;

use alfonso_core::wire::{media, transcript};
use subc_client_rs::CallError;

use crate::{chat::levels::Level, state::App};

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            "../../../fixtures/phone-reader-media-video-v3/",
            $name
        ))
    };
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Clip {
    Frame,
    Turned,
    Facts,
    Refused,
}

impl Clip {
    pub(crate) fn reply(self) -> Result<Vec<u8>, CallError> {
        Ok(match self {
            Self::Frame => recording!("03-thumb-h264.json").to_vec(),
            Self::Turned => recording!("04-thumb-turned.json").to_vec(),
            Self::Facts => recording!("05-thumb-no-decoder.json").to_vec(),
            Self::Refused => {
                return Err(CallError::Module(
                    serde_json::from_slice(recording!("06-thumb-webm-refused.json")).unwrap(),
                ));
            }
        })
    }

    pub(crate) fn request(self) -> serde_json::Value {
        serde_json::from_slice(match self {
            Self::Frame => &recording!("03-thumb-h264.request.json")[..],
            Self::Turned => &recording!("04-thumb-turned.request.json")[..],
            Self::Facts => &recording!("05-thumb-no-decoder.request.json")[..],
            Self::Refused => &recording!("06-thumb-webm-refused.request.json")[..],
        })
        .unwrap()
    }

    /// Shows one message from the recorded page so each tile can be seen in full.
    pub(crate) fn show(self, s: &mut App) -> Option<String> {
        self.show_page(s, true)
    }

    /// As [`Clip::show`], with the video's facts taken off the page, as a
    /// page from before Occipital gave them.
    #[cfg(test)]
    pub(crate) fn show_older(self, s: &mut App) -> Option<String> {
        self.show_page(s, false)
    }

    fn show_page(self, s: &mut App, with_facts: bool) -> Option<String> {
        let agent = super::show(s)?;
        let now = Instant::now();
        let key = ("opencode2".into(), "ses_head".into());
        let mut page = transcript::page(recording!("01-newest-page.json")).unwrap();
        let request = self.request();
        page.messages.retain(|message| {
            message.parts.iter().any(|part| {
                matches!(part,
                    transcript::Part::File { sha256: Some(digest), .. }
                        if request["params"]["sha256"].as_str() == Some(digest.as_str())
                )
            })
        });
        assert_eq!(page.messages.len(), 1);
        if !with_facts {
            for part in &mut page.messages[0].parts {
                if let transcript::Part::File { video, .. } = part {
                    *video = None;
                }
            }
        }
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
            .answered(key.clone(), Ok(Some("broca".into())), None, now);
        s.data.transcripts.acquire(&key, false);
        s.data
            .transcripts
            .apply_update(&key, 0, transcript::Update::Page(page));
        s.data.transcripts.apply_update(
            &key,
            0,
            transcript::Update::Readable(transcript::Readable::Ready),
        );
        s.chat_pick(s.windows.first_id(), &agent, Level::Conversation);
        s.project_recorded_chat();
        Some(agent)
    }
}

/// The video tile pictures, listed with the app's other named scenes.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("chat-video-frame", frame),
    ("chat-video-turned", turned),
    ("chat-video-facts", facts),
    ("chat-video-refused", refused),
    ("chat-video-waiting", waiting),
];

pub(crate) fn frame(s: &mut App) {
    show(s, Clip::Frame);
}

pub(crate) fn turned(s: &mut App) {
    show(s, Clip::Turned);
}

pub(crate) fn facts(s: &mut App) {
    show(s, Clip::Facts);
}

pub(crate) fn refused(s: &mut App) {
    show(s, Clip::Refused);
}

/// A video whose page gives its facts, before its thumbnail read answers:
/// the tile at its final size, with no frame yet.
pub(crate) fn waiting(s: &mut App) {
    Clip::Frame.show(s);
}

fn show(s: &mut App, clip: Clip) {
    if clip.show(s).is_none() {
        return;
    }
    let request = clip.request();
    let digest = request["params"]["sha256"].as_str().unwrap();
    let thumbnail = clip
        .reply()
        .map_err(media::failed)
        .and_then(|bytes| media::decode_thumb(&bytes).map_err(media::Failed::Retry));
    if let Some(frame) = thumbnail.as_ref().ok().and_then(media::Thumbnail::frame) {
        crate::chat::files::scene_stored_picture(s, digest, frame.bytes.clone());
    }
    s.data.chat_thumbs.landed(digest, thumbnail, Instant::now());
}
