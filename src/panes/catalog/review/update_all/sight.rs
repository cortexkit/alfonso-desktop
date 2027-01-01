//! Tracks the parts of each access summary actually drawn inside the scroll
//! viewport. A jump to the bottom can't count for text it skipped.

use std::cell::RefCell;
use std::collections::BTreeMap;

use rune::{El, Live, Tx};

use super::{BODY_KEY, opened};
use crate::dialog::Dialog;
use crate::shown::Shown;
use crate::state::{App, InWindow};

type Rect = [f32; 4];

pub(super) struct Sight {
    viewport: Live<Rect>,
    reading: RefCell<(u64, BTreeMap<String, Passage>)>,
}

struct Passage {
    rect: Live<Rect>,
    size: [f32; 2],
    seen: Vec<(f32, f32)>,
    complete: bool,
}

impl Default for Sight {
    fn default() -> Self {
        Self {
            viewport: Live::new([0.; 4]),
            reading: RefCell::default(),
        }
    }
}

impl Default for Passage {
    fn default() -> Self {
        Self {
            rect: Live::new([0.; 4]),
            size: [0.; 2],
            seen: Vec::new(),
            complete: false,
        }
    }
}

impl Passage {
    fn first_unseen(&self) -> Option<f32> {
        let [_, y, w, h] = self.rect.get();
        if self.complete || w <= 0. || h <= 0. {
            return None;
        }
        let covered = self.seen.iter().find(|(start, _)| *start <= 0.5);
        Some(y + covered.map_or(0., |&(_, end)| end))
    }

    fn read(&mut self, [x, top, width, height]: Rect) -> bool {
        if self.complete {
            return false;
        }
        let [left, y, w, h] = self.rect.get();
        // A rewrap changes which words each band of the text contained.
        if self.size != [w, h] {
            self.size = [w, h];
            self.seen.clear();
        }
        if w <= 0. || h <= 0. || height <= 0. || left < x - 0.5 || left + w > x + width + 0.5 {
            return false;
        }
        let lo = (top - y).max(0.);
        let hi = (top + height - y).min(h);
        if lo >= hi {
            return false;
        }
        // Merge only bands that touch, not a gap jumped over by the scrollbar
        // or a focus move. A summary taller than the viewport can still be read.
        let (mut lo, mut hi) = (lo, hi);
        self.seen.retain(|&(start, end)| {
            if lo <= end && start <= hi {
                lo = lo.min(start);
                hi = hi.max(end);
                false
            } else {
                true
            }
        });
        self.seen.push((lo, hi));
        self.complete = lo <= 0.5 && hi >= h - 0.5;
        self.complete
    }
}

impl Sight {
    fn measure(&self) -> (u64, Vec<String>) {
        let viewport = self.viewport.get();
        let mut reading = self.reading.borrow_mut();
        let seen = reading
            .1
            .iter_mut()
            .filter_map(|(name, row)| {
                if row.read(viewport) {
                    Some(name.clone())
                } else {
                    None
                }
            })
            .collect();
        (reading.0, seen)
    }

    pub(super) fn page(&self, revision: u64, pending: &[&str], tx: &mut Tx) {
        let [_, top, _, height] = self.viewport.get();
        if height > 0. {
            let reading = self.reading.borrow();
            let earlier = (reading.0 == revision)
                .then(|| {
                    pending
                        .iter()
                        .filter_map(|name| reading.1.get(*name)?.first_unseen())
                        .filter(|y| *y < top - 1.)
                        .min_by(f32::total_cmp)
                })
                .flatten();
            // Tab or a scrollbar jump can leave unread words above the view.
            let step = earlier.map_or((height - 24.).max(height / 2.), |y| y - top - 8.);
            tx.scroll_by(BODY_KEY, 0., step);
        }
    }
}

pub(in crate::panes::catalog::review) fn viewport(s: &InWindow, body: El) -> El {
    let Some(opened) = opened(s, s.id()) else {
        return body;
    };
    body.drawn_rect_into(&opened.sight.viewport)
        .on_drawn_layout_tx(measure)
}

pub(in crate::panes::catalog::review) fn summary(
    s: &InWindow,
    summary: El,
    package: &str,
    revision: u64,
) -> El {
    let Some(opened) = opened(s, s.id()) else {
        return summary;
    };
    let mut reading = opened.sight.reading.borrow_mut();
    if reading.0 != revision {
        *reading = (revision, BTreeMap::new());
    }
    let passage = reading.1.entry(package.to_owned()).or_default();
    summary
        .key(format!("update-summary-{package}-{revision}"))
        .drawn_rect_into(&passage.rect)
        .on_drawn_layout_tx(measure)
}

fn measure(s: &mut App, _: Rect, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    let Some((revision, seen)) = opened(s, window).map(|opened| opened.sight.measure()) else {
        tx.live_only();
        return;
    };
    if seen.is_empty() {
        tx.live_only();
        return;
    }
    Shown::apply(&mut s.windows.get_mut(window).dialog, |dialog| {
        let Some(Dialog::UpdateAll(opened)) = dialog else {
            return false;
        };
        for name in &seen {
            opened.dialog.saw(revision, name);
        }
        true
    });
}
