//! Dialogs opened over other dialogs. A reader, a step or a call opened
//! from inside a dialog covers it (`App::cover_with_reader`), and the
//! covered dialog is kept in its window's `covered_dialogs`
//! (`WindowState`) until the one over it closes. The window draws each
//! covered dialog, the lowest first, where it
//! stood when it was on top, each under the dimming sheet of the dialog
//! over it, so the person still sees where they came from. Only the dialog
//! on top takes presses, keys and focus. A covered one is drawn and nothing
//! more, and hidden from screen readers. A press on the part of it that
//! shows is a press outside the dialog on top, which closes that one as a
//! press outside any dialog does.
//!
//! A dialog over others stands `INSET` points in from its own place on the
//! left, the right and the top for each dialog under it, and lays itself
//! out for a window twice that much shorter, so nothing of it is cut off. A
//! dialog whose height is a share of the window's comes out shorter by that
//! share of the difference, so its bottom edge rises by less than `INSET`.
//! A dialog with none under it stands where it always has. A run's
//! transcript opened over its Runs detail is presented with that detail as
//! one: it stands where the detail stands, over it, and a dialog opened
//! over the two stands one `INSET` in. So is a Catalog review opened from a
//! computer's row of a saved result, over that result. Only where they stand counts them
//! as one; history, focus and what each dialog is stay their own.
//!
//! A covered dialog is kept between frames as a Rune region: it is built
//! again only when something it reads changes, not on every frame the
//! dialog over it or the window behind changes.

use rune::{Cx, El, el};

use super::{Dialog, draw_one};
use crate::state::{App, InWindow, Which};

/// How far a dialog over others stands in from its own place, for each
/// dialog under it.
const INSET: f32 = 24.;

/// Where one dialog stands among the dialogs drawn at once.
#[derive(Clone, Copy)]
pub(super) struct Place {
    /// How far in from its own place the dialog stands.
    pub(super) inset: f32,
    /// Whether another dialog stands over this one. A covered dialog is
    /// only drawn: it is no modal, asks for no focus, and draws no reading
    /// backdrop, history arrows or list of names.
    pub(super) covered: bool,
}

/// Draws the window's open dialog, if there is one, into `layer`, over the
/// dialogs it covers.
pub(super) fn draw(s: &InWindow, cx: &mut Cx<App>, layer: &mut Vec<El>) {
    let Some(top) = &*s.window().dialog else {
        return;
    };
    let depth = s.window().covered_dialogs.len();
    // The covered dialogs are built before the open one, the lowest first.
    // A draw records some of what it drew for the dialog's keys to read (a
    // reader's width, say), and the open dialog's record must be the one
    // left standing.
    let covered: Vec<El> = (0..depth).map(|at| covered(s, cx, at)).collect();
    let held = s.window();
    let under: Vec<&Dialog> = held
        .covered_dialogs
        .iter()
        .map(|(dialog, _)| dialog)
        .collect();
    let open = open(s, cx, top, &under, depth);
    // The open dialog comes first in the tree, so a lookup by key (a layout
    // read, a focus move) finds it before the dialogs it covers, as it would
    // if it stood alone. Those still paint beneath it, by their paint order.
    let levels = open.into_iter().chain(covered.into_iter().rev());
    layer.push(all(levels));
}

/// The holder of every level.
pub(super) fn all(levels: impl IntoIterator<Item = El>) -> El {
    el().key("dialog-levels")
        .absolute(0., 0.)
        .w_full()
        .h_full()
        .children(levels)
}

/// Draws the question in front of setup, where there is one, while setup stands
/// as the whole window rather than as a sheet. Says whether there is.
pub(crate) fn draw_over_setup(s: &InWindow, cx: &mut Cx<App>, layer: &mut Vec<El>) -> bool {
    let held = s.window();
    let asks = match &*held.dialog {
        Some(closing @ Dialog::CloseAlfonso(_)) => closing,
        _ => match super::discard::asked(held) {
            Some(question) => question,
            None => return false,
        },
    };
    let mut drawn = Vec::new();
    let place = Place {
        inset: 0.,
        covered: false,
    };
    draw_one(s, cx, asks, place, &mut drawn);
    let depth = held.covered_dialogs.len() + 1;
    layer.push(all([level(depth).children(drawn)]));
    true
}

/// The holders of the open dialog `top`, which stands over `under` at `depth`,
/// and before it that of the question in front of it, if one is asked there.
/// The dialog then is only drawn, as a covered one is.
pub(super) fn open(
    s: &InWindow,
    cx: &mut Cx<App>,
    top: &Dialog,
    under: &[&Dialog],
    depth: usize,
) -> Vec<El> {
    let mut dialogs = under.to_vec();
    dialogs.push(top);
    let question = super::discard::asked(s.window());
    let mut drawn = Vec::new();
    let place = Place {
        inset: inset(&dialogs),
        covered: question.is_some(),
    };
    draw_one(s, cx, top, place, &mut drawn);
    let holder = level(depth).children(drawn);
    let Some(question) = question else {
        return vec![holder];
    };
    dialogs.push(question);
    let mut asked = Vec::new();
    let place = Place {
        inset: inset(&dialogs),
        covered: false,
    };
    draw_one(s, cx, question, place, &mut asked);
    vec![
        level(depth + 1).children(asked),
        holder.inert().a11y_hidden().paint_order(-1),
    ]
}

/// How far the last of `dialogs`, which run from the bottom of the stack
/// up to it, stands in from its own place.
fn inset(dialogs: &[&Dialog]) -> f32 {
    let kinds: Vec<Kind> = dialogs
        .iter()
        .map(|dialog| match dialog {
            Dialog::RunDetail(_) => Kind::RunDetail,
            Dialog::RunTranscript(_) => Kind::RunTranscript,
            Dialog::CatalogReview(_) => Kind::CatalogReview,
            _ => Kind::Other,
        })
        .collect();
    INSET * depth(&kinds) as f32
}

/// What a dialog is, as far as where it stands goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    RunDetail,
    RunTranscript,
    /// A Catalog review, which a review opened from a computer's row of a
    /// saved result covers.
    CatalogReview,
    Other,
}

/// How many steps in the last of `kinds`, which run from the bottom of the
/// stack up to it, stands: one for each dialog under it, less one for each
/// run's transcript standing right over its Runs detail, and for each
/// Catalog review standing right over the saved result it was opened from,
/// each presented with the one under it as one.
fn depth(kinds: &[Kind]) -> usize {
    let under = kinds.len().saturating_sub(1);
    let together = kinds
        .windows(2)
        .filter(|pair| {
            *pair == [Kind::RunDetail, Kind::RunTranscript]
                || *pair == [Kind::CatalogReview, Kind::CatalogReview]
        })
        .count();
    under.saturating_sub(together)
}

/// The covered dialog `at` places from the bottom, drawn where it stood on
/// top and inert.
fn covered(s: &InWindow, cx: &mut Cx<App>, at: usize) -> El {
    #[cfg(test)]
    let outside = tests::read_depth();
    rune::memo::region_with(level_key(at), (), || {
        #[cfg(test)]
        tests::built(outside);
        let mut drawn = Vec::new();
        // Read inside the region, so that a change to a covered dialog
        // builds it again.
        let covered_dialogs = &s.window().covered_dialogs;
        if let Some((under, _)) = covered_dialogs.get(at) {
            let below: Vec<&Dialog> = covered_dialogs
                .iter()
                .take(at + 1)
                .map(|(dialog, _)| dialog)
                .collect();
            let place = Place {
                inset: inset(&below),
                covered: true,
            };
            draw_one(s, cx, under, place, &mut drawn);
        }
        // Below the open dialog's order of 0, and the lower ones first.
        let order = i16::try_from(at).unwrap_or(i16::MAX).saturating_sub(1_000);
        level(at)
            .inert()
            .a11y_hidden()
            .paint_order(order)
            .children(drawn)
    })
}

pub(super) fn level_key(at: usize) -> String {
    format!("dialog-level-{at}")
}

/// The key of the holder that the dialog `is` picks out is drawn in, in the
/// window `which`: that of the covered dialog it picks, or else the open
/// dialog's, above them all. Every dialog's surface is keyed `SURFACE`, and
/// a lookup by key finds the open dialog's first, so a dialog that reads
/// the layout of its own surface reads it within this holder.
pub(crate) fn level_of(s: &App, which: impl Which, is: impl Fn(&Dialog) -> bool) -> String {
    let covered = &s.windows.get(which).covered_dialogs;
    let at = covered
        .iter()
        .position(|(dialog, _)| is(dialog))
        .unwrap_or(covered.len());
    level_key(at)
}

/// The window-sized holder of the dialog `at` places from the bottom. A
/// dialog's elements sit under the same holder whether it is on top or
/// covered, so what Rune keeps for them, such as scroll offsets, stays with
/// them while a dialog covers them and after it closes, and two dialogs'
/// elements with the same key stay apart.
fn level(at: usize) -> El {
    el().key(level_key(at)).absolute(0., 0.).w_full().h_full()
}

#[cfg(test)]
pub(super) mod tests {
    use std::cell::Cell;

    use super::{Kind, depth};

    /// A run’s transcript over its detail, and a Catalog review over the
    /// result it was opened from, stand where the one under it stands,
    /// and what opens over the two stands one step in; every other stack
    /// counts each dialog under the one on top.
    #[test]
    fn a_runs_transcript_over_its_detail_stands_as_one_with_it() {
        use Kind::{CatalogReview, Other, RunDetail, RunTranscript};
        for (kinds, steps) in [
            (&[RunDetail][..], 0),
            (&[CatalogReview, CatalogReview], 0),
            (&[CatalogReview, CatalogReview, Other], 1),
            (&[RunDetail, RunTranscript], 0),
            (&[RunDetail, RunTranscript, Other], 1),
            (&[RunDetail, RunTranscript, Other, Other], 2),
            (&[Other, Other], 1),
            (&[RunDetail, Other], 1),
            (&[RunTranscript, RunDetail], 1),
            (&[Other, RunDetail, RunTranscript], 1),
        ] {
            assert_eq!(depth(kinds), steps, "{kinds:?}");
        }
    }

    thread_local! {
        static BUILDS: Cell<usize> = const { Cell::new(0) };
    }

    /// How deep Rune is in recording reads. A region's own build records
    /// them one level deeper than its caller; Rune's debug check of a kept
    /// region builds it again at its caller's level and throws it away.
    pub(super) fn read_depth() -> u32 {
        let recording = rune::tracked::pause();
        rune::tracked::resume(recording);
        recording
    }

    /// Counts a build of a covered dialog that lands, called from inside
    /// its region with the recording depth of the region's caller.
    pub(super) fn built(outside: u32) {
        if read_depth() > outside {
            BUILDS.set(BUILDS.get() + 1);
        }
    }

    /// How many builds of a covered dialog have landed on this thread.
    pub(crate) fn builds() -> usize {
        BUILDS.get()
    }
}
