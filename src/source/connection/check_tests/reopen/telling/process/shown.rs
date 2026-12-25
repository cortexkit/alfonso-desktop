//! Windows: the message box, found and closed as another program finds a
//! window. No person sees it on a computer that only runs tests.

use super::*;
use std::ffi::c_void;

type Window = *mut c_void;

const WM_GETTEXT: u32 = 0x000D;
const WM_CLOSE: u32 = 0x0010;

#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowExW(parent: Window, after: Window, class: *const u16, title: *const u16)
    -> Window;
    fn GetWindowThreadProcessId(window: Window, process: *mut u32) -> u32;
    fn SendMessageW(window: Window, message: u32, w: usize, l: isize) -> isize;
    fn PostMessageW(window: Window, message: u32, w: usize, l: isize) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Every window of `class` in `parent`, or on the desktop when that is null.
fn windows(parent: Window, class: &str, title: Option<&str>) -> Vec<Window> {
    let class = wide(class);
    let title = title.map(wide);
    let title = title
        .as_ref()
        .map_or(std::ptr::null(), |title| title.as_ptr());
    let mut found: Vec<Window> = Vec::new();
    loop {
        let after = found.last().copied().unwrap_or(std::ptr::null_mut());
        // SAFETY: both texts end in a zero and outlive the call.
        let next = unsafe { FindWindowExW(parent, after, class.as_ptr(), title) };
        if next.is_null() || found.contains(&next) {
            return found;
        }
        found.push(next);
    }
}

/// The message boxes titled "Alfonso" that `process` shows.
fn boxes(process: u32) -> Vec<Window> {
    let mut found = windows(std::ptr::null_mut(), "#32770", Some("Alfonso"));
    found.retain(|window| {
        let mut owner = 0;
        // SAFETY: a window that has gone gives 0 and leaves `owner` alone.
        unsafe { GetWindowThreadProcessId(*window, &mut owner) };
        owner == process
    });
    found
}

/// The words in the box. Its icon is a part of the same class, without any.
fn words(shown: Window) -> String {
    windows(shown, "Static", None)
        .into_iter()
        .map(|part| {
            let mut text = vec![0u16; 1024];
            // SAFETY: the system copies at most `text.len()` units into it,
            // also from another process.
            let read =
                unsafe { SendMessageW(part, WM_GETTEXT, text.len(), text.as_mut_ptr() as isize) };
            String::from_utf16_lossy(&text[..usize::try_from(read).unwrap_or(0)])
        })
        .collect()
}

/// Runs the copy until its box shows, within its limits, sees that the box
/// stays and is the only one, closes it, and waits for the end.
#[track_caller]
fn run(case: Case) -> Quit {
    let mut quit = Quit::start(case, |_, _| {});
    let asked = quit.asked();
    let process = quit.child.id();
    let until = asked + case.answer() + SLACK;
    let shown = quit.wait("no box came", until, |_| {
        let shown = boxes(process).into_iter().next()?;
        (words(shown) == case.sentence()).then_some(shown)
    });
    // Longer than a notification may take on Linux.
    std::thread::sleep(TELLING + Duration::from_millis(500));
    assert!(quit.child.try_wait().unwrap().is_none(), "the box left");
    assert_eq!(boxes(process), [shown]);
    // SAFETY: a message to a window that has gone is refused.
    unsafe { PostMessageW(shown, WM_CLOSE, 0, 0) };
    quit.ends_by(Instant::now() + SLACK);
    quit
}

#[test]
fn one_box_says_it_until_it_is_closed_and_so_does_the_log() {
    assert_eq!(run(CASE).logged(), (1, 1));
}

#[test]
fn with_no_room_in_the_log_or_no_log_standard_error_has_the_sentence() {
    for (locked, full) in [(true, true), (false, false)] {
        let case = Case {
            locked,
            full,
            ..CASE
        };
        assert_eq!(run(case).logged(), (0, 1), "{case:?}");
    }
}

#[test]
fn nobody_reading_standard_error_holds_up_neither_the_box_nor_the_end() {
    for locked in [true, false] {
        for answered in [true, false] {
            run(Case {
                locked,
                answered,
                errors: Errors::Stuck,
                ..CASE
            });
        }
    }
}
