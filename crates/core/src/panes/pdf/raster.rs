//! How large a picture of each page to ask the renderer for: within the
//! renderer's limits on one picture, and within the pixels one preview may
//! hold, shared fairly between its pages.
//!
//! The width a preview wants follows its zoom and pane width only (see
//! [`View::desired_width`]). Each page then gets the widest picture up to
//! that width that its shape allows within [`MAX_WIDTH`], [`MAX_HEIGHT`] and
//! [`MAX_PIXELS`], and within an equal share of [`VIEWER_PIXELS`]. The share
//! depends on how many pages the pane can show at once at this zoom, not on
//! which are in sight now, so a picture stays right as pages scroll by.

use super::{PageSize, view::View};
use std::ops::RangeInclusive;

/// The widest picture the renderer draws, in pixels.
pub const MAX_WIDTH: u32 = 4_096;

/// The tallest picture the renderer draws, in pixels.
pub const MAX_HEIGHT: u32 = 6_144;

/// The most pixels in one picture.
pub const MAX_PIXELS: u64 = 12_000_000;

/// The most pixels one preview holds at once: the pictures it shows, the
/// one it reads ahead, and those asked for that haven't been let go.
pub const VIEWER_PIXELS: u64 = 24_000_000;

/// A picture of one page to ask the renderer for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub page: usize,
    /// The width to ask for, in pixels.
    pub width: u32,
    /// The height the answer should have, give or take a row of the
    /// renderer's rounding.
    pub height: u32,
    /// The rows set aside for the answer before it is asked for: its height
    /// and a row more for rounding, but never more than [`MAX_HEIGHT`].
    pub rows: u32,
}

impl Target {
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.rows)
    }
}

/// A page whose shape gives no picture at least one pixel wide and one
/// pixel tall within [`MAX_WIDTH`], [`MAX_HEIGHT`] and [`MAX_PIXELS`]: a
/// failure of that page alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unrenderable;

/// The picture of `page` to ask for: the widest up to `desired` pixels that
/// fits the limits and whose rows fit in `allowance` pixels. Where even the
/// narrowest picture it can have needs more than `allowance`, that narrowest
/// one. A very wide page is asked for wider than `desired` where that is
/// what it takes to give it a whole row.
pub fn target(
    page: usize,
    size: PageSize,
    desired: u32,
    allowance: u64,
) -> Result<Target, Unrenderable> {
    let widths = widths(size).ok_or(Unrenderable)?;
    let (narrowest, widest) = (*widths.start(), *widths.end());
    let most = desired.clamp(narrowest, widest);
    let width = last(narrowest..=most, |width| {
        pixels(size, width).is_some_and(|pixels| pixels <= allowance)
    })
    .unwrap_or(narrowest);
    let (height, rows) = rows(size, width).ok_or(Unrenderable)?;
    Ok(Target {
        page,
        width,
        height,
        rows,
    })
}

/// The widths `size` can be drawn at: from the narrowest that gives it a
/// whole row to the widest within the limits.
fn widths(size: PageSize) -> Option<RangeInclusive<u32>> {
    let narrowest = first(1..=MAX_WIDTH, |width| exact_height(size, width) >= 1.)?;
    let widest = last(narrowest..=MAX_WIDTH, |width| {
        pixels(size, width).is_some_and(|pixels| pixels <= MAX_PIXELS)
    })?;
    Some(narrowest..=widest)
}

/// The height in pixels a picture of `size` would have at `width` pixels,
/// before any rounding.
fn exact_height(size: PageSize, width: u32) -> f64 {
    f64::from(size.height) * f64::from(width) / f64::from(size.width)
}

/// The height to expect and the rows to set aside at `width`, or none where
/// the picture would be under one row or over [`MAX_HEIGHT`].
fn rows(size: PageSize, width: u32) -> Option<(u32, u32)> {
    let exact = exact_height(size, width);
    // Also false for a height that is not a number.
    if !(exact >= 1. && exact.ceil() <= f64::from(MAX_HEIGHT)) {
        return None;
    }
    let height = exact.ceil() as u32;
    Some((height, (height + 1).min(MAX_HEIGHT)))
}

/// The pixels set aside for a picture `width` pixels wide.
fn pixels(size: PageSize, width: u32) -> Option<u64> {
    rows(size, width).map(|(_, rows)| u64::from(width) * u64::from(rows))
}

/// The first of `range` that `holds` is true for, where it is false up to
/// some point and true from there on.
fn first(range: RangeInclusive<u32>, holds: impl Fn(u32) -> bool) -> Option<u32> {
    let (mut low, mut high) = (*range.start(), *range.end() + 1);
    let end = high;
    while low < high {
        let middle = low + (high - low) / 2;
        if holds(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    (low < end).then_some(low)
}

/// The last of `range` that `holds` is true for, where it is true up to
/// some point and false from there on.
fn last(range: RangeInclusive<u32>, holds: impl Fn(u32) -> bool) -> Option<u32> {
    let start = *range.start();
    let (mut low, mut high) = (start, *range.end() + 1);
    while low < high {
        let middle = low + (high - low) / 2;
        if holds(middle) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    (low > start).then(|| low - 1)
}

/// A picture a preview holds, or one it has asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raster {
    pub page: usize,
    pub width: u32,
    /// A held picture's height, or the rows set aside for one asked for.
    pub rows: u32,
}

impl Raster {
    pub fn pixels(&self) -> u64 {
        u64::from(self.width) * u64::from(self.rows)
    }
}

impl From<Target> for Raster {
    fn from(target: Target) -> Self {
        Self {
            page: target.page,
            width: target.width,
            rows: target.rows,
        }
    }
}

/// What a preview does with its pictures next.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Pictures held to let go of.
    pub release: Vec<Raster>,
    /// Requests no longer wanted. Their rows stay set aside until the
    /// renderer's client lets them go.
    pub cancel: Vec<Raster>,
    /// Pictures to ask for, the most needed first.
    pub requests: Vec<Target>,
    /// Pages in sight, or the one after them, that no picture within the
    /// limits can show: each is a failure of its own page.
    pub unrenderable: Vec<usize>,
}

/// Plans one preview's pictures, at `scale` pixels to the point, given the
/// pictures it `held` and those `pending`, asked for and not yet let go. It
/// holds pictures only of the pages in sight and the one after them, and
/// never asks again for a page `failed` says has failed.
///
/// A page in sight keeps its picture until a replacement arrives: when the
/// pixels run short, the picture of the page after those in sight goes
/// first. When nothing asked for would ever free room, a page in sight is
/// asked for at a narrower width that fits what is left, rather than wait.
pub fn plan(
    view: &View,
    scale: f32,
    held: &[Raster],
    pending: &[Raster],
    failed: impl Fn(usize) -> bool,
) -> Plan {
    let sight = view.in_sight();
    let after = (!sight.is_empty() && sight.end < view.count()).then_some(sight.end);
    let wanted = |page: usize| sight.contains(&page) || after == Some(page);
    let desired = view.desired_width(scale);
    // An equal share for each page the pane can show at once, the page
    // after them, and one replacement on its way.
    let share = VIEWER_PIXELS / (view.most_in_sight() as u64 + 2);
    let goal = |page: usize| {
        let size = view.layout().size(page)?;
        Some((size, target(page, size, desired?, share)))
    };
    let kept: u64 = held
        .iter()
        .filter(|r| wanted(r.page))
        .map(Raster::pixels)
        .sum();
    let asked: u64 = pending.iter().map(Raster::pixels).sum();
    let mut room = VIEWER_PIXELS.saturating_sub(kept.saturating_add(asked));
    let still_wanted = |r: &Raster| {
        if !wanted(r.page) || failed(r.page) {
            return false;
        }
        let Some((size, Ok(best))) = goal(r.page) else {
            return false;
        };
        if best.width == r.width {
            return true;
        }
        // A visible page can be replacing a large picture at a smaller
        // width to free space. Recheck that choice with its own reservation
        // returned. Comparing only to the ideal width would cancel it on
        // every redraw before it could finish.
        let available = room.saturating_add(r.pixels());
        sight.contains(&r.page)
            && r.width < best.width
            && best.pixels() > available
            && target(r.page, size, best.width, available)
                .is_ok_and(|fallback| Raster::from(fallback) == *r)
    };
    let mut plan = Plan {
        release: held.iter().filter(|r| !wanted(r.page)).copied().collect(),
        cancel: pending
            .iter()
            .filter(|r| !still_wanted(r))
            .copied()
            .collect(),
        ..Plan::default()
    };
    let mut evicted = false;
    for page in sight.clone().chain(after) {
        if failed(page) {
            continue;
        }
        let Some((size, best)) = goal(page) else {
            break;
        };
        let Ok(best) = best else {
            plan.unrenderable.push(page);
            continue;
        };
        let shown = held.iter().find(|r| r.page == page);
        if shown.is_some_and(|r| r.width == best.width)
            || pending
                .iter()
                .any(|r| r.page == page && r.width == best.width)
        {
            continue;
        }
        let in_sight = sight.contains(&page);
        if !in_sight && evicted {
            // Its picture was let go just now to make room for one in sight.
            break;
        }
        if in_sight && best.pixels() > room && !evicted {
            evicted = true;
            for r in held.iter().filter(|r| Some(r.page) == after) {
                plan.release.push(*r);
                room += r.pixels();
            }
            for r in pending.iter().filter(|r| Some(r.page) == after) {
                if !plan.cancel.contains(r) {
                    plan.cancel.push(*r);
                }
            }
        }
        if best.pixels() <= room {
            room -= best.pixels();
            plan.requests.push(best);
            continue;
        }
        if in_sight && pending.is_empty() && plan.requests.is_empty() {
            // Nothing on its way will free any room, so waiting would wait
            // for ever. A narrower picture is worth asking for unless the
            // one shown is already at least as wide and no wider than wanted;
            // if it isn't, a later page in sight may still gain from one.
            if let Ok(narrower) = target(page, size, best.width, room)
                && narrower.pixels() <= room
                && !shown.is_some_and(|r| (narrower.width..best.width).contains(&r.width))
            {
                plan.requests.push(narrower);
                break;
            }
            continue;
        }
        break;
    }
    plan
}

#[cfg(test)]
mod tests;
