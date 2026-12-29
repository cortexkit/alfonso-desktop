//! The Sessions list at 980 by 640: where its parts stand, and, for looking at,
//! pictures of the list, its sort menu and its empty state.

use super::*;
use crate::rail::panel::{FILTER_BUTTON, PANEL};

pub(super) const SIZE: (f32, f32) = (980., 640.);

/// The sample's sessions: a titled one three minutes old, one eighteen minutes old,
/// and one with no title yet, which the rail calls a new session.
pub(super) fn reference() -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    let (mut rig, a, b) = two(
        SIZE,
        |rig| {
            vec![session(
                rig,
                (A, "Workshop"),
                "windows",
                Some("Why did the Windows check fail?"),
                "D:\\Work\\Projects\\bakery-orders",
                3,
            )]
        },
        |rig| {
            vec![
                session(
                    rig,
                    (B, "Studio"),
                    "notes",
                    Some("Check the release notes"),
                    "/Users/me/Work/trail-club",
                    18,
                ),
                session(rig, (B, "Studio"), "garden", None, "/Users/me/garden", 160),
            ]
        },
    );
    click_row(&mut rig.rt, A, "windows");
    rig.rt.pointer_leave();
    settle(&mut rig.rt, 4);
    (rig, a, b)
}

/// `actual` is within `by` points of where the frame draws it.
#[track_caller]
fn near(what: &str, actual: f32, frame: f32, by: f32) {
    println!("{what}: {actual:.1} here, {frame:.1} in the frame");
    assert!(
        (actual - frame).abs() <= by,
        "{what}: {actual} against {frame}"
    );
}

/// The text element reading `words` inside the element keyed `key`.
fn words_in(rt: &Runtime<App>, key: &str, words: &str) -> ElementInfo {
    let within = element(rt, key).unwrap_or_else(|| panic!("{key} drawn"));
    rt.elements()
        .into_iter()
        .find(|e| {
            !e.exiting && e.path.starts_with(&within.path) && e.text.as_deref() == Some(words)
        })
        .unwrap_or_else(|| panic!("{words:?} in {key}"))
}

/// Where the parts stand at 980 by 640: the heading, rows, row words and sort menu
/// stand at their expected places and sizes.
#[test]
fn the_list_parts_stand_at_their_expected_places() {
    let (mut rig, _, _) = reference();
    let heading = words_in(&rig.rt, LIST, "RECENT SESSIONS");
    near(
        "heading's middle",
        heading.rect[1] + heading.rect[3] / 2.,
        97.,
        4.,
    );
    near("heading's left", heading.rect[0], 17., 3.);
    let rows = drawn_rows(&rig.rt);
    let first = &rows[0];
    assert_eq!(first.key, Some(key_of(A, "windows")));
    near("first row's top", first.rect[1], 113., 3.);
    near("first row's left", first.rect[0], 8., 2.);
    near("first row's width", first.rect[2], 218., 3.);
    near("row height", first.rect[3], 46., 6.);
    let title = words_in(
        &rig.rt,
        &key_of(A, "windows"),
        "Why did the Windows check fail?",
    );
    assert!(title.text_cut, "a long title gives way");
    near("title's left", title.rect[0], 42., 3.);
    let age = words_in(&rig.rt, &key_of(A, "windows"), "3m");
    near("age's right", age.rect[0] + age.rect[2], 218., 4.);
    assert!(!age.text_cut);
    let folder = words_in(&rig.rt, &key_of(A, "windows"), "bakery-orders");
    assert!(!folder.text_cut);
    // The session with no title yet, over its paired computer, its folder
    // and when it started.
    let garden = words_in(
        &rig.rt,
        &key_of(B, "garden"),
        crate::source::quick_sessions::chats::UNTITLED,
    );
    assert!(!garden.text_cut);
    let started = rig.rt.state.model.now - 160 * 60_000;
    let under = format!(
        "Studio \u{b7} garden \u{b7} {}",
        alfonso_core::model::clock(started, rig.rt.state.zone())
    );
    words_in(&rig.rt, &key_of(B, "garden"), &under);
    // Both computers are paired ones, so every row names its computer.
    assert!(rig.rail(1).unwrap().rows.iter().all(|row| !row.here));

    click_key(&mut rig.rt, FILTER_BUTTON);
    let menu = element(&rig.rt, PANEL).expect("the sort menu");
    near("menu's left", menu.rect[0], 239., 3.);
    near("menu's top", menu.rect[1], 46., 3.);
    near("menu's width", menu.rect[2], 206., 2.);
    near("menu's height", menu.rect[3], 105., 6.);
    for (key, top) in [("rail-menu-0", 77.), ("rail-menu-1", 111.)] {
        near(key, rect_of(&rig.rt, key).unwrap()[1], top, 3.);
    }
}

/// The empty list says so where `empty-980-check.png` does.
#[test]
fn the_empty_list_says_so_where_the_frame_does() {
    let mut rig = Rig::with_service_sized(SIZE);
    press_switch(&mut rig, SESSIONS);
    rig.until("this computer read in full", |rig| {
        notice(&rig.rt).as_deref() == Some(crate::rail::sessions::EMPTY)
    });
    let words = element(&rig.rt, NOTICE).unwrap();
    near(
        "words' middle",
        words.rect[1] + words.rect[3] / 2.,
        112.,
        5.,
    );
    let list = list(&rig.rt);
    near(
        "words' centre",
        words.rect[0] + words.rect[2] / 2.,
        list.rect[0] + list.rect[2] / 2.,
        1.,
    );
}

/// Writes pictures of the list into the folder `SESSIONS_CAPTURE` names: the rows,
/// the sort menu over them, and the empty list.
#[test]
#[ignore = "writes PNGs and needs an off-screen GPU"]
fn capture_the_sessions_rail() {
    use rune::render::write_png;

    let out = std::path::PathBuf::from(
        std::env::var_os("SESSIONS_CAPTURE").expect("set SESSIONS_CAPTURE"),
    );
    std::fs::create_dir_all(&out).unwrap();
    let (width, height) = (SIZE.0 as u32, SIZE.1 as u32);
    // One picture per window: a second renderer on a window already drawn
    // once left its words out.
    let shoot = |rt: &mut Runtime<App>, name: &str| {
        rt.pointer_leave();
        settle(rt, 6);
        let pixels = crate::screen_tests::gpu::Pictures::sized(width, height).capture(rt);
        write_png(&out.join(format!("{name}-980.png")), width, height, &pixels).unwrap();
    };
    let (mut rig, _, _) = reference();
    shoot(&mut rig.rt, "remote");
    drop(rig);
    let (mut rig, _, _) = reference();
    click_key(&mut rig.rt, FILTER_BUTTON);
    shoot(&mut rig.rt, "sort");
    drop(rig);
    let mut rig = Rig::with_service_sized(SIZE);
    press_switch(&mut rig, SESSIONS);
    rig.until("empty", |rig| {
        notice(&rig.rt).as_deref() == Some(crate::rail::sessions::EMPTY)
    });
    shoot(&mut rig.rt, "empty");
}

/// A local daemon without quick sessions explicitly refuses the watch. The
/// rail shows the update notice, not an empty list or a way to start a session.
#[test]
fn the_local_service_refusing_an_unknown_session_operation_needs_an_update() {
    use crate::rail::sessions::NEEDS_UPDATE;
    use crate::source::quick_sessions::readiness::entry_ready;

    let mut rig = Rig::with_service_sized(SIZE);
    rig.service().without_sessions();
    press_switch(&mut rig, SESSIONS);
    rig.until("the update notice", |rig| {
        notice(&rig.rt).as_deref() == Some(NEEDS_UPDATE)
    });
    assert!(element(&rig.rt, LIST).is_some());
    assert!(!entry_ready(&rig.rt.state));
}

#[test]
fn the_scene_shows_the_update_notice_in_the_list() {
    let rt = crate::screen_tests::nothing_touches::scene("rail-sessions-needs-update", SIZE, None);
    let notice = words_in(&rt, LIST, crate::rail::sessions::NEEDS_UPDATE);
    assert_eq!(notice.key.as_deref(), Some(NOTICE));
    assert_eq!(notice.role, "status");
    assert!(!notice.text_cut);
}

/// Captures the scene with no paired computers and a local service that
/// cannot list or start sessions.
#[test]
#[ignore = "writes a PNG and needs an off-screen GPU"]
fn capture_sessions_without_operations() {
    use rune::render::write_png;

    let out = std::path::PathBuf::from(
        std::env::var_os("SESSIONS_CAPTURE").expect("set SESSIONS_CAPTURE"),
    );
    std::fs::create_dir_all(&out).unwrap();
    let mut rt =
        crate::screen_tests::nothing_touches::scene("rail-sessions-needs-update", SIZE, None);
    let (width, height) = (SIZE.0 as u32, SIZE.1 as u32);
    let pixels = crate::screen_tests::gpu::Pictures::sized(width, height).capture(&mut rt);
    write_png(
        &out.join("sessions-without-operations.png"),
        width,
        height,
        &pixels,
    )
    .unwrap();
}
