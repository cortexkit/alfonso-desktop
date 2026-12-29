//! The system's instructions and a module's prompt as a run's transcript
//! shows them: one entry each, on the quiet ground everything that isn't
//! either side's own words stands on, with only its opening laid out.
//!
//! A module's prompt names the module and when it was sent over its
//! opening. The system's instructions go by that name alone; when they are
//! longer than their opening they are one line, since their opening says
//! little, and when they are not, their words stand whole under the name.
//! Where a message goes on past its opening, Show full text opens the whole
//! message in the Step reader by the message's own id.

use alfonso_core::spoken;
use rune::{Cursor, El, Tx, col, row, text};

use super::{Around, BODY, SMALL, figures, ground, weight};
use crate::chat::items::{Prompt, PromptFrom};
use crate::state::App;
use crate::ui::scale::{S2, S4, S6, S8, S12};
use crate::ui::{MEDIUM, SEMIBOLD};

/// The name the system's instructions go by.
pub(crate) const SYSTEM: &str = "System instructions";
/// The control that opens a whole message, and its spoken label.
pub(crate) const SHOW_FULL: &str = "Show full text";

/// The key of the control that opens the whole message `prompt` stands for.
pub(crate) fn show_full_key(prompt: &str) -> String {
    format!("prompt-show-full-{prompt}")
}

pub(super) fn entry(prompt: &Prompt, a: &Around) -> El {
    let c = a.c;
    let name = match &prompt.from {
        PromptFrom::System => SYSTEM,
        PromptFrom::Module(name) => name.as_str(),
    };
    let named = text(name.to_owned())
        .font(weight(SMALL, SEMIBOLD))
        .color(c.ink)
        .min_w(0.)
        .shrink()
        .truncate();
    if prompt.from == PromptFrom::System && prompt.more {
        return ground(c).px(S12).py(S4).child(
            row()
                .w_full()
                .min_w(0.)
                .gap(S8)
                .center_y()
                .justify_between()
                .child(named)
                .child(show_full(prompt, a)),
        );
    }
    let mut head = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .justify_between()
        .child(named);
    if !prompt.time.is_empty() {
        head = head.child(
            text(prompt.time.clone())
                .font(figures(SMALL))
                .color(c.ink_3)
                .nowrap(),
        );
    }
    let mut card = ground(c).px(S12).py(S6).gap(S2).child(head);
    // Blank lines can fill the whole opening of a message whose words come
    // later; Show full text below still reaches them.
    let words = !prompt.excerpt.trim().is_empty();
    let excerpt = || {
        text(prompt.excerpt.clone())
            .font(BODY)
            .color(c.ink)
            .wrap()
            .min_w(0.)
    };
    if prompt.more && words && fits_on_one_line(prompt, a.width - 2. * S12) {
        // A short opening of one line takes Show full text right after it;
        // its words still wrap rather than run out of the card.
        let line = row()
            .w_full()
            .min_w(0.)
            .gap(S4)
            .center_y()
            .child(excerpt().shrink())
            .child(show_full(prompt, a));
        return col().w_full().child(card.child(line));
    }
    if words {
        card = card.child(excerpt().w_full());
    }
    if prompt.more {
        card = card.child(row().child(show_full(prompt, a)));
    }
    col().w_full().child(card)
}

/// Whether the opening of `prompt`, one line long, and Show full text fit
/// side by side in `room` points.
fn fits_on_one_line(prompt: &Prompt, room: f32) -> bool {
    let width = |words: &str, style| rune::text::measure(words, &[], style, None).0;
    !prompt.excerpt.contains('\n')
        && width(&prompt.excerpt, BODY) + S4 + width(&show_full_words(), weight(SMALL, MEDIUM))
            <= room
}

/// The words of Show full text, with the mark after them.
fn show_full_words() -> String {
    format!("{SHOW_FULL} \u{203a}")
}

/// Show full text, which opens the message `prompt` stands for in the
/// Step reader, by pointer or by keyboard.
fn show_full(prompt: &Prompt, a: &Around) -> El {
    let c = a.c;
    let control = row()
        .key(show_full_key(&prompt.id))
        .role("button")
        .label(spoken::about_text(
            SHOW_FULL,
            &prompt.excerpt,
            sentences::Language::English,
        ))
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .child(
            text(show_full_words())
                .font(weight(SMALL, MEDIUM))
                .color(c.ink_2)
                .nowrap(),
        );
    let (pane, subject, item, message, name) = (
        a.pane,
        a.key.to_owned(),
        prompt.id.clone(),
        prompt.message.clone(),
        a.name.to_owned(),
    );
    crate::ui::pressable(control, move |s: &mut App, tx: &mut Tx| {
        open(s, pane, &subject, &item, &message, &name, tx);
    })
}

/// Opens message `message` in the Step reader, for a press on the row
/// `item` of the transcript the window shows under `subject` in pane
/// `pane`. A press drawn before the window stopped showing that
/// transcript, or before its row stopped standing for that message, opens
/// nothing: it never opens another transcript's message.
pub(crate) fn open(
    s: &mut App,
    pane: u64,
    subject: &str,
    item: &str,
    message: &str,
    name: &str,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    let Some((_, chat)) = s
        .shown_chats(window)
        .into_iter()
        .find(|(shown, _)| shown.key() == subject)
    else {
        return;
    };
    let reader = s.chat_reader(window, pane, subject);
    let exact = reader
        .zip(s.chat_parts(window, pane, subject))
        .is_some_and(|(reader, parts)| reader.origin_of(item, &parts) == Some(message));
    if exact {
        crate::dialog::step::open(s, pane, chat, message.to_owned(), name.to_owned(), tx);
    }
}

#[cfg(test)]
mod tests;
