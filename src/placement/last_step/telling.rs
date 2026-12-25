//! Tells the person something once every window has gone: in a message box on
//! Windows, as the launcher does, and in a desktop notification on Linux. On
//! macOS only the log has it, because nothing there comes to this.

use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(any(windows, target_os = "linux"))]
use alfonso_core::instance::APP_NAME;

/// How long the process stays for the notification and the log together. The
/// notification keeps the same limit by itself. A message box stays until the
/// person closes it.
const LIMIT: Duration = Duration::from_secs(2);

pub(crate) fn tell(sentence: String) {
    let until = Instant::now() + LIMIT;
    // The log first, in case the notification can't be shown.
    let written = write(sentence.clone());
    #[cfg(target_os = "linux")]
    crate::notifications::post_startup_failure(APP_NAME, APP_NAME, &sentence);
    #[cfg(windows)]
    show_box(&sentence);
    #[cfg(not(any(windows, target_os = "linux")))]
    drop(sentence);
    let _ = written.recv_timeout(until.saturating_duration_since(Instant::now()));
}

/// Writes the sentence to the log on a thread of its own, which nobody joins:
/// a write to a full pipe that nobody reads never ends. A word comes once the
/// line is written.
fn write(sentence: String) -> Receiver<()> {
    let (done, written) = channel();
    // If the thread can't be started, `done` is dropped and nobody waits.
    let _ = thread::Builder::new()
        .name("last-words".into())
        .spawn(move || {
            alfonso_core::log_line!("{sentence}");
            let _ = done.send(());
        });
    written
}

/// Shows the box and waits until it is closed. It gets a thread of its own,
/// since what the event loop left in this one's message queue could close it
/// at once.
#[cfg(windows)]
fn show_box(sentence: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            window: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            kind: u32,
        ) -> i32;
    }
    const MB_ICONERROR: u32 = 0x10;
    let wide = |text: &str| text.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (text, caption) = (wide(sentence), wide(APP_NAME));
    let show = move || {
        // SAFETY: both texts end in a zero and live until the call returns,
        // and a box may have no window that owns it.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                caption.as_ptr(),
                MB_ICONERROR,
            );
        }
    };
    if let Ok(shown) = thread::Builder::new().name("last-box".into()).spawn(show) {
        let _ = shown.join();
    }
}
