use alfonso_core::panes::details_dialog::PendingPersona;
use rune::text::Span;
use rune::{El, Tx, row, text};

use super::super::super::draw::feedback_action;
use super::super::cards::fact_of;
use super::{Opened, button, glyph, icons, pending_persona, title, under};
use crate::dialog::Weight;
use crate::state::{App, InWindow};
use crate::ui::scale::{DETAILS_ROW_GAP, S4, TEXT};

pub(super) fn link(s: &InWindow, words: &str, target: pending_persona::Target, tab: i32) -> El {
    let ink = s.palette.ink;
    text(words.to_owned())
        .font(TEXT)
        .color(ink)
        .spans(vec![Span::new(0, words.len()).underline(s.palette.ink_3)])
        .key(pending_persona::LINK)
        .role("link")
        .label(words)
        .self_start()
        .focusable(true)
        .keyboard_focus_only()
        .cursor(rune::Cursor::Pointer)
        .press_on_return()
        .tab_index(tab)
        .on_press(move |s: &mut App, tx: &mut Tx| pending_persona::open(s, &target, tx))
}

pub(super) fn question(
    s: &InWindow,
    opened: &Opened,
    waiting: &PendingPersona,
    question: pending_persona::Question,
    name: &str,
    tab: i32,
) -> El {
    let sending = opened.pending_persona.writing();
    let cancel = button(
        s,
        pending_persona::CANCEL,
        "Cancel",
        Weight::Plain,
        true,
        |s, tx| {
            pending_persona::cancel(s, tx);
        },
    );
    let use_now = feedback_action(
        s,
        pending_persona::CONFIRM,
        (waiting.confirm(), "Changing…"),
        Weight::Primary,
        !sending,
        opened.pending_persona.feedback(),
        move |s, tx| pending_persona::confirm(s, &question, tx),
    );
    let actions = row()
        .min_w(0.)
        .shrink()
        .gap(S4)
        .flex_wrap()
        .justify_end()
        .child(cancel.control.tab_index(tab))
        .child(use_now.control.tab_index(tab));
    row_of(
        s,
        title(s, waiting.question()),
        Some(actions),
        [under(s, waiting.cost(name))],
    )
}

/// Leave the full row width for the explanation below the heading and actions.
pub(super) fn row_of(
    s: &InWindow,
    heading: El,
    actions: Option<El>,
    below: impl IntoIterator<Item = El>,
) -> El {
    let top = row()
        .min_w(0.)
        .items_start()
        .gap(DETAILS_ROW_GAP)
        .child(heading.min_w(0.).grow(1.).shrink())
        .children(actions);
    fact_of(
        "details-persona-row",
        glyph(s, &icons::USER),
        top,
        below,
        None,
    )
    .items_start()
}
