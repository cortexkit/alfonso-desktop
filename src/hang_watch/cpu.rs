//! A CPU clock for the window thread that the watchdog can read without
//! interrupting that thread.

#[cfg(target_os = "macos")]
pub(super) use super::macos::ThreadClock;

#[cfg(target_os = "linux")]
pub(super) use linux::ThreadClock;
#[cfg(windows)]
pub(super) use windows::ThreadClock;

#[cfg(target_os = "linux")]
mod linux {
    use std::time::Duration;

    pub(in crate::hang_watch) struct ThreadClock(libc::clockid_t);

    impl ThreadClock {
        pub(in crate::hang_watch) fn this_thread() -> Option<Self> {
            let mut clock = 0;
            // SAFETY: pthread_self names this live thread and clock is writable.
            let status = unsafe { libc::pthread_getcpuclockid(libc::pthread_self(), &mut clock) };
            (status == 0).then_some(Self(clock))
        }

        pub(in crate::hang_watch) fn read(&self) -> Option<Duration> {
            let mut time = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // SAFETY: the clock ID was returned by pthread_getcpuclockid. A
            // thread that is no longer live can make this read fail.
            let status = unsafe { libc::clock_gettime(self.0, &mut time) };
            if status != 0 {
                return None;
            }
            Some(Duration::new(
                time.tv_sec.try_into().ok()?,
                time.tv_nsec.try_into().ok()?,
            ))
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
    use std::time::Duration;

    #[derive(Default)]
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        fn ticks(self) -> u64 {
            (u64::from(self.high) << 32) | u64::from(self.low)
        }
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn OpenThread(access: u32, inherit: i32, id: u32) -> RawHandle;
        fn GetThreadTimes(
            thread: RawHandle,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }

    pub(in crate::hang_watch) struct ThreadClock(OwnedHandle);

    impl ThreadClock {
        pub(in crate::hang_watch) fn this_thread() -> Option<Self> {
            const THREAD_QUERY_LIMITED_INFORMATION: u32 = 0x0800;
            // SAFETY: the current thread is live. OpenThread gives the
            // watchdog a real owned handle, not a calling-thread pseudo-handle.
            let handle =
                unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, GetCurrentThreadId()) };
            if handle.is_null() {
                return None;
            }
            // SAFETY: a successful OpenThread transfers ownership to the caller.
            Some(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
        }

        pub(in crate::hang_watch) fn read(&self) -> Option<Duration> {
            let [mut created, mut exited, mut kernel, mut user] =
                std::array::from_fn(|_| FileTime::default());
            // SAFETY: the handle stays open and the four outputs are writable.
            let status = unsafe {
                GetThreadTimes(
                    self.0.as_raw_handle(),
                    &mut created,
                    &mut exited,
                    &mut kernel,
                    &mut user,
                )
            };
            if status == 0 {
                return None;
            }
            let nanos = kernel.ticks().checked_add(user.ticks())?.checked_mul(100)?;
            Some(Duration::from_nanos(nanos))
        }
    }
}
