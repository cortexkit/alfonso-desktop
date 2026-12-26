//! Idle time and screen lock as the host system reports them.

#[cfg(target_os = "macos")]
mod platform {
    use std::{ffi::c_void, time::Duration};

    type CFTypeRef = *const c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
        fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFTypeRef;
        static kCGWindowOwnerName: CFTypeRef;
        static kCGWindowLayer: CFTypeRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFArrayGetCount(array: CFTypeRef) -> isize;
        fn CFArrayGetValueAtIndex(array: CFTypeRef, index: isize) -> CFTypeRef;
        fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
        fn CFNumberGetValue(number: CFTypeRef, kind: isize, out: *mut c_void) -> u8;
        fn CFStringGetCString(string: CFTypeRef, buffer: *mut i8, size: isize, encoding: u32)
        -> u8;
        fn CFRelease(object: CFTypeRef);
    }

    /// How long since any input on the computer, as the window server counts
    /// it (kCGEventSourceStateHIDSystemState, kCGAnyInputEventType).
    pub fn idle_for() -> Option<Duration> {
        let seconds = unsafe { CGEventSourceSecondsSinceLastEventType(1, u32::MAX) };
        (seconds.is_finite() && seconds >= 0.).then(|| Duration::from_secs_f64(seconds))
    }

    /// Whether the screen is locked: loginwindow then draws its shield
    /// windows on screen, at layer 1999 or above. macOS 27 no longer reports
    /// the session's `CGSSessionScreenIsLocked`, so the window list is the
    /// signal. A window's owner and layer need no screen-recording permission.
    pub fn screen_locked() -> Option<bool> {
        // kCGWindowListOptionOnScreenOnly, of every window (kCGNullWindowID).
        let list = unsafe { CGWindowListCopyWindowInfo(1, 0) };
        if list.is_null() {
            return None;
        }
        let mut locked = false;
        for index in 0..unsafe { CFArrayGetCount(list) } {
            let window = unsafe { CFArrayGetValueAtIndex(list, index) };
            let layer = unsafe { CFDictionaryGetValue(window, kCGWindowLayer) };
            let owner = unsafe { CFDictionaryGetValue(window, kCGWindowOwnerName) };
            let mut level: i32 = 0;
            // kCFNumberSInt32Type.
            let read = !layer.is_null()
                && unsafe { CFNumberGetValue(layer, 3, (&raw mut level).cast()) } != 0;
            if !read || level < 1999 || owner.is_null() {
                continue;
            }
            let mut name = [0i8; 32];
            // kCFStringEncodingUTF8; a longer name doesn't fit and isn't
            // loginwindow.
            let fits = unsafe {
                CFStringGetCString(owner, name.as_mut_ptr(), name.len() as isize, 0x0800_0100)
            } != 0;
            if fits
                && unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) }.to_bytes() == b"loginwindow"
            {
                locked = true;
                break;
            }
        }
        unsafe { CFRelease(list) };
        Some(locked)
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::time::Duration;

    #[repr(C)]
    struct LastInputInfo {
        size: u32,
        time: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetLastInputInfo(info: *mut LastInputInfo) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount() -> u32;
    }

    /// How long since the session's last input, from the tick counts
    /// Windows records, which wrap after 49 days.
    pub fn idle_for() -> Option<Duration> {
        let mut info = LastInputInfo {
            size: size_of::<LastInputInfo>() as u32,
            time: 0,
        };
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return None;
        }
        let now = unsafe { GetTickCount() };
        Some(Duration::from_millis(u64::from(
            now.wrapping_sub(info.time),
        )))
    }

    /// Windows has no cheap way to tell that the screen is locked. A locked
    /// computer takes no input, so the app reports idle after two minutes.
    pub fn screen_locked() -> Option<bool> {
        None
    }
}

#[cfg(target_os = "linux")]
#[path = "presence_system/linux.rs"]
mod platform;

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod platform {
    use std::time::Duration;

    /// No other system is read, so the app never reports idle there.
    pub fn idle_for() -> Option<Duration> {
        None
    }

    /// Nor that the screen is locked.
    pub fn screen_locked() -> Option<bool> {
        None
    }
}

pub use platform::{idle_for, screen_locked};
