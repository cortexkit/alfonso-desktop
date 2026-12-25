use std::num::NonZeroIsize;

use alfonso_page_view::measure_tls;
use windows::{
    Win32::UI::WindowsAndMessaging::{
        CW_USEDEFAULT, CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE,
        PeekMessageW, TranslateMessage, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    },
    core::w,
};
use wry::raw_window_handle::{RawWindowHandle, Win32WindowHandle, WindowHandle};

use super::BOUNDS;

pub(super) fn run() -> Result<i32, String> {
    // SAFETY: STATIC is a system class. The window and the message pump both
    // belong to the calling thread, and no caller-owned pointers are passed in.
    unsafe {
        let parent = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!("Page view TLS probe"),
            WS_POPUP | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            BOUNDS.width as i32,
            BOUNDS.height as i32,
            None,
            None,
            None,
            None,
        )
        .map_err(|error| error.to_string())?;
        let hwnd = NonZeroIsize::new(parent.0 as isize).ok_or("no parent HWND")?;
        let handle = WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(hwnd)));
        let code = measure_tls(handle, BOUNDS, || {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        });
        let _ = DestroyWindow(parent);
        Ok(code)
    }
}
