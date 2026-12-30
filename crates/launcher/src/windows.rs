//! Windows: the open copy's windows are found by the program file their
//! process runs, and the message is the system's own message box.

use std::{
    ffi::{OsString, c_void},
    os::windows::ffi::OsStringExt as _,
    path::{Path, PathBuf},
    ptr::null_mut,
};

use crate::{
    OpenCopy,
    windows_match::{choose_window, matches_program},
};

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

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const LOCAL_APP_DATA: Guid = Guid(
    0xf1b3_2785,
    0x6fba,
    0x4fcf,
    [0x9d, 0x55, 0x7b, 0x8e, 0x7f, 0x15, 0x70, 0x91],
);

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(
        folder: *const Guid,
        flags: u32,
        token: *mut c_void,
        path: *mut *mut u16,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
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
    last_used_window(copy.program, None, None).is_some_and(present)
}

pub(crate) fn bring_alfonso_forward(program: &Path, pid: Option<u32>) -> bool {
    last_used_window(program, app_launch().as_deref(), pid).is_some_and(present)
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
/// Setup can give its own place in front directly to Alfonso.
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
        || last_used_window(program, app_launch().as_deref(), None),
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

/// The service keeps its copies in the current user's local app data. Ask
/// Windows for the known folder so an environment override cannot substitute
/// a different place for the service's files.
fn app_launch() -> Option<PathBuf> {
    let mut raw = null_mut();
    // SAFETY: the folder ID and writable output pointer live through the call.
    // A null token requests the folder of the current user.
    let status = unsafe { SHGetKnownFolderPath(&LOCAL_APP_DATA, 0, null_mut(), &raw mut raw) };
    let local = if status >= 0 && !raw.is_null() {
        // SAFETY: a successful call returned a readable, zero-terminated path.
        // Copy its code units before freeing the allocation.
        let path = unsafe {
            let len = (0..).take_while(|&index| *raw.add(index) != 0).count();
            OsString::from_wide(std::slice::from_raw_parts(raw, len))
        };
        Some(PathBuf::from(path))
    } else {
        None
    };
    // SAFETY: the Shell transfers ownership of any allocation written to
    // `raw`, even on failure. CoTaskMemFree also accepts null.
    unsafe { CoTaskMemFree(raw.cast()) };
    let data = std::fs::canonicalize(local?.join("cortexkit")).ok()?;
    Some(data.join("app-launch"))
}

fn last_used_window(program: &Path, app_launch: Option<&Path>, pid: Option<u32>) -> Option<Window> {
    let installed = std::fs::canonicalize(program).ok();
    if installed.is_none() && app_launch.is_none() {
        return None;
    }
    let mut windows = Vec::<Window>::new();
    // SAFETY: the synchronous callback only appends to this vector, which
    // outlives the call and is otherwise unused until the call returns.
    unsafe { EnumWindows(collect_window, &raw mut windows as isize) };
    let windows = windows
        .into_iter()
        .filter(|&window| is_app_window(window))
        .filter_map(|window| owner_of(window).map(|id| (window, id)));
    choose_window(windows, pid, |id| {
        program_file(id)
            .and_then(|path| std::fs::canonicalize(path).ok())
            .is_some_and(|path| matches_program(&path, installed.as_deref(), app_launch))
    })
}

unsafe extern "system" fn collect_window(window: Window, data: isize) -> i32 {
    // SAFETY: `last_used_window` passes an exclusive pointer to its vector.
    let windows = unsafe { &mut *(data as *mut Vec<Window>) };
    windows.push(window);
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

fn owner_of(window: Window) -> Option<u32> {
    let mut id = 0;
    // SAFETY: `id` lives until the call returns.
    unsafe { GetWindowThreadProcessId(window, &raw mut id) };
    (id != 0).then_some(id)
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
