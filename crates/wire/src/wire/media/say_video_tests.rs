//! A video an agent sends with `say`, as Occipital's say video samples serve
//! it: the facts on the message's file item, and the still read by the
//! file's artifact and the message that sends it.

use super::*;
use crate::wire::transcript::{self, Part, SayMedia};

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/phone-reader-say-video-v1/",
            $name
        ))
    };
}

/// The recorded chat, a Broca session.
fn key() -> Key {
    ("broca".into(), "alfonso:head".into())
}

/// Each `say` item of a page, with the id of the message that sends it.
fn say_items(page: &[transcript::Message]) -> Vec<(String, SayMedia)> {
    page.iter()
        .flat_map(|message| {
            message.parts.iter().filter_map(move |part| match part {
                Part::Message(said) => Some((message.message_id.clone(), said.media.clone())),
                _ => None,
            })
        })
        .flat_map(|(message, media)| media.into_iter().map(move |item| (message.clone(), item)))
        .collect()
}

fn refusal(body: &[u8]) -> CallError {
    CallError::Module(serde_json::from_slice(body).unwrap())
}

fn facts(codec: &str) -> VideoFacts {
    VideoFacts {
        duration_ms: Some(1000),
        width: 64,
        height: 64,
        codec: codec.into(),
    }
}

#[test]
fn a_say_page_gives_facts_only_on_the_videos_occipital_read() {
    let page = transcript::page_messages(recording!("01-newest-page.json"));
    let items: Vec<_> = say_items(&page)
        .into_iter()
        .map(|(message, item)| {
            (
                message,
                item.name.unwrap(),
                item.artifact.unwrap(),
                item.video,
            )
        })
        .collect();
    let said = |message: &str,
                name: &str,
                artifact: &str,
                video: Option<VideoFacts>|
     -> (String, String, String, Option<VideoFacts>) {
        (message.into(), name.into(), artifact.into(), video)
    };
    assert_eq!(
        items,
        [
            said(
                "m2",
                "clip.mp4",
                "art_00000000000000a1",
                Some(facts("h264"))
            ),
            said(
                "m2",
                "clip-av1.mp4",
                "art_00000000000000a2",
                Some(facts("av1"))
            ),
            said("m4", "clip.webm", "art_00000000000000a3", None),
            said("m4", "notes.pdf", "art_00000000000000a4", None),
        ]
    );
}

#[test]
fn a_say_videos_still_is_asked_for_as_occipitals_samples_ask() {
    for (recorded, artifact, message) in [
        (
            &recording!("02-thumb-h264.request.json")[..],
            "art_00000000000000a1",
            "m2",
        ),
        (
            &recording!("03-thumb-no-decoder.request.json")[..],
            "art_00000000000000a2",
            "m2",
        ),
        (
            &recording!("04-thumb-webm-refused.request.json")[..],
            "art_00000000000000a3",
            "m4",
        ),
        (
            &recording!("05-thumb-pdf-refused.request.json")[..],
            "art_00000000000000a4",
            "m4",
        ),
        (
            &recording!("06-thumb-other-message-refused.request.json")[..],
            "art_00000000000000a1",
            "m4",
        ),
    ] {
        let name = Name::Said {
            artifact: artifact.into(),
            message: message.into(),
        };
        assert_eq!(name.held_as(), artifact);
        let (_, _, body) = request(Op::OccipitalMedia, &name.thumb_params(&key()));
        let sent: Value = serde_json::from_slice(&body).unwrap();
        let recorded: Value = serde_json::from_slice(recorded).unwrap();
        assert_eq!(sent, recorded, "{artifact} sent by {message}");
    }
    // Any other runner's chat names its harness, as the person's reads do.
    let other = Name::Said {
        artifact: "art_00000000000000a1".into(),
        message: "m2".into(),
    }
    .thumb_params(&("opencode2".into(), "ses_head".into()));
    assert_eq!(other["harness"], "opencode2");
    assert_eq!(other["session"], "ses_head");
}

#[test]
fn a_say_videos_still_decodes_and_its_refusals_are_read_by_code() {
    let Thumbnail::Video {
        facts: read,
        frame: Some(frame),
    } = decode_thumb(recording!("02-thumb-h264.json")).unwrap()
    else {
        panic!("an H.264 clip has its facts and a still");
    };
    assert_eq!(read, facts("h264"));
    assert_eq!(
        (frame.mime.as_str(), frame.width, frame.height),
        ("image/jpeg", 64, 64)
    );
    assert!(
        frame.bytes.starts_with(&[0xff, 0xd8]),
        "a JPEG's first bytes"
    );
    assert_eq!(
        decode_thumb(recording!("03-thumb-no-decoder.json")).unwrap(),
        Thumbnail::Video {
            facts: facts("av1"),
            frame: None,
        }
    );
    for (body, refused) in [
        (
            &recording!("04-thumb-webm-refused.json")[..],
            Refused::NotImage,
        ),
        (
            &recording!("05-thumb-pdf-refused.json")[..],
            Refused::NotImage,
        ),
        (
            &recording!("06-thumb-other-message-refused.json")[..],
            Refused::UnknownMedia,
        ),
    ] {
        assert_eq!(
            failed(refusal(body)),
            Failed::Refused(refused.clone()),
            "{refused:?}"
        );
    }
}

// The page says the message sends the file and Occipital says it doesn't,
// so the chat draws the file; the disagreement is written to the log.
#[test]
fn a_file_occipital_says_the_message_does_not_send_is_logged() {
    let said = Name::Said {
        artifact: "art_00000000000000a1".into(),
        message: "m4".into(),
    };
    let mut result = None;
    let lines = crate::log::capture(|| {
        result = Some(thumb_reply(
            &said,
            Err(refusal(recording!("06-thumb-other-message-refused.json"))),
        ));
    });
    assert_eq!(result.unwrap(), Err(Failed::Refused(Refused::UnknownMedia)));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("message m4 doesn't send file art_00000000000000a1"),
        "{}",
        lines[0]
    );
    // A refusal the chat expects says nothing.
    let lines = crate::log::capture(|| {
        let webm = Name::Said {
            artifact: "art_00000000000000a3".into(),
            message: "m4".into(),
        };
        let refused = thumb_reply(
            &webm,
            Err(refusal(recording!("04-thumb-webm-refused.json"))),
        );
        assert_eq!(refused, Err(Failed::Refused(Refused::NotImage)));
    });
    assert!(lines.is_empty(), "{lines:?}");
}

// A `video` this app can't read leaves the file and its message as they are,
// without the facts.
#[test]
fn an_unreadable_video_on_a_say_file_is_logged_and_left_off() {
    let mut body: Value = serde_json::from_slice(recording!("01-newest-page.json")).unwrap();
    body["result"]["messages"][1]["parts"][0]["media"][0]["video"] = json!({"width": "wide"});
    let mut page = None;
    let lines = crate::log::capture(|| {
        page = Some(transcript::page_messages(
            &serde_json::to_vec(&body).unwrap(),
        ));
    });
    let items = say_items(&page.unwrap());
    assert_eq!(items.len(), 4, "every item still shows");
    assert_eq!(items[0].1.name.as_deref(), Some("clip.mp4"));
    assert_eq!(items[0].1.video, None);
    assert_eq!(items[1].1.video, Some(facts("av1")));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("unreadable video facts")),
        "{lines:?}"
    );
}
