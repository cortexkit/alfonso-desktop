//! Check the instructions: a problem the service found in the
//! instructions, in place of a preview. It names the problem, the line it
//! is on and that line as written, and Back to line puts the caret there.
//! It changes nothing in the draft, and no earlier preview shows behind
//! it: the opening drops every answer to an earlier ask.

use alfonso_core::panes::persona_authoring::OpeningToken;
use alfonso_core::panes::persona_template::preview::{
    DONE, PROBLEM_TITLE, Problem, back_to_line, line_start, line_words,
};
use rune::{TextStyle, Tx, col, row};

use super::{BUTTON_MAX, Opened, View, dialog_mut, editor_of, key, words};
use crate::dialog::persona_instructions::{caret_to, field_key};
use crate::dialog::{BODY_TAB, Foot, FootAction, Frame, Ground, Head, Hint};
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::RADIUS_CONTROL;
use crate::ui::{REGULAR, SEMIBOLD};

/// The dialog's width: 534 points, and the 24 points a dialog standing over
/// another gives up on each side (`dialog::stack`).
const WIDTH: f32 = 582.;
/// The body's insets and the room above its first line.
const INSET: f32 = 21.;
const BODY_ABOVE: f32 = 21.;
/// The problem, the line's number and the line itself, and the help.
const SAID_SIZE: f32 = 14.;
const SAID: TextStyle = TextStyle::new(SAID_SIZE, SEMIBOLD).lh(18.);
const LINE_ABOVE: f32 = 20.;
const LINE_LABEL_SIZE: f32 = 12.5;
const LINE_LABEL: TextStyle = TextStyle::new(LINE_LABEL_SIZE, SEMIBOLD).lh(16.);
const QUOTE_ABOVE: f32 = 11.5;
const QUOTE_INSET_X: f32 = 12.;
const QUOTE_INSET_Y: f32 = 11.;
const QUOTE_SIZE: f32 = 13.;
const QUOTE: TextStyle = TextStyle::new(QUOTE_SIZE, REGULAR).lh(18.);
const HELP_ABOVE: f32 = 19.;
const HELP_SIZE: f32 = 13.;
const HELP: TextStyle = TextStyle::new(HELP_SIZE, REGULAR).lh(17.);
const BODY_BELOW: f32 = 30.5;

pub(super) fn draw(s: &InWindow, opened: &Opened, problem: &Problem) -> Frame {
    let p = &s.palette;
    let (token, serial) = (opened.token, opened.serial);
    let place = problem.line.as_ref().map(|(line, text)| {
        col()
            .w_full()
            .min_w(0.)
            .child(
                row()
                    .pt(LINE_ABOVE)
                    .child(words(line_words(*line), LINE_LABEL, p.ink_3)),
            )
            .child(
                row().w_full().min_w(0.).pt(QUOTE_ABOVE).child(
                    row()
                        .key(key(serial, "line"))
                        .w_full()
                        .min_w(0.)
                        .px(QUOTE_INSET_X)
                        .py(QUOTE_INSET_Y)
                        .radius(RADIUS_CONTROL)
                        .fill(p.diff_removed.0)
                        .child(
                            words(text.clone(), QUOTE, p.danger)
                                .min_w(0.)
                                .shrink()
                                .wrap_anywhere(),
                        ),
                ),
            )
    });
    let hints: [Hint; 0] = [];
    let mut foot = Foot::new(hints);
    foot.hide_escape_hint();
    foot.actions.push(match &problem.line {
        Some((line, _)) => back_button(s, token, serial, *line),
        None => done_button(s, serial),
    });
    Frame {
        width: WIDTH,
        label: PROBLEM_TITLE.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: true,
        scroll: false,
        head: Head::new(s, PROBLEM_TITLE),
        body: col()
            .key(key(serial, "problem"))
            .w_full()
            .min_w(0.)
            .px(INSET)
            .pt(BODY_ABOVE)
            .pb(BODY_BELOW)
            .role("alert")
            .child(
                words(problem.said.clone(), SAID, p.danger)
                    .min_w(0.)
                    .shrink()
                    .wrap(),
            )
            .children(place)
            .child(
                row()
                    .w_full()
                    .min_w(0.)
                    .pt(HELP_ABOVE)
                    .child(words(problem.help, HELP, p.ink).min_w(0.).shrink().wrap()),
            ),
        foot,
    }
}

/// Back to line: closes the problem and puts the caret at the start of
/// line `line` of the instructions.
fn back_button(s: &InWindow, token: OpeningToken, serial: u64, line: u32) -> FootAction {
    let p = &s.palette;
    let window = s.id();
    let label = back_to_line(line);
    let (_, width) = action::draw(p, &label, Weight::Plain, Size::Form, None, BUTTON_MAX);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(p, &label, Weight::Plain, Size::Form, true)
                .key(key(serial, "back-to-line"))
                .tab_index(BODY_TAB),
            move |s: &mut App, tx: &mut Tx| back(s, window, token, serial, line, tx),
        ),
        width,
    )
}

/// Done: closes the problem, when the service gave it no line.
fn done_button(s: &InWindow, serial: u64) -> FootAction {
    let p = &s.palette;
    let (_, width) = action::draw(p, DONE, Weight::Plain, Size::Form, None, BUTTON_MAX);
    FootAction::fixed(
        crate::ui::pressable(
            action::button(p, DONE, Weight::Plain, Size::Form, true)
                .key(key(serial, "done"))
                .tab_index(BODY_TAB),
            crate::dialog::close_pressed,
        ),
        width,
    )
}

// --- What the presses do ----------------------------------------------------------

/// Closes the problem of preview `serial` and gives the keyboard to the
/// instructions with the caret at the start of line `line`. The text stays
/// as it is.
fn back(s: &mut App, window: WindowId, token: OpeningToken, serial: u64, line: u32, tx: &mut Tx) {
    let showing = dialog_mut(s, window, token, serial)
        .is_some_and(|opened| matches!(opened.view, View::Problem(_)));
    if !showing {
        return;
    }
    let caret = editor_of(s, window, token)
        .and_then(|editor| editor.instructions.rules.text())
        .and_then(|text| line_start(text, line));
    crate::dialog::close(s, tx);
    if let Some(caret) = caret {
        caret_to(s, window, token, caret);
        crate::ui::focus(tx, field_key(token));
    }
}

#[cfg(test)]
pub(super) fn back_as_drawn(
    s: &mut App,
    window: WindowId,
    token: OpeningToken,
    serial: u64,
    line: u32,
    tx: &mut Tx,
) {
    back(s, window, token, serial, line, tx);
}
