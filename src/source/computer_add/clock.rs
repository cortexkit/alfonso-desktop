//! A steady clock that includes sleep. The page measures elapsed time here;
//! the wall clock is used separately for times supplied by Connected Devices.

#[cfg(target_os = "linux")]
pub(super) fn milliseconds() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // The pointer is to a writable timespec for the duration of this call.
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut time) } != 0 {
        return 0;
    }
    (time.tv_sec as u64)
        .saturating_mul(1000)
        .saturating_add((time.tv_nsec as u64) / 1_000_000)
}

#[cfg(target_os = "macos")]
pub(super) fn milliseconds() -> u64 {
    use std::sync::OnceLock;

    unsafe extern "C" {
        fn mach_continuous_time() -> u64;
        fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
    }
    static SCALE: OnceLock<[u32; 2]> = OnceLock::new();
    let &[num, den] = SCALE.get_or_init(|| {
        let mut info = [1, 1];
        // The system writes the numerator and denominator of its timebase.
        let _ = unsafe { mach_timebase_info(&mut info) };
        info
    });
    // The clock takes no arguments and returns a counter by value.
    let ticks = unsafe { mach_continuous_time() };
    let millis = u128::from(ticks) * u128::from(num) / (u128::from(den.max(1)) * 1_000_000);
    millis.min(u128::from(u64::MAX)) as u64
}

#[cfg(windows)]
pub(super) fn milliseconds() -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTickCount64() -> u64;
    }
    // The clock takes no arguments and returns a counter by value.
    unsafe { GetTickCount64() }
}
