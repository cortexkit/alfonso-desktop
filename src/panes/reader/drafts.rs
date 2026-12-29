//! The person's drafts on a review in the reader: the reply field under a
//! note, a reply waiting in a note's thread, a state waiting on a note with
//! Undo, a new note at the end with Edit and Delete, and the bar at the
//! foot that counts them and sends them all as one round. Only Send sends,
//! through the input gate; everything else waits in the drafts file under
//! the reviewed document's notes key ([`change_drafts`]).

use alfonso_core::panes::reader::{DraftCard, MarkLine, ReplyLine};
use alfonso_core::panes::review_send::{self, Bar, Tone};
use alfonso_core::spoken;
use alfonso_core::wire::reviews::MarkState;
use rune::{Cursor, El, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, row, text_input};

use super::{note_button, note_words, words};
use crate::icons;
use crate::palette::Palette;
use crate::panes::document::notes::{
    DrawnSend, OnReview, Origin, Unfinished, change_drafts, send_round,
};
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{self, CONTROL_REGULAR, RADIUS_CONTROL, S2, S4, S6, S8, S10, S12};
use crate::ui::{REGULAR, SEMIBOLD, icon};
use crate::views::NodeView as _;

/// A field open in one reader pane.
pub(crate) enum Field {
    /// The reply field under note `note`. `editing` names the waiting reply
    /// Edit opened it for, whose words `was` Add reply replaces, and `back`
    /// the control focus returns to when it closes.
    Reply {
        on: OnReview,
        note: String,
        editing: Option<String>,
        was: String,
        text: TextEdit,
        back: Option<String>,
    },
    /// A new note's words, open in its card; they save as they are typed.
    /// `label` is what its field is called.
    Note {
        on: OnReview,
        id: String,
        label: &'static str,
        text: TextEdit,
        back: String,
    },
}

impl Field {
    fn text_mut(&mut self) -> &mut TextEdit {
        match self {
            Self::Reply { text, .. } | Self::Note { text, .. } => text,
        }
    }

    /// Whether it is a reply field with words that are nowhere else yet.
    fn writes_a_reply(&self) -> bool {
        matches!(self, Self::Reply { text, was, .. }
            if !text.text.trim().is_empty() && text.text != *was)
    }

    fn back(&self) -> Option<&str> {
        match self {
            Self::Reply { back, .. } => back.as_deref(),
            Self::Note { back, .. } => Some(back),
        }
    }

    /// Whether this is the reply field under note `note` of review `review`.
    pub(crate) fn replies_to(&self, review: &str, note: &str) -> bool {
        matches!(self, Self::Reply { on, note: held, .. } if on.review == review && held == note)
    }
}

/// The key of pane `pane`'s field, and of what it is called by.
pub(crate) fn field_key(pane: u64) -> String {
    format!("reader-{pane}-field")
}

fn control(pane: u64, what: &str, id: &str) -> String {
    format!("reader-{pane}-{what}-{id}")
}

fn held(s: &App, window: impl Which, pane: u64) -> Option<&Field> {
    s.windows.get(window).panes.reader.fields.get(&pane)
}

fn held_mut(s: &mut App, window: impl Which, pane: u64) -> Option<&mut Field> {
    s.windows.get_mut(window).panes.reader.fields.get_mut(&pane)
}

/// Opens `field` in `pane`, with the keyboard in it. A reply that another
/// field there still held waits with the person's other drafts.
fn open(s: &mut App, pane: u64, field: Field, tx: &mut Tx) {
    keep_reply(s, tx.window_key(), pane);
    s.windows
        .get_mut(tx.window_key())
        .panes
        .reader
        .fields
        .insert(pane, field);
    tx.instant();
    crate::ui::focus_when_shown(tx, field_key(pane));
}

/// Takes `pane`'s reply field away, if one is open there with words in it,
/// and keeps the words as a waiting reply.
fn keep_reply(s: &mut App, which: impl Which, pane: u64) {
    if !held(s, which, pane).is_some_and(Field::writes_a_reply) {
        return;
    }
    let fields = &mut s.windows.get_mut(which).panes.reader.fields;
    if let Some(Field::Reply {
        on,
        note,
        editing,
        text,
        ..
    }) = fields.remove(&pane)
    {
        let unfinished = Unfinished {
            on,
            note,
            editing,
            text: text.text.clone(),
        };
        unfinished.keep(s, which);
    }
}

/// Whether a reply is being written in a Reader pane of `window`.
pub(crate) fn writes_a_reply(window: &crate::state::window::WindowState) -> bool {
    let mut fields = window.panes.reader.fields.values();
    fields.any(Field::writes_a_reply)
}

/// The window `which` closes: a reply still being written in one of its
/// Reader panes becomes a waiting one.
pub(crate) fn keep_replies(s: &mut App, which: impl Which) {
    let panes: Vec<u64> = s
        .windows
        .get(which)
        .panes
        .reader
        .fields
        .keys()
        .copied()
        .collect();
    for pane in panes {
        keep_reply(s, which, pane);
    }
}

/// Keeps a reply whose field nobody can come back to by itself: its pane was
/// taken from its page, or shows another review now.
pub(crate) fn settle(s: &mut App, which: impl Which) {
    let fields = &s.windows.get(which).panes.reader.fields;
    let gone: Vec<u64> = fields
        .iter()
        .filter(|(pane, field)| {
            let Field::Reply { on, .. } = field else {
                return false;
            };
            if !field.writes_a_reply() {
                return false;
            }
            let shown = s
                .shown_panes(which)
                .contains(&(**pane, crate::views::Component::Reader));
            if !shown {
                return !s
                    .pages
                    .views()
                    .iter()
                    .any(|view| view.root.find(**pane).is_some());
            }
            let agent = s.view_of(which).root.pane_subject(**pane).map(|(_, a)| a);
            super::picked_review(s, which, agent).as_ref() != Some(&on.review)
        })
        .map(|(pane, _)| *pane)
        .collect();
    for pane in gone {
        keep_reply(s, which, pane);
    }
}

/// Closes `pane`'s field and gives the keyboard back to the control that
/// opened it, or to the pane.
pub(crate) fn close(s: &mut App, pane: u64, tx: &mut Tx) {
    let Some(field) = s
        .windows
        .get_mut(tx.window_key())
        .panes
        .reader
        .fields
        .remove(&pane)
    else {
        return;
    };
    let back = field
        .back()
        .map_or_else(|| crate::holder::pane_key(pane), str::to_owned);
    crate::ui::focus_when_shown(tx, back);
}

/// Opens the reply field under note `note`.
pub(crate) fn reply(s: &mut App, pane: u64, on: OnReview, note: &str, tx: &mut Tx) {
    let field = Field::Reply {
        on,
        note: note.to_owned(),
        editing: None,
        was: String::new(),
        text: TextEdit::new(""),
        back: None,
    };
    open(s, pane, field, tx);
}

/// Puts the reply field's words at the end of its note's thread, or in
/// place of the waiting reply it edits, and closes it. Empty words keep it
/// open.
fn add_reply(s: &mut App, pane: u64, tx: &mut Tx) {
    let Some(Field::Reply {
        on,
        note,
        editing,
        text,
        ..
    }) = held(s, tx.window_key(), pane)
    else {
        return;
    };
    let (on, note, editing, text) = (on.clone(), note.clone(), editing.clone(), text.text.clone());
    if text.trim().is_empty() {
        return;
    }
    if editing.is_some() && !held(s, tx.window_key(), pane).is_some_and(Field::writes_a_reply) {
        return close(s, pane, tx);
    }
    let at = s.app_clock_ms();
    if change_drafts(s, tx.window_key(), &on.key, &on.subject, |notes| {
        notes.put_reply(editing.as_deref(), (&on.review, &note), &text, at)
    }) {
        close(s, pane, tx);
    }
}

/// Gives note `note` a state that waits with the person's other drafts.
pub(crate) fn mark(s: &mut App, which: impl Which, on: &OnReview, note: &str, state: MarkState) {
    change_drafts(s, which, &on.key, &on.subject, |notes| {
        notes.mark(&on.review, note, state, None)
    });
}

/// Takes back the state waiting on note `note`, with its reason.
pub(crate) fn undo(s: &mut App, which: impl Which, on: &OnReview, note: &str) {
    change_drafts(s, which, &on.key, &on.subject, |notes| {
        notes.unmark(&on.review, note)
    });
}

/// A text control: words a press acts on, which the keyboard reaches with
/// Tab and shows a ring on only then.
fn text_button(key: String, label: &'static str, colour: rune::Color) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .child(note_words(label, 11.5, 1.43, REGULAR, colour).nowrap())
}

/// A note's waiting state, in place of its own: "Done · not sent", with
/// Undo while its round isn't on its way. `about` is the note in words.
pub(super) fn mark_line(
    pane: u64,
    on: &OnReview,
    note: &str,
    about: &str,
    mark: MarkLine,
    p: &Palette,
) -> El {
    let undo = mark.undo.then(|| {
        let (on, note, key) = (on.clone(), note.to_owned(), control(pane, "undo", note));
        text_button(key, review_send::UNDO, p.link_ink)
            .label(spoken::about_text(
                review_send::UNDO,
                about,
                sentences::Language::English,
            ))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                undo(s, tx.window_key(), &on, &note);
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            })
    });
    row()
        .gap(S4)
        .center_y()
        .child(words(mark.state, 11.5, SEMIBOLD, p.ink).nowrap())
        .child(
            words(
                format!("\u{b7} {}", review_send::MARK_NOT_SENT),
                11.5,
                REGULAR,
                p.ink_3,
            )
            .nowrap(),
        )
        .children(undo.map(|undo| undo.ml(4.)))
}

/// Why the last round was refused for the draft above it.
pub(super) fn refusal(line: &str, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .center_y()
        .child(icon(&icons::CIRCLE_ALERT, 13., p.danger))
        .child(
            note_words(line.to_owned(), 12., 1.33, REGULAR, p.danger)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
        )
}

/// One reply in a note's thread: a sent one on the thread's fill, and one
/// that waits to be sent outlined, with Edit and Delete and why the last
/// round was refused for it.
pub(super) fn thread_reply(
    pane: u64,
    on: Option<&OnReview>,
    note: &str,
    reply: ReplyLine,
    p: &Palette,
) -> El {
    let ReplyLine {
        id: reply_id,
        who,
        when,
        text,
        draft,
    } = reply;
    let mut head = row()
        .w_full()
        .min_w(0.)
        .gap(S6)
        .center_y()
        .child(note_words(who, 11., 1.55, REGULAR, p.ink_3).nowrap())
        .child(note_words(when, 11., 1.55, REGULAR, p.ink_3).nowrap());
    let said = note_words(text.clone(), 12.5, 1.52, REGULAR, p.ink)
        .min_w(0.)
        .wrap_anywhere();
    let Some(draft) = draft else {
        return col()
            .key(control(pane, "thread", &reply_id))
            .w_full()
            .min_w(0.)
            .gap(S2)
            .px(S12)
            .py(S8)
            .radius(8.)
            .fill(p.sheet_2)
            .child(head)
            .child(said);
    };
    head = head.child(note_words(review_send::NOT_SENT, 11., 1.5, SEMIBOLD, p.ink_2).nowrap());
    if let Some(on) = on.filter(|_| draft.editable) {
        let edit = {
            let (on, note, id, words_now) =
                (on.clone(), note.to_owned(), draft.id.clone(), text.clone());
            let key = control(pane, "edit", &draft.id);
            let back = key.clone();
            text_button(key, review_send::EDIT, p.ink_2)
                .label(spoken::about_text(
                    review_send::EDIT,
                    &text,
                    sentences::Language::English,
                ))
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    let field = Field::Reply {
                        on: on.clone(),
                        note: note.clone(),
                        editing: Some(id.clone()),
                        was: words_now.clone(),
                        text: crate::drafts::words(&words_now),
                        back: Some(back.clone()),
                    };
                    open(s, pane, field, tx);
                })
        };
        let delete = {
            let (on, id) = (on.clone(), draft.id.clone());
            text_button(
                control(pane, "delete", &draft.id),
                review_send::DELETE,
                p.ink_2,
            )
            .label(spoken::about_text(
                review_send::DELETE,
                &text,
                sentences::Language::English,
            ))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                change_drafts(s, tx.window_key(), &on.key, &on.subject, |notes| {
                    notes.remove_reply(&id)
                });
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            })
        };
        head = head.child(el().grow(1.)).child(edit).child(delete.ml(6.));
    }
    col()
        .key(control(pane, "draft-reply", &draft.id))
        .w_full()
        .min_w(0.)
        .gap(S2)
        .px(11.)
        .py(7.)
        .radius(8.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(head)
        .child(said)
        .children(draft.refusal.map(|line| refusal(line, p).mt(6.)))
}

/// The field under a note that writes a reply, then Add reply and Cancel.
/// Escape cancels without adding it to the drafts.
pub(super) fn reply_field(s: &InWindow, pane: u64, note: &str, p: &Palette) -> El {
    let window = s.id();
    let Some(Field::Reply { text, .. }) = held(s, window, pane) else {
        return col();
    };
    let input = text_input(text, TextStyle::new(13., REGULAR).lh(16.))
        .key(field_key(pane))
        .w_full()
        .min_w(0.)
        .label(review_send::REPLY_PLACEHOLDER)
        .placeholder(review_send::REPLY_PLACEHOLDER, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .autofocus();
    let input = crate::chat::composer::message_input(
        input,
        move |s| s.editor_or_spare(|s| held_mut(s, window, pane).map(|field| field.text_mut())),
        |_, _| {},
        move |s, tx| add_reply(s, pane, tx),
    );
    let add = note_button(review_send::ADD_REPLY, p)
        .key(control(pane, "add", note))
        .role("button")
        .label(review_send::ADD_REPLY)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| add_reply(s, pane, tx));
    let cancel = row()
        .key(control(pane, "cancel", note))
        .role("button")
        .label(review_send::CANCEL)
        .focusable(true)
        .keyboard_focus_only()
        .cursor(Cursor::Pointer)
        .h(CONTROL_REGULAR)
        .px(S10)
        .center_y()
        .child(words(review_send::CANCEL, 12., REGULAR, p.ink_2).nowrap())
        .on_press(move |s: &mut App, tx: &mut Tx| close(s, pane, tx));
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .on_key_preview(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            if matches!(ev.key, Key::Escape) {
                close(s, pane, tx);
                return true;
            }
            false
        })
        .child(
            col()
                .key(format!("{}-box", field_key(pane)))
                .w_full()
                .min_w(0.)
                .px(S8)
                .radius(RADIUS_CONTROL)
                .border(1., p.rule_2)
                .border_layout()
                .focus_visible_within_ring(2., 0., p.ink_4)
                .child(input),
        )
        .child(row().gap(S8).child(add).child(cancel))
        .child(
            row().gap(S8).flex_wrap().children(
                crate::chat::composer::message_hints(s, review_send::ADD_REPLY)
                    .map(|hint| crate::dialog::hint_line(s, hint)),
            ),
        )
}

/// A new note that waits to be sent, at the end of the review's notes:
/// what it is and where, with Not sent, Edit and Delete, its quote and its
/// words, or its field while Edit has it open.
pub(super) fn draft_card(s: &InWindow, pane: u64, on: &OnReview, card: DraftCard) -> El {
    let p = &s.palette;
    let window = s.id();
    let editing = held(s, window, pane)
        .is_some_and(|field| matches!(field, Field::Note { id, .. } if *id == card.id));
    let mut head = row()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .center_y()
        .child(
            words(card.place, 11.5, REGULAR, p.ink_3)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .truncate(),
        )
        .child(words(review_send::NOT_SENT, 11.5, SEMIBOLD, p.ink_2).nowrap());
    if card.editable {
        if !editing {
            let (on, id, words_now) = (
                on.clone(),
                card.id.clone(),
                card.text.clone().unwrap_or_default(),
            );
            let label = alfonso_core::panes::document::notes::fields(card.kind).placeholder;
            let key = control(pane, "edit", &card.id);
            let back = key.clone();
            head = head.child(text_button(key, review_send::EDIT, p.ink_2).on_press(
                move |s: &mut App, tx: &mut Tx| {
                    let field = Field::Note {
                        on: on.clone(),
                        id: id.clone(),
                        label,
                        text: crate::drafts::words(&words_now),
                        back: back.clone(),
                    };
                    open(s, pane, field, tx);
                },
            ));
        }
        let (on, id) = (on.clone(), card.id.clone());
        head = head.child(
            text_button(
                control(pane, "delete", &card.id),
                review_send::DELETE,
                p.ink_2,
            )
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if change_drafts(s, tx.window_key(), &on.key, &on.subject, |notes| {
                    notes.remove(&id)
                }) && held(s, tx.window_key(), pane).is_some_and(
                    |field| matches!(field, Field::Note { id: open, .. } if *open == id),
                ) {
                    close(s, pane, tx);
                }
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            }),
        );
    }
    let body = if editing {
        note_field(s, pane, p)
    } else {
        col()
            .w_full()
            .min_w(0.)
            .gap(S10)
            .children(card.text.map(|line| {
                note_words(line, 13., 1.5, REGULAR, p.ink)
                    .min_w(0.)
                    .wrap_anywhere()
            }))
            .children(card.suggests.map(|line| {
                note_words(line, 13., 1.5, REGULAR, p.ink)
                    .min_w(0.)
                    .wrap_anywhere()
            }))
    };
    col()
        .key(control(pane, "draft", &card.id))
        .w_full()
        .min_w(0.)
        .gap(S10)
        .px(11.)
        .py(S10)
        .radius(10.)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .child(head)
        .children(card.quote.map(|exact| super::quote(exact, p)))
        .child(body)
}

/// A new note's words, open for Edit: they save as they are typed, and
/// Keep draft or Escape closes the field.
fn note_field(s: &InWindow, pane: u64, p: &Palette) -> El {
    let window = s.id();
    let Some(Field::Note { text, label, .. }) = held(s, window, pane) else {
        return col();
    };
    let input = text_input(text, scale::BODY)
        .key(field_key(pane))
        .w_full()
        .min_w(0.)
        .label(*label)
        .placeholder(*label, p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .wrap_anywhere()
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| held_mut(s, window, pane).map(|field| field.text_mut()))
        })
        .on_input_change(move |s: &mut App, tx| {
            let Some(Field::Note { on, id, text, .. }) = held(s, tx.window_key(), pane) else {
                return;
            };
            let (on, id, text) = (on.clone(), id.clone(), text.text.clone());
            change_drafts(s, tx.window_key(), &on.key, &on.subject, |notes| {
                notes.edit(&id, Some(text), None)
            });
        });
    let keep = text_button(
        format!("reader-{pane}-keep"),
        alfonso_core::panes::document::notes::KEEP_DRAFT,
        p.ink_2,
    )
    .on_press(move |s: &mut App, tx: &mut Tx| close(s, pane, tx));
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .on_key_preview(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            if matches!(ev.key, Key::Escape) {
                close(s, pane, tx);
                return true;
            }
            false
        })
        .child(
            col()
                .w_full()
                .min_w(0.)
                .padding(S6)
                .radius(RADIUS_CONTROL)
                .border(1., p.rule_2)
                .border_layout()
                .focus_visible_within_ring(2., 0., p.ink_4)
                .role("textbox")
                .child(rune::auto_grow(input, 2, 8)),
        )
        .child(row().justify_end().child(keep))
}

/// The bar at the reader's foot: what waits, or how the last round went,
/// and Send while anything waits, as `drawn`.
pub(super) fn bar(pane: u64, drawn: &DrawnSend, bar: Bar, p: &Palette) -> El {
    let Bar { line, tone, send } = bar;
    let ink = match tone {
        Tone::Plain => p.ink_2,
        Tone::Refused => p.danger,
        Tone::Unknown => p.page_warning,
    };
    let send = send.map(|send| {
        let key = format!("reader-{pane}-send");
        let parent = drawn.key(&key);
        let drawn = drawn.clone();
        let pressed = key.clone();
        let button = row()
            .h(CONTROL_REGULAR)
            .px(S10)
            .radius(8.)
            .center_y()
            .child(words(send.label.clone(), 12., SEMIBOLD, p.main_ink).nowrap())
            .key(key)
            .role("button")
            .label(send.label)
            .focusable(true)
            .keyboard_focus_only()
            .cursor(crate::ui::hand_if(send.enabled))
            .disabled(!send.enabled)
            .fill(if send.enabled {
                p.main_fill
            } else {
                p.main_fill.alpha(0.3)
            })
            .on_press(move |s: &mut App, tx: &mut Tx| drawn.press(s, tx, &pressed));
        row().key(parent).child(button)
    });
    // The pane's own border is the bar's first point, so its words start
    // 16 points in from the pane's edge, as the notes above them do.
    row()
        .key(format!("reader-{pane}-bar"))
        .w_full()
        .px(15.)
        .py(S12)
        .gap(S12)
        .center_y()
        .fill(p.sheet)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(
            note_words(line, 12., 1.33, REGULAR, ink)
                .key(format!("reader-{pane}-bar-words"))
                .grow(1.)
                .shrink()
                .min_w(0.)
                .truncate(),
        )
        .children(send)
}

/// Sends the drafts on review `review`, which reader pane `pane` shows from
/// `agent`'s list, from the keyboard, as Send does.
pub(super) fn send_key(s: &mut App, pane: u64, agent: Option<&str>, review: String, tx: &mut Tx) {
    let origin = Origin::Reader {
        pane,
        agent: agent.map(str::to_owned),
        review,
    };
    let press = s.key_press(tx);
    send_round(s, tx, origin, press);
}
