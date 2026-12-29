//! The card that has the person choose a new main computer once the old one
//! was removed from the account. What it says and offers is core's
//! (`panes::computers::hub_move`); this file draws it, passes each press
//! through the input gate, and has `source::main_computer` run the one
//! program a press stands for.

use alfonso_core::gate::Press;
use alfonso_core::panes::computers::Control;
use alfonso_core::panes::computers::hub_move::{self as rules, Body, Card, Row};
use alfonso_core::spoken;
use rune::{El, Tx, col, row, text};

use super::main_computer::{self, boxed, words};
use super::sight::{self, Drawn};
use super::{control, cursor, sheet};
use crate::ui::action::Size;
use crate::ui::scale::{
    CONTROL_SMALL, FOLDER_COMPUTER, PLAN_INSET, QUESTION, S4, S8, S10, S16, TEXT, TITLE,
};
use crate::{
    holder::pane_key,
    palette::Palette,
    state::{App, InWindow},
};

pub(crate) mod scenes;

/// Names the card among those a pane notes the drawn controls of.
const CARD: &str = "hub-move";
const DONE: &str = "done";

fn card(s: &App) -> Option<Card> {
    s.data.hub_move.card(&s.data.computers)
}

/// The key of a control of the card: [`DONE`], or the button of the computer
/// with this fingerprint.
pub(super) fn control_key(pane: u64, control: &str) -> String {
    format!("computers-{pane}-{CARD}-{control}")
}

fn stop_id(control: &str) -> String {
    format!("{CARD}/{control}")
}

/// The names of the controls that take a press, in the order they stand.
fn controls(card: &Card) -> Vec<String> {
    match &card.body {
        Body::Choose { rows, .. } => rows
            .iter()
            .filter(|row| row.connected)
            .map(|row| row.fingerprint.clone())
            .collect(),
        Body::Running => Vec::new(),
        Body::Ended(_) => vec![DONE.into()],
    }
}

/// The stops of the pane's cursor on the card.
pub(super) fn stops(s: &App) -> Vec<String> {
    let controls = card(s).map_or_else(Vec::new, |card| controls(&card));
    controls.iter().map(|control| stop_id(control)).collect()
}

/// The control the cursor's stop `stop` stands on, for bringing it in sight.
pub(super) fn stop_key(pane: u64, stop: &str) -> Option<String> {
    let control = stop.strip_prefix(CARD)?.strip_prefix('/')?;
    Some(control_key(pane, control))
}

/// Enter on the cursor's stop `stop`: presses what it stands on. False when
/// the card has no such stop now.
pub(super) fn press_stop(s: &mut App, pane: u64, stop: &str, tx: &mut Tx) -> bool {
    let Some(control) = stops(s)
        .iter()
        .find(|held| *held == stop)
        .and_then(|held| held.strip_prefix(CARD)?.strip_prefix('/'))
        .map(str::to_owned)
    else {
        return false;
    };
    if !tx.key_repeat() {
        press(s, pane, &control, tx);
    }
    true
}

/// A press on the control `control`, by pointer or key. A computer's button
/// starts one move, and only while it still stands for what it was drawn
/// for, long enough to be read.
fn press(s: &mut App, pane: u64, control: &str, tx: &mut Tx) {
    // Where no program runs, a button is only a picture of one.
    if !s.main_computer_run.runs(s.live.as_ref(), s.run()) {
        return;
    }
    let link = s.data.sign_ins_transport_epoch;
    let done = control == DONE;
    let operation = s
        .data
        .hub_move
        .operation(&s.data.computers, control, link)
        .filter(|_| !done);
    let which = tx.window_key();
    if (!done && operation.is_none())
        || !main_computer::stands(s, which, pane, CARD, control, operation.as_ref())
    {
        alfonso_core::log_line!(
            "main computer: a press on the card for a new one did nothing: it was drawn for \
             something else, or has only just come up"
        );
        return;
    }
    let key = control_key(pane, control);
    let kind = super::actions::press_kind(s, &key, tx);
    if kind == Press::Refused {
        return;
    }
    let Some(operation) = operation else {
        s.data.hub_move.put_away();
        return;
    };
    if !s.allows_press(which, &key, &operation, kind) {
        return;
    }
    let data = &mut s.data;
    if let Some(number) = data.hub_move.start(&data.computers, control) {
        s.main_computer_run
            .start_move(s.live.as_ref(), number, control);
    }
}

fn on_press(el: El, pane: u64, control: String) -> El {
    el.on_press(move |s: &mut App, tx: &mut Tx| {
        press(s, pane, &control, tx);
        crate::ui::focus(tx, pane_key(pane));
    })
}

/// A control of the card, ringed while the pane's cursor stands on it.
fn button(s: &InWindow, pane: u64, label: &str, look: &Control, size: Size, name: &str) -> El {
    let p = &s.palette;
    let reached = cursor(s, s.id(), pane) == Some(&stop_id(name));
    let el = control(label, look, size, p)
        .key(control_key(pane, name))
        .focus_selected(reached);
    let el = if reached && crate::panes::shows_ring(s, pane) {
        el.border(1., p.picked_rule_strong).border_layout()
    } else {
        el
    };
    on_press(el, pane, name.to_owned())
}

/// The card, while there is one.
pub(super) fn draw(s: &InWindow, pane: u64) -> Option<El> {
    let Some(card) = card(s) else {
        sight::gone(s, s.id(), pane, CARD);
        return None;
    };
    let p = &s.palette;
    let link = s.data.sign_ins_transport_epoch;
    let operations = controls(&card)
        .into_iter()
        .map(|control| {
            let operation = s
                .data
                .hub_move
                .operation(&s.data.computers, &control, link)
                .filter(|_| control != DONE);
            (control, operation)
        })
        .collect();
    // What a click began on must still be there as it ends, so the controls'
    // place changes with what they stand for.
    let revision = main_computer::note(s, pane, CARD, operations);
    let (step, inside) = match &card.body {
        Body::Choose {
            words: lines,
            failure,
            rows,
        } => {
            let failure = failure.as_ref().map(|failure| {
                let ink = p.write_failure(failure.words);
                col()
                    .min_w(0.)
                    .gap(S4)
                    .child(words(failure.words, QUESTION, ink))
                    .children(
                        failure
                            .why
                            .as_ref()
                            .map(|why| words(why.clone(), TEXT, p.ink_3)),
                    )
            });
            let step = if failure.is_some() {
                "failed"
            } else {
                "choose"
            };
            let inside = col()
                .min_w(0.)
                .gap(S10)
                .child(words(lines.clone(), QUESTION, p.ink_2))
                .children(failure)
                .child(
                    boxed(p)
                        .role("list")
                        .label("Your computers")
                        .gap(S4)
                        .children(rows.iter().map(|row| computer(s, pane, row, p))),
                );
            (step, inside)
        }
        Body::Running => (
            "running",
            col()
                .min_w(0.)
                .child(words(rules::TAKES_A_WHILE, QUESTION, p.ink_2)),
        ),
        Body::Ended(follow) => (
            "ended",
            col()
                .min_w(0.)
                .gap(S10)
                .children(
                    follow
                        .as_ref()
                        .map(|line| words(line.clone(), QUESTION, p.ink_2)),
                )
                .child(row().child(button(
                    s,
                    pane,
                    rules::DONE,
                    &Control::Primary,
                    Size::Form,
                    DONE,
                ))),
        ),
    };
    let el = sheet(false, p)
        .gap(S10)
        .px(S16)
        .py(PLAN_INSET)
        .role("group")
        .label(card.title.clone())
        .child(words(card.title.clone(), TITLE, p.ink))
        .child(inside.key(format!("{CARD}-{revision}")));
    let drawn = Drawn {
        place: CARD,
        step: step.to_owned(),
        key: format!("computers-{pane}-{CARD}"),
        main: matches!(card.body, Body::Ended(_)).then(|| control_key(pane, DONE)),
    };
    Some(sight::step(s, s.id(), pane, drawn, el))
}

/// One computer that can take over, with its button, or why it can't now in
/// the button's place.
fn computer(s: &InWindow, pane: u64, held: &Row, p: &Palette) -> El {
    let ink = if held.connected { p.ink } else { p.ink_3 };
    let mark = (held.here && held.name != rules::THIS_COMPUTER)
        .then(|| main_computer::this_computer(p).a11y_hidden());
    let named = if held.here {
        format!("{}, {}", held.name, rules::THIS_COMPUTER)
    } else {
        held.name.clone()
    };
    let state = if held.connected {
        button(
            s,
            pane,
            rules::MAKE_MAIN,
            &Control::Plain,
            Size::Compact,
            &held.fingerprint,
        )
        .label(spoken::about(
            rules::MAKE_MAIN,
            &held.name,
            sentences::Language::English,
        ))
    } else {
        text(rules::NOT_CONNECTED)
            .font(TEXT)
            .color(p.ink_3)
            .nowrap()
    };
    row()
        .role("listitem")
        .label(if held.connected {
            named
        } else {
            format!("{named}, {}", rules::NOT_CONNECTED)
        })
        .w_full()
        .min_w(0.)
        .min_h(CONTROL_SMALL)
        .center_y()
        .gap(S8)
        .child(
            row()
                .min_w(0.)
                .shrink()
                .grow(1.)
                .center_y()
                .gap(S8)
                .child(
                    text(held.name.clone())
                        .font(FOLDER_COMPUTER)
                        .color(ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .children(mark),
        )
        .child(state)
}
