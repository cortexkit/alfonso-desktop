//! What a closed form keeps of the person's answers: their words and
//! pictures as they were, on a card to read, copy or send to the Fonso's own
//! chat. They have no message box to stay in, and the form may have lost its
//! questions. Look them up by ask ID: a replacement question from the same
//! agent must not inherit these words.

use super::closed_draft::{self, Slot, ToChat};
use super::{ANSWER, App, InWindow, Opened, parts, photos};
use crate::ui::{avatar, pressable, scale, scrolled_by_keys};
use alfonso_core::panes::ask_dialog::closed_draft as rules;
use rune::{Cursor, El, ScrollSpec, Tx, col, row, text};
use std::rc::Rc;

/// The card's button, which has no message box to stand in.
pub(super) const SEND: &str = "ask-closed-draft-send";

/// Keep the controls in the composer's place even in a long conversation.
/// Scroll the text independently so its length cannot push Copy off screen.
pub(super) fn section(s: &InWindow, opened: &Opened, height: f32, name: &str) -> Option<El> {
    if opened.after.sent(Slot::Form) {
        return Some(closed_draft::sent_line(s, opened, Slot::Form, name));
    }
    let drawn = Rc::new(ToChat::from(s, opened, Slot::Form)?);
    let p = &s.palette;
    let title = if closed_draft::discarding(s, opened, Slot::Form) {
        closed_draft::discard_question(s, opened, Slot::Form)
    } else {
        text("Your draft")
            .font(scale::TITLE)
            .color(p.ink)
            .grow(1.)
            .min_w(0.)
            .truncate()
    };
    let heading = row()
        .w_full()
        .center_y()
        .gap(scale::S4)
        .child(title)
        .children(closed_draft::actions(s, opened, Slot::Form));
    let viewport = "ask-draft-text";
    let body = s.drafts.held().ask_answers(&opened.id).map(|words| {
        let body = col()
            .key(viewport)
            .w_full()
            .max_h(height / 3.)
            .scroll(ScrollSpec::default())
            .child(
                text(words)
                    .font(scale::BODY)
                    .color(p.ink)
                    .w_full()
                    .wrap()
                    .wrap_anywhere()
                    .selectable(true)
                    .selection_color(s.kit.selection()),
            );
        scrolled_by_keys(body, viewport.into(), scale::S24)
    });
    let (words, ink) = closed_draft::card_line(s, opened, name);
    let foot = row()
        .w_full()
        .center_y()
        .gap(scale::S10)
        .child(
            text(words)
                .key("ask-closed-draft-note")
                .font(scale::TEXT)
                .color(ink)
                .wrap()
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
        .child(send(s, opened, drawn, name));
    Some(
        parts::card(
            col()
                .w_full()
                .gap(scale::S8)
                .child(heading)
                .children(body)
                .children(photos::tray(s, &opened.id, ANSWER))
                .child(foot),
            p,
        )
        .key("ask-closed-draft"),
    )
}

fn send(s: &InWindow, opened: &Opened, drawn: Rc<ToChat>, name: &str) -> El {
    let p = &s.palette;
    let button = closed_draft::button(s, opened, Slot::Form);
    let label = rules::send_card_label(name);
    let agent = s.model.agent(&opened.held.borrow().agent);
    let control = row()
        .key(SEND)
        .role("button")
        .label(label.clone())
        .help(button.help)
        .h(scale::CONTROL_REGULAR)
        .max_w(260.)
        .px(scale::S10)
        .gap(scale::S6)
        .center_y()
        .radius(scale::RADIUS_CONTROL)
        .fill(if button.ready { p.main_fill } else { p.sheet_3 })
        .children(agent.map(|agent| avatar(s, agent, 16.).a11y_hidden()))
        .child(
            text(label)
                .font(scale::LABEL)
                .color(if button.ready {
                    p.main_ink
                } else {
                    p.faint_words()
                })
                .truncate()
                .min_w(0.)
                .shrink()
                .a11y_hidden(),
        );
    let around = row().key(drawn.parent(SEND));
    if button.off {
        return around.child(control.disabled(true));
    }
    let control = control
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer);
    around.child(pressable(control, move |s: &mut App, tx: &mut Tx| {
        closed_draft::pressed(s, &drawn, SEND, tx)
    }))
}
