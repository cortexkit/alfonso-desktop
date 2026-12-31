use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::watch::Watch;
use super::{
    Board, Entry, MAIN_WINDOW, PARTS, Part, TRACK, enter, window_name, window_number, with_track,
};

/// When the stuck part below began, in milliseconds after the anchor, and
/// what the wall clock read then: 2025-12-08T17:56:57Z.
const SINCE: u64 = 2_000;
const WALL_AT_SINCE: i64 = 1_765_216_617_000;

fn word(window: u16, part: Part, since_ms: u64) -> u64 {
    Entry {
        window,
        part,
        since_ms,
    }
    .pack()
}

/// The lines a watch writes looking every `step_ms` from `from_ms` to
/// `to_ms` after the anchor while the record reads `word`. Each stack it
/// asks for is counted in `stacks`.
fn looks(
    watch: &mut Watch,
    word: u64,
    (from_ms, to_ms, step_ms): (u64, u64, u64),
    stacks: &mut usize,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut now = from_ms;
    while now <= to_ms {
        let wall = WALL_AT_SINCE + (now as i64 - SINCE as i64);
        lines.extend(watch.look(
            word,
            now,
            wall,
            None,
            &mut || {
                *stacks += 1;
                Some("AppKit+0x10 -[NSApplication run]".to_owned())
            },
            &mut || None,
        ));
        now += step_ms;
    }
    lines
}

#[test]
fn hang_lines_show_wall_time_and_the_cpu_sample_interval() {
    let mut watch = Watch::default();
    let mut look = |word, now, cpu_ms| {
        watch.look(
            word,
            now,
            WALL_AT_SINCE + (now as i64 - SINCE as i64),
            Some(Duration::from_millis(cpu_ms)),
            &mut || None,
            &mut || None,
        )
    };
    let active = word(0, Part::Outside, SINCE - 1_000);
    assert!(look(active, SINCE - 400, 2_000).is_empty());
    let poll = word(MAIN_WINDOW, Part::Poll, SINCE);
    assert!(look(poll, SINCE + 600, 2_500).is_empty());
    assert_eq!(
        look(poll, SINCE + 6_000, 7_700),
        [
            "hang: main stuck for 6.0 s (thread CPU 5.7 s of the last 6.4 s) in the app’s poll (since 2025-12-08T17:56:57.000Z)"
        ]
    );
    let resting = word(0, Part::Waiting, SINCE + 6_300);
    assert_eq!(
        look(resting, SINCE + 7_000, 7_900),
        ["hang: main moved on after 6.3 s (thread CPU 5.9 s of the last 7.4 s) in the app’s poll"]
    );
    assert!(
        !watch.needs_cpu(resting),
        "resting ticks don't read the clock"
    );
}

#[test]
fn a_stuck_poll_counts_each_producer_including_the_running_arrival() {
    use std::panic::Location;

    let board = watch_this_thread();
    let poll = enter(Part::Poll, None);
    let first = Location::caller();
    let second = Location::caller();
    crate::poll_log::arrival(first, || {});
    crate::poll_log::arrival(first, || {});
    crate::poll_log::arrival(second, || {
        let _arrivals = enter(Part::Arrivals, None);
        let current = on(board);
        let lines = Watch::default().look(
            current.pack(),
            current.since_ms + 5_000,
            WALL_AT_SINCE + 5_000,
            None,
            &mut || None,
            &mut || board.arrivals.describe(|| true),
        );
        let file = first.file().replace('\\', "/");
        assert!(lines[0].ends_with(&format!(
            "; poll arrivals: {file}:{}=2, {file}:{}=1",
            first.line(),
            second.line()
        )));
    });
    drop(poll);
    let _next = enter(Part::Poll, Some("window-2"));
    assert_eq!(board.arrivals.describe(|| true).as_deref(), Some("none"));
}

#[test]
fn the_window_thread_cpu_clock_can_be_read_from_another_thread() {
    use std::sync::mpsc::channel;

    std::thread::scope(|scope| {
        let (give_clock, read_clock) = channel();
        let (start, go) = channel();
        let (finish, done) = channel();
        let (stop, keep_alive) = channel();
        scope.spawn(move || {
            let clock = super::cpu::ThreadClock::this_thread().expect("capture thread clock");
            give_clock.send(clock).unwrap();
            go.recv().unwrap();
            let until = Instant::now() + Duration::from_millis(75);
            while Instant::now() < until {
                std::hint::spin_loop();
            }
            finish.send(()).unwrap();
            let _ = keep_alive.recv();
        });
        let clock = read_clock.recv().unwrap();
        let before = clock.read().expect("read thread CPU before work");
        start.send(()).unwrap();
        done.recv().unwrap();
        let after = clock.read().expect("read thread CPU after work");
        stop.send(()).unwrap();
        assert!(
            after.saturating_sub(before) >= Duration::from_millis(1),
            "the watched thread ran while the reader waited"
        );
    });
}

#[test]
fn a_stuck_part_is_told_at_5_15_and_60_s_and_once_when_it_moves_on() {
    let mut watch = Watch::default();
    let mut stacks = 0;
    let stuck = word(MAIN_WINDOW, Part::Present, SINCE);
    let lines = looks(
        &mut watch,
        stuck,
        (SINCE + 1_000, SINCE + 70_000, 1_000),
        &mut stacks,
    );
    let since = "(since 2025-12-08T17:56:57.000Z)";
    assert_eq!(
        lines,
        [
            format!(
                "hang: main stuck for 5.0 s in presenting to the display {since}; stack, innermost first: AppKit+0x10 -[NSApplication run]"
            ),
            format!("hang: main stuck for 15.0 s in presenting to the display {since}"),
            format!("hang: main stuck for 60.0 s in presenting to the display {since}"),
        ],
    );
    assert_eq!(stacks, 1, "only the first line samples the stack");
    // The window thread left the part 70.4 s in and went to sleep.
    let resting = word(0, Part::Waiting, SINCE + 70_400);
    let lines = looks(
        &mut watch,
        resting,
        (SINCE + 71_000, SINCE + 700_000, 1_000),
        &mut stacks,
    );
    assert_eq!(
        lines,
        ["hang: main moved on after 70.4 s in presenting to the display"]
    );
    assert_eq!(stacks, 1);
}

#[test]
fn a_part_under_5_s_writes_nothing() {
    let mut watch = Watch::default();
    let mut stacks = 0;
    let slow = word(3, Part::Layout, SINCE);
    let mut lines = looks(&mut watch, slow, (SINCE, SINCE + 4_900, 100), &mut stacks);
    let next = word(3, Part::Paint, SINCE + 4_950);
    lines.extend(looks(
        &mut watch,
        next,
        (SINCE + 5_000, SINCE + 5_000, 1),
        &mut stacks,
    ));
    // Resting is never a hang, however long it lasts.
    let resting = word(0, Part::Waiting, SINCE + 5_000);
    lines.extend(looks(
        &mut watch,
        resting,
        (SINCE + 6_000, SINCE + 3_600_000, 1_000),
        &mut stacks,
    ));
    assert_eq!(lines, Vec::<String>::new());
    assert_eq!(stacks, 0);
}

#[test]
fn a_late_look_says_once_how_long_the_part_has_lasted() {
    let mut watch = Watch::default();
    let mut stacks = 0;
    let stuck = word(0, Part::Outside, SINCE);
    let mut lines = looks(
        &mut watch,
        stuck,
        (SINCE + 3_000, SINCE + 3_000, 1),
        &mut stacks,
    );
    // The computer slept between two looks.
    lines.extend(looks(
        &mut watch,
        stuck,
        (SINCE + 75_000, SINCE + 120_000, 1_000),
        &mut stacks,
    ));
    let moved = word(MAIN_WINDOW, Part::Frame, SINCE + 121_000);
    lines.extend(looks(
        &mut watch,
        moved,
        (SINCE + 121_500, SINCE + 121_500, 1),
        &mut stacks,
    ));
    assert_eq!(
        lines,
        [
            "hang: window thread stuck for 75.0 s outside any event, between wake and sleep (since 2025-12-08T17:56:57.000Z); stack, innermost first: AppKit+0x10 -[NSApplication run]",
            "hang: window thread moved on after 121.0 s outside any event, between wake and sleep",
        ],
    );
}

#[test]
fn the_same_part_entered_again_is_a_new_stretch() {
    let mut watch = Watch::default();
    let mut stacks = 0;
    let first = word(2, Part::View, SINCE);
    let mut lines = looks(
        &mut watch,
        first,
        (SINCE + 1_000, SINCE + 6_000, 1_000),
        &mut stacks,
    );
    let again = word(2, Part::View, SINCE + 6_500);
    lines.extend(looks(
        &mut watch,
        again,
        (SINCE + 7_500, SINCE + 11_500, 1_000),
        &mut stacks,
    ));
    assert_eq!(
        lines,
        [
            "hang: window-2 stuck for 5.0 s in building the view (since 2025-12-08T17:56:57.000Z); stack, innermost first: AppKit+0x10 -[NSApplication run]",
            "hang: window-2 moved on after 6.5 s in building the view",
            "hang: window-2 stuck for 5.0 s in building the view (since 2025-12-08T17:57:03.500Z); stack, innermost first: AppKit+0x10 -[NSApplication run]",
        ],
    );
}

#[test]
fn every_part_and_window_survives_the_record() {
    for (number, &part) in PARTS.iter().enumerate() {
        assert_eq!(part as usize, number, "{part:?} is out of place in PARTS");
        for window in [0, 2, 77, MAIN_WINDOW] {
            let entry = Entry {
                window,
                part,
                since_ms: 123_456_789,
            };
            assert_eq!(Entry::unpack(entry.pack()), entry);
        }
    }
    assert_eq!(window_number(None), MAIN_WINDOW);
    assert_eq!(window_number(Some("main")), MAIN_WINDOW);
    assert_eq!(window_number(Some("window-3")), 3);
    assert_eq!(window_number(Some("window-x")), 0);
    assert_eq!(window_name(window_number(Some("main"))), "main");
    assert_eq!(window_name(window_number(Some("window-3"))), "window-3");
    assert_eq!(window_name(0), "window thread");
}

/// Makes this test's thread the watched one, writing to a board of its own.
fn watch_this_thread() -> &'static Board {
    let board: &'static Board = Box::leak(Box::new(Board::new(Instant::now())));
    TRACK.with_borrow_mut(|track| track.board = Some(board));
    board
}

fn on(board: &Board) -> Entry {
    Entry::unpack(board.word.load(Ordering::Relaxed))
}

fn entry(window: u16, part: Part, since_ms: u64) -> Entry {
    Entry {
        window,
        part,
        since_ms,
    }
}

#[test]
fn the_window_thread_writes_the_part_it_is_in_and_since_when() {
    let board = watch_this_thread();
    let at = |ms| board.anchor + Duration::from_millis(ms);
    let begin =
        |part, window, ms| with_track(|track, board| track.begin(board, part, window, at(ms)));
    let end = |part, ms| with_track(|track, board| track.end(board, part, at(ms)));
    begin(Part::Frame, 3, 10);
    assert_eq!(on(board), entry(3, Part::Frame, 10));
    begin(Part::Runtime, 3, 11);
    begin(Part::Poll, 3, 12);
    begin(Part::Arrivals, 3, 13);
    assert_eq!(on(board), entry(3, Part::Arrivals, 13));
    // Back in the part around it, from when the inner one ended.
    end(Part::Arrivals, 20);
    assert_eq!(on(board), entry(3, Part::Poll, 20));
    end(Part::Poll, 21);
    assert_eq!(on(board), entry(3, Part::Runtime, 21));
    begin(Part::View, 3, 22);
    end(Part::View, 30);
    assert_eq!(on(board), entry(3, Part::Runtime, 30));
    end(Part::Runtime, 31);
    end(Part::Frame, 40);
    assert_eq!(on(board), entry(0, Part::Waiting, 40));
    // A part that ends while one inside it is still open closes that too.
    begin(Part::Frame, 3, 50);
    begin(Part::Layout, 3, 51);
    end(Part::Frame, 60);
    assert_eq!(on(board), entry(0, Part::Waiting, 60));
    // Ending a part that isn't open changes nothing.
    begin(Part::Frame, 3, 70);
    end(Part::Paint, 80);
    assert_eq!(on(board), entry(3, Part::Frame, 70));
    assert_eq!(TRACK.with_borrow(|track| track.open), 1);
}

#[test]
fn the_app_s_own_part_lasts_until_its_guard_is_dropped() {
    let board = watch_this_thread();
    let frame_at = board.anchor + Duration::from_millis(5);
    with_track(|track, board| track.begin(board, Part::Frame, MAIN_WINDOW, frame_at));
    {
        let _poll = enter(Part::Poll, None);
        assert_eq!(on(board).part, Part::Poll);
        assert_eq!(on(board).window, MAIN_WINDOW);
    }
    assert_eq!(on(board).part, Part::Frame);
}

#[test]
fn a_thread_that_isn_t_watched_writes_nothing() {
    std::thread::spawn(|| {
        assert_eq!(enter(Part::Poll, Some("window-2")).0, None);
        assert_eq!(with_track(|_, _| ()), None);
    })
    .join()
    .unwrap();
}

#[test]
fn a_run_loop_asleep_inside_a_part_is_resting() {
    let board = watch_this_thread();
    let at = |ms| board.anchor + Duration::from_millis(ms);
    let run_loop = |part, ms| with_track(|track, board| track.run_loop(board, part, at(ms)));
    // Until the run loop's sleep is watched, its waking says nothing: the
    // thread could not be seen to rest again.
    run_loop(Part::Outside, 1);
    assert_eq!(on(board), entry(0, Part::Waiting, 0));
    TRACK.with_borrow_mut(|track| track.loop_watched = true);
    run_loop(Part::Outside, 2);
    assert_eq!(on(board), entry(0, Part::Outside, 2));
    with_track(|track, board| track.begin(board, Part::Frame, MAIN_WINDOW, at(3)));
    with_track(|track, board| track.end(board, Part::Frame, at(4)));
    assert_eq!(on(board), entry(0, Part::Outside, 4));
    // A key handler opens a dialog whose own run loop sleeps.
    with_track(|track, board| track.begin(board, Part::Key, MAIN_WINDOW, at(5)));
    run_loop(Part::Waiting, 6);
    assert_eq!(on(board), entry(0, Part::Waiting, 6));
    run_loop(Part::Outside, 7);
    with_track(|track, board| track.end(board, Part::Key, at(8)));
    assert_eq!(on(board), entry(0, Part::Outside, 8));
    run_loop(Part::Waiting, 9);
    assert_eq!(on(board), entry(0, Part::Waiting, 9));
}

#[cfg(target_os = "macos")]
mod macos;

mod event_loop;
