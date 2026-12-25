//! The macOS parts, against the system itself: a real thread's stack and a
//! real run loop's sleeps and wakes.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::super::macos::{AFTER_WAITING, BEFORE_WAITING, Sampler, names, observe, sleeps, woke};
use super::super::{Entry, Part, TRACK};
use super::{on, watch_this_thread};

#[test]
fn a_sample_of_a_sleeping_thread_starts_in_the_system_call_it_sleeps_in() {
    let (send, sampler) = mpsc::channel();
    let sleeper = std::thread::spawn(move || {
        send.send(Sampler::this_thread()).unwrap();
        std::thread::sleep(Duration::from_secs(2));
    });
    let sampler = sampler.recv().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        sampler.sample(|| false).is_none(),
        "a thread that moved on gives no stack"
    );
    let frames = sampler
        .sample(|| true)
        .expect("a sample of the sleeping thread");
    let named = names(frames.as_slice());
    assert!(frames.as_slice().len() >= 3, "too few frames: {named}");
    assert!(
        named.starts_with("libsystem_kernel.dylib+"),
        "the innermost frame should be the kernel call: {named}"
    );
    sleeper.join().unwrap();
}

/// The record the run loop's timer read when it fired.
static SEEN_IN_TIMER: AtomicU64 = AtomicU64::new(0);

#[allow(non_upper_case_globals, non_snake_case)]
unsafe extern "C" {
    static kCFRunLoopDefaultMode: *const c_void;
    fn CFRunLoopGetCurrent() -> *mut c_void;
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFRunLoopTimerCreate(
        allocator: *const c_void,
        fire_date: f64,
        interval: f64,
        flags: usize,
        order: isize,
        callout: extern "C" fn(*mut c_void, *mut c_void),
        context: *mut c_void,
    ) -> *mut c_void;
    fn CFRunLoopAddTimer(run_loop: *mut c_void, timer: *mut c_void, mode: *const c_void);
    fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, after_one_source: u8) -> i32;
}

thread_local! {
    static BOARD_WORD: std::cell::Cell<Option<&'static AtomicU64>> = const { std::cell::Cell::new(None) };
}

extern "C" fn timer_fired(_: *mut c_void, _: *mut c_void) {
    if let Some(word) = BOARD_WORD.get() {
        SEEN_IN_TIMER.store(word.load(Ordering::Relaxed), Ordering::Relaxed);
    }
}

#[test]
fn the_run_loop_s_wake_is_an_event_and_its_sleep_is_rest() {
    let board = watch_this_thread();
    BOARD_WORD.set(Some(&board.word));
    TRACK.with_borrow_mut(|track| track.loop_watched = true);
    // Reads the record while the run loop sleeps between its two timers.
    let asleep = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(180));
        on(board)
    });
    // SAFETY: this thread's run loop lives as long as the thread; the timers
    // and the observers are its for the rest of the test.
    unsafe {
        let run_loop = CFRunLoopGetCurrent();
        observe(run_loop, AFTER_WAITING, isize::MIN, woke);
        observe(run_loop, BEFORE_WAITING, isize::MAX, sleeps);
        // A run loop left with no timer or source returns at once, without
        // sleeping again, so a second timer keeps it running past the first.
        for after in [0.05, 0.35] {
            let timer = CFRunLoopTimerCreate(
                std::ptr::null(),
                CFAbsoluteTimeGetCurrent() + after,
                0.,
                0,
                0,
                timer_fired,
                std::ptr::null_mut(),
            );
            CFRunLoopAddTimer(run_loop, timer, kCFRunLoopDefaultMode);
        }
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.5, 0);
    }
    let in_timer = Entry::unpack(SEEN_IN_TIMER.load(Ordering::Relaxed));
    assert_eq!(
        in_timer.part,
        Part::Outside,
        "the timers ran after the run loop woke"
    );
    assert_eq!(
        asleep.join().unwrap().part,
        Part::Waiting,
        "between its two timers the run loop slept"
    );
}
