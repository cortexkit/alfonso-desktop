//! The small form that asks why a review note won't be fixed. Its button
//! marks the note so, with the reason, among the person's other drafts on
//! the review; nothing is sent until the person sends them all together.

use alfonso_core::artifacts_list::sum_up;
use alfonso_core::panes::reader::Writing;
use alfonso_core::wire::reviews::{MarkState, Note};
use rune::{El, TextEdit, TextStyle, auto_grow, col, text_input};

use super::{BODY_TAB, Dialog, Foot, Frame, Ground, Head, Weight, form_button, words};
use crate::chat::composer;
use crate::panes::document::notes::{OnReview, change_drafts};
use crate::state::{App, InWindow, Which};
use crate::ui::REGULAR;
use crate::ui::scale::{RADIUS_CONTROL, S8, S10, S16};

const MARK: &str = "note-send";
const FIELD: &str = "note-writing";

pub struct Opened {
    on: OnReview,
    note: String,
    summary: String,
    writing: Writing,
    draft: TextEdit,
    refusal: Option<&'static str>,
}

impl Opened {
    /// Whether the person has typed something that isn't saved.
    pub(super) fn holds_changes(&self) -> bool {
        !self.draft.text.trim().is_empty()
    }
}

/// Opens the form for note `note` of the review `on` names.
pub(crate) fn open(s: &mut App, which: impl Which, on: OnReview, note: &Note, writing: Writing) {
    s.open_dialog(
        which,
        Dialog::Note(Box::new(Opened {
            on,
            note: note.id.clone(),
            summary: sum_up(note),
            writing,
            draft: TextEdit::new(""),
            refusal: None,
        })),
    );
}

fn opened(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::Note(opened)) => Some(opened),
        _ => None,
    }
}

/// Marks the note won't fix with the reason written, and closes the form.
/// An empty reason says what is missing instead: Prefrontal needs one.
fn submit(s: &mut App, which: impl Which) {
    let Some(dialog) = opened(s, which) else {
        return;
    };
    let reason = match dialog.writing.reason(&dialog.draft.text) {
        Ok(reason) => reason,
        Err(words) => {
            dialog.refusal = Some(words);
            return;
        }
    };
    let (on, note) = (dialog.on.clone(), dialog.note.clone());
    if change_drafts(s, which, &on.key, &on.subject, |notes| {
        notes.mark(&on.review, &note, MarkState::WontFix, Some(reason))
    }) {
        s.close_dialog(which);
    }
}

fn field(s: &InWindow, dialog: &Opened) -> El {
    let window = s.id();
    let p = &s.palette;
    let placeholder = dialog.writing.placeholder();
    let editor = text_input(
        &dialog.draft,
        TextStyle::new(13., REGULAR).lh(13. * crate::panes::LINE_HEIGHT),
    )
    .key(FIELD)
    .w_full()
    .min_w(0.)
    .label(placeholder)
    .color(p.ink)
    .placeholder(placeholder, p.ink_3)
    .caret(p.ink, p.text_selection)
    .wrap_anywhere()
    .tab_index(BODY_TAB)
    .autofocus();
    let editor = composer::message_input(
        editor,
        move |s| s.editor_or_spare(|s| opened(s, window).map(|opened| &mut opened.draft)),
        |_, _| {},
        |s, tx| submit(s, tx.window_key()),
    );
    col()
        .w_full()
        .min_w(0.)
        .padding(S8)
        .radius(RADIUS_CONTROL)
        .border(1., p.rule_2)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.ink_4)
        .role("textbox")
        .child(auto_grow(editor, 2, 8))
}

pub(super) fn draw(s: &InWindow, dialog: &Opened) -> Frame {
    let p = &s.palette;
    let title = dialog.writing.title();
    let mark = form_button(
        s,
        MARK,
        dialog.writing.button(),
        Weight::Primary,
        |s, tx| {
            tx.instant();
            submit(s, tx.window_key());
        },
    )
    .bind(|button| button.preserve_focus_on_press(true));
    let mut foot = Foot::new(
        composer::message_hints(s, Writing::SEND_HINT)
            .into_iter()
            .rev(),
    );
    foot.cancel = true;
    foot.actions.push(mark);
    Frame {
        width: 520.,
        label: title.into(),
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head: Head::new(s, title),
        body: col()
            .w_full()
            .min_w(0.)
            .padding(S16)
            .gap(S10)
            .child(
                col()
                    .w_full()
                    .min_w(0.)
                    .radius(8.)
                    .px(S10)
                    .py(7.)
                    .fill(p.sheet_2)
                    .child(
                        words(&dialog.summary, 12., REGULAR, p.ink_2)
                            .wrap_anywhere()
                            .max_lines(3),
                    ),
            )
            .child(field(s, dialog))
            .children(
                dialog
                    .refusal
                    .map(|line| words(line, 12., REGULAR, p.write_failure(line)).wrap_anywhere()),
            ),
        foot,
    }
}
