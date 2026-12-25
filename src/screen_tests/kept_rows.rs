//! Counts the indexed row builders reached by an unrelated window commit.

use std::cell::Cell;

use super::{pane_cells, settle};
use crate::state::App;
use rune::Runtime;

const FRAMES: usize = 8;

#[derive(Clone, Copy)]
pub(crate) enum List {
    AskReplies,
    Asks,
    Chat,
    Board,
    Commands,
    DeviceAccess,
    DocumentFormattedComparison,
    DocumentSource,
    DocumentSourceComparison,
    Fleet,
    Permissions,
    Room,
    Settings,
}

thread_local! {
    static ROWS: [Cell<usize>; List::Settings as usize + 1] = const { [const { Cell::new(0) }; List::Settings as usize + 1] };
    static REGIONS: [Cell<(usize, usize)>; List::Settings as usize + 1] = const { [const { Cell::new((0, 0)) }; List::Settings as usize + 1] };
}

impl List {
    pub(crate) fn built(self) {
        ROWS.with(|counts| {
            let count = &counts[self as usize];
            count.set(count.get() + 1);
        });
    }

    pub(crate) fn read_depth() -> u32 {
        let recording = rune::tracked::pause();
        rune::tracked::resume(recording);
        recording
    }

    /// Rune starts a read recorder for a new region. Its debug check of a
    /// kept region instead runs at whatever depth the caller was already at.
    pub(crate) fn region_built(self, enclosing_depth: u32) {
        let new_recorder = Self::read_depth() > enclosing_depth;
        REGIONS.with(|counts| {
            let count = &counts[self as usize];
            let (calls, builds) = count.get();
            count.set((calls + 1, builds + usize::from(new_recorder)));
        });
    }

    fn region_counts(self) -> (usize, usize) {
        REGIONS.with(|counts| counts[self as usize].get())
    }

    pub(crate) fn count(self) -> usize {
        ROWS.with(|counts| counts[self as usize].get())
    }

    pub(crate) fn measure(self, rt: &mut Runtime<App>, name: &str, pane: Option<u64>) -> Sample {
        measure(rt, name, pane, |_| self.count())
    }
}

pub(crate) struct Sample {
    pub(crate) rows: [usize; FRAMES],
    pane_builds: [usize; FRAMES],
    list_builds: [usize; FRAMES],
}

impl Sample {
    #[track_caller]
    pub(crate) fn assert_kept(self) {
        self.assert_rows_kept();
        assert_eq!(
            self.pane_builds, [0; FRAMES],
            "pane builds per unrelated commit"
        );
    }

    #[track_caller]
    pub(crate) fn assert_list_kept(&self) {
        assert_eq!(
            self.list_builds, [0; FRAMES],
            "list-region builds per unrelated commit"
        );
    }

    #[track_caller]
    pub(crate) fn assert_rows_kept(&self) {
        assert_eq!(self.rows, [0; FRAMES], "row builds per unrelated commit");
    }
}

/// Asks for real commits by changing a title-bar cell, without invalidating
/// the pane or moving its viewport. The extra commit before sampling lets
/// Rune record which rows and layout nodes it can reuse from the first draw.
#[track_caller]
pub(crate) fn measure(
    rt: &mut Runtime<App>,
    name: &str,
    pane: Option<u64>,
    rows: impl Fn(&App) -> usize,
) -> Sample {
    measure_list(rt, name, pane, None, rows)
}

#[track_caller]
pub(crate) fn measure_list(
    rt: &mut Runtime<App>,
    name: &str,
    pane: Option<u64>,
    list: Option<List>,
    rows: impl Fn(&App) -> usize,
) -> Sample {
    settle(rt, 12);
    let tick = |rt: &mut Runtime<App>| {
        let before = pane_cells::chrome_builds("title-bar");
        rt.update(|s, _| *s.notifications_off = !*s.notifications_off);
        rt.frame(0.);
        assert!(pane_cells::chrome_builds("title-bar") > before);
    };
    tick(rt);
    let mut landed = [0; FRAMES];
    let mut calls = [0; FRAMES];
    let mut list_calls = [0; FRAMES];
    let mut list_builds = [0; FRAMES];
    let built = std::array::from_fn(|frame| {
        let before = rows(&rt.state);
        let builds_before = pane.map(pane_cells::builds_of);
        let list_before = list.map(List::region_counts);
        let (panes, _) = pane_cells::record_frame(rt, tick);
        if let Some((pane, before)) = pane.zip(builds_before) {
            landed[frame] = pane_cells::builds_of(pane) - before;
            calls[frame] = panes
                .into_iter()
                .filter(|((id, _), _)| *id == pane)
                .map(|(_, count)| count)
                .sum();
        }
        if let Some((list, (calls, builds))) = list.zip(list_before) {
            let (next_calls, next_builds) = list.region_counts();
            list_calls[frame] = next_calls - calls;
            list_builds[frame] = next_builds - builds;
        }
        rows(&rt.state) - before
    });
    println!("{name}: rows {built:?}, pane calls {calls:?}, pane builds {landed:?}");
    if list.is_some() {
        println!("{name}: list-region calls {list_calls:?}, list-region builds {list_builds:?}");
    }
    Sample {
        rows: built,
        pane_builds: landed,
        list_builds,
    }
}
