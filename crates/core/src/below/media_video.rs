//! Tests of `crate::wire::media` that need a page: its words, rows or controls.

use crate::wire::media::*;
use serde_json::Value;

macro_rules! recording {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/phone-reader-media-video-v3/",
            $name
        ))
    };
}

/// Each file part of the recorded page with its digest and the video facts
/// the page gives it.
fn page_videos() -> Vec<(String, String, Option<VideoFacts>)> {
    let page = crate::wire::transcript::page(recording!("01-newest-page.json")).unwrap();
    page.messages
        .iter()
        .flat_map(|message| &message.parts)
        .filter_map(|part| match part {
            crate::wire::transcript::Part::File {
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
fn a_tile_sized_from_the_page_is_the_size_the_thumbnail_read_gives() {
    use crate::panes::chat_files::video_tile_size;
    let parts = page_videos();
    let mut compared = 0;
    for (thumb, request) in [
        (
            &recording!("02-thumb-iphone-portrait.json")[..],
            &recording!("02-thumb-iphone-portrait.request.json")[..],
        ),
        (
            &recording!("03-thumb-h264.json")[..],
            &recording!("03-thumb-h264.request.json")[..],
        ),
        (
            &recording!("04-thumb-turned.json")[..],
            &recording!("04-thumb-turned.request.json")[..],
        ),
        (
            &recording!("05-thumb-no-decoder.json")[..],
            &recording!("05-thumb-no-decoder.request.json")[..],
        ),
        (
            &recording!("07-thumb-other-codec.json")[..],
            &recording!("07-thumb-other-codec.request.json")[..],
        ),
    ] {
        let request: Value = serde_json::from_slice(request).unwrap();
        let digest = request["params"]["sha256"].as_str().unwrap();
        let Thumbnail::Video { facts: read, .. } = decode_thumb(thumb).unwrap() else {
            panic!("expected a video thumbnail for {digest}");
        };
        let page = parts
            .iter()
            .find_map(|(_, sha256, video)| (sha256 == digest).then_some(video.as_ref()))
            .flatten()
            .unwrap_or_else(|| panic!("the page gives no facts for {digest}"));
        assert_eq!(page, &read, "{digest}");
        for column in [300., 60.] {
            assert_eq!(
                video_tile_size(page, column),
                video_tile_size(&read, column),
                "{digest} in a column {column} wide"
            );
        }
        compared += 1;
    }
    assert_eq!(compared, 5);
}
