//! What the question says of the person's unsent notes on its documents:
//! beside each document's name, and in the line under the answer, which
//! says that they go with it or how the last try to send them ended, and
//! names those left on a document that was taken out of the question. The
//! words are core's (`alfonso_core::panes::ask_dialog::notes_with_answer`).

use alfonso_core::model::{Ask, Attachment};
use alfonso_core::panes::ask_dialog::notes_with_answer::{self as rules, Behind, RowWords};
use alfonso_core::panes::review_send::Tone;
use alfonso_core::wire::notes::Waiting;
use rune::{Cursor, El, col, row, text};

use super::{Opened, send::with_notes};
use crate::state::{App, InWindow};
use crate::ui::scale::{CLEAR, LABEL, S4, TEXT};

/// The key of the line under the answer.
pub(super) const LINE: &str = "ask-notes-line";
/// The key of the line for the notes on a document that was taken out.
pub(super) const TAKEN_OUT: &str = "ask-notes-taken-out";
/// The key of the control that leaves the notes out of the answer.
pub(super) const WITHOUT: &str = "ask-answer-without-notes";

/// The unsent notes on copies that `ask` no longer carries.
pub(super) fn behind(s: &InWindow, ask: &Ask) -> Behind {
    Behind::of(ask, s.drafts.all_notes())
}

/// What the row of `attachment`, the document of `ask` at `at`, says of the
/// notes on it and on the copies it replaced, with the copy that pressing
/// the latter's words opens: none when this app can't open it.
pub(super) fn row_words(
    s: &InWindow,
    ask: &Ask,
    (at, attachment): (usize, &Attachment),
    behind: &Behind,
    can_open: bool,
) -> (RowWords, Option<String>) {
    let now = rules::key(&ask.id, attachment);
    let earlier = behind.replaced_by(at);
    (
        rules::row_words(now.and_then(|key| s.drafts.notes(&key)), earlier),
        earlier
            .filter(|_| can_open)
            .map(|earlier| earlier.artifact.clone()),
    )
}

/// The line at the end of the answer's column, `going` with the answer. It
/// stands below everything that answers, so it moves none of it when it
/// comes or goes. The notes on a document that was taken out have a line of
/// their own under it, while they are kept.
pub(super) fn draw(s: &InWindow, opened: &Opened, ask: &Ask, going: Waiting) -> Option<El> {
    let going = line(s, opened, ask, going);
    let Some(words) = behind(s, ask).line() else {
        return going;
    };
    let taken_out = text(words)
        .font(TEXT)
        .color(s.palette.ink_2)
        .wrap()
        .key(TAKEN_OUT)
        .px(S4);
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(CLEAR)
            .children(going)
            .child(taken_out),
    )
}

/// The line for the notes that go with the answer, or for how the last try
/// to send them ended.
fn line(s: &InWindow, opened: &Opened, ask: &Ask, going: Waiting) -> Option<El> {
    let p = &s.palette;
    let line = |words: String, ink| text(words).font(TEXT).color(ink).wrap().key(LINE).px(S4);
    let Some(said) = with_notes::said(s, ask, opened) else {
        return rules::goes_with(going).map(|words| line(words, p.ink_2));
    };
    let ink = match said.tone {
        Tone::Plain => p.ink_2,
        Tone::Refused => p.danger,
        Tone::Unknown => p.page_warning,
    };
    if !said.offers_without {
        return Some(line(said.words, ink));
    }
    let id = ask.id.clone();
    let without = text(rules::ANSWER_WITHOUT)
        .font(LABEL)
        .color(p.ink)
        .key(WITHOUT)
        .role("button")
        .label(rules::ANSWER_WITHOUT)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, _: &mut rune::Tx| with_notes::leave_notes(s, &id));
    Some(
        col()
            .w_full()
            .min_w(0.)
            .gap(CLEAR)
            .child(line(said.words, ink))
            .child(row().px(S4).child(without)),
    )
}
