//! A video an Alfonso sends with `say` is the same tile as a video the person
//! sends, read from Occipital's say video samples.

use std::time::{Duration, Instant};

use alfonso_core::{
    history::Document,
    wire::{Op, media, transcript},
};

use super::*;
use crate::{
    chat::scenes::say_video::{self, Still},
    dialog::Dialog,
    panes::device_approvals::calls,
};

/// Each item's place in the chat: the message that sends it, then its place
/// among that message's items.
const H264: &str = "say-media-m2:0:media-0";
const AV1: &str = "say-media-m2:0:media-1";
const WEBM: &str = "say-media-m4:0:media-0";
const PDF: &str = "say-media-m4:0:media-1";
const PLAY: &str = "message-video-play";
const LENGTH: &str = "message-video-length";
const SIZE: (u32, u32) = (1000, 800);
/// A 64 by 64 clip's tile, at the most a video's tile is on a side.
const TILE: (f32, f32) = (120., 120.);
/// The height of a file the Alfonso sends.
const FILE: f32 = 32.;

fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let start = Instant::now();
    while !ready(rt) && start.elapsed() < Duration::from_secs(4) {
        rt.frame(0.);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ready(rt), "{what} did not reach the window");
}

fn reads(rt: &Runtime<App>) -> Vec<serde_json::Value> {
    calls::requests(rt)
        .into_iter()
        .filter_map(|(op, body)| (op == Op::OccipitalMedia).then_some(body))
        .collect()
}

/// Shows `page` as the recorded chat and waits until `tile` is drawn and
/// `asked` reads of stills went out.
fn showing(page: transcript::Page, tile: &str, asked: usize) -> Runtime<App> {
    let mut rt = window_of((SIZE.0 as f32, SIZE.1 as f32));
    rt.update(|s, _| {
        s.computer_calls = Some(Default::default());
        say_video::show(s, page).expect("the sample shows a chat");
    });
    wait(&mut rt, "the chat with its stills asked for", |rt| {
        rect_of(rt, tile).is_some() && reads(rt).len() >= asked
    });
    rt
}

/// Where the play mark centred on `tile` is drawn, if one is.
fn play_on(rt: &Runtime<App>, [x, y, w, h]: [f32; 4]) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .filter(|element| element.key.as_deref() == Some(PLAY) && !element.exiting)
        .map(|element| element.rect)
        .find(|[px, py, pw, ph]| {
            (px + pw / 2. - x - w / 2.).abs() <= 1. && (py + ph / 2. - y - h / 2.).abs() <= 1.
        })
}

/// `key`'s video tile at its final size, with its play mark in its middle
/// and its length in its corner, and the words a reader hears for it.
fn tile(rt: &Runtime<App>, key: &str, name: &str) -> [f32; 4] {
    let tile @ [x, y, w, h] = rect_of(rt, key).unwrap();
    assert_eq!((w, h), TILE, "{name}'s tile");
    assert!(play_on(rt, tile).is_some(), "{name} has no play mark");
    assert!(
        rt.elements().into_iter().any(|element| {
            let [lx, ly, lw, lh] = element.rect;
            element.key.as_deref() == Some(LENGTH)
                && x + w - (lx + lw) <= 8.
                && lx + lw <= x + w
                && y + h - (ly + lh) <= 8.
                && ly + lh <= y + h
        }),
        "{name} has no length in its corner"
    );
    let spoken = format!("Video, 0:01, {name}. Press to play.");
    assert_eq!(labelled(rt, &spoken), Some(tile), "{spoken}");
    tile
}

/// `key` drawn as a file, opened by a press, with no play mark.
fn file(rt: &Runtime<App>, key: &str, name: &str) -> [f32; 4] {
    let chip = rect_of(rt, key).unwrap();
    assert_eq!(chip[3], FILE, "{name} isn't drawn as a file");
    assert!(play_on(rt, chip).is_none(), "{name} has a play mark");
    assert_eq!(labelled(rt, &format!("Open file: {name}")), Some(chip));
    chip
}

fn pixels(rt: &mut Runtime<App>, [x, y, w, h]: [f32; 4]) -> [[u8; 3]; 4] {
    let image = super::gpu::Pictures::sized(SIZE.0, SIZE.1).capture(rt);
    [(0.23, 0.23), (0.77, 0.23), (0.23, 0.77), (0.77, 0.77)].map(|(dx, dy)| {
        let x = (x + w * dx).round() as usize;
        let y = (y + h * dy).round() as usize;
        let start = (y * SIZE.0 as usize + x) * 4;
        image[start..start + 3].try_into().unwrap()
    })
}

// The page gives each clip's facts, so its tile has its final size with the
// message and nothing moves when the still arrives: the still only fills the
// tile in. The WebM clip and the PDF carry none, so they are files, and
// nothing is read for them.
#[test]
fn a_say_video_is_its_final_tile_before_its_still_and_the_still_fills_it() {
    let mut rt = showing(say_video::page(), AV1, 2);
    assert_eq!(reads(&rt), [Still::H264.request(), Still::Av1.request()]);
    let before = tile(&rt, H264, "clip.mp4");
    assert!(matches!(
        rt.state.data.chat_thumbs.get(&Still::H264.artifact()),
        Some(media::Held::Reading)
    ));
    let files = [file(&rt, WEBM, "clip.webm"), file(&rt, PDF, "notes.pdf")];

    calls::land(&mut rt, Still::H264.reply());
    let artifact = Still::H264.artifact();
    wait(&mut rt, "the clip's still", |rt| {
        rt.state.chat_files.stored_picture(&artifact).is_some()
    });
    rt.frame(0.);
    assert_eq!(tile(&rt, H264, "clip.mp4"), before, "the tile moved");
    assert_eq!(
        [file(&rt, WEBM, "clip.webm"), file(&rt, PDF, "notes.pdf")],
        files,
        "what follows the tile moved"
    );
    // Every clip shows a blue picture with a red top-left quarter.
    for (quarter, [r, g, b]) in pixels(&mut rt, before).into_iter().enumerate() {
        assert!(
            if quarter == 0 {
                r > b.saturating_add(100) && r > g.saturating_add(100)
            } else {
                b > r.saturating_add(100) && b > g.saturating_add(100)
            },
            "quarter {quarter} has {r}, {g}, {b}"
        );
    }
    assert_eq!(reads(&rt), [Still::H264.request(), Still::Av1.request()]);

    // The tile opens the video as the file opens: its bytes come from
    // prefrontal.
    click(&mut rt, before);
    let Some(Dialog::Document(opened)) = &*rt.state.windows.first().dialog else {
        panic!("the tile did not open the reader");
    };
    assert_eq!(opened.original, Document::Artifact { id: artifact });
}

// No computer here decodes AV1, so its read gives the facts and no still,
// and the tile stays, empty.
#[test]
fn an_av1_say_video_keeps_its_tile_with_no_still() {
    let mut rt = showing(say_video::page(), AV1, 2);
    let before = tile(&rt, AV1, "clip-av1.mp4");
    calls::land(&mut rt, Still::H264.reply());
    calls::land(&mut rt, Still::Av1.reply());
    let artifact = Still::Av1.artifact();
    wait(&mut rt, "the clip's facts", |rt| {
        matches!(
            rt.state.data.chat_thumbs.get(&artifact),
            Some(media::Held::Ready(_))
        )
    });
    rt.frame(0.);
    assert_eq!(tile(&rt, AV1, "clip-av1.mp4"), before);
    let grounds = pixels(&mut rt, before);
    assert!(
        grounds.windows(2).all(|pair| pair[0] == pair[1]),
        "the tile has a still: {grounds:?}"
    );
    assert_eq!(reads(&rt), [Still::H264.request(), Still::Av1.request()]);
}

// A message whose page says it sends the H.264 clip, which Occipital says
// it doesn't: the read is refused for good, the clip is drawn as a file, and
// the disagreement is logged.
#[test]
fn a_say_video_occipital_says_its_message_does_not_send_is_a_file_and_logged() {
    let mut page = say_video::page();
    let clip = page.messages[1].parts[0].clone();
    page.messages.retain(|message| message.message_id != "m2");
    let (transcript::Part::Message(sent), transcript::Part::Message(claimed)) =
        (&clip, &mut page.messages[2].parts[0])
    else {
        panic!("the samples' say messages moved");
    };
    claimed.media[0] = sent.media[0].clone();
    let mut rt = showing(page, WEBM, 1);
    assert_eq!(reads(&rt), [Still::OtherMessage.request()]);
    tile(&rt, WEBM, "clip.mp4");

    let log = alfonso_core::log::capture(|| calls::land(&mut rt, Still::OtherMessage.reply()));
    assert!(
        log.iter()
            .any(|line| line.contains("message m4 doesn't send file art_00000000000000a1")),
        "{log:?}"
    );
    wait(&mut rt, "the clip as a file", |rt| {
        rect_of(rt, WEBM).is_some_and(|chip| chip[3] == FILE)
    });
    file(&rt, WEBM, "clip.mp4");
    rt.frame(0.);
    assert_eq!(
        reads(&rt),
        [Still::OtherMessage.request()],
        "a refused still is asked for again"
    );
}
