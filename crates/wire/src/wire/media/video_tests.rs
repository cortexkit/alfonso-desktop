use super::*;

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/phone-reader-media-video-v3/",
            $name
        ))
    };
}

#[test]
fn video_samples_decode_the_chat_page_and_original() {
    let page = super::super::transcript::page(recording!("01-newest-page.json")).unwrap();
    assert_eq!(page.messages.len(), 6);
    for (message, name) in page.messages.iter().zip([
        "IMG_0043.MOV",
        "clip.mp4",
        "turned.mp4",
        "clip-av1.mp4",
        "clip.webm",
        "IMG_0042.MOV",
    ]) {
        assert!(
            message.parts.iter().any(|part| matches!(
                part,
                super::super::transcript::Part::File {
                    name: Some(file), width: None, height: None, sha256: Some(_), ..
                } if file == name
            )),
            "{name} had no file part without picture dimensions"
        );
    }
    let piece = decode_piece(recording!("08-full.json")).unwrap();
    assert_eq!(
        (piece.mime.as_str(), piece.size, piece.offset),
        ("video/mp4", 1852, 0)
    );
    assert_eq!(piece.bytes.as_slice(), recording!("clip.mp4"));
}

/// Each file part of the recorded page with its digest and the video facts
/// the page gives it.
fn page_videos() -> Vec<(String, String, Option<VideoFacts>)> {
    let page = super::super::transcript::page(recording!("01-newest-page.json")).unwrap();
    page.messages
        .iter()
        .flat_map(|message| &message.parts)
        .filter_map(|part| match part {
            super::super::transcript::Part::File {
                name: Some(name),
                sha256: Some(digest),
                video,
                ..
            } => Some((name.clone(), digest.clone(), video.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_page_gives_each_videos_facts_on_its_file_part_and_files_entry() {
    let hevc = |width, height| VideoFacts {
        duration_ms: Some(1000),
        width,
        height,
        codec: "hevc".into(),
    };
    let codec = |codec: &str, width, height| VideoFacts {
        codec: codec.into(),
        ..hevc(width, height)
    };
    let expected = [
        ("IMG_0043.MOV", Some(hevc(32, 64))),
        ("clip.mp4", Some(codec("h264", 64, 64))),
        ("turned.mp4", Some(codec("h264", 32, 64))),
        ("clip-av1.mp4", Some(codec("av1", 64, 64))),
        // Occipital doesn't read WebM, so its page gives no facts.
        ("clip.webm", None),
        ("IMG_0042.MOV", Some(codec("other", 32, 32))),
    ];
    let parts = page_videos();
    assert_eq!(
        parts
            .iter()
            .map(|(name, _, video)| (name.as_str(), video.clone()))
            .collect::<Vec<_>>(),
        expected
    );

    // The message's `files` list repeats each file part; its facts read the
    // same with the same decoder.
    let raw: Value = serde_json::from_slice(recording!("01-newest-page.json")).unwrap();
    let entries: Vec<_> = raw["result"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|message| message["files"].as_array().unwrap())
        .map(|entry| {
            let video = entry
                .get("video")
                .map(|video| serde_json::from_value::<VideoFacts>(video.clone()).unwrap());
            (entry["sha256"].as_str().unwrap().to_string(), video)
        })
        .collect();
    assert_eq!(
        entries,
        parts
            .into_iter()
            .map(|(_, digest, video)| (digest, video))
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_video_member_that_cant_be_read_leaves_the_file_without_facts() {
    let file = |video: &str| {
        let part = format!(
            r#"{{"type":"file","filename":"clip.mp4","mime":"video/mp4","sha256":"ab"{video}}}"#
        );
        serde_json::from_str::<super::super::transcript::Part>(&part).unwrap()
    };
    for video in [
        "",
        r#","video":null"#,
        r#","video":{"width":32,"codec":"h264"}"#,
    ] {
        assert!(
            matches!(
                file(video),
                super::super::transcript::Part::File {
                    name: Some(_),
                    sha256: Some(_),
                    video: None,
                    ..
                }
            ),
            "{video}"
        );
    }
}

#[test]
fn video_samples_decode_frame_facts_and_refusal() {
    for (body, codec, width, height, has_frame) in [
        (
            &recording!("02-thumb-iphone-portrait.json")[..],
            "hevc",
            32,
            64,
            true,
        ),
        (&recording!("03-thumb-h264.json")[..], "h264", 64, 64, true),
        (
            &recording!("04-thumb-turned.json")[..],
            "h264",
            32,
            64,
            true,
        ),
        (
            &recording!("05-thumb-no-decoder.json")[..],
            "av1",
            64,
            64,
            false,
        ),
        (
            &recording!("07-thumb-other-codec.json")[..],
            "other",
            32,
            32,
            false,
        ),
    ] {
        let Thumbnail::Video { facts, frame } = decode_thumb(body).unwrap() else {
            panic!("expected a video thumbnail for {codec}");
        };
        assert_eq!(
            facts,
            VideoFacts {
                duration_ms: Some(1000),
                width,
                height,
                codec: codec.into()
            }
        );
        assert_eq!(frame.is_some(), has_frame);
        if let Some(frame) = frame {
            assert_eq!(
                (frame.mime.as_str(), frame.width, frame.height),
                ("image/jpeg", width, height)
            );
            assert!(frame.bytes.starts_with(&[0xff, 0xd8]));
        }
    }

    let body = recording!("06-thumb-webm-refused.json");
    assert!(decode_thumb(body).is_err());
    let refusal = serde_json::from_slice(body).unwrap();
    assert_eq!(
        failed(CallError::Module(refusal)),
        Failed::Refused(Refused::NotImage)
    );
}

#[test]
fn video_thumbnail_can_omit_duration_but_needs_complete_facts_and_frame() {
    let Thumbnail::Video { facts, frame: None } =
        decode_thumb(br#"{"result":{"video":{"width":1920,"height":1080,"codec":"h264"}}}"#)
            .unwrap()
    else {
        panic!("expected a video thumbnail without a frame");
    };
    assert_eq!(facts.duration_ms, None);
    assert!(decode_thumb(br#"{"result":{"video":{"height":1080,"codec":"h264"}}}"#).is_err());
    assert!(decode_thumb(br#"{"result":{"mime":"image/jpeg","width":32,"height":64}}"#).is_err());
}
