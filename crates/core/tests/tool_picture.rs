//! Chat Views' two calls have the same provider page. Only the exact reply
//! to the first names a file. The second must never inherit its thumbnail.

use std::path::Path;

use alfonso_core::{
    panes::call_dialog::CallId,
    panes::call_view::{
        Part,
        page::{self, Page, PagePart},
    },
    wire::{
        Op, media,
        tool_display::{Call, Display, PinView, Read, ToolDisplay},
        transcript::{self, Part as MessagePart},
    },
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const DIGEST: &str = "f4b14dc3efbbd0c41251d797f465de371efbb9476778e6fb13e1838b6f80af67";

fn sample(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/phone-reader-tool-picture-v1")
        .join(format!("{name}.json"));
    std::fs::read(path).unwrap()
}

fn request(name: &str, op: Op, mut params: Value) {
    let recorded: Value = serde_json::from_slice(&sample(&format!("{name}.request"))).unwrap();
    // On Model Runner the desktop can omit the harness; this recording names it.
    if params.get("session").is_some() && params.get("harness").is_none() {
        params["harness"] = json!("broca");
    }
    assert_eq!(
        recorded,
        json!({"method": op.name(), "params": params}),
        "{name}"
    );
}

#[test]
fn only_the_call_that_returned_the_picture_draws_it() {
    let chat = ("broca".to_owned(), "alfonso:head".to_owned());
    let history = transcript::page_messages(&sample("01-page"));
    let calls: Vec<_> = history
        .iter()
        .flat_map(|m| m.parts.iter().filter_map(Call::of))
        .collect();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].pin, calls[1].pin);
    let mut display = ToolDisplay::default();
    let load = |display: &mut ToolDisplay, name, read: Read| {
        let (op, params) = read.request().unwrap();
        request(name, op, params);
        assert!(display.landed(&read, Ok(sample(name))).is_empty(), "{name}");
    };
    load(
        &mut display,
        "02-views",
        Read::Views(vec![calls[0].pin.clone()], Default::default()),
    );
    let Some(PinView::View(view)) = display.pin(&calls[0].pin).cloned() else {
        panic!("missing picture view")
    };
    load(
        &mut display,
        "03-template-row",
        Read::Template(view.row.unwrap()),
    );
    load(
        &mut display,
        "04-template-page",
        Read::Template(view.page.unwrap()),
    );
    assert!(
        display
            .land_records(&chat, &sample("05-records"))
            .is_empty()
    );
    for (name, ordinal, message_id, key) in [
        ("06-exact-read-picture", 2, "m2", "call-shot"),
        ("07-exact-read-no-picture", 4, "m4", "call-none"),
    ] {
        let call = calls.iter().find(|call| call.key == key).unwrap();
        assert!(matches!(
            display.row(&chat, call, 5000, "UTC"),
            Display::Rich { .. }
        ));
        request(
            name,
            Op::OccipitalTranscriptPage,
            transcript::exact_params(&chat, ordinal),
        );
        let exact =
            transcript::exact_message(&sample(name), message_id, sentences::Language::English)
                .unwrap();
        let [
            MessagePart::Tool {
                call_key, media, ..
            },
        ] = exact.message.parts.as_slice()
        else {
            panic!("{name}: expected one tool")
        };
        assert_eq!(call_key.as_deref(), Some(key));
        let Display::Rich { tree, .. } = display.page(&chat, call, Some(&exact), 5000, "UTC")
        else {
            panic!("{name}: page not evaluated")
        };
        let drawn = page::project(
            &tree,
            &Page {
                title: None,
                media,
                shell: &|_| None,
            },
        )
        .unwrap();
        assert_eq!(drawn.blocks.len(), 1);
        let parts = drawn.blocks[0].parts.as_slice();
        if key == "call-none" {
            assert!(
                matches!(parts, [PagePart::Native(Part::Hint {text, ..})] if text == page::PICTURE_UNAVAILABLE)
            );
            assert!(drawn.pictures().reads.is_empty());
        } else {
            assert_eq!(drawn.pictures().reads, [DIGEST]);
            assert!(
                matches!(parts, [PagePart::Native(Part::Picture(p))] if p.sha256.as_deref() == Some(DIGEST) && p.width == Some(48) && p.height == Some(24))
            );

            // When the template can no longer identify its source, its own
            // place never shows the picture. The call did return it, so it
            // shows as the call's, beside what the template says.
            let mut ambiguous = exact.clone();
            ambiguous.message.parts.push(exact.message.parts[0].clone());
            let selected = CallId {
                message: message_id.into(),
                part: 0,
            };
            let mut messages = history.iter();
            let message = messages.find(|it| it.message_id == selected.message);
            let original = &message.unwrap().parts[selected.part];
            assert!(selected.in_whole(original, &ambiguous.message).is_none());
            let mut partial = exact.clone();
            partial.unavailable = Some("not_recorded".into());
            for other in [None, Some(&ambiguous), Some(&partial)] {
                let Display::Rich { tree, .. } = display.page(&chat, call, other, 5000, "UTC")
                else {
                    panic!("the page should have a missing-picture line")
                };
                for returned in [&media[..0], media.as_slice()] {
                    let drawn = page::project(
                        &tree,
                        &Page {
                            title: None,
                            media: returned,
                            shell: &|_| None,
                        },
                    )
                    .unwrap();
                    let pictures = drawn.pictures();
                    assert!(pictures.drawn.is_empty());
                    assert_eq!(pictures.attached.len(), returned.len());
                    assert_eq!(pictures.reads.len(), returned.len());
                    assert!(
                        matches!(drawn.blocks[0].parts.as_slice(), [PagePart::Native(Part::Hint {text, ..})] if text == page::PICTURE_UNAVAILABLE)
                    );
                }
            }
        }
    }
}

#[test]
fn the_returned_png_and_its_thumbnail_are_requested_by_the_same_id() {
    let chat = ("broca".to_owned(), "alfonso:head".to_owned());
    for (name, size) in [("08-media-thumb", "thumb"), ("09-media-full", "full")] {
        request(
            name,
            Op::OccipitalMedia,
            media::params(&chat, DIGEST, size, None),
        );
    }
    let thumb = media::decode_thumb(&sample("08-media-thumb")).unwrap();
    let frame = thumb.frame().unwrap();
    assert_eq!(
        (frame.width, frame.height, frame.mime.as_str()),
        (48, 24, "image/jpeg")
    );
    let original = media::decode_piece(&sample("09-media-full")).unwrap();
    assert_eq!(
        (original.size, original.offset, original.mime.as_str()),
        (284, 0, "image/png")
    );
    assert_eq!(format!("{:x}", Sha256::digest(&original.bytes)), DIGEST);
}
