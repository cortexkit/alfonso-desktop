//! Windows: the open copy's windows are found by the program file their
//! process runs, and the message is the system's own message box.

use std::{
    ffi::{OsString, c_void},
    os::windows::ffi::OsStringExt as _,
    path::{Path, PathBuf},
    ptr::null_mut,
};

use crate::OpenCopy;

type Window = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(each: unsafe extern "system" fn(Window, isize) -> i32, data: isize) -> i32;
    fn GetClassNameW(window: Window, name: *mut u16, length: i32) -> i32;
    fn GetLastActivePopup(window: Window) -> Window;
    fn GetForegroundWindow() -> Window;
    fn GetWindow(window: Window, which: u32) -> Window;
    fn GetWindowLongW(window: Window, index: i32) -> i32;
    fn GetWindowThreadProcessId(window: Window, process: *mut u32) -> u32;
    fn IsIconic(window: Window) -> i32;
    fn IsWindowVisible(window: Window) -> i32;
    fn MessageBoxW(window: Window, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn SetForegroundWindow(window: Window) -> i32;
    fn ShowWindowAsync(window: Window, how: i32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> *mut c_void;
    fn QueryFullProcessImageNameW(
        process: *mut c_void,
        flags: u32,
        name: *mut u16,
        length: *mut u32,
    ) -> i32;
}

const GW_OWNER: u32 = 4;
const GWL_EXSTYLE: i32 = -20;
const WS_EX_TOOLWINDOW: u32 = 0x80;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const SW_RESTORE: i32 = 9;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
/// The class of the system's dialogs, message boxes among them.
const DIALOG_CLASS: &str = "#32770";
/// The longest path Windows gives a program file, in UTF-16 units.
const LONGEST_PATH: usize = 32_768;

/// The message box's sign for something that went wrong.
pub const MB_ICONERROR: u32 = 0x10;
const MB_ICONINFORMATION: u32 = 0x40;
const MB_SETFOREGROUND: u32 = 0x1_0000;

/// Gives the foreground to the window of `copy.program` the person used
/// last, restored if it's minimized. False when there is none, or when
/// Windows refuses this program the right to change the foreground.
pub(crate) fn bring_forward(copy: OpenCopy) -> bool {
    let Some(window) = last_used_window(copy.program) else {
        return false;
    };
    present(window)
}

fn present(window: Window) -> bool {
    // SAFETY: these take any window handle; a window that has closed since
    // makes them fail.
    unsafe {
        if IsIconic(window) != 0 {
            // Unlike ShowWindow it doesn't wait, so a copy that hangs can't
            // hold up this program.
            ShowWindowAsync(window, SW_RESTORE);
        }
        // An open dialog of that window takes the keyboard in its place;
        // without one this is the window itself.
        SetForegroundWindow(GetLastActivePopup(window)) != 0
    }
}

/// A successful first launch reports a process start, not a visible window.
/// Setup can give its own place in front directly to the installed program.
/// Never take it back if the person has gone to another application.
pub fn finish_setup(program: &Path) {
    use std::time::{Duration, Instant};
    let deadline = Instant::now() + Duration::from_secs(5);
    let foreground = || {
        // SAFETY: this reads a window handle without taking ownership of it.
        let window = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        if !window.is_null() {
            // SAFETY: pid is writable until the call returns. If the window
            // has closed, the call fails and pid stays zero.
            unsafe { GetWindowThreadProcessId(window, &raw mut pid) };
        }
        pid == std::process::id()
    };
    hand_off(
        foreground,
        || last_used_window(program),
        present,
        || {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
            true
        },
    );
}

fn hand_off<T>(
    mut foreground: impl FnMut() -> bool,
    mut find: impl FnMut() -> Option<T>,
    show: impl FnOnce(T) -> bool,
    mut wait: impl FnMut() -> bool,
) {
    while foreground() {
        if let Some(window) = find() {
            // The search can span a change of focus. One attempt is enough:
            // Windows can deny the request, and the app still opened.
            if foreground() {
                show(window);
            }
            return;
        }
        if !wait() {
            return;
        }
    }
}

#[test]
fn setup_waits_for_the_window_but_yields_to_another_app() {
    for leave in [None, Some(0), Some(1), Some(2), Some(3)] {
        let mut checks = 0;
        let mut scans = 0;
        let mut shown = None;
        hand_off(
            || {
                checks += 1;
                Some(checks - 1) != leave
            },
            || {
                scans += 1;
                (scans == 3).then_some(47)
            },
            |window| {
                shown = Some(window);
                true
            },
            || true,
        );
        assert_eq!(shown, leave.is_none().then_some(47));
        assert!(scans <= 3);
    }
    let mut scans = 0;
    hand_off(
        || true,
        || {
            scans += 1;
            None::<u32>
        },
        |_| panic!("no window"),
        || false,
    );
    assert_eq!(scans, 1);
}

pub(crate) fn tell(_program: &str, title: &str, text: &str) {
    message_box(title, text, MB_ICONINFORMATION | MB_SETFOREGROUND);
}

/// Shows the system's message box and returns once the person closed it.
pub fn message_box(title: &str, text: &str, kind: u32) {
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (text, title) = (wide(text), wide(title));
    // SAFETY: both texts end in a zero and live until the call returns, and a
    // box may have no window that owns it.
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), title.as_ptr(), kind) };
}

struct Search {
    program: PathBuf,
    found: Option<Window>,
}

fn last_used_window(program: &Path) -> Option<Window> {
    let mut search = Search {
        program: std::fs::canonicalize(program).ok()?,
        found: None,
    };
    // Windows goes through the windows from front to back, so the first match
    // is the one used last.
    // SAFETY: `look` takes the data as the `Search` it is, which outlives the
    // call.
    unsafe { EnumWindows(look, &raw mut search as isize) };
    search.found
}

/// Ends the search with 0 at the first window that fits.
unsafe extern "system" fn look(window: Window, search: isize) -> i32 {
    // SAFETY: `last_used_window` passes its own `Search`, which nothing else
    // uses during the call.
    let search = unsafe { &mut *(search as *mut Search) };
    if is_app_window(window) && program_of(window).as_ref() == Some(&search.program) {
        search.found = Some(window);
        return 0;
    }
    1
}

/// Whether `window` is one a person opens and closes. Left out are a window
/// that belongs to another one, and the invisible helper window the window
/// library keeps, which counts as visible but says that it's a tool window.
/// So is a message box standing alone: it's what an earlier second copy of
/// this same program told the person, not the app.
fn is_app_window(window: Window) -> bool {
    let mut class = [0u16; 16];
    // SAFETY: these take any window handle, and the class name is cut to the
    // length given.
    let (visible, owned, style, length) = unsafe {
        (
            IsWindowVisible(window) != 0,
            !GetWindow(window, GW_OWNER).is_null(),
            GetWindowLongW(window, GWL_EXSTYLE).cast_unsigned(),
            GetClassNameW(window, class.as_mut_ptr(), class.len() as i32),
        )
    };
    let class = String::from_utf16_lossy(&class[..usize::try_from(length).unwrap_or(0)]);
    visible && !owned && style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) == 0 && class != DIALOG_CLASS
}

/// The file of the program `window` belongs to, with links followed.
fn program_of(window: Window) -> Option<PathBuf> {
    let mut id = 0;
    // SAFETY: `id` lives until the call returns.
    unsafe { GetWindowThreadProcessId(window, &raw mut id) };
    std::fs::canonicalize(program_file(id)?).ok()
}

/// The file process `id` runs, or none where Windows doesn't say.
fn program_file(id: u32) -> Option<PathBuf> {
    let mut name = vec![0u16; LONGEST_PATH];
    let mut length = LONGEST_PATH as u32;
    // SAFETY: the handle is closed once, right after its only use, and the
    // name is written up to the length given, which the call sets to what it
    // wrote.
    let read = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return None;
        }
        let read = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &raw mut length) != 0;
        CloseHandle(process);
        read
    };
    read.then(|| OsString::from_wide(&name[..length as usize]).into())
}

/// A copy is recognised by its file, so the path Windows gives for a process
/// must be the one the program knows itself by.
#[cfg(test)]
#[test]
fn a_running_process_is_known_by_its_program_file() {
    let own = std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
    let read = program_file(std::process::id()).expect("Windows names this process's file");
    assert_eq!(std::fs::canonicalize(read).unwrap(), own);
    assert_eq!(program_file(0), None, "the idle process has no file");
}
