//! The tab's first card, "How good is 100?": the switch that has 100 follow
//! the strongest model, the slider with every marked model's name and score
//! over it, what the score means, and who would do the recent delegated
//! jobs. Each mark is a button for its score. Its line stands exactly at
//! that score. Names that would touch take another tier above, and one past
//! an edge of the slider moves in while its line stays.

use alfonso_core::panes::settings::routing_page::draft::Control;
use alfonso_core::panes::settings::routing_page::tasks::{self as rules, Dial, Scale, ScaleJobs};
use alfonso_core::panes::settings::routing_page::words::{self, Names, Part};
use alfonso_core::wire::routing_page::AskedChange;
use rune::{Align, El, LiveRegion, TextStyle, col, el, row, text};

use super::super::{
    BASE, CARD_GAP, CARD_PAD_X, DOT_GAP, LEADING, SMALL, SMALL_SIZE, asks, dot, heading, part_key,
    sub, unpressable, wrapping,
};
use super::slider::{self, Look, OFF, THUMB_SIZE, along, standing};
use super::{KEY_GAP_X, KEY_GAP_Y, colour, split, takes};
use crate::palette::Palette;
use crate::panes::settings::fields;
use crate::state::{App, InWindow};
use crate::ui::scale::{RADIUS_CHIP, S2, S4, S6, S8, S10, S12, S16, TEXT};
use crate::ui::{REGULAR, SEMIBOLD};

/// The switch, the slider's parts and the lines under it, by their parts of
/// the page's keys.
pub(super) const FOLLOW: &str = "scale-follow";
pub(super) const TRACK: &str = "scale-marks";
pub(super) const LOCKED: &str = "scale-locked";
pub(super) const REFUSED: &str = "scale-refused";
pub(super) const JOBS: &str = "scale-jobs";

const SMALL_STRONG: TextStyle = TextStyle::new(SMALL_SIZE, SEMIBOLD).lh(SMALL_SIZE * LEADING);
/// What 100 means, the largest words on the card, and the heading over the
/// jobs.
const BIG_SIZE: f32 = 17.;
const BIG: TextStyle = TextStyle::new(BIG_SIZE, SEMIBOLD).lh(BIG_SIZE * LEADING);
const MINOR_SIZE: f32 = 13.5;
const MINOR: TextStyle = TextStyle::new(MINOR_SIZE, SEMIBOLD).lh(MINOR_SIZE * LEADING);

/// The room at either end of the slider's track inside the card.
const TRACK_PAD: f32 = 14.;
/// A mark's two lines: its model's name and its score.
const MARK_SIZE: f32 = 11.5;
const MARK_LINE: f32 = MARK_SIZE * 1.15;
const MARK: TextStyle = TextStyle::new(MARK_SIZE, REGULAR).lh(MARK_LINE);
const MARK_ON: TextStyle = TextStyle::new(MARK_SIZE, SEMIBOLD).lh(MARK_LINE);
const MARK_HEIGHT: f32 = 2. * MARK_LINE;
/// The widest a mark's words get. A longer name is cut short there. A screen
/// reader says all of it, and so does the line under the slider once 100
/// stands at it.
const MARK_MOST: f32 = 180.;
/// The room between a mark's words and its line, how long the line of the
/// lowest tier is, and how much higher each further tier stands.
const LINE_GAP: f32 = 3.;
const LINE_SHORT: f32 = 8.;
const TIER: f32 = 28.;
/// The least room between two marks' words on one tier, and between words
/// and a line that passes them.
const WORDS_GAP: f32 = 6.;
const LINE_CLEAR: f32 = 3.;
/// The bar of the jobs: its height and its rounding.
const JOBS_HEIGHT: f32 = 26.;
const JOBS_RADIUS: f32 = 7.;
/// The rounding of the note that stands in for a missing scale.
const NOTE_RADIUS: f32 = 10.;

/// The button of the mark of `model`, after the pane's own part.
pub(super) fn mark_part(model: &str) -> String {
    format!("mark-{model}")
}

/// The card on a page `width` wide.
pub(super) fn card(s: &InWindow, pane: u64, names: &Names, scale: Scale, width: f32) -> El {
    let p = &s.palette;
    let dial = scale.dial.map(|dial| standing(s, s.id(), dial));
    let head = row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .flex_wrap()
        .child(heading(words::SCALE, p))
        .child(el().grow(1.))
        .children(
            dial.as_ref()
                .map(|(dial, pending)| follow(s, pane, dial, *pending)),
        );
    let card = super::super::card(p)
        .key(part_key(pane, "scale"))
        .child(head)
        .child(sub(words::SCALE_ABOUT, p).mt(S2))
        .children(scale.missing.map(|why| missing(why, p)));
    let card = match &dial {
        Some((dial, pending)) => card
            .child(marked_slider(s, pane, dial, *pending, track_width(width)))
            .child(means(dial, p).mt(S10))
            .child(sub(dial.about, p).mt(S2)),
        None => card,
    };
    let total = names
        .task_row(rules::DELEGATED)
        .and_then(|task| task.jobs.as_ref())
        .map_or(0, |jobs| jobs.total);
    card.children(
        scale
            .jobs
            .map(|recent| jobs(s, pane, &recent, total).mt(S16)),
    )
}

/// The width of the slider's track on a page `width` wide: the card's room
/// inside its border, less the room at either end of the track.
fn track_width(width: f32) -> f32 {
    (width - 2. - 2. * CARD_PAD_X - 2. * TRACK_PAD).max(0.)
}

/// The switch that has 100 follow the strongest model. Its words press it
/// too.
fn follow(s: &App, pane: u64, dial: &Dial, pending: bool) -> El {
    let p = &s.palette;
    let change = AskedChange::Own(dial.follow(!dial.follows));
    let live = takes(s, &change);
    let mark = fields::switch(dial.follows, p)
        .cursor(crate::ui::hand_if(live))
        .opacity(if pending { OFF } else { 1. });
    let face = row()
        .role("switch")
        .checked(dial.follows)
        .label(words::FOLLOW)
        .gap(S8)
        .center_y()
        .radius(RADIUS_CHIP)
        .cursor(crate::ui::hand_if(live))
        .child(mark.a11y_hidden())
        .child(wrapping(words::FOLLOW, BASE, p.ink).a11y_hidden());
    if live {
        asks::asks(pane, FOLLOW, face.focusable(true).focus_on_press(), change)
    } else {
        unpressable(face, dial.locked.is_some())
            .key(part_key(pane, FOLLOW))
            .opacity(OFF)
    }
}

/// Why there are no scores to choose from, in the slider's place.
fn missing(why: &str, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .mt(CARD_GAP)
        .px(S16)
        .py(S12)
        .radius(NOTE_RADIUS)
        .fill(p.sheet_2)
        .child(wrapping(why, BASE, p.ink_2).shrink())
}

/// The marks over the slider, the words at its ends, and under them why it
/// is locked, or why routing refused the last change.
fn marked_slider(s: &InWindow, pane: u64, dial: &Dial, pending: bool, track: f32) -> El {
    let p = &s.palette;
    // Following is within every limit, so this says whether the scale takes
    // a change at all.
    let live = takes(s, &AskedChange::Own(dial.follow(true)));
    let look = Look { live, pending };
    let draft = s.data.routing_page.draft();
    let refused = draft
        .refusal(&Control::QualityScale)
        .map(|refusal| words::invalid(refusal.reason.as_ref()));
    let end = |said| wrapping(said, TEXT, p.ink_3).shrink();
    col()
        .w_full()
        .min_w(0.)
        .pt(S10)
        .child(
            row()
                .w_full()
                .px(TRACK_PAD)
                .child(marks(s, pane, dial, track)),
        )
        .child(
            row()
                .w_full()
                .px(TRACK_PAD - THUMB_SIZE / 2.)
                .child(slider::slider(s, pane, dial, track, look)),
        )
        .child(
            row()
                .w_full()
                .min_w(0.)
                .px(TRACK_PAD)
                .justify_between()
                .gap(S8)
                .child(end(words::SCALE_LOW))
                .child(end(words::SCALE_HIGH)),
        )
        .children(dial.locked.map(|why| {
            wrapping(why, SMALL, p.ink_2)
                .key(part_key(pane, LOCKED))
                .mt(S6)
        }))
        .children(refused.map(|why| {
            wrapping(why, SMALL, p.page_warning)
                .key(part_key(pane, REFUSED))
                .role("status")
                .label(why)
                .live_region(LiveRegion::Polite)
                .mt(S6)
        }))
}

/// Where a mark's words stand over a track: the mark's own place, the
/// words' left edge and width, and their tier, 0 the lowest.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placed {
    /// The mark's place in the list of marks.
    mark: usize,
    x: f32,
    left: f32,
    width: f32,
    tier: usize,
}

/// Places the words of the marks over a track `width` wide, in the order of
/// their scores. The words stand centred over their mark, or moved in from
/// an edge they would cross. They take the lowest tier, by turns the first
/// or the second, where they touch no other words and no line passes
/// through any. Where marks stand so close that every tier has a line
/// through words, they take the lowest one where the words don't touch, and
/// the line passes behind the words it crosses.
fn place(dial: &Dial, width: f32) -> Vec<Placed> {
    let mut order: Vec<usize> = (0..dial.marks.len()).collect();
    order.sort_by(|a, b| {
        let score = |at: &usize| dial.marks[*at].score.get();
        score(a).total_cmp(&score(b))
    });
    let mut placed: Vec<Placed> = Vec::new();
    for (turn, mark) in order.into_iter().enumerate() {
        let shown = &dial.marks[mark];
        let measure = |said: &str| rune::text::measure(said, &[], style(shown.on), None).0;
        let said = (measure(&shown.name).max(measure(&shown.score.to_string())) + 1.)
            .ceil()
            .min(MARK_MOST);
        let x = along(dial, shown.score) * width;
        let left = (x - said / 2.).clamp(0., (width - said).max(0.));
        let clashes = |tier: usize, other: &Placed, lines: bool| {
            let beside = |l1: f32, w1: f32, l2: f32, w2: f32, gap: f32| {
                l1 < l2 + w2 + gap && l2 < l1 + w1 + gap
            };
            (tier == other.tier && beside(left, said, other.left, other.width, WORDS_GAP))
                || (lines
                    && tier > other.tier
                    && beside(x, 0., other.left, other.width, LINE_CLEAR))
                || (lines && other.tier > tier && beside(other.x, 0., left, said, LINE_CLEAR))
        };
        // With one more tier than there are marks, one tier is always free.
        let tiers = dial.marks.len();
        let free =
            |tier: &usize, lines: bool| placed.iter().all(|other| !clashes(*tier, other, lines));
        let tier = std::iter::once(turn % 2)
            .chain(0..=tiers)
            .find(|tier| free(tier, true))
            .or_else(|| (0..=tiers).find(|tier| free(tier, false)))
            .unwrap_or(tiers);
        placed.push(Placed {
            mark,
            x,
            left,
            width: said,
            tier,
        });
    }
    placed
}

fn style(on: bool) -> TextStyle {
    if on { MARK_ON } else { MARK }
}

/// How long the line from words on `tier` down to the slider is.
fn line(tier: usize) -> f32 {
    LINE_SHORT + tier as f32 * TIER
}

/// The marks over a track `width` wide. Every line is drawn before any
/// words, so a line that has to pass words passes behind them.
fn marks(s: &App, pane: u64, dial: &Dial, width: f32) -> El {
    let p = &s.palette;
    let placed = place(dial, width);
    let tiers = placed.iter().map(|each| each.tier).max().unwrap_or(0);
    let height = line(tiers) + LINE_GAP + MARK_HEIGHT;
    let foot = |each: &Placed| height - line(each.tier);
    let lines = placed.iter().map(|each| {
        el().key(part_key(pane, &format!("mark-line-{}", each.mark)))
            .absolute(each.x - 0.5, foot(each))
            .w(1.)
            .h(line(each.tier))
            .fill(p.control_rule)
            .a11y_hidden()
    });
    let words = placed.iter().map(|each| {
        let mark = &dial.marks[each.mark];
        let ink = if mark.on { p.ink } else { p.ink_3 };
        let said = |said: &str| {
            text(said.to_owned())
                .font(style(mark.on))
                .color(ink)
                .align(Align::Center)
                .truncate()
                .w_full()
                .a11y_hidden()
        };
        let face = col()
            .absolute(each.left, foot(each) - LINE_GAP - MARK_HEIGHT)
            .w(each.width)
            .radius(RADIUS_CHIP)
            .fill(p.raised)
            .role("button")
            .label(&mark.spoken)
            .focus_selected(mark.on)
            .a11y_selected(mark.on)
            .child(said(&mark.name))
            .child(said(&mark.score.to_string()));
        let part = mark_part(&mark.model);
        let change = AskedChange::Own(Dial::set(mark.score));
        if !takes(s, &change) {
            unpressable(face, dial.locked.is_some()).key(part_key(pane, &part))
        } else if mark.on && !dial.follows {
            // It is what the scale is set to, so there is nothing to ask
            // for. It keeps the keyboard that a press on it had.
            face.key(part_key(pane, &part))
                .focusable(true)
                .cursor(crate::ui::hand_if(false))
        } else {
            let face = face.focusable(true).focus_on_press().hover_fill(p.sheet_2);
            asks::asks(pane, &part, face, change)
        }
    });
    el().key(part_key(pane, TRACK))
        .w_full()
        .h(height)
        .children(lines)
        .children(words)
}

/// What 100 asks for at the score shown.
fn means(dial: &Dial, p: &Palette) -> El {
    let (said, score) = dial.means(dial.shown);
    row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .items_baseline()
        .flex_wrap()
        .child(wrapping(said, BIG, p.ink).shrink())
        .children(score.map(|score| wrapping(score, SMALL, p.ink_3)))
}

/// Who would do the recent delegated jobs under the settings shown, out of
/// `total` jobs.
fn jobs(s: &App, pane: u64, recent: &ScaleJobs, total: u64) -> El {
    let p = &s.palette;
    let head = col()
        .key(part_key(pane, JOBS))
        .w_full()
        .min_w(0.)
        .child(wrapping(&recent.title, MINOR, p.ink));
    if recent.parts.is_empty() {
        return head;
    }
    let bar = row()
        .h(JOBS_HEIGHT)
        .mt(S8)
        .mb(S6)
        .radius(JOBS_RADIUS)
        .clip_rounded(JOBS_RADIUS);
    head.child(split(s, bar, &recent.parts, total)).child(
        row()
            .w_full()
            .min_w(0.)
            .flex_wrap()
            .gaps(KEY_GAP_Y, KEY_GAP_X)
            .children(recent.parts.iter().map(|part| named(s, part))),
    )
}

/// One part of the bar: its colour, its name, its share and its jobs.
fn named(s: &App, part: &Part) -> El {
    let p = &s.palette;
    let said = |said: String, style| wrapping(said, style, p.ink_3).a11y_hidden();
    row()
        .center_y()
        .min_w(0.)
        .shrink()
        .role("label")
        .label(part.spoken())
        .child(dot(colour(s, part)))
        .child(
            row()
                .ml(DOT_GAP)
                .min_w(0.)
                .shrink()
                .gap(S4)
                .center_y()
                .child(said(part.name.clone(), SMALL).shrink())
                .child(said(words::percent(part.percent), SMALL_STRONG))
                .child(said(format!("· {}", words::jobs(part.jobs)), SMALL)),
        )
}
