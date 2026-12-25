//! The notice above all others while no task can run by itself: the person
//! has only keys with a price per use, and hasn't said whether Fonsos may
//! use them by themselves. A press on an answer is a change of the page's
//! draft like any other, and Save saves it. Its rules and words are core's
//! ([`alfonso_core::panes::settings::routing_page::paid_choice::notice`]).

use alfonso_core::panes::settings::routing_page::paid_choice::notice::{Line, Notice, notice};
use alfonso_core::panes::settings::routing_page::paid_choice::words;
use alfonso_core::panes::settings::routing_page::words::Names;
use alfonso_core::wire::routing_page::AskedChange;
use rune::{El, col, row};

use super::super::fields;
use super::tasks::takes;
use super::{BASE, SMALL, STRONG, asks, part_key, unpressable, wrapping};
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{RADIUS_PANEL, S4, S8, S12, S16};

/// The least width a key's name keeps before its buttons go under it.
const NAME_MIN: f32 = 160.;

/// The part of the page's keys of the answer `on` for `plan`.
pub(super) fn answer_part(plan: &str, on: bool) -> String {
    format!("paid-choice-{plan}-{}", if on { "yes" } else { "no" })
}

/// None while tasks can run by themselves.
pub(super) fn card(s: &InWindow, pane: u64, names: &Names) -> Option<El> {
    let p = &s.palette;
    let Notice { text, lines } = notice(s.data.routing_page.draft(), names)?;
    let several = lines.len() > 1;
    let said = format!("{}. {text}", words::NO_JOB_RUNS);
    Some(
        col()
            .key(part_key(pane, "paid-choice"))
            .role("group")
            .label(said)
            .w_full()
            .min_w(0.)
            .gap(S12)
            .px(S16)
            .py(S12)
            .radius(RADIUS_PANEL)
            .fill(p.ask_wash)
            .border(1., p.ask_rule)
            .border_layout()
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .gap(S4)
                    .child(wrapping(words::NO_JOB_RUNS, STRONG, p.ask_ink).role("heading"))
                    .child(wrapping(text, BASE, p.ink)),
            )
            .children(lines.iter().map(|each| line(s, pane, each, several))),
    )
}

/// One key's two answers, after its company's name where there are several.
fn line(s: &App, pane: u64, line: &Line, named: bool) -> El {
    let p = &s.palette;
    let answers = row()
        .role("radiogroup")
        .label(line.company.clone())
        .min_w(0.)
        .flex_wrap()
        .gap(S8)
        .children([false, true].map(|on| answer(s, pane, line, on)));
    let name = named.then(|| {
        wrapping(line.company.clone(), STRONG, p.ink)
            .w(0.)
            .grow(1.)
            .min_w(NAME_MIN)
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(
            row()
                .w_full()
                .min_w(0.)
                .flex_wrap()
                .center_y()
                .gap(S12)
                .children(name)
                .child(answers),
        )
        .children(line.locked.map(|why| wrapping(why, SMALL, p.ink_2)))
}

/// One answer. The one the draft holds is filled, and the other replaces it.
fn answer(s: &App, pane: u64, line: &Line, on: bool) -> El {
    let picked = line.picked == Some(on);
    let weight = if picked {
        Weight::Primary
    } else {
        Weight::Plain
    };
    let label = words::button(on);
    let part = answer_part(&line.plan, on);
    let change = AskedChange::Own(line.change(on));
    let live = line.locked.is_none() && takes(s, &change);
    // A press on the picked answer has nothing to change, and the button
    // keeps the keyboard and its look.
    let face = fields::command(&s.palette, label, weight, Size::Form, live || picked)
        .role("radio")
        .checked(picked);
    if live && !picked {
        asks::asks(pane, &part, face, change)
    } else {
        unpressable(face, line.locked.is_some()).key(part_key(pane, &part))
    }
}
