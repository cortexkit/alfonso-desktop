//! An approval card's lists to choose from, under "Choose what it may
//! use": a card for each list, with its label and how many may be picked,
//! and a check for each option, or a radio in a list that takes exactly
//! one. When the lists changed while the person chose, a band over them
//! says what is gone. Where the picks give lasting permissions, what gets
//! signed stands under them. What is shown, and what a press picks, is
//! core's (`approval::picks`).

use alfonso_core::panes::ask_dialog::approval::picks::{self, ShownSection};
use rune::{Cursor, El, Tx, col, row};

use super::sections::{block, divide};
use super::{BODY, INSET, Opened, RADIUS, SMALL, card, send, signs, words};
use crate::icons;
use crate::state::App;
use crate::ui::scale::{RADIUS_CHIP, S4, S8, S10, TITLE};
use crate::ui::{avatar, icon};

/// The options' place in the card's Tab order: after the services to
/// connect, before the answers.
const PICKS_TAB: i32 = 6;
/// The height of one option's row in a list.
const OPTION_HEIGHT: f32 = 34.;
/// The band's alert sign, a check's square and a radio's circle, and the
/// radio's dot.
const SIGN: f32 = 16.;
const MARK: f32 = 16.;
const MARK_ROUND: f32 = MARK / 2.;
const DOT: f32 = 6.;
const DOT_ROUND: f32 = DOT / 2.;
/// A Fonso's picture before its name.
const FACE: f32 = 24.;
/// The check in a picked mark.
const TICK: f32 = 12.;

pub(super) fn draw(s: &App, opened: &Opened, shown: picks::Shown<'_>) -> El {
    let p = &s.palette;
    let band = shown.band.map(|line| {
        row()
            .key("approval-picks-changed")
            .w_full()
            .min_w(0.)
            .gap(S8)
            .items_start()
            .px(INSET)
            .py(S10)
            .radius(RADIUS)
            .fill(p.ask_wash)
            .role("label")
            .label(line.clone())
            .child(icon(&icons::CIRCLE_ALERT, SIGN, p.warn).a11y_hidden())
            .child(words(s, &line, BODY, p.ink).grow(1.).shrink().min_w(0.))
    });
    let body = col()
        .key("approval-picks")
        .w_full()
        .min_w(0.)
        .gap(S8)
        .children(band)
        .children(shown.sections.iter().map(|section| {
            let fonsos = opened
                .lasting
                .get()
                .is_some_and(|held| held.signs.covers(section.key));
            list(s, section, fonsos, PICKS_TAB, send::toggle_card_pick)
        }))
        .children(
            opened
                .lasting
                .get()
                .and_then(|held| signs::draw(s, &held.signs, PICKS_TAB, send::signs_again)),
        );
    block(s, picks::CAPTION, body)
}

/// `fonsos` says that each option is a Fonso, by its id, whose picture then
/// stands before its name.
///
/// A Catalog review puts the same choice list beside the package it belongs
/// to. Its presses change that review, never a waiting approval card.
pub(in crate::panes) fn list(
    s: &App,
    section: &ShownSection<'_>,
    fonsos: bool,
    tab: i32,
    toggle: impl Fn(&mut App, &str, &str, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let mut options = col().w_full().min_w(0.);
    for (at, option) in section.options.iter().enumerate() {
        let (key, id) = (section.key.to_owned(), option.id.to_owned());
        let toggle = toggle.clone();
        let face = fonsos.then(|| s.agent(option.id)).flatten();
        let line = choice(
            s,
            format!("approval-pick-{}-{}", section.key, option.id),
            face.map(|agent| avatar(s, agent, FACE).a11y_hidden()),
            option.label,
            None,
            option.picked,
            section.one,
            tab,
            move |s, tx| toggle(s, &key, &id, tx),
        );
        options = options.child(if at == 0 { line } else { divide(line, p) });
    }
    card(
        col()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .gap(S8)
                    .child(
                        words(s, section.label, TITLE, p.ink)
                            .grow(1.)
                            .shrink()
                            .min_w(0.),
                    )
                    .child(words(s, &section.hint, SMALL, p.ink_3)),
            )
            .children(section.note.map(|note| {
                words(s, note, SMALL, p.ink_3).key(format!("approval-pick-note-{}", section.key))
            }))
            .child(options),
        p,
    )
}

/// One option of a list, keyed `key`: its mark, a check's square or, where
/// the list takes exactly `one`, a radio's circle, beside its words and,
/// when given, the picture of what it stands for between the two, and a
/// quieter `second` line under them. A press, or Return or
/// Space on it, does `press`; a screen reader reads it as a check box or a
/// radio button with its checked state.
#[allow(
    clippy::too_many_arguments,
    reason = "the option's own inputs, named once"
)]
pub(in crate::panes) fn choice(
    s: &App,
    key: String,
    picture: Option<El>,
    label: &str,
    second: Option<&str>,
    picked: bool,
    one: bool,
    tab: i32,
    press: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let p = &s.palette;
    let spoken = match second {
        Some(second) => format!("{label}, {second}"),
        None => label.to_owned(),
    };
    crate::ui::pressable(
        row()
            .key(key)
            .w_full()
            .min_w(0.)
            .min_h(OPTION_HEIGHT)
            .gap(S10)
            .center_y()
            .role(if one { "radio" } else { "checkbox" })
            .label(spoken)
            .checked(picked)
            .focusable(true)
            .tab_index(tab)
            .keyboard_focus_only()
            .cursor(Cursor::Pointer)
            .child(mark(s, picked, one))
            .children(picture)
            .child(
                col()
                    .min_w(0.)
                    .shrink()
                    .grow(1.)
                    .a11y_hidden()
                    .child(
                        rune::text(label.to_owned())
                            .font(BODY)
                            .color(p.ink)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
                    .children(second.map(|second| {
                        rune::text(second.to_owned())
                            .font(SMALL)
                            .color(p.ink_3)
                            .min_w(0.)
                            .shrink()
                            .truncate()
                    })),
            ),
        press,
    )
}

/// The square of a check, or the circle of a radio, filled when picked.
fn mark(s: &App, on: bool, one: bool) -> El {
    let p = &s.palette;
    let shape = row()
        .size(MARK, MARK)
        .radius(if one { MARK_ROUND } else { RADIUS_CHIP })
        .center()
        .border(1.5, if on { p.picked_mark } else { p.rule_2 })
        .border_layout()
        .fill(if on { p.picked_mark } else { p.sheet })
        .a11y_hidden();
    match (on, one) {
        (false, _) => shape,
        (true, true) => shape.child(row().size(DOT, DOT).radius(DOT_ROUND).fill(p.sheet)),
        (true, false) => shape.child(icon(&icons::CHECK, TICK, p.sheet)),
    }
}
