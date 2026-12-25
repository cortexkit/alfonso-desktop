//! The cap on the memory the program holds.
//!
//! Every allocation, the parser's included, goes through [`Capped`], which
//! counts the bytes asked for and not yet given back. A request that would
//! take the count past [`LIMIT`] stops the program at once with the
//! [`Failure::Memory`] status. This bounds what was asked of the allocator,
//! not the memory the operating system reports for the process.

use crate::Failure;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The most bytes that may be allocated at once: 256 MiB.
pub(crate) const LIMIT: usize = 256 << 20;

/// Bytes allocated and not yet freed.
static LIVE: AtomicUsize = AtomicUsize::new(0);

/// The system allocator with every allocation counted against [`LIMIT`].
pub(crate) struct Capped;

/// The count after `more` bytes are added to `live`, if that stays within
/// `limit` without overflowing.
fn admit(live: usize, more: usize, limit: usize) -> Option<usize> {
    live.checked_add(more).filter(|total| *total <= limit)
}

/// Counts `more` bytes as live, or stops the program if they don't fit.
fn reserve(more: usize) {
    if !update(|live| admit(live, more, LIMIT)) {
        // Returning null instead would make the standard library print the
        // size it failed to get and abort, which some systems record as a
        // crash; exiting says the same with the status alone. The reply is
        // written only after all the work is done, so none of it has been
        // written yet.
        std::process::exit(i32::from(Failure::Memory as u8));
    }
}

/// Stops counting `fewer` bytes, which were counted when they were reserved.
fn release(fewer: usize) {
    // Every block was counted before it was handed out, so the count can't
    // fall below zero; if it ever would, it is left as it is rather than
    // wrapped round to a huge number.
    update(|live| live.checked_sub(fewer));
}

/// Sets the count to what `change` makes of it, unless `change` gives
/// `None`. Returns whether the count was set.
fn update(change: impl Fn(usize) -> Option<usize>) -> bool {
    let mut live = LIVE.load(Ordering::Relaxed);
    loop {
        let Some(next) = change(live) else {
            return false;
        };
        match LIVE.compare_exchange_weak(live, next, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(now) => live = now,
        }
    }
}

// SAFETY: every call is passed on to the system allocator unchanged; the
// count only decides whether the program goes on.
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        reserve(layout.size());
        // SAFETY: the caller's guarantees for `layout` hold for this call.
        let pointer = unsafe { System.alloc(layout) };
        if pointer.is_null() {
            release(layout.size());
        }
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        reserve(layout.size());
        // SAFETY: as for `alloc`. Asking the system for zeroed memory lets it
        // hand over fresh pages without writing them.
        let pointer = unsafe { System.alloc_zeroed(layout) };
        if pointer.is_null() {
            release(layout.size());
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from this allocator with `layout`, and so
        // from the system allocator.
        unsafe { System.dealloc(pointer, layout) };
        release(layout.size());
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let old_size = layout.size();
        if new_size > old_size {
            // Only the growth is new; counting the old and new blocks both
            // would stop a buffer that doubles below the cap.
            let growth = new_size - old_size;
            reserve(growth);
            // SAFETY: the caller's guarantees for `pointer`, `layout` and
            // `new_size` hold for this call.
            let moved = unsafe { System.realloc(pointer, layout, new_size) };
            if moved.is_null() {
                release(growth);
            }
            moved
        } else {
            // SAFETY: as above.
            let moved = unsafe { System.realloc(pointer, layout, new_size) };
            if !moved.is_null() {
                release(old_size - new_size);
            }
            moved
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_up_to_the_limit_and_no_further() {
        assert_eq!(admit(0, LIMIT, LIMIT), Some(LIMIT));
        assert_eq!(admit(LIMIT - 10, 10, LIMIT), Some(LIMIT));
        assert_eq!(admit(LIMIT - 10, 11, LIMIT), None);
        assert_eq!(admit(LIMIT, 1, LIMIT), None);
    }

    #[test]
    fn a_size_that_would_overflow_the_count_is_refused() {
        assert_eq!(admit(1, usize::MAX, usize::MAX), None);
        assert_eq!(admit(usize::MAX, 1, usize::MAX), None);
    }
}
