//! The models a task may use, each with its plan, how far it reaches, what
//! it really gets and its rule. The ones routing never picks by itself fold
//! away behind a button, where each is found again with the same choice.
//!
//! There can be hundreds of them, so only the lines near sight are built.

use std::rc::Rc;

use alfonso_core::panes::settings::ABSENT;
use alfonso_core::panes::settings::routing_page::tasks::{Line, Models};
use alfonso_core::panes::settings::routing_page::words;
use alfonso_core::wire::routing_page::Number;
use rune::{El, GrowthSpec, col, el, row, text};

use super::super::{DOT, DOT_GAP, SMALL, STRONG, dot, heading, part_key, sub, tint, wrapping};
use super::control::field;
use super::picker::{self, What};
use super::{COLUMN_GAP, NAME_WIDTH, RULE_WIDTH, Room};
use crate::panes::settings::{fields, views, views_mut};
use crate::source::routing_page::presses;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{META, S6, S8, S12, S16};

/// The least height of a line, and what one is taken for before it is
/// built.
const LINE: f32 = 52.;
/// A track's height and rounding, and how strong the part a model is good
/// enough for is against the part it gets.
const TRACK: f32 = 18.;
const TRACK_RADIUS: f32 = 5.;
const REACH: f32 = 0.22;
/// The outline of what a model would reach that routing never picks.
const DASH: f32 = 3.;
/// Past this difficulty there is no room for the words about a reach beside
/// it, so its number stands at the end inside it.
const INSIDE: f64 = 75.;
/// How many difficulties the solid part takes at least to hold that number.
const HOLDS_NUMBER: f64 = 12.;
/// The line that marks the difficulty being tried, and its strength.
const MARK: f32 = 1.5;
const MARK_STRENGTH: f32 = 0.55;

/// The button that shows the models routing never picks by itself.
pub(super) const FOLD: &str = "fold";

/// The rule of a model, by its part of the page's keys.
pub(super) fn rule_part(model: &str) -> String {
    format!("rule-{model}")
}

/// Where a line's rule is for, and what is drawn beside it.
#[derive(Clone)]
pub(super) struct Shows {
    pub window: WindowId,
    pub pane: u64,
    pub room: Room,
    /// The task's name.
    pub name: String,
    /// Whether the models' tracks are drawn. Difficulty decides nothing for
    /// reviewers.
    pub tracks: bool,
    /// The difficulty being tried.
    pub at: Option<u32>,
}

/// The lines of the models routing may pick, and the fold with the rest.
pub(super) fn list(s: &InWindow, shows: &Shows, models: Models) -> El {
    let p = &s.palette;
    let Shows { window, pane, .. } = *shows;
    let open = views(s, window).routing_page.task_page.fold_open;
    let hidden = models.fold.len();
    let return_focus = (!open)
        .then(|| picker::folded_pick(s, window, &models))
        .flatten();
    let toggle = move |s: &mut App, _: &mut rune::Tx| {
        presses::pressed(s, window);
        let own = &mut views_mut(s, window).routing_page.task_page;
        own.fold_open = !own.fold_open;
    };
    let fold = (hidden > 0).then(|| {
        let said = if open {
            words::HIDE.to_owned()
        } else {
            words::show_models(hidden)
        };
        let button = fields::command(p, &said, Weight::Plain, Size::Form, true).expanded(open);
        row()
            .w_full()
            .min_w(0.)
            .mt(S16)
            .gap(S12)
            .center_y()
            .flex_wrap()
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .child(heading(words::NOT_PICKED, p))
                    .child(sub(words::NOT_PICKED_ABOUT, p)),
            )
            .child(fields::activate(button, part_key(pane, FOLD), toggle))
    });
    col()
        .w_full()
        .min_w(0.)
        .children((!models.allowed.is_empty()).then(|| lines(shows, "allowed", models.allowed)))
        .children(fold)
        .children(return_focus.map(|anchor| {
            let anchor = anchor.to_owned();
            let fold = part_key(pane, FOLD);
            el().key(format!("{anchor}-moved-into-fold"))
                .absolute(0., 0.)
                .size(0., 0.)
                .a11y_hidden()
                .on_mount(move |s: &mut App, tx| picker::focus_fold(s, window, &anchor, &fold, tx))
        }))
        .children((open && hidden > 0).then(|| lines(shows, "folded", models.fold).mt(S8)))
}

fn lines(shows: &Shows, name: &str, models: Vec<Line>) -> El {
    let (models, shows) = (Rc::new(models), shows.clone());
    let (keys, pane, folded) = (models.clone(), shows.pane, name == "folded");
    col()
        .key(part_key(pane, name))
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            models.len(),
            LINE,
            move |_: &App, at| part_key(pane, &format!("line-{}", keys[at].model)).into(),
            move |s, at| line(s, &shows, &models[at], at > 0, folded),
        )
}

fn line(s: &App, shows: &Shows, line: &Line, below: bool, folded: bool) -> El {
    let p = &s.palette;
    let colour = tint(s, &line.model);
    let about: Vec<&str> = [
        Some(line.plan.as_str()),
        line.sign_ins.as_deref(),
        line.pays,
    ]
    .into_iter()
    .flatten()
    .collect();
    let name = col()
        .min_w(0.)
        .child(
            row()
                .min_w(0.)
                .gap(DOT_GAP)
                .center_y()
                .child(dot(colour).shrink_by(0.))
                .child(wrapping(line.name.as_str(), STRONG, p.ink).shrink()),
        )
        .child(wrapping(about.join(" \u{b7} "), SMALL, p.ink_3).ml(DOT + DOT_GAP));
    let rule = field(
        s,
        shows.window,
        shows.pane,
        &rule_part(&line.model),
        &line.rule,
        |value| words::cell_spoken(&line.name, &shows.name, value, false, None),
        What::Rule(line.model.clone()),
    );
    let (window, anchor) = (shows.window, part_key(shows.pane, &rule_part(&line.model)));
    let rule = rule.on_focus_within_change(move |s: &mut App, within, _: &mut rune::Tx| {
        if !within {
            picker::left_rule(s, window, &anchor);
        }
    });
    let track = shows.tracks.then(|| track(s, shows, line, folded));
    let face = if shows.room.narrow {
        col()
            .gap(S8)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(COLUMN_GAP)
                    .center_y()
                    .child(name.grow(1.).shrink())
                    .child(rule.w(RULE_WIDTH).shrink_by(0.)),
            )
            .children(track)
            .py(S8)
    } else {
        let name = if shows.tracks {
            name.w(NAME_WIDTH).shrink_by(0.)
        } else {
            name.grow(1.).shrink()
        };
        row()
            .gap(COLUMN_GAP)
            .items_stretch()
            .child(name.justify_center().py(S6))
            .children(track.map(|track| track.w(0.).grow(1.).shrink()))
            .child(rule.w(RULE_WIDTH).shrink_by(0.).justify_center().py(S6))
    };
    let face = face
        .role("group")
        .label(line.name.as_str())
        .w_full()
        .min_w(0.)
        .min_h(LINE);
    if below {
        face.border_sides([1., 0., 0., 0.], p.rule).border_layout()
    } else {
        face
    }
}

/// How far a model reaches, and the parts of it that it really gets, on a
/// line from the easiest job to the hardest.
fn track(s: &App, shows: &Shows, line: &Line, folded: bool) -> El {
    let p = &s.palette;
    let colour = tint(s, &line.model);
    let ground = el()
        .w_full()
        .h(TRACK)
        .radius(TRACK_RADIUS)
        .clip_rounded(TRACK_RADIUS)
        .fill(p.sheet_2);
    let reach = line.reach.map(|reach| {
        let face = el().h_full().w_frac(share(reach)).radius(TRACK_RADIUS);
        let face = if folded {
            face.border(1., p.ink_4).border_dash(DASH, DASH)
        } else {
            face.fill(colour.alpha(REACH))
        };
        over().child(face)
    });
    let gets = line.gets.iter().map(|(from, to)| {
        // Both limits are inside, so a part starts where the one before it
        // ends.
        let start = share_of(from.get() - 1.);
        over()
            .child(el().w_frac(start))
            .child(el().h_full().w_frac(share(*to) - start).fill(colour))
    });
    let reaches = line.reach.map(words::up_to);
    let said = reaches.clone().unwrap_or_else(|| words::NOT_KNOWN.into());
    let label = |ink| {
        let shown = reaches.clone().unwrap_or_else(|| ABSENT.to_owned());
        text(shown).font(META).color(ink).nowrap().px(S6)
    };
    let label = match line.reach {
        Some(reach) if reach.get() > INSIDE => {
            let solid = !folded
                && line.gets.last().is_some_and(|(from, to)| {
                    to.get() >= reach.get() && to.get() - from.get() >= HOLDS_NUMBER
                });
            let ink = if solid { p.ink_on(colour) } else { p.ink_2 };
            over().center_y().child(
                row().w_frac(share(reach)).justify_end().child(
                    text(reach.to_string())
                        .font(META)
                        .color(ink)
                        .nowrap()
                        .px(S6),
                ),
            )
        }
        Some(reach) => over()
            .center_y()
            .child(el().w_frac(share(reach)))
            .child(label(p.ink_3)),
        None => over().center_y().child(label(p.ink_3)),
    };
    let track = ground
        .children(reach)
        .children(gets)
        .child(label)
        .role("img")
        .label(format!("{}: {said}", line.name));
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .child(track)
        .children(shows.at.map(|at| mark(s, at)))
}

/// A layer over the whole of what it stands in.
pub(super) fn over() -> El {
    row().pin(Some(0.), Some(0.), Some(0.), Some(0.))
}

/// The upright line at the difficulty being tried.
pub(super) fn mark(s: &App, at: u32) -> El {
    let line = el()
        .pin(Some(-MARK / 2.), Some(0.), None, Some(0.))
        .w(MARK)
        .fill(s.palette.ink.alpha(MARK_STRENGTH));
    over()
        .child(el().w_frac(share_of(at.into())))
        .child(el().w(0.).h_full().child(line))
        .a11y_hidden()
        .inert()
}

/// Where a difficulty stands between the easiest and the hardest.
fn share(difficulty: Number) -> f32 {
    share_of(difficulty.get())
}

fn share_of(difficulty: f64) -> f32 {
    (difficulty / 100.).clamp(0., 1.) as f32
}
