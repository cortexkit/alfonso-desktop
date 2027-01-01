//! Windows puts a new program's window in front only when the program that is
//! in front allows it. The copy that follows this one is started by CortexKit's
//! service, which nobody has in front, so its window would open behind
//! whatever else is open.

/// Allows the copy that opens in this one's place to come to the front. Only
/// for a quit in which the person was in one of this copy's windows. Windows
/// takes it back as soon as they use another program, so the new window
/// doesn't come in front of that.
pub(super) fn hand_on() {
    #[cfg(any(test, feature = "test-support"))]
    HANDED_ON.set(HANDED_ON.get() + 1);
    #[cfg(all(windows, not(any(test, feature = "test-support"))))]
    {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn AllowSetForegroundWindow(process: u32) -> i32;
        }
        // The next copy has no process yet, so none can be named.
        const ASFW_ANY: u32 = u32::MAX;
        // SAFETY: the call takes no pointer.
        if unsafe { AllowSetForegroundWindow(ASFW_ANY) } == 0 {
            alfonso_core::log_line!("Windows may open the next copy behind other windows");
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    /// How often this thread's app would have allowed it.
    pub(crate) static HANDED_ON: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}
