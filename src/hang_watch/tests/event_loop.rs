//! Rune's event-loop hook (`App::on_event_loop`) in the record, and what the
//! watching thread then logs, played on a clock the test sets.

use std::sync::atomic::Ordering;
use std::time::Duration;

use rune::EventLoopActivity::{self, Begin, End, Sleep, Wake};
use rune::FrameStage;
use rune::LoopEventKind::{Pointer, Redraw};

use super::super::watch::Watch;
use super::super::{Board, Part, TRACK, loop_activity, rest, with_track};
use super::{SINCE, entry, looks, on, watch_this_thread};

/// The hook reports `activity` `ms` after the board's anchor.
fn report(board: &Board, activity: EventLoopActivity, ms: u64) {
    loop_activity(activity, board.anchor + Duration::from_millis(ms));
}

/// What the watch logs looking every second from `from_ms` to `to_ms`
/// after the anchor, while the record stays as it is now.
fn logged(board: &Board, watch: &mut Watch, from_ms: u64, to_ms: u64) -> Vec<String> {
    let word = board.word.load(Ordering::Relaxed);
    looks(watch, word, (from_ms, to_ms, 1_000), &mut 0)
}

#[test]
fn a_loop_that_has_gone_to_sleep_is_never_told_however_long_it_rests() {
    let board = watch_this_thread();
    let mut watch = Watch::default();
    report(board, Wake, 1_000);
    report(board, Begin(Pointer), 1_010);
    report(board, End(Pointer), 1_020);
    report(board, Sleep, 1_030);
    let lines = logged(board, &mut watch, 2_000, 3_600_000);
    assert_eq!(lines, Vec::<String>::new(), "an hour at rest is no hang");
}

#[test]
fn an_event_that_lasts_is_told_by_its_kind_at_5_15_and_60_s_and_when_it_ends() {
    let board = watch_this_thread();
    let mut watch = Watch::default();
    // Two windows are open, and each one's hook hears the whole loop.
    let twice = |activity, ms| {
        report(board, activity, ms);
        report(board, activity, ms);
    };
    twice(Sleep, 500);
    twice(Wake, 1_500);
    twice(Begin(Pointer), SINCE);
    assert_eq!(
        TRACK.with_borrow(|track| track.open),
        1,
        "one event, heard by two windows' hooks, is open once"
    );
    let lines = logged(board, &mut watch, SINCE + 1_000, SINCE + 70_000);
    let since = "(since 2025-12-08T17:56:57.000Z)";
    assert_eq!(
        lines,
        [
            format!(
                "hang: window thread stuck for 5.0 s in a pointer event {since}; stack, innermost first: AppKit+0x10 -[NSApplication run]"
            ),
            format!("hang: window thread stuck for 15.0 s in a pointer event {since}"),
            format!("hang: window thread stuck for 60.0 s in a pointer event {since}"),
        ],
    );
    twice(End(Pointer), SINCE + 70_400);
    twice(Sleep, SINCE + 70_450);
    let lines = logged(board, &mut watch, SINCE + 71_000, SINCE + 700_000);
    assert_eq!(
        lines,
        ["hang: window thread moved on after 70.4 s in a pointer event"]
    );
}

#[test]
fn a_frame_stage_inside_a_redraw_event_is_named_by_its_stage() {
    let board = watch_this_thread();
    let at = |ms| board.anchor + Duration::from_millis(ms);
    let begin =
        |stage, ms| with_track(|track, board| track.begin(board, Part::of(stage), 3, at(ms)));
    let end = |stage, ms| with_track(|track, board| track.end(board, Part::of(stage), at(ms)));
    report(board, Wake, 1_000);
    report(board, Begin(Redraw), 1_500);
    begin(FrameStage::Redraw, 1_600);
    begin(FrameStage::Layout, SINCE);
    let mut watch = Watch::default();
    let lines = logged(board, &mut watch, SINCE + 1_000, SINCE + 5_000);
    assert_eq!(
        lines,
        [
            "hang: window-3 stuck for 5.0 s in layout (since 2025-12-08T17:56:57.000Z); stack, innermost first: AppKit+0x10 -[NSApplication run]"
        ],
    );
    end(FrameStage::Layout, SINCE + 5_500);
    end(FrameStage::Redraw, SINCE + 5_600);
    assert_eq!(on(board), entry(0, Part::EventRedraw, SINCE + 5_600));
    report(board, End(Redraw), SINCE + 5_700);
    assert_eq!(on(board), entry(0, Part::Outside, SINCE + 5_700));
}

#[test]
fn a_loop_asleep_inside_an_event_rests_until_that_event_ends() {
    let board = watch_this_thread();
    // Before the hook has said anything, the thread is taken to be resting.
    assert_eq!(on(board), entry(0, Part::Waiting, 0));
    report(board, Wake, 10);
    assert_eq!(on(board), entry(0, Part::Outside, 10));
    report(board, Begin(Pointer), 11);
    // The press opened a menu, whose own loop sleeps.
    report(board, Sleep, 12);
    assert_eq!(on(board), entry(0, Part::Waiting, 12));
    // An event that loop handles is work; after it, the loop rests again.
    report(board, Begin(Redraw), 13);
    assert_eq!(on(board), entry(0, Part::EventRedraw, 13));
    report(board, End(Redraw), 14);
    assert_eq!(on(board), entry(0, Part::Waiting, 14));
    // Awake again, the thread is still inside the press.
    report(board, Wake, 15);
    assert_eq!(on(board), entry(0, Part::EventPointer, 15));
    report(board, Sleep, 16);
    // The menu closed and the press ended: the loop around it is busy
    // until it goes to sleep.
    report(board, End(Pointer), 17);
    assert_eq!(on(board), entry(0, Part::Outside, 17));
    report(board, Sleep, 18);
    assert_eq!(on(board), entry(0, Part::Waiting, 18));
}

/// The last call of a quitting app is made from inside the event loop, which
/// is never returned to, and the app can wait there for some seconds more.
#[test]
fn the_wait_after_the_app_has_quit_is_no_hang() {
    let board = watch_this_thread();
    let mut watch = Watch::default();
    report(board, Wake, 1_000);
    report(board, Begin(Pointer), 1_010);
    rest();
    let lines = logged(board, &mut watch, 2_000, 3_600_000);
    assert_eq!(lines, Vec::<String>::new());
}
