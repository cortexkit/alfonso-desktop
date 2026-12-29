//! Window probes for the arrival and typing tables. They never connect to a daemon.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use rune::Runtime;

use super::{busy_fleet, pane_cells, settle};
use crate::state::App;

pub(super) mod inputs;
mod quiet;
tests_in! { screens: mod there; }

pub(super) const WIDTH: u32 = 1728;
pub(super) const HEIGHT: u32 = 1080;
const CHROME: [&str; 3] = ["rail", "status", "title-bar"];
type Reads = BTreeMap<String, BTreeSet<u64>>;

#[derive(Default)]
struct Trace {
    enabled: bool,
    current: Option<(String, BTreeSet<u64>)>,
    reads: Reads,
}

thread_local! {
    static TRACE: RefCell<Trace> = RefCell::new(Trace::default());
}

pub(crate) struct Region;

// Whether Rune is recording a region's reads now. `pause` returns the
// recording depth and leaves the reads collected so far in place, so pausing
// and resuming at once only looks. In a debug build Rune builds every region
// it kept once more, to compare the result with what it kept, and throws that
// build away; it records no reads for it, so this is false there and such a
// build is not counted as the region's.
fn recording() -> bool {
    let depth = rune::tracked::pause();
    rune::tracked::resume(depth);
    depth > 0
}

pub(crate) fn region(key: &str) -> Option<Region> {
    TRACE.with_borrow_mut(|trace| {
        if !trace.enabled || !recording() {
            return None;
        }
        assert!(
            trace
                .current
                .replace((key.into(), BTreeSet::new()))
                .is_none()
        );
        Some(Region)
    })
}

pub(crate) fn read(id: u64) {
    TRACE.with_borrow_mut(|trace| {
        if let Some((_, reads)) = &mut trace.current
            && recording()
        {
            reads.insert(id);
        }
    });
}

impl Drop for Region {
    fn drop(&mut self) {
        TRACE.with_borrow_mut(|trace| {
            let (key, reads) = trace.current.take().unwrap();
            trace.reads.insert(key, reads);
        });
    }
}

fn trace() {
    TRACE.with_borrow_mut(|trace| {
        *trace = Trace {
            enabled: true,
            ..Trace::default()
        }
    });
}

fn reads() -> Reads {
    TRACE.with_borrow(|trace| trace.reads.clone())
}

fn parts(rt: &Runtime<App>) -> BTreeMap<String, String> {
    rt.state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .map(|(id, kind)| {
            (
                crate::holder::pane_key(id),
                format!("{} #{id}", kind.title()),
            )
        })
        .chain(CHROME.map(|key| (key.into(), key.into())))
        .collect()
}

const PAGES: &[&str] = &[
    "Focus",
    "Transcripts",
    "Fleet",
    busy_fleet::EIGHT_CHATS,
    busy_fleet::FOUR_BOARDS,
    busy_fleet::REARRANGED_FOCUS,
    "Rooms",
    "Usage",
    "Flows",
    "Computers",
    "Permissions",
    "Artifacts",
    "Analytics",
    "Settings",
    "Asks",
];

pub(super) use super::gpu::Pictures;

pub(super) fn crop(image: &[u8], [x, y, w, h]: [f32; 4]) -> Vec<u8> {
    let x0 = x.ceil().clamp(0., WIDTH as f32) as usize;
    let y0 = y.ceil().clamp(0., HEIGHT as f32) as usize;
    let x1 = (x + w).floor().clamp(0., WIDTH as f32) as usize;
    let y1 = (y + h).floor().clamp(0., HEIGHT as f32) as usize;
    (y0..y1)
        .flat_map(|y| {
            let start = (y * WIDTH as usize + x0) * 4;
            let end = (y * WIDTH as usize + x1.max(x0)) * 4;
            image[start..end].iter().copied()
        })
        .collect()
}

trait Frames {
    fn one_frame(
        &mut self,
        rt: &mut Runtime<App>,
        case: &str,
        page: &str,
        run: impl FnOnce(&mut Runtime<App>),
    );

    fn another_frame(
        &mut self,
        rt: &mut Runtime<App>,
        case: &str,
        page: &str,
        run: impl FnOnce(&mut Runtime<App>),
    ) {
        self.one_frame(rt, case, page, run);
    }

    /// The reply's own pane isn't shown. Compare the picture, not which
    /// regions the reply normally rebuilds when its pane is present.
    fn off_page_frame(
        &mut self,
        _rt: &mut Runtime<App>,
        _case: &str,
        _page: &str,
        _run: impl FnOnce(&mut Runtime<App>),
    ) {
    }
}
