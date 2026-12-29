//! A task routing picks the models for: its recent jobs by difficulty, a
//! job to try with who would get it, the models, and what happens when none
//! is good enough.
//!
//! The job tried is this window's own. It changes nothing: routing is only
//! asked who would get it under the settings shown
//! ([`crate::source::routing_page::jobs`]).

use alfonso_core::panes::settings::routing_page::simulation::{Answer, DIFFICULTY, passed_over};
use alfonso_core::panes::settings::routing_page::tasks::{Automatic, Bar, Control, Recent};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::Task;
use rune::{El, col, el, row, text};
use rune_kit::Slider;

use super::super::{
    BASE, DOT_GAP, SMALL, STRONG, card, dot, heading, part_key, sub, tint, wrapping,
};
use super::control::segments;
use super::models::{self, Shows, mark};
use super::{COLUMN_GAP, NAME_WIDTH, RULE_WIDTH, Room, try_again};
use crate::panes::settings::{views, views_mut};
use crate::source::routing_page::jobs::{Job, Tried};
use crate::source::routing_page::presses;
use crate::state::{App, InWindow, WindowId};
use crate::ui::scale::{BODY, RADIUS_CARD, S2, S4, S8, S12, S16, TEXT};

/// The bars: their room, the tallest one, the least that shows for any job,
/// the room between two and the rounding at their top.
const BARS: f32 = 92.;
const TALLEST: f32 = 84.;
const LEAST: f32 = 2.;
const BAR_GAP: f32 = 2.;
const BAR_RADIUS: f32 = 3.;
/// How strong the colour is of jobs that no model takes.
const NOBODY: f32 = 0.35;
/// The slider's height, and how far its knob's middle stands in from its
/// ends. It reaches that far past the bars, so the knob's middle is right
/// under the difficulty it stands for.
const SLIDER: f32 = 24.;
const KNOB: f32 = 9.;
/// The room inside the box with who gets the job.
const BOX_PAD_X: f32 = 16.;
const BOX_PAD_Y: f32 = 14.;
/// The least width the words before a choice keep before the choice goes
/// under them.
const WORDS_LEAST: f32 = 230.;

/// The slider, and Try again beside an answer that didn't come.
pub(super) const DIFFICULTY_PART: &str = "difficulty";
pub(super) const AGAIN: &str = "job-again";
/// The two choices under the models.
pub(super) const BELOW_BAR: &str = "below-bar";
pub(super) const SPEED: &str = "speed";

pub(super) fn body(
    s: &InWindow,
    pane: u64,
    room: Room,
    names: &Names,
    task: &Task,
    automatic: Automatic,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let at = views(s, window).routing_page.task_page.difficulty();
    let at = automatic.tries.then_some(at);
    let tried = s.data.routing_page.tried(window);
    let shows = Shows {
        window,
        pane,
        room,
        name: names.task(&task.id),
        tracks: true,
        at,
    };
    let no_jobs = (automatic.recent == Recent::NoJobs)
        .then(|| wrapping(words::NO_RECENT_JOBS, SMALL, p.ink_3).mt(S8));
    let who = card(p)
        .child(heading(words::WHO_GETS_WHICH, p))
        .child(sub(automatic.about, p))
        .children(no_jobs)
        .children(chart(s, pane, room, &automatic.bars, at, tried))
        .children(tried.and_then(|tried| verdict(s, pane, names, tried)))
        .child(models::list(s, &shows, automatic.models).mt(S12));
    let choices = [(automatic.below_bar, BELOW_BAR), (automatic.speed, SPEED)];
    let choices: Vec<El> = choices
        .into_iter()
        .filter_map(|(control, part)| Some(choice(s, pane, part, &control?)))
        .collect();
    let more = (!choices.is_empty()).then(|| {
        let last = choices.len() - 1;
        card(p).gap(S12).children(
            choices
                .into_iter()
                .enumerate()
                .flat_map(move |(at, choice)| {
                    let rule = (at < last).then(|| el().w_full().h(1.).fill(p.rule));
                    std::iter::once(choice).chain(rule)
                }),
        )
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(super::super::CARD_GAP)
        .child(who)
        .children(more)
}

/// One of the two choices under the models, after what it is about.
fn choice(s: &App, pane: u64, part: &str, control: &Control) -> El {
    let p = &s.palette;
    let (name, about) = if part == SPEED {
        (words::SPEED, words::SPEED_ABOUT)
    } else {
        (words::BELOW_BAR, words::BELOW_BAR_ABOUT)
    };
    row()
        .w_full()
        .min_w(0.)
        .gaps(S8, S16)
        .center_y()
        .flex_wrap()
        .child(
            col()
                .w(0.)
                .grow(1.)
                .shrink()
                .min_w(WORDS_LEAST)
                .child(wrapping(name, STRONG, p.ink))
                .child(wrapping(about, SMALL, p.ink_3))
                .children(
                    (control.apart.as_ref()).map(|apart| wrapping(apart.clone(), SMALL, p.ink_2)),
                ),
        )
        .child(segments(s, pane, part, name, control))
}

/// The recent jobs by difficulty, and under them the slider that tries one.
/// Both stand over the models' tracks, with the same ends. None where
/// routing gives neither.
fn chart(
    s: &InWindow,
    pane: u64,
    room: Room,
    bars: &[Bar],
    at: Option<u32>,
    tried: Option<Tried>,
) -> Option<El> {
    let p = &s.palette;
    if bars.is_empty() && at.is_none() {
        return None;
    }
    // Between the columns of the models' names and rules.
    let between = |before: Option<El>, middle: El| {
        if room.narrow {
            return col().w_full().min_w(0.).children(before).child(middle);
        }
        row()
            .w_full()
            .min_w(0.)
            .gap(COLUMN_GAP)
            .center_y()
            .child(row().w(NAME_WIDTH).shrink_by(0.).children(before))
            .child(middle.w(0.).grow(1.).shrink())
            .child(el().w(RULE_WIDTH).shrink_by(0.))
    };
    let try_one = at.map(|at| {
        let ends = row()
            .w_full()
            .min_w(0.)
            .justify_between()
            .gap(S4)
            .a11y_hidden()
            .children(
                words::DIFFICULTIES
                    .iter()
                    .map(|said| text(*said).font(TEXT).color(p.ink_3).nowrap()),
            );
        let off = tried.is_none_or(|tried| tried.off);
        between(
            Some(wrapping(words::DRAG_TO_TRY, SMALL, p.ink_3)),
            col()
                .w_full()
                .min_w(0.)
                .child(slider(s, pane, at, off))
                .child(ends),
        )
    });
    let bars = (!bars.is_empty()).then(|| between(None, bars_of(s, pane, bars, at)));
    Some(
        col()
            .w_full()
            .min_w(0.)
            .mt(S12)
            .children(bars)
            .children(try_one),
    )
}

/// The bars, each as high as its jobs are many against the fullest one.
fn bars_of(s: &App, pane: u64, bars: &[Bar], at: Option<u32>) -> El {
    let p = &s.palette;
    let most = bars.iter().map(Bar::height).max().unwrap_or(0).max(1) as f32;
    let drawn = bars.iter().enumerate().map(|(at, bar)| {
        let last = bar.parts.len().saturating_sub(1);
        // The first part served stands at the foot.
        let parts = bar
            .parts
            .iter()
            .enumerate()
            .rev()
            .map(|(part, (model, jobs))| {
                let colour = match model {
                    Some(model) => tint(s, model),
                    None => p.danger.alpha(NOBODY),
                };
                let face = el()
                    .w_full()
                    .h((*jobs as f32 / most * TALLEST).max(LEAST))
                    .shrink_by(0.)
                    .fill(colour);
                if part == last {
                    face.radius(BAR_RADIUS)
                } else {
                    face
                }
            });
        col()
            .key(part_key(pane, &format!("bar-{at}")))
            .role("img")
            .label(bar.spoken.as_str())
            .help(bar.spoken.as_str())
            .w(0.)
            .grow(1.)
            .h_full()
            .justify_end()
            .children(parts)
    });
    row()
        .w_full()
        .min_w(0.)
        .h(BARS)
        .gap(BAR_GAP)
        .border_sides([0., 0., 1., 0.], p.control_rule)
        .children(drawn)
        .children(at.map(|at| mark(s, at)))
}

fn slider(s: &InWindow, pane: u64, at: u32, off: bool) -> El {
    let window = s.id();
    let (least, most) = (*DIFFICULTY.start() as f32, *DIFFICULTY.end() as f32);
    let slider = Slider::new(part_key(pane, DIFFICULTY_PART), at as f32)
        .range(least..=most)
        .step(1.)
        .label(words::DIFFICULTY_SPOKEN)
        .hide_label()
        .value_text(at.to_string())
        .fill()
        .disabled(off)
        .on_change_tx(move |s: &mut App, value, done, _| {
            if done {
                presses::pressed(s, window);
            }
            try_at(s, window, value.round() as u32);
        })
        .build(&s.kit);
    el().w_full().h(SLIDER).child(
        row()
            .pin(Some(-KNOB), Some(0.), Some(-KNOB), Some(0.))
            .child(slider),
    )
}

/// The job tried in `window` has this difficulty from now on. The next poll
/// asks who gets it.
fn try_at(s: &mut App, window: WindowId, difficulty: u32) {
    if s.windows.has(window) && views(s, window).routing_page.task_page.difficulty() != difficulty {
        let own = &mut views_mut(s, window).routing_page.task_page;
        own.difficulty = Some(difficulty);
        s.wake_for_poll();
    }
}

/// Who gets the job tried, why, and why each of the others doesn't. While a
/// newer difficulty is being asked about, the last answer stands with its
/// own difficulty in its heading. None until the first answer.
fn verdict(s: &App, pane: u64, names: &Names, tried: Tried) -> Option<El> {
    let p = &s.palette;
    let answer = tried.reply.and_then(|(job, reply)| {
        let Job::Tried { iq, .. } = job else {
            return None;
        };
        let answer = Answer::of(names, reply, s.fleet_model().now, s.zone());
        let why = [Some(answer.why.as_str()), answer.runs_out.as_deref()];
        let why: Vec<&str> = why.into_iter().flatten().collect();
        let said = answer.heading(*iq);
        let others = passed_over(names, reply).into_iter().map(|other| {
            row()
                .min_w(0.)
                .gap(DOT_GAP)
                .center_y()
                .child(dot(tint(s, &other.model)).shrink_by(0.))
                .child(wrapping(other.name, BODY, p.ink_3).shrink())
        });
        Some(
            col()
                .min_w(0.)
                .gap(S4)
                .child(
                    wrapping(said.as_str(), STRONG, p.ink)
                        .role("status")
                        .label(said.as_str())
                        .live_region(rune::LiveRegion::Polite),
                )
                .child(wrapping(why.join(" "), BODY, p.ink_2))
                .children(others),
        )
    });
    let failed = tried.failed.then(|| {
        row()
            .min_w(0.)
            .gaps(S2, S12)
            .center_y()
            .flex_wrap()
            .child(
                wrapping(words::SIMULATION_FAILED, BASE, p.ink)
                    .role("status")
                    .label(words::SIMULATION_FAILED),
            )
            .child(try_again(p, pane, AGAIN, |s, tx| {
                presses::try_job_again(s, tx.window_key());
            }))
    });
    if answer.is_none() && failed.is_none() {
        return None;
    }
    Some(
        col()
            .key(part_key(pane, "verdict"))
            .w_full()
            .min_w(0.)
            .mt(BOX_PAD_Y)
            .px(BOX_PAD_X)
            .py(BOX_PAD_Y)
            .gap(S8)
            .radius(RADIUS_CARD)
            .fill(p.sheet_2)
            .children(answer)
            .children(failed),
    )
}
