use super::*;
use alfonso_chat::list::sample::Sample;
use alfonso_core::wire::transcript;
use rune::Runtime;
use std::time::{Duration, Instant};

use crate::chat::scenes::{give_page, reply};
use crate::chat::served::Served;
use crate::screen_tests::{chat_area, rect_of, settle, window_at_scale, window_of};
use crate::views::{Component, NodeView};

const PANE: u64 = 2;
const ROWS: usize = 240;
const PHOTO: usize = ROWS / 2;
const SIZE: (f32, f32) = (1728., 1080.);
const WORDS: &str = "Did the build pass?";
const DIGEST: &str = "b1ff9c8ea3a780bad09b346c423d2d0e46815926879b18e841d928376a946640";

/// The rows of a page that is long enough for only some of them to be built.
fn rows(name: &str) -> serde_json::Value {
    let short = reply(include_bytes!(
        "../../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json"
    ));
    let picture = reply(include_bytes!(
        "../../../fixtures/phone-reader-files-v2/01-files-newest-page.json"
    ));
    let rows = (0..ROWS).map(|i| {
        let page = if i == PHOTO { &picture } else { &short };
        let mut row = page["messages"][0].clone();
        row["messageId"] = format!("{name}-{i}").into();
        row["ordinal"] = (i + 1).into();
        row
    });
    serde_json::json!({"messages": rows.collect::<Vec<_>>()})
}

fn recording(name: &str) -> Vec<transcript::Message> {
    let page = serde_json::json!({"result": rows(name)}).to_string();
    transcript::page_messages(page.as_bytes())
}

fn long_chat(size: (f32, f32)) -> (Runtime<App>, String, Vec<transcript::Message>) {
    long_chat_window(size, true, 1.)
}

fn writable_long_chat(size: (f32, f32)) -> (Runtime<App>, String, Vec<transcript::Message>) {
    long_chat_window(size, false, 1.)
}

fn long_chat_window(
    size: (f32, f32),
    look_only: bool,
    scale: f32,
) -> (Runtime<App>, String, Vec<transcript::Message>) {
    let mut rt = window_at_scale(size, scale);
    rt.check_live_only(false);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let messages = recording("recorded");
    rt.update(|s, tx| {
        if look_only {
            s.windows.get_mut(tx.window_key()).gate.look_only();
        }
        let session = serde_json::from_value(serde_json::json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": "pi", "session": "recorded", "state": "active"},
        }))
        .unwrap();
        s.data.residences.rows.insert(agent.clone(), session);
        s.show_pane_alone(agent.clone(), Component::Chat);
        give_page(s, &agent, &rows("recorded"), Level::Conversation);
        tx.focus(crate::holder::pane_key(PANE), false);
    });
    settle(&mut rt, 6);
    (rt, agent, messages)
}

/// The long chat of `agent` as Chat Views has it, for a test in which it goes on.
fn served(rt: &mut Runtime<App>, agent: &str) -> Served {
    let chat = rt.state.data.chat_of(agent).unwrap();
    let mut served = None;
    rt.update(|s, _| served = Some(Served::new(s, agent, &chat, &rows("recorded"))));
    settle(rt, 6);
    served.unwrap()
}

/// The chat `subject` as pane `pane` shows it.
fn shown<'a>(s: &'a App, pane: u64, subject: &str) -> &'a PaneChat {
    s.chat_reader(crate::state::FIRST, pane, subject)
        .expect("the pane shows the chat")
}

fn row(rt: &Runtime<App>, agent: &str, i: usize) -> Option<[f32; 4]> {
    rect_of(rt, &shown(&rt.state, PANE, agent).list.rows()[i].name)
}

fn scroll_to_row(rt: &mut Runtime<App>, agent: &str, i: usize) {
    let key = format!(
        "rows-{PANE}/{}",
        shown(&rt.state, PANE, agent).list.rows()[i].name
    );
    rt.update(|_, tx| tx.scroll_key_to(key, 0.));
    rt.frame(0.);
}

fn wheel(rt: &mut Runtime<App>, delta: f32) {
    let [x, y, w, h] = rect_of(rt, &chat_area(&rt.state, 2)).unwrap();
    rt.wheel(x + w / 2., y + h / 2., delta);
    rt.frame(0.);
}

/// How far the chat is scrolled: how far Rune says its viewport's offset
/// carries the list of rows.
fn position(rt: &Runtime<App>) -> f32 {
    let list = format!("rows-{PANE}");
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(list.as_str()))
        .expect("the chat's list is drawn")
        .scrolled[1]
}

fn assert_covered(rt: &Runtime<App>, agent: &str) {
    assert_covered_in(rt, PANE, agent, &chat_area(&rt.state, 2));
}

fn assert_covered_in(rt: &Runtime<App>, pane: u64, chat_key: &str, viewport: &str) {
    let [_, y, _, height] = rect_of(rt, viewport).unwrap();
    let mut edge = y;
    let foot = y + height;
    let chat = shown(&rt.state, pane, chat_key);
    let elements = rt.elements();
    for r in chat.list.rows() {
        let Some(element) = elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(&*r.name))
        else {
            continue;
        };
        let [_, top, _, h] = element.rect;
        if top >= foot || top + h <= y {
            continue;
        }
        assert!(top <= edge + 1., "blank {edge}..{top} before {}", r.name);
        edge = edge.max(top + h);
    }
    assert!(edge >= foot - 1., "blank {edge}..{foot} at the chat's foot");
}

fn builds_and_elements(rt: &mut Runtime<App>, agent: &str) -> (usize, usize) {
    shown(&rt.state, PANE, agent).built_rows.set(0);
    rt.update(|s, _| {
        // Measure the rows built when the pane is drawn again, not the
        // zero-build case of a kept one: an edit of its reader that changes
        // nothing.
        s.edit_chat_reader(crate::state::FIRST, PANE, agent, |_, _| {});
    });
    rt.frame(0.);
    let built = shown(&rt.state, PANE, agent).built_rows.get();
    let elements = rt.elements();
    let pane_key = crate::holder::pane_key(PANE);
    let pane = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(&pane_key))
        .unwrap();
    let mounted = elements
        .iter()
        .filter(|e| {
            e.path == pane.path
                || e.path
                    .strip_prefix(&pane.path)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .count();
    (built, mounted)
}

#[test]
fn chat_builds_at_most_two_viewports_of_rows_away_from_the_end() {
    let (mut rt, agent, _) = long_chat(SIZE);
    // Use the run of one-line recorded user messages, well away from the
    // picture and the trailing spacer. A row is at least its 18 pt line,
    // the bubble's 8 pt padding on each side, and the room above it.
    scroll_to_row(&mut rt, &agent, ROWS / 4);
    settle(&mut rt, 8);
    let height = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap()[3];
    let min_row = super::super::rows::APART + 18. + 2. * 8.;
    let bound = (2. * height / min_row).ceil() as usize + 1;
    let (built, mounted) = builds_and_elements(&mut rt, &agent);
    println!(
        "chat: {built} row builds, {mounted} mounted elements, viewport {height}, bound {bound}"
    );
    assert!(
        (1..=bound).contains(&built),
        "built {built} chat rows, expected 1–{bound}"
    );
}

#[test]
fn a_chat_at_its_end_builds_only_what_its_viewport_and_reach_need() {
    // A short window, so that fewer rows fit than the 32 Rune keeps built
    // at a list's end when the list doesn't say how many it wants.
    let (mut rt, agent, _) = long_chat((1728., 600.));
    let [_, top, _, height] = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap();
    let last = shown(&rt.state, PANE, &agent).list.len() - 1;
    let [_, y, _, h] = row(&rt, &agent, last).expect("the newest row is built");
    assert!(
        y < top + height && y + h > top,
        "the chat did not open at its end: newest row at {y}, viewport {top}..{}",
        top + height
    );
    // The same least row as away from the end, and the same two viewports.
    let min_row = super::super::rows::APART + 18. + 2. * 8.;
    let bound = (2. * height / min_row).ceil() as usize + 1;
    assert!(
        bound < 32,
        "{bound} rows would pass with Rune's own 32 too; use a shorter window"
    );
    let (built, mounted) = builds_and_elements(&mut rt, &agent);
    println!(
        "chat at its end: {built} row builds, {mounted} mounted elements, viewport {height}, bound {bound}"
    );
    assert!(
        (1..=bound).contains(&built),
        "built {built} chat rows at the end, expected 1–{bound}"
    );
    assert_covered(&rt, &agent);
}

#[test]
fn a_large_wheel_move_both_ways_fills_the_chat_in_its_frame() {
    let (mut rt, agent, _) = long_chat(SIZE);
    scroll_to_row(&mut rt, &agent, ROWS / 4);
    settle(&mut rt, 8);
    let h = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap()[3];
    assert_covered(&rt, &agent);
    for direction in [1., -1.] {
        let before = position(&rt);
        wheel(&mut rt, -direction * 2.5 * h);
        let after = position(&rt);
        assert!(
            direction * (after - before) > h,
            "wheel moved from {before} to {after}, viewport {h}"
        );
        assert_covered(&rt, &agent);
    }
}

#[test]
fn the_chat_restores_selected_words_after_scrolling_out_and_back() {
    // Copy needs a writable sample window, but uses only an in-memory clipboard.
    let (mut rt, agent, _) = writable_long_chat(SIZE);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let index = ROWS / 4;
    scroll_to_row(&mut rt, &agent, index);
    settle(&mut rt, 8);
    let key = &shown(&rt.state, PANE, &agent).list.rows()[index].name;
    let elements = rt.elements();
    let number = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap();
    let text = elements
        .iter()
        .find(|e| {
            e.text.as_deref() == Some(WORDS) && e.path.starts_with(&format!("{}/", number.path))
        })
        .unwrap();
    rt.update(|_, tx| tx.select_text(text.path.clone(), 8..13));
    rt.frame(0.);
    assert_eq!(rt.selected_text().as_deref(), Some("build"));
    let [_, y, _, h] = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap();
    let before = position(&rt);
    wheel(&mut rt, -3.5 * h);
    assert!(position(&rt) - before > 2. * h);
    assert!(row(&rt, &agent, index).is_none_or(|r| r[1] + r[3] < y));
    assert_covered(&rt, &agent);
    scroll_to_row(&mut rt, &agent, index);
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    rt.frame(0.);
    let result = clipboard.content().map(|content| content.text().to_owned());
    println!("chat Copy after scrolling out and back: {result:?}");
    assert_eq!(result.as_deref(), Some("build"));
}

#[test]
fn a_tall_picture_row_is_requested_before_it_is_visible_without_moving_the_reader() {
    let (mut rt, agent, _) = long_chat(SIZE);
    let [_, top, _, h] = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap();
    scroll_to_row(
        &mut rt,
        &agent,
        PHOTO + 1 + (2.5 * h / ROW_GUESS).ceil() as usize,
    );
    settle(&mut rt, 8);
    assert!(row(&rt, &agent, PHOTO).is_none());
    assert!(rt.state.chat_files.wants().is_empty());
    let mut first_request = None;
    let mut first_visible = None;
    let delta = 16.;
    for frame in 0..(4. * h / delta) as usize {
        let first = shown(&rt.state, PANE, &agent).in_sight().start;
        let anchor = (first + 1, row(&rt, &agent, first + 1).unwrap()[1]);
        wheel(&mut rt, delta);
        assert_covered(&rt, &agent);
        if first_request.is_none()
            && rt
                .state
                .chat_files
                .wants()
                .iter()
                .any(|(_, digest)| digest == DIGEST)
        {
            let [_, at, _, height] =
                row(&rt, &agent, PHOTO).expect("the row that requested a picture was built");
            assert!(
                height > 2. * ROW_GUESS,
                "the recorded picture row is not tall: {height}"
            );
            let actual = row(&rt, &agent, anchor.0).unwrap()[1];
            assert!(
                (actual - anchor.1 - delta).abs() < 1.,
                "measuring the tall row moved the reader from {} to {actual}, wheel {delta}",
                anchor.1
            );
            first_request = Some(frame);
            println!(
                "picture requested with its row's foot {} points above the viewport",
                top - at - height
            );
        }
        if row(&rt, &agent, PHOTO).is_some_and(|[_, at, _, height]| at + height > top) {
            first_visible = Some(frame);
            break;
        }
    }
    let first_request = first_request.expect("the picture requested its thumbnail");
    let first_visible = first_visible.expect("the picture scrolled into sight");
    println!("picture: request frame {first_request}, visible frame {first_visible}");
    assert!(
        first_request < first_visible,
        "the picture was not requested ahead of the viewport"
    );
}

/// The long chat with its picture's row in sight, on a stand-in connection
/// that records the thumbnail reads the poll sends.
fn picture_in_sight() -> (Runtime<App>, String) {
    let (mut rt, agent, _) = long_chat(SIZE);
    rt.update(|s, _| s.computer_calls = Some(Default::default()));
    scroll_to_row(&mut rt, &agent, PHOTO);
    settle(&mut rt, 8);
    assert!(
        shown(&rt.state, PANE, &agent).in_sight().contains(&PHOTO),
        "the picture's row is in sight"
    );
    (rt, agent)
}

/// How many reads of the picture's thumbnail went out.
fn thumb_reads(rt: &Runtime<App>) -> usize {
    crate::panes::device_approvals::calls::requests(rt)
        .iter()
        .filter(|(op, body)| {
            *op == alfonso_core::wire::Op::OccipitalMedia && body.to_string().contains(DIGEST)
        })
        .count()
}

/// The picture's read fails, and its wait ends `wait` from now: the read
/// lands as the stand-in connection lands it, and then the time it failed
/// is moved back, as if the five minutes had nearly passed.
fn fail_read(rt: &mut Runtime<App>, wait: Duration) -> Instant {
    use alfonso_core::wire::media;
    crate::panes::device_approvals::calls::land(
        rt,
        Err(subc_client_rs::CallError::OutcomeUnknown(
            "recorded lost thumbnail".into(),
        )),
    );
    assert!(matches!(
        rt.state.data.chat_thumbs.get(DIGEST),
        Some(media::Held::Failed(until, _))
            if *until > Instant::now() + media::RETRY_AFTER - Duration::from_secs(5)
    ));
    let now = Instant::now();
    rt.update(|s, _| {
        s.data.chat_thumbs.landed(
            DIGEST,
            Err(media::Failed::Retry("recorded lost thumbnail".into())),
            now + wait - media::RETRY_AFTER,
        );
    });
    settle(rt, 4);
    now + wait
}

/// Frames that each build the window again, as a key or a reply elsewhere
/// would: a pane whose state did not change is kept, not built.
fn idle_frames(rt: &mut Runtime<App>, frames: usize) {
    for _ in 0..frames {
        rt.invalidate();
        rt.frame(0.);
    }
}

/// The rows around a picture must not move when its read fails.
#[test]
fn a_picture_whose_read_failed_keeps_its_square() {
    let (mut rt, _) = picture_in_sight();
    let square = |rt: &Runtime<App>| crate::screen_tests::rect_of(rt, "message-file-0");
    let waiting = square(&rt).expect("the picture's square is drawn");
    assert_eq!(waiting[2], waiting[3], "a square while the picture is read");
    fail_read(&mut rt, Duration::from_secs(60));
    assert_eq!(square(&rt), Some(waiting));
}

#[test]
fn a_failed_picture_in_sight_is_asked_for_again_by_the_poll_when_its_wait_ends() {
    // The wait is real time, because the poll reads the real clock. On a
    // busy machine three frames can outlast a short wait, and then the
    // window says nothing about waiting. So the window is set up again with
    // a longer wait until the frames end inside it; only what happens
    // inside the wait and after it is asserted.
    let mut wait = Duration::from_millis(300);
    let (mut rt, until, built) = loop {
        let (mut rt, _) = picture_in_sight();
        assert_eq!(thumb_reads(&rt), 1, "the picture in sight was asked for");
        let until = fail_read(&mut rt, wait);
        let built = crate::screen_tests::pane_cells::builds_of(PANE);
        idle_frames(&mut rt, 3);
        if Instant::now() < until {
            break (rt, until, built);
        }
        wait *= 4;
        assert!(
            wait <= Duration::from_secs(20),
            "three frames took longer than the longest wait tried, 19 seconds"
        );
    };
    assert_eq!(thumb_reads(&rt), 1, "asked again before its wait ended");
    assert_eq!(
        crate::screen_tests::pane_cells::builds_of(PANE),
        built,
        "the chat pane was built while it waited"
    );
    std::thread::sleep(until.saturating_duration_since(Instant::now()) + Duration::from_millis(5));
    rt.frame(0.);
    assert_eq!(
        thumb_reads(&rt),
        2,
        "the poll asked again once the wait ended"
    );
    idle_frames(&mut rt, 3);
    assert_eq!(thumb_reads(&rt), 2, "one read is out at a time");
}

#[test]
fn a_failed_picture_out_of_sight_waits_until_its_row_is_back_in_sight() {
    use alfonso_core::wire::media;
    let (mut rt, agent) = picture_in_sight();
    fail_read(&mut rt, Duration::from_secs(60));
    scroll_to_row(&mut rt, &agent, ROWS / 4);
    settle(&mut rt, 8);
    assert!(
        row(&rt, &agent, PHOTO).is_none(),
        "the picture scrolled away"
    );
    // Make the retry due only after the scroll has landed. A slow test
    // machine may take longer to lay out the distant rows than a short wait.
    rt.update(|s, _| {
        s.data.chat_thumbs.landed(
            DIGEST,
            Err(media::Failed::Retry("recorded lost thumbnail".into())),
            Instant::now() - media::RETRY_AFTER,
        );
    });
    idle_frames(&mut rt, 6);
    assert_eq!(
        thumb_reads(&rt),
        1,
        "a picture out of sight was asked for again"
    );
    scroll_to_row(&mut rt, &agent, PHOTO);
    settle(&mut rt, 8);
    assert_eq!(thumb_reads(&rt), 2, "back in sight, it is asked for once");
    // It fails again, and waits the whole wait again.
    crate::panes::device_approvals::calls::land(
        &mut rt,
        Err(subc_client_rs::CallError::OutcomeUnknown(
            "recorded lost thumbnail".into(),
        )),
    );
    let Some(media::Held::Failed(again, _)) = rt.state.data.chat_thumbs.get(DIGEST).cloned() else {
        panic!("the second read failed");
    };
    assert!(again > Instant::now() + media::RETRY_AFTER - Duration::from_secs(5));
    idle_frames(&mut rt, 6);
    assert_eq!(thumb_reads(&rt), 2, "asked again before the wait ended");
}

#[test]
fn a_chat_that_leaves_the_view_wants_no_picture_in_that_frame() {
    let (mut rt, _) = picture_in_sight();
    fail_read(&mut rt, Duration::from_secs(60));
    assert!(
        rt.state
            .chat_files
            .wants()
            .iter()
            .any(|(_, digest)| digest == DIGEST),
        "the picture that failed is still wanted"
    );
    rt.update(|s, _| s.show_view_keyed("Fleet"));
    rt.frame(0.);
    assert!(rt.state.chat_files.wants().is_empty());
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

/// What the pane says it has in sight decides which older entries are read: the
/// rows a person sees, and not those that are built above them.
#[test]
fn what_is_read_follows_the_first_visible_row_not_the_mounted_rows() {
    let (mut rt, agent, _) = long_chat(SIZE);
    const NEAR_TOP: usize = 12;
    let first = |rt: &Runtime<App>| {
        let place = crate::state::chat_screens::SpotPlace::Pane(PANE);
        let window = rt.state.windows.first_id();
        let spot = crate::state::chat_screens::Spot { window, place };
        let screen = rt.state.chat_screens.screen_at(spot).unwrap();
        let sees = shown(&rt.state, PANE, &agent).has_in_sight(rt.state.data.chat_drawn.of(screen));
        (sees.between.map(|(first, _)| first), sees.at_end)
    };
    // At the end it names what it shows, too, so that a gap in sight is read.
    let (above, at_end) = first(&rt);
    assert!(above.is_some() && at_end, "it stands at the chat's end");
    scroll_to_row(&mut rt, &agent, NEAR_TOP);
    assert_eq!(shown(&rt.state, PANE, &agent).in_sight().start, NEAR_TOP);
    assert!(
        row(&rt, &agent, NEAR_TOP - 1).is_some(),
        "overscan built an older row"
    );
    settle(&mut rt, 2);
    let named = |at: usize| (Some(format!("recorded-{at}")), false);
    assert_eq!(first(&rt), named(NEAR_TOP), "the offscreen row counted");
    let above = row(&rt, &agent, NEAR_TOP).unwrap();
    let top = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap()[1];
    wheel(&mut rt, above[1] - top + 2.);
    assert_eq!(
        shown(&rt.state, PANE, &agent).in_sight().start,
        NEAR_TOP - 1
    );
    settle(&mut rt, 2);
    assert_eq!(first(&rt), named(NEAR_TOP - 1));
}

#[test]
fn a_message_reveal_builds_the_unmounted_row_in_the_request_frame() {
    use crate::chat::going::{Request, Ring, Stand, Target};

    let (mut rt, agent, messages) = long_chat(SIZE);
    let message = &messages[ROWS / 4].message_id;
    let index = {
        let parts = rt
            .state
            .chat_parts(crate::state::FIRST, PANE, &agent)
            .unwrap();
        shown(&rt.state, PANE, &agent)
            .place_of(message, &parts)
            .unwrap()
    };
    assert!(row(&rt, &agent, index).is_none());
    rt.update(|s, tx| {
        let request = Request {
            window: s.windows.id_of(tx.window_key()),
            pane: PANE,
            subject: Subject::Alfonso(agent.clone()),
            target: Target::Message(message.clone()),
            stand: Stand::Top,
            ring: Ring::Stays,
        };
        assert!(crate::chat::going::go(s, request, tx));
    });
    rt.frame(0.);
    let target = row(&rt, &agent, index).expect("the requested message was built in the frame");
    let y = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap()[1];
    assert!(
        (target[1] - y).abs() < 1.,
        "{target:?}, viewport starts at {y}"
    );
    assert!(rt.state.windows.first().going.is_empty());
    assert_covered(&rt, &agent);
}

#[test]
fn the_chat_opens_at_its_end_and_follows_a_new_message_and_a_growing_reply() {
    streaming_chat_follows_the_end_at_scale(1.);
}

#[test]
fn the_chat_follows_a_growing_reply_at_fractional_scale() {
    streaming_chat_follows_the_end_at_scale(1.25);
}

fn streaming_chat_follows_the_end_at_scale(scale: f32) {
    let (mut rt, agent, _) = long_chat_window(SIZE, true, scale);
    let mut served = served(&mut rt, &agent);
    let at_foot = |rt: &Runtime<App>| {
        let [_, y, _, h] = rect_of(rt, &chat_area(&rt.state, 2)).unwrap();
        let [_, top, _, height] = rect_of(rt, "end").expect("chat's last row was built");
        assert!(
            (top + height - y - h).abs() * scale < 1.,
            "last row ends at {}, viewport at {}, scale {scale}",
            top + height,
            y + h
        );
        position(rt)
    };
    // The words come out at the pace, by a clock that the test moves.
    let mut at = std::time::Instant::now();
    let mut played = |rt: &mut Runtime<App>| {
        for _ in 0..80 {
            at += std::time::Duration::from_millis(50);
            rt.state.test_reveal_at = Some(at);
            rt.invalidate();
            rt.frame(0.);
            at_foot(rt);
        }
    };
    let initial = at_foot(&rt);
    let mut incoming = served.page["messages"][0].clone();
    incoming["messageId"] = "arrived".into();
    incoming["ordinal"] = (ROWS + 1).into();
    rt.update(|s, _| served.stores(s, &[incoming]));
    rt.frame(0.);
    let added = at_foot(&rt);
    assert!(added > initial, "the chat did not follow the new message");
    let notice = reply(include_bytes!(
        "../../../fixtures/phone-reader-live-ids-v3/03-watch-notice.json"
    ));
    let frame = &notice["frames"][0]["frame"];
    let chunk = frame["chunk"].as_str().expect("recorded words");
    let message_id = &frame["messageID"];
    // The recorded words, as one text of the reply being written.
    let writes = |rt: &mut Runtime<App>, served: &mut Served, text: &str| {
        let row = serde_json::json!({
            "messageId": message_id, "role": "assistant", "replyMethod": "text",
            "parts": [{"type": "text", "text": text}],
        });
        rt.update(|s, _| served.writes(s, &row));
    };
    writes(&mut rt, &mut served, chunk);
    played(&mut rt);
    let started = at_foot(&rt);
    assert!(started > added);
    let more = format!("{chunk}{}", format!(" {chunk}").repeat(24));
    writes(&mut rt, &mut served, &more);
    played(&mut rt);
    assert!(
        at_foot(&rt) > started,
        "the chat did not follow the growing reply"
    );
}

#[test]
fn a_distance_scroll_reaches_previously_unmounted_rows() {
    let (mut rt, agent, _) = long_chat((650., 305.));
    let exceeds_overscan =
        CHAT_SCROLL_STEP > rect_of(&rt, &chat_area(&rt.state, 2)).unwrap()[3] * 0.5;
    assert!(exceeds_overscan);
    for (up, index) in [(true, ROWS / 4), (false, ROWS / 3)] {
        scroll_to_row(&mut rt, &agent, index);
        if !up {
            // Start at the lower edge of the row so Down passes the half
            // viewport of rows already built below the viewport.
            wheel(&mut rt, -46.);
        }
        let before = shown(&rt.state, PANE, &agent).in_sight();
        let mounted: HashSet<_> = rt
            .elements()
            .into_iter()
            .filter_map(|element| element.key)
            .collect();
        step_scroll(&mut rt, up);
        let after = shown(&rt.state, PANE, &agent).in_sight();
        assert!(if up {
            after.start < before.start
        } else {
            after.end > before.end
        });
        assert!(
            after
                .into_iter()
                .any(|i| !mounted.contains(&*shown(&rt.state, PANE, &agent).list.rows()[i].name)),
            "{} did not reach an unmounted row",
            if up {
                "Upward scroll"
            } else {
                "Downward scroll"
            }
        );
        assert_covered(&rt, &agent);
    }
}

#[test]
fn distance_scroll_moves_sixty_points_when_the_rows_are_measured() {
    let (mut rt, agent, _) = long_chat(SIZE);
    let index = ROWS / 4;
    scroll_to_row(&mut rt, &agent, index);
    let y = row(&rt, &agent, index).unwrap()[1];
    step_scroll(&mut rt, true);
    assert!((row(&rt, &agent, index).unwrap()[1] - y - CHAT_SCROLL_STEP).abs() < 1.);
    step_scroll(&mut rt, false);
    assert!((row(&rt, &agent, index).unwrap()[1] - y).abs() < 1.);
}

#[test]
fn ten_distance_scrolls_each_move_the_text_by_the_step_through_unbuilt_rows() {
    // A pane lower than two steps: every press goes past the half viewport
    // of rows built above it and reaches rows that stand at their estimate.
    let (mut rt, agent, _) = long_chat((650., 305.));
    scroll_to_row(&mut rt, &agent, ROWS / 4);
    settle(&mut rt, 8);
    let mut fresh = 0;
    for n in 1..=10 {
        let built: HashSet<_> = rt
            .elements()
            .into_iter()
            .filter_map(|element| element.key)
            .collect();
        // The first row in sight is still in sight one step lower.
        let index = shown(&rt.state, PANE, &agent).in_sight().start;
        let before = row(&rt, &agent, index).unwrap()[1];
        step_scroll(&mut rt, true);
        let after = row(&rt, &agent, index).expect("the row is still built")[1];
        assert!(
            (after - before - CHAT_SCROLL_STEP).abs() < 1.,
            "press {n}: the text moved {} points, the step is {CHAT_SCROLL_STEP}",
            after - before
        );
        let chat = shown(&rt.state, PANE, &agent);
        if chat
            .in_sight()
            .any(|i| !built.contains(&*chat.list.rows()[i].name))
        {
            fresh += 1;
        }
        assert_covered(&rt, &agent);
    }
    assert!(
        fresh >= 5,
        "{fresh} of ten presses reached a row that was not built: too few to show the fault"
    );
}

fn step_scroll(rt: &mut Runtime<App>, up: bool) {
    // The chat's arrows pick stops now. Exercise the same viewport operation
    // that the read-only transcript's line keys still use.
    rt.update(|s, tx| {
        tx.scroll_by(
            chat_area(s, 2),
            0.,
            if up {
                -CHAT_SCROLL_STEP
            } else {
                CHAT_SCROLL_STEP
            },
        )
    });
    rt.frame(0.);
}

/// A delegated worker's read-only transcript, as the Delegated work dialog
/// reads it with its side closed.
#[test]
fn read_only_chat_scroll_keys_fill_the_viewport_in_the_key_frame() {
    use crate::dialog::work;
    let mut rt = window_of((900., 480.));
    let mut chat_key = String::new();
    let mut viewport = String::new();
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only();
        let agent = work::scene::seed(s, false);
        s.work_side.set_open(false);
        let item = s.model.work[&agent][0].clone();
        assert!(work::open(s, tx.window_key(), &agent, &item));
        let (subject, session) = work::opened(s, tx.window_key())
            .and_then(work::Opened::reader)
            .expect("the worker's session is read");
        chat_key = subject.key().into();
        viewport = subject.viewport(work::PANE);
        s.data
            .hold_chat_list(&session, &Sample::of_page(&rows("run-recorded")));
        tx.focus(crate::holder::pane_key(work::PANE), false);
    });
    settle(&mut rt, 6);
    let end = shown(&rt.state, work::PANE, &chat_key).in_sight();
    assert!(end.start > ROWS / 2);
    press(&mut rt, Key::Home);
    assert_eq!(shown(&rt.state, work::PANE, &chat_key).in_sight().start, 0);
    assert_covered_in(&rt, work::PANE, &chat_key, &viewport);
    for (key, down) in [
        (Key::PageDown, true),
        (Key::Text(" ".into()), true),
        (Key::Down, true),
        (Key::Text("j".into()), true),
        (Key::Up, false),
        (Key::Text("k".into()), false),
        (Key::PageUp, false),
    ] {
        let before = shown(&rt.state, work::PANE, &chat_key).in_sight();
        press(&mut rt, key.clone());
        let after = shown(&rt.state, work::PANE, &chat_key).in_sight();
        assert!(
            if down {
                after.end > before.end
            } else {
                after.start < before.start
            },
            "{key:?}: {before:?} to {after:?}"
        );
        assert_covered_in(&rt, work::PANE, &chat_key, &viewport);
    }
    // End glides to the newest message: its first frame is filled too, and
    // it lands on the end the chat opened at.
    press(&mut rt, Key::End);
    assert_covered_in(&rt, work::PANE, &chat_key, &viewport);
    crate::screen_tests::glide_to_end(&mut rt, &viewport);
    assert_eq!(shown(&rt.state, work::PANE, &chat_key).in_sight(), end);
    assert_covered_in(&rt, work::PANE, &chat_key, &viewport);
}

const NEWEST: &str = "chat-newest-2";

#[test]
fn newest_survives_switching_between_two_scrolled_chats() {
    let (mut rt, first, _) = writable_long_chat(SIZE);
    let second = crate::rail::order(&rt.state.model, None)
        .into_iter()
        .find(|f| f.id != first)
        .unwrap()
        .id
        .clone();
    rt.update(|s, tx| {
        s.set_chat_level(tx.window_key(), PANE, Some(Level::Everything));
        give_page(s, &second, &rows("second"), Level::Everything);
    });
    settle(&mut rt, 6);
    assert_eq!(rt.scroll_at_bottom(&chat_area(&rt.state, 2)), Some(true));
    for (i, who) in [&first, &second, &first].into_iter().enumerate() {
        if i != 0 {
            rt.update(|s, tx| s.show_alfonso(who, tx));
            settle(&mut rt, 6);
        }
        assert_eq!(
            rt.state
                .view_of(crate::state::FIRST)
                .root
                .pane_subject(PANE)
                .unwrap()
                .1,
            who
        );
        if i < 2 {
            rt.update(|s, tx| tx.scroll_by(chat_area(s, 2), 0., -1000.));
            settle(&mut rt, 6);
        }
        assert_eq!(
            rt.scroll_at_bottom(&chat_area(&rt.state, 2)),
            Some(false),
            "visit {i} must still be reading history"
        );
        assert!(
            rect_of(&rt, NEWEST).is_some(),
            "missing button on visit {i}"
        );
        rt.frame(30.);
    }
    press_newest(&mut rt);
    let area = chat_area(&rt.state, 2);
    crate::screen_tests::glide_to_end(&mut rt, &area);
    assert_eq!(rt.scroll_at_bottom(&chat_area(&rt.state, 2)), Some(true));
    assert!(rect_of(&rt, NEWEST).is_none());
}

#[test]
fn newest_tracks_each_window_even_if_the_chat_and_pane_are_the_same() {
    let (mut rt, other) = crate::screen_tests::window_draws::two_windows();
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        give_page(s, &agent, &rows("shared"), Level::Conversation);
    });
    let page = rt.state.windows.first().pages.shown.clone();
    crate::screen_tests::window_draws::in_window(&mut rt, &other, |s, tx| s.open_view(&page, tx));
    settle(&mut rt, 6);
    rt.update(|s, tx| tx.scroll_by(chat_area(s, 2), 0., -1200.));
    settle(&mut rt, 4);
    assert_eq!(rt.scroll_at_bottom(&chat_area(&rt.state, 2)), Some(false));
    assert!(rect_of(&rt, NEWEST).is_some());
    rt.with_window(&other, |second| {
        settle(second, 6);
        assert_eq!(
            second
                .state
                .view_of(Some(other.as_str()))
                .root
                .pane_subject(PANE)
                .unwrap()
                .1,
            agent
        );
        assert_eq!(
            second.scroll_at_bottom(&chat_area(&second.state, 2)),
            Some(true)
        );
        assert!(rect_of(second, NEWEST).is_none());
        second.update(|s, tx| tx.scroll_by(chat_area(s, 2), 0., -400.));
        settle(second, 4);
        assert_eq!(
            second.scroll_at_bottom(&chat_area(&second.state, 2)),
            Some(false)
        );
        assert!(rect_of(second, NEWEST).is_some());
    })
    .unwrap();
    press_newest(&mut rt);
    let area = chat_area(&rt.state, 2);
    crate::screen_tests::glide_to_end(&mut rt, &area);
    assert_eq!(rt.scroll_at_bottom(&chat_area(&rt.state, 2)), Some(true));
    rt.with_window(&other, |second| {
        settle(second, 4);
        assert_eq!(
            second.scroll_at_bottom(&chat_area(&second.state, 2)),
            Some(false)
        );
        assert!(rect_of(second, NEWEST).is_some());
    })
    .unwrap();
}

#[test]
fn newest_survives_taking_keyboard_focus_in_a_scrolled_chat() {
    let (mut rt, agent) = above_the_end(1200.);
    assert!(rect_of(&rt, NEWEST).is_some());
    rt.update(|_, tx| tx.focus(crate::holder::pane_key(PANE), true));
    settle(&mut rt, 3);
    press(&mut rt, Key::Up);
    settle(&mut rt, 4);
    assert!(
        rt.state
            .chat_reader(crate::state::FIRST, PANE, &agent)
            .unwrap()
            .ringed()
            .is_some()
    );
    assert_eq!(rt.scroll_at_bottom(&chat_area(&rt.state, 2)), Some(false));
    assert!(
        rect_of(&rt, NEWEST).is_some(),
        "creating a pane reader lost the position"
    );
}

/// A writable long chat scrolled `up` points above its end, where it shows
/// the Newest button.
fn above_the_end(up: f32) -> (Runtime<App>, String) {
    let (mut rt, agent, _) = writable_long_chat(SIZE);
    rt.update(|s, tx| tx.scroll_by(chat_area(s, 2), 0., -up));
    settle(&mut rt, 4);
    assert_eq!(rt.scroll_at_bottom(&chat_area(&rt.state, 2)), Some(false));
    (rt, agent)
}

/// A click on Newest, and the frame it is handled in.
fn press_newest(rt: &mut Runtime<App>) {
    let button = rect_of(rt, NEWEST).expect("Newest shows above the chat's end");
    crate::screen_tests::click(rt, button);
}

#[test]
fn newest_glides_to_the_chats_end_and_lands_exactly_on_it() {
    let (mut rt, _) = above_the_end(400.);
    let start = position(&rt);
    press_newest(&mut rt);
    settle(&mut rt, 2);
    assert!(
        position(&rt) > start && rt.scroll_at_bottom(&chat_area(&rt.state, 2)) == Some(false),
        "Newest jumped, or did not move: {start} to {}",
        position(&rt)
    );
    let area = chat_area(&rt.state, 2);
    let frames = crate::screen_tests::glide_to_end(&mut rt, &area);
    println!("Newest glided for {frames} frames");
    assert!(frames <= 45, "a glide of {frames} frames is not short");
    assert_eq!(rt.scroll_at_bottom(&chat_area(&rt.state, 2)), Some(true));
    assert!(rect_of(&rt, NEWEST).is_none(), "Newest is drawn at the end");
    // Where an instant jump to the end puts the list is where the glide
    // left it.
    let landed = position(&rt);
    rt.update(|s, tx| tx.scroll_to_bottom_instant(chat_area(s, 2)));
    rt.frame(0.);
    assert_eq!(position(&rt), landed, "the glide stopped short of the end");
}

#[test]
fn with_reduced_motion_newest_lands_on_the_chats_end_in_the_press_frame() {
    let (mut rt, _) = above_the_end(400.);
    rt.set_system_reduced_motion(true);
    settle(&mut rt, 2);
    press_newest(&mut rt);
    assert_eq!(rt.scroll_at_bottom(&chat_area(&rt.state, 2)), Some(true));
    assert_eq!(rt.scroll_pinned(&chat_area(&rt.state, 2)), Some(true));
}

/// The indices of the chat's rows Rune has mounted, which a list that
/// builds only the rows near sight has built.
fn mounted_rows(rt: &Runtime<App>, agent: &str) -> std::collections::BTreeSet<usize> {
    let index: HashMap<&str, usize> = shown(&rt.state, PANE, agent)
        .list
        .rows()
        .iter()
        .enumerate()
        .map(|(i, row)| (&*row.name, i))
        .collect();
    rt.elements()
        .iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| index.get(element.key.as_deref()?).copied())
        .collect()
}

#[test]
fn newest_from_the_top_of_a_long_chat_builds_only_rows_near_its_end() {
    let (mut rt, agent, _) = writable_long_chat(SIZE);
    rt.update(|s, tx| tx.scroll_to_y(chat_area(s, 2), 0.));
    settle(&mut rt, 6);
    assert!(
        row(&rt, &agent, 0).is_some(),
        "the chat shows its first row"
    );
    let at_the_top = mounted_rows(&rt, &agent);
    // A window at rest drops the rows Rune kept built near the end the chat
    // opened at, so the trip has to build the rows it shows.
    rt.rest();
    shown(&rt.state, PANE, &agent).built_rows.set(0);
    press_newest(&mut rt);
    let mut on_the_way = mounted_rows(&rt, &agent);
    for _ in 0..90 {
        rt.frame(1. / 60.);
        on_the_way.extend(mounted_rows(&rt, &agent));
        if rt.scroll_pinned(&chat_area(&rt.state, 2)) == Some(true) {
            break;
        }
    }
    settle(&mut rt, 2);
    assert_eq!(
        rt.scroll_pinned(&chat_area(&rt.state, 2)),
        Some(true),
        "Newest did not land"
    );
    let built = shown(&rt.state, PANE, &agent).built_rows.get();
    let rows = shown(&rt.state, PANE, &agent).list.len();
    let height = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap()[3];
    // The same least row as above. Rune measures the end, cuts to two
    // viewports above it and glides the rest: three viewports of rows, and
    // what the list builds past each edge, stay within four.
    let min_row = super::super::rows::APART + 18. + 2. * 8.;
    let near = (4. * height / min_row).ceil() as usize + 1;
    let far = on_the_way
        .difference(&at_the_top)
        .filter(|&&at| at + near < rows)
        .collect::<Vec<_>>();
    println!(
        "Newest from the top: {built} row builds, {} rows mounted on the way, viewport {height}, {near} rows near the end",
        on_the_way.len()
    );
    assert!(
        far.is_empty(),
        "Newest built rows more than {near} rows above the end on its way: {far:?}"
    );
    // Each row near the end is built on the way, and built once more as the
    // end lands and the button leaves, as an instant jump there does too.
    assert!(
        2 * near < rows - at_the_top.len(),
        "{near} rows near the end of {rows} can't tell this trip from one through every row"
    );
    // The rows that stood at the top may be built once more as they leave:
    // the press ends the reading place that they were drawn for.
    let most = 2 * near + at_the_top.len();
    assert!(
        built <= most,
        "Newest built {built} chat rows on its way, expected at most {most}"
    );
}

fn measure_kept_chat(caret: bool) {
    use crate::screen_tests::kept_rows::{List, measure_list};

    let (mut rt, agent, _) = long_chat(SIZE);
    let mut served = served(&mut rt, &agent);
    let label = format!("Message {}", rt.state.agent(&agent).unwrap().name);
    let field = crate::screen_tests::labelled(&rt, &label).expect("message box");
    if caret {
        crate::screen_tests::click(&mut rt, field);
        settle(&mut rt, 12);
    }
    assert_eq!(
        rt.elements().iter().any(|e| e.focused && e.caret.is_some()),
        caret,
    );
    assert!(row(&rt, &agent, 0).is_none());
    assert!(row(&rt, &agent, ROWS - 1).is_some());
    let name = if caret {
        "chat with caret"
    } else {
        "chat at end"
    };
    let rows = measure_list(&mut rt, name, Some(PANE), Some(List::Chat), |s| {
        shown(s, PANE, &agent).built_rows.get()
    });

    assert_eq!(
        rt.elements().iter().any(|e| e.focused && e.caret.is_some()),
        caret,
        "unrelated commits did not move the keyboard",
    );
    let mut next = served.page["messages"][ROWS - 1].clone();
    next["messageId"] = "kept-rows-new-message".into();
    next["ordinal"] = (ROWS + 1).into();
    rt.update(|s, _| served.stores(s, &[next]));
    settle(&mut rt, 4);
    assert!(shown(&rt.state, PANE, &agent).built_rows.get() > 0);
    assert!(row(&rt, &agent, ROWS).is_some(), "newest message is drawn");
    if caret {
        rows.assert_rows_kept();
    } else {
        rows.assert_list_kept();
        rows.assert_kept();
    }
}

#[test]
fn kept_rows_chat_at_end() {
    measure_kept_chat(false);
}

#[test]
fn kept_rows_chat_with_a_caret() {
    measure_kept_chat(true);
}

#[test]
fn kept_rows_chat_with_a_selection() {
    use crate::screen_tests::kept_rows::{List, measure_list};

    let (mut rt, agent, _) = long_chat(SIZE);
    let index = ROWS / 4;
    scroll_to_row(&mut rt, &agent, index);
    settle(&mut rt, 12);
    let key = &shown(&rt.state, PANE, &agent).list.rows()[index].name;
    let elements = rt.elements();
    let row = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .unwrap();
    let text = elements
        .iter()
        .find(|e| e.text.as_deref() == Some(WORDS) && e.path.starts_with(&format!("{}/", row.path)))
        .unwrap();
    rt.update(|_, tx| tx.select_text(text.path.clone(), 8..13));
    settle(&mut rt, 4);
    assert_eq!(rt.selected_text().as_deref(), Some("build"));
    let built = measure_list(
        &mut rt,
        "chat selection",
        Some(PANE),
        Some(List::Chat),
        |s| shown(s, PANE, &agent).built_rows.get(),
    );
    built.assert_list_kept();
    built.assert_rows_kept();
    assert_eq!(rt.selected_text().as_deref(), Some("build"));
}

/// A word more costs one row a frame in a chat of any length, and a frame in
/// which nothing came costs none. That it makes one part, too, is counted where
/// the parts are made.
#[test]
fn one_more_word_in_a_chat_of_3000_entries_builds_one_row() {
    let (mut rt, agent, _) = long_chat(SIZE);
    let key = rt.state.data.chat_of(&agent).unwrap();
    let rows: Vec<serde_json::Value> = (1..=3_000)
        .map(|at| {
            serde_json::json!({
                "messageId": format!("m{at}"), "ordinal": at, "role": "assistant",
                "replyMethod": "text",
                "parts": [{"type": "text", "text": format!("Message {at}"), "partIndex": 0}],
            })
        })
        .collect();
    // The Fonso works all the while, so the line that says so stands.
    let mut page = crate::chat::served::page(&rows);
    page["activity"] = "busy".into();
    page["lastRun"] = serde_json::json!({"runId": "r1", "state": "active"});
    let mut served = None;
    rt.update(|s, _| served = Some(Served::new(s, &agent, &key, &page)));
    let mut served = served.unwrap();
    let mut at = std::time::Instant::now();
    let mut built = |rt: &mut Runtime<App>, frames: usize| -> Vec<usize> {
        let count = || crate::screen_tests::kept_rows::List::Chat.count();
        let mut made = Vec::new();
        for _ in 0..frames {
            let before = count();
            at += std::time::Duration::from_millis(50);
            rt.state.test_reveal_at = Some(at);
            rt.invalidate();
            rt.frame(0.);
            made.push(count() - before);
        }
        made
    };
    let writes = |rt: &mut Runtime<App>, served: &mut Served, text: &str| {
        let row = serde_json::json!({
            "messageId": "m3001", "role": "assistant", "replyMethod": "text",
            "parts": [{"type": "text", "text": text}],
        });
        rt.update(|s, _| served.writes(s, &row));
    };
    writes(&mut rt, &mut served, "One word ");
    built(&mut rt, 80);
    assert_eq!(built(&mut rt, 10), [0; 10], "a chat at rest builds rows");
    writes(&mut rt, &mut served, "One word more ");
    let made = built(&mut rt, 80);
    assert!(made.iter().all(|rows| *rows <= 1), "{made:?}");
    assert!(made.iter().sum::<usize>() > 0, "the word was never drawn");
}
