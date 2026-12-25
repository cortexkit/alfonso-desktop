use std::{process::ExitCode, thread};

use windows::{
    UI::WindowId,
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Threading::GetCurrentThreadId,
        UI::WindowsAndMessaging::{
            CW_USEDEFAULT, CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, MSG,
            PostThreadMessageW, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WS_CAPTION,
            WS_VISIBLE,
        },
    },
    core::w,
};

const PROBE_FINISHED: u32 = WM_APP + 1;

pub(super) fn run(exercise: impl FnOnce(WindowId) -> ExitCode + Send) -> ExitCode {
    // SAFETY: STATIC is a system class. The window belongs to this thread and
    // all optional creation pointers are null.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            w!("Approval Key Probe"),
            WS_CAPTION | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            420,
            120,
            None,
            None,
            None,
            None,
        )
    };
    let Ok(owner) = window else {
        eprintln!("Could not open a window for the Windows Hello prompt.");
        return ExitCode::FAILURE;
    };
    // The desktop WindowId carries the native HWND value. Creating the window
    // also gives the owner thread a message queue before the worker starts.
    let window = WindowId {
        Value: owner.0 as usize as u64,
    };
    // SAFETY: This reads the current thread's id without changing the thread.
    let owner_thread = unsafe { GetCurrentThreadId() };
    let outcome = thread::scope(|scope| {
        let worker = scope.spawn(move || {
            let _complete = NotifyOwner(owner_thread);
            exercise(window)
        });
        let completed = pump(owner);
        let result = worker.join().unwrap_or(ExitCode::FAILURE);
        if completed { result } else { ExitCode::FAILURE }
    });
    // SAFETY: The creating thread still owns the live window; the worker has finished.
    let _ = unsafe { DestroyWindow(owner) };
    outcome
}

fn pump(owner: HWND) -> bool {
    let mut message = MSG::default();
    // SAFETY: The owner thread alone receives and dispatches messages to its window.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == PROBE_FINISHED && message.hwnd.0.is_null() {
            return true;
        }
        // Keep the owner available until the worker has closed the Hello operation.
        if message.hwnd == owner && message.message == WM_CLOSE {
            continue;
        }
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    false
}

struct NotifyOwner(u32);

impl Drop for NotifyOwner {
    fn drop(&mut self) {
        // SAFETY: The owner thread and its queue outlive this scoped worker.
        let _ = unsafe { PostThreadMessageW(self.0, PROBE_FINISHED, WPARAM(0), LPARAM(0)) };
    }
}
