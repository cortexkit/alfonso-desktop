//! What a window at rest does: it draws the same again and builds no pane, and
//! mounts no more elements than it needs for what is in sight.

use std::cell::RefCell;
use std::collections::BTreeMap;

use rune::Runtime;

use crate::state::App;

/// How many elements a page may mount.
pub const MOUNTED: usize = 3_000;

thread_local! {
    static BUILDS: RefCell<BTreeMap<u64, usize>> = const { RefCell::new(BTreeMap::new()) };
}

/// Counts one build of pane `id`, called from inside its region.
pub(crate) fn built(id: u64) {
    // Rune records a region's cell reads only while it really builds the
    // region. Its debug check of a kept region calls the same closure again
    // outside that recording and throws the result away, so only a call made
    // while reads are recorded is a build that lands.
    let recording = rune::tracked::pause();
    rune::tracked::resume(recording);
    if recording > 0 {
        BUILDS.with_borrow_mut(|builds| *builds.entry(id).or_default() += 1);
    }
}

/// How many times pane `id` has been built on this thread, counting only the
/// builds that land, in a debug build as in a release build.
pub fn builds_of(id: u64) -> usize {
    BUILDS.with_borrow(|builds| builds.get(&id).copied().unwrap_or(0))
}

/// Draws the window once more with nothing changed. Returns how often a cell of
/// the app was written meanwhile, and how often a pane was built.
pub fn one_more_frame(rt: &mut Runtime<App>) -> (u64, usize) {
    let panes = rt.state.shown_panes(crate::state::FIRST);
    let count = || panes.iter().map(|(id, _)| builds_of(*id)).sum::<usize>();
    let (written, built) = (crate::shown::write_stamp(), count());
    rt.invalidate();
    rt.frame(0.);
    (crate::shown::write_stamp() - written, count() - built)
}

/// How many elements the window mounts, all of them and not only those in
/// sight.
pub fn mounted(rt: &mut Runtime<App>) -> usize {
    rt.update(|_, _| {});
    rt.frame(0.);
    rt.stats.layout_nodes
}
