use alfonso_core::{
    history::Document,
    panes::call_dialog::Tab,
    wire::{Op, transcript::Message},
};
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{
    Dialog, ExactMessage, FIRST, Key, hit, land_whole, letter, opened, press, reached, rect_of,
    selected, settle, top_of, window_with_message,
};
use crate::{panes::device_approvals::calls, screen_tests::press_return, state::App};

const DIGEST: &str = "5e9f2a63a82f40d8b37be1d12688d8a1a4b7a39b94fbb67f31f3a4642ca70e18";
const PICTURE: &str = "call-view-0-image";

/// Encodes a made-up PNG for a recorded thumbnail reply without adding a
/// base64 dependency to the application itself.
fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let value = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for place in 0..4 {
            let digit = (value >> (18 - 6 * place)) & 63;
            encoded.push(if place > chunk.len() {
                '='
            } else {
                DIGITS[digit as usize] as char
            });
        }
    }
    encoded
}

fn picture_message(tool: &str, digest: Option<&str>, content: Option<&str>) -> Message {
    picture_message_sized(tool, digest, content, 640, 160)
}

fn picture_message_sized(
    tool: &str,
    digest: Option<&str>,
    content: Option<&str>,
    width: u32,
    height: u32,
) -> Message {
    let input = if tool == "read" {
        json!({"path":"captures/station.png"})
    } else {
        json!({"action":"screenshot"})
    };
    serde_json::from_value(json!({
        "messageId":"dialog-step", "ordinal":7, "role":"assistant", "parts":[{
            "type":"tool", "tool":tool, "status":"completed", "input":input,
            "content":content,
            "media":[{
                "type":"file", "mime":"image/png", "byteCount":4800,
                "sha256":digest, "width":width, "height":height
            }]
        }]
    }))
    .unwrap()
}

fn picture_window(message: Message) -> Runtime<App> {
    let mut rt = window_with_message((1180., 800.), message);
    rt.update(|s, _| s.computer_calls = Some(Default::default()));
    settle(&mut rt, 3);
    assert!(
        media_reads(&rt).is_empty(),
        "the chat row read a tool call's picture"
    );
    rt
}

fn media_reads(rt: &Runtime<App>) -> Vec<Value> {
    calls::requests(rt)
        .into_iter()
        .filter(|(op, _)| *op == Op::OccipitalMedia)
        .map(|(_, body)| body)
        .collect()
}

fn open(rt: &mut Runtime<App>) {
    hit(rt, FIRST);
    assert_eq!(selected(rt), Tab::View);
}

/// A chat's list never has the files of a call. They come with the read of the
/// whole message, which the open page asks for.
fn land_picture(rt: &mut Runtime<App>) {
    let chat = opened(rt).chat.clone().unwrap();
    let message = rt.state.data.told_messages(&chat)[0].clone();
    let whole = ExactMessage {
        message,
        unavailable: None,
    };
    land_whole(rt, Ok(whole));
}

fn open_and_read(rt: &mut Runtime<App>) {
    open(rt);
    land_picture(rt);
    reached(rt, |rt| media_reads(rt).len() == 1);
    let reads = media_reads(rt);
    assert_eq!(reads[0]["method"], "session.media");
    assert_eq!(reads[0]["params"]["sha256"], DIGEST);
    assert_eq!(reads[0]["params"]["size"], "thumb");
    assert_eq!(reads[0]["params"]["harness"], "opencode2");
    assert_eq!(reads[0]["params"]["session"], "call-dialog-test");
}

fn land_thumb(rt: &mut Runtime<App>, width: u32, height: u32) {
    land_thumb_at(rt, PICTURE, width, height);
}

fn land_thumb_at(rt: &mut Runtime<App>, key: &str, width: u32, height: u32) {
    let png = crate::chat::scenes::map_png(width, height, 0);
    let data = base64(&png);
    calls::land(
        rt,
        Ok(serde_json::to_vec(&json!({"result":{
            "mime":"image/png", "width":width, "height":height, "data":data
        }}))
        .unwrap()),
    );
    reached(rt, |rt| {
        rt.elements().iter().any(|element| {
            element.key.as_deref() == Some(key)
                && element
                    .label
                    .as_deref()
                    .is_some_and(|label| label.ends_with(", Open"))
        })
    });
}

#[test]
fn aft_read_page_draws_its_returned_picture_above_the_output() {
    use super::super::scenes::aft::{PICTURE_OUTPUT, picture_page};

    let message: Message = serde_json::from_value(json!({
        "messageId":"dialog-step", "ordinal":7, "role":"assistant", "parts":[{
            "type":"tool", "tool":"read", "status":"completed",
            "input":{"path":"captures/station.png"}, "content":PICTURE_OUTPUT,
            "media":[{"type":"file", "name":"station.png", "mime":"image/png",
                "sha256":DIGEST, "byteCount":4800, "width":640, "height":160}]
        }]
    }))
    .unwrap();
    let mut rt = picture_window(picture_message("read", None, None));
    open(&mut rt);
    rt.update(|s, _| {
        // The built-in adapter takes precedence over this older page in the
        // desktop picker, so select the recorded page to exercise its painter.
        super::super::active_mut(s, crate::state::FIRST)
            .unwrap()
            .test_page = Some(picture_page("captures/station.png"));
    });
    land_whole(
        &mut rt,
        Ok(ExactMessage {
            message,
            unavailable: None,
        }),
    );

    const IMAGE: &str = "call-attachment-0-image";
    reached(&mut rt, |rt| {
        media_reads(rt).len() == 1 && rect_of(rt, IMAGE).is_some()
    });
    assert_eq!(media_reads(&rt)[0]["params"]["sha256"], DIGEST);
    let before = rect_of(&rt, IMAGE).unwrap();
    land_thumb_at(&mut rt, IMAGE, 640, 160);
    assert_eq!(rect_of(&rt, IMAGE), Some(before));
    assert!(
        before[1] + before[3] <= top_of(&rt, PICTURE_OUTPUT).expect("the recorded page's output")
    );
    assert!(rt.elements().iter().any(|el| {
        el.key.as_deref() == Some(IMAGE) && el.label.as_deref() == Some("station.png, Open")
    }));
}

#[test]
fn opening_reads_one_thumbnail_and_reopening_does_not_duplicate_it() {
    let mut rt = picture_window(picture_message(
        "read",
        Some(DIGEST),
        Some("An image of 640x160."),
    ));
    open_and_read(&mut rt);
    settle(&mut rt, 4);
    assert_eq!(media_reads(&rt).len(), 1);

    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    open(&mut rt);
    settle(&mut rt, 4);
    assert_eq!(
        media_reads(&rt).len(),
        1,
        "the thumbnail already being read was requested again"
    );
    land_thumb(&mut rt, 640, 160);
    press(&mut rt, Key::Escape);
    open(&mut rt);
    settle(&mut rt, 4);
    assert_eq!(
        media_reads(&rt).len(),
        1,
        "the thumbnail already held was requested again"
    );
}

#[test]
fn the_frame_and_the_rows_below_it_do_not_move_when_the_picture_lands() {
    let mut rt = picture_window(picture_message(
        "read",
        Some(DIGEST),
        Some("The returned station chart."),
    ));
    open_and_read(&mut rt);
    let before = rect_of(&rt, PICTURE).expect("the empty picture frame");
    let following_before = rect_of(&rt, "call-view-1").expect("the result below the picture");
    land_thumb(&mut rt, 640, 160);
    assert_eq!(rect_of(&rt, PICTURE), Some(before));
    assert_eq!(rect_of(&rt, "call-view-1"), Some(following_before));
    assert_eq!(media_reads(&rt).len(), 1);
}

#[test]
fn a_reference_without_a_digest_keeps_the_existing_sentence_and_sends_nothing() {
    let mut rt = picture_window(picture_message("read", None, Some("An image of 640x160.")));
    open(&mut rt);
    assert!(top_of(&rt, "The picture is not held here.").is_some());
    assert!(rect_of(&rt, PICTURE).is_none());
    settle(&mut rt, 4);
    assert!(media_reads(&rt).is_empty());
}

#[test]
fn a_screen_control_picture_is_read_once_and_shown() {
    let mut rt = picture_window(picture_message_sized(
        "computer_use",
        Some(DIGEST),
        None,
        320,
        240,
    ));
    open_and_read(&mut rt);
    let picture = "call-view-1-image";
    land_thumb_at(&mut rt, picture, 320, 240);
    assert!(top_of(&rt, "PNG · 320 × 240").is_some());
    assert!(top_of(&rt, "The picture is not held here.").is_none());
    assert!(rt.elements().iter().any(|element| {
        element.key.as_deref() == Some(picture) && element.label.as_deref() == Some("Picture, Open")
    }));
    settle(&mut rt, 4);
    assert_eq!(media_reads(&rt).len(), 1);
}

#[test]
fn an_exact_picture_is_not_read_until_view_is_showing() {
    let mut rt = picture_window(picture_message("read", None, None));
    hit(&mut rt, FIRST);
    letter(&mut rt, "2");
    assert_eq!(selected(&rt), Tab::Raw);
    land_whole(
        &mut rt,
        Ok(ExactMessage {
            message: picture_message("read", Some(DIGEST), Some("An image of 640x160.")),
            unavailable: None,
        }),
    );
    settle(&mut rt, 4);
    assert!(
        media_reads(&rt).is_empty(),
        "a picture under the Raw tab caused a read"
    );
    letter(&mut rt, "1");
    reached(&mut rt, |rt| media_reads(rt).len() == 1);
}

#[test]
fn a_refusal_shows_the_reader_words_and_is_not_read_again() {
    let mut rt = picture_window(picture_message(
        "read",
        Some(DIGEST),
        Some("An image of 640x160."),
    ));
    open_and_read(&mut rt);
    let refusal =
        serde_json::from_value(json!({"code":"unknown_media","message":"no such media"})).unwrap();
    calls::land(&mut rt, Err(CallError::Module(refusal)));
    reached(&mut rt, |rt| {
        top_of(rt, "This chat no longer holds this image.").is_some()
    });
    assert!(top_of(&rt, "Try again").is_none());
    assert!(rect_of(&rt, "call-view-0-retry").is_none());
    settle(&mut rt, 5);
    assert_eq!(media_reads(&rt).len(), 1);
}

#[test]
fn a_failure_offers_try_again_and_the_press_reads_once() {
    let mut rt = picture_window(picture_message(
        "read",
        Some(DIGEST),
        Some("An image of 640x160."),
    ));
    open_and_read(&mut rt);
    calls::land(
        &mut rt,
        Err(CallError::OutcomeUnknown("recorded lost thumbnail".into())),
    );
    reached(&mut rt, |rt| {
        top_of(rt, "Chat Views didn’t answer in time.").is_some()
    });
    assert!(rect_of(&rt, "call-view-0-retry").is_some());
    hit(&mut rt, "call-view-0-retry");
    reached(&mut rt, |rt| media_reads(rt).len() == 2);
    settle(&mut rt, 4);
    assert_eq!(media_reads(&rt).len(), 2);
}

#[test]
fn closing_before_the_answer_opens_nothing() {
    let mut rt = picture_window(picture_message(
        "read",
        Some(DIGEST),
        Some("An image of 640x160."),
    ));
    open_and_read(&mut rt);
    press(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    let png = crate::chat::scenes::map_png(640, 160, 0);
    let data = base64(&png);
    calls::land(
        &mut rt,
        Ok(serde_json::to_vec(&json!({"result":{
            "mime":"image/png", "width":640, "height":160, "data":data
        }}))
        .unwrap()),
    );
    settle(&mut rt, 3);
    assert!(rt.state.windows.first().dialog.is_none());
    assert!(rt.state.windows.first().covered_dialogs.is_empty());
    assert_eq!(media_reads(&rt).len(), 1);
}

fn assert_picture_reader(rt: &Runtime<App>) {
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Document(reader))
            if reader.original == Document::ChatFile {
                chat: ("opencode2".into(), "call-dialog-test".into()),
                sha256: DIGEST.into(),
                name: "station.png".into(),
                mime: None,
            }
    ));
}

fn assert_call_place(rt: &mut Runtime<App>, top: f32, picture_y: f32) {
    reached(rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Call(_)))
            && (opened(rt).view_scroll.get() - top).abs() < 0.5
            && rt.elements().iter().any(|element| {
                element.key.as_deref() == Some(PICTURE)
                    && (element.scrolled[1] - picture_y).abs() < 0.5
            })
    });
    assert_eq!(selected(rt), Tab::View);
    assert!(opened(rt).expanded.contains(&2));
    assert!(rect_of(rt, "call-view-2-show").is_none());
}

#[test]
fn pressing_or_returning_a_picture_opens_the_reader_and_restores_the_call() {
    let output = (1..=1_000)
        .map(|line| format!("station reading {line}\n"))
        .collect::<String>();
    let mut rt = picture_window(picture_message("read", Some(DIGEST), Some(&output)));
    open_and_read(&mut rt);
    land_thumb(&mut rt, 640, 160);
    reached(&mut rt, |rt| rect_of(rt, "call-view-2-show").is_some());
    rt.update(|_, tx| tx.focus("call-view-2-show", false));
    press_return(&mut rt, false);
    assert!(opened(&rt).expanded.contains(&2));

    let scroller = format!("call-scroll-{:?}-View", opened(&rt).call);
    rt.update(|_, tx| tx.scroll_to_instant(scroller, 0., 12.));
    reached(&mut rt, |rt| opened(rt).view_scroll.get() >= 11.);
    let top = opened(&rt).view_scroll.get();
    let picture_y = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(PICTURE))
        .unwrap()
        .scrolled[1];

    hit(&mut rt, PICTURE);
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Document(_)))
    });
    assert_picture_reader(&rt);
    press(&mut rt, Key::Escape);
    assert_call_place(&mut rt, top, picture_y);

    rt.update(|_, tx| tx.focus(PICTURE, false));
    press_return(&mut rt, false);
    reached(&mut rt, |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Document(_)))
    });
    assert_picture_reader(&rt);
    press(&mut rt, Key::Escape);
    assert_call_place(&mut rt, top, picture_y);
    assert_eq!(media_reads(&rt).len(), 1);
}
