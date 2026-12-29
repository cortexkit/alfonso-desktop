//! When the parts of opening a linked line ran, for the timed trial in
//! `markdown_link_tests`.

use std::{cell::Cell, time::Instant};

pub(crate) enum Stage {
    Parsing,
    Parsed,
    Building,
    Built,
}

thread_local! {
    pub(super) static PROFILE: Cell<Option<[Option<Instant>; 4]>> = const { Cell::new(None) };
}

// Measure only the first draw of the linked trial, not ordinary release tests.
pub(crate) fn checkpoint(stage: Stage) {
    let Some(mut times) = PROFILE.get() else {
        return;
    };
    times[stage as usize].get_or_insert_with(Instant::now);
    PROFILE.set(Some(times));
}
