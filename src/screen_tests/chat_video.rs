use std::time::{Duration, Instant};

use alfonso_core::{
    history::Document,
    wire::{Op, media},
};

use super::*;
use crate::{chat::scenes::video::Clip, dialog::Dialog, panes::device_approvals::calls};

const TILE: &str = "message-file-0";
const PLAY: &str = "message-video-play";
const LENGTH: &str = "message-video-length";
const SIZE: (u32, u32) = (1000, 800);

fn wait(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    let start = Instant::now();
    while !ready(rt) && start.elapsed() < Duration::from_secs(4) {
        rt.frame(0.);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        ready(rt),
        "the expected video state did not reach the window"
    );
}

fn reads(rt: &Runtime<App>) -> Vec<serde_json::Value> {
    calls::requests(rt)
        .into_iter()
        .filter_map(|(op, body)| (op == Op::OccipitalMedia).then_some(body))
        .collect()
}

fn digest(clip: Clip) -> String {
    clip.request()["params"]["sha256"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Shows `clip`'s message and waits until its thumbnail read is asked for.
/// An `older` page doesn't give the video's facts, as a page from before
/// Occipital gave them.
fn pending(clip: Clip, older: bool) -> (Runtime<App>, String) {
    let mut rt = window_of((SIZE.0 as f32, SIZE.1 as f32));
    let mut agent = None;
    rt.update(|s, _| {
        s.computer_calls = Some(Default::default());
        agent = if older {
            clip.show_older(s)
        } else {
            clip.show(s)
        };
    });
    wait(&mut rt, |rt| {
        rect_of(rt, TILE).is_some() && !reads(rt).is_empty()
    });
    assert_eq!(reads(&rt), [clip.request()]);
    (rt, agent.unwrap())
}

fn chip_while_reading(rt: &Runtime<App>) {
    assert_eq!(
        rect_of(rt, TILE).unwrap()[3],
        28.,
        "while reading, keep the chip"
    );
    assert!(rect_of(rt, PLAY).is_none());
}

/// Waits until the thumbnail read's frame is decoded, and draws it.
fn frame_landed(rt: &mut Runtime<App>, clip: Clip) {
    let digest = digest(clip);
    wait(rt, |rt| {
        rt.state.chat_files.stored_picture(&digest).is_some()
    });
    rt.frame(0.);
}

fn played(rt: &Runtime<App>, clip: Clip, filename: &str) {
    let request = clip.request();
    let Some(Dialog::Document(opened)) = &*rt.state.windows.first().dialog else {
        panic!("the tile did not open the reader");
    };
    assert_eq!(
        opened.original,
        Document::ChatFile {
            chat: ("opencode2".into(), "ses_head".into()),
            sha256: request["params"]["sha256"].as_str().unwrap().into(),
            name: filename.into(),
            mime: Some("video/mp4".into()),
        }
    );
}

fn label(rt: &Runtime<App>, name: &str, with_duration: bool) {
    let spoken = if with_duration {
        format!("Video, 0:01, {name}. Press to play.")
    } else {
        format!("Video, {name}. Press to play.")
    };
    assert!(rt.elements().iter().any(|e| e.key.as_deref() == Some(TILE)
        && e.role == "button"
        && e.label.as_deref() == Some(spoken.as_str())));
}

fn place_marks(rt: &Runtime<App>, (width, height): (f32, f32)) -> [f32; 4] {
    let tile @ [x, y, w, h] = rect_of(rt, TILE).unwrap();
    assert_eq!((w, h), (width, height));
    let [px, py, pw, ph] = rect_of(rt, PLAY).unwrap();
    assert!((px + pw / 2. - x - w / 2.).abs() <= 1.);
    assert!((py + ph / 2. - y - h / 2.).abs() <= 1.);
    let [lx, ly, lw, lh] = rect_of(rt, LENGTH).unwrap();
    assert!(x + w - (lx + lw) <= 8. && lx + lw <= x + w);
    assert!(y + h - (ly + lh) <= 8. && ly + lh <= y + h);
    tile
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

fn check_frame(clip: Clip, width: f32, red_quarter: usize) -> (Runtime<App>, String) {
    let (mut rt, agent) = pending(clip, false);
    calls::land(&mut rt, clip.reply());
    frame_landed(&mut rt, clip);
    let tile = place_marks(&rt, (width, 120.));
    for (quarter, [r, g, b]) in pixels(&mut rt, tile).into_iter().enumerate() {
        assert!(
            if quarter == red_quarter {
                r > b.saturating_add(100) && r > g.saturating_add(100)
            } else {
                b > r.saturating_add(100) && b > g.saturating_add(100)
            },
            "{clip:?} quarter {quarter} has {r}, {g}, {b}"
        );
    }
    assert_eq!(reads(&rt), [clip.request()]);
    (rt, agent)
}

#[test]
fn video_tiles_show_the_frame_and_open_the_video_by_pointer_or_ring() {
    let clip = Clip::Frame;
    let (mut rt, agent) = check_frame(clip, 120., 0);
    label(&rt, "clip.mp4", true);
    let tile = rect_of(&rt, TILE).unwrap();
    click(&mut rt, tile);
    played(&rt, clip, "clip.mp4");

    press_key(&mut rt, Key::Escape);
    rt.update(|_, tx| tx.focus(pane_key(2), false));
    for _ in 0..3 {
        if rt
            .state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .and_then(|chat| chat.ringed())
            .is_some_and(|id| id.ends_with(TILE))
        {
            break;
        }
        press_key(&mut rt, Key::Up);
    }
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .and_then(|chat| chat.ringed()),
        Some("user-msg_clip2:person/message-files/message-file-0")
    );
    press_key(&mut rt, Key::Enter);
    played(&rt, clip, "clip.mp4");
}

#[test]
fn video_tiles_use_the_turned_aspect_and_already_upright_frame() {
    let (rt, _) = check_frame(Clip::Turned, 60., 2);
    label(&rt, "turned.mp4", true);
}

// A page that gives a video's facts draws its tile at its final size with
// the message, so the chat doesn't move when the thumbnail read answers: the
// frame only fills the tile in.
#[test]
fn a_video_whose_page_gives_its_facts_is_a_tile_of_its_final_height_before_its_thumbnail() {
    let clip = Clip::Frame;
    let row = "user-msg_clip2:person";
    let (mut rt, _) = pending(clip, false);
    assert!(matches!(
        rt.state.data.chat_thumbs.get(&digest(clip)),
        Some(media::Held::Reading)
    ));
    let tile = place_marks(&rt, (120., 120.));
    label(&rt, "clip.mp4", true);
    let height = rect_of(&rt, row).unwrap()[3];
    calls::land(&mut rt, clip.reply());
    frame_landed(&mut rt, clip);
    assert_eq!(place_marks(&rt, (120., 120.)), tile);
    assert_eq!(
        rect_of(&rt, row).unwrap()[3],
        height,
        "the row's height changed when the thumbnail read answered"
    );
}

#[test]
fn video_tiles_show_facts_with_no_frame_and_hide_unknown_duration() {
    let clip = Clip::Facts;
    let (mut rt, _) = pending(clip, false);
    calls::land(&mut rt, clip.reply());
    wait(&mut rt, |rt| {
        matches!(
            rt.state.data.chat_thumbs.get(&digest(clip)),
            Some(media::Held::Ready(_))
        )
    });
    rt.frame(0.);
    label(&rt, "clip-av1.mp4", true);
    let tile = place_marks(&rt, (120., 120.));
    let grounds = pixels(&mut rt, tile);
    assert!(grounds.windows(2).all(|pair| pair[0] == pair[1]));

    // A page without the facts keeps the chip until the thumbnail read gives
    // them, and a length only when the read has one.
    let (mut rt, _) = pending(clip, true);
    chip_while_reading(&rt);
    let mut unknown: serde_json::Value = serde_json::from_slice(&clip.reply().unwrap()).unwrap();
    unknown["result"]["video"]
        .as_object_mut()
        .unwrap()
        .remove("durationMs");
    calls::land(&mut rt, Ok(serde_json::to_vec(&unknown).unwrap()));
    wait(&mut rt, |rt| rect_of(rt, PLAY).is_some());
    assert!(rect_of(&rt, LENGTH).is_none());
    label(&rt, "clip-av1.mp4", false);
}

#[test]
fn video_tiles_keep_the_refused_chip_unchanged() {
    let clip = Clip::Refused;
    let (mut rt, _) = pending(clip, false);
    chip_while_reading(&rt);
    let chip = rect_of(&rt, TILE);
    calls::land(&mut rt, clip.reply());
    let request = clip.request();
    let digest = request["params"]["sha256"].as_str().unwrap();
    wait(&mut rt, |rt| {
        matches!(
            rt.state.data.chat_thumbs.get(digest),
            Some(media::Held::Refused(media::Refused::NotImage))
        )
    });
    assert_eq!(rect_of(&rt, TILE), chip);
    assert!(rect_of(&rt, PLAY).is_none());
    assert!(rect_of(&rt, LENGTH).is_none());
    assert_eq!(reads(&rt), [request]);
}
