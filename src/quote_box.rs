//! The fields around quoted passages, shared by chat and room message boxes.
//!
//! A quoted passage shows as a card over the message box, with a field after
//! it for what the person writes about it. The stack of cards and fields is
//! the tray; the pane that owns the message box, a chat or a room, is its
//! host. The box's own field is always the last one, under the tray.

use alfonso_core::drafts as saved;
use alfonso_core::panes::room::quote_box::{self as rules, Quoted, Remove};
use alfonso_core::spoken;
use rune::{Color, Cursor, El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, el, row, text};
use rune_kit::TextArea;

use crate::icons;
use crate::panes::LINE_HEIGHT;
use crate::state::App;
use crate::ui::scale::{S2, S4, S8};
use crate::ui::{REGULAR, icon};

#[derive(Default)]
pub(crate) struct Draft {
    pub(crate) quotes: Vec<Part>,
    pub(crate) after: TextEdit,
    deleting_text: bool,
    first_focused_in: Option<u64>,
}

pub(crate) struct Part {
    pub(crate) before: TextEdit,
    pub(crate) quote: String,
}

/// The element keys of one message box's fields. The last field is the
/// host's own; the tray's fields are named the same way in a chat and a room,
/// with the pane's id in each key so two panes on one page stay apart.
pub(crate) struct Keys {
    kind: &'static str,
    pane: u64,
    pub(crate) after: String,
}

impl Keys {
    pub(crate) fn new(kind: &'static str, pane: u64, after: String) -> Self {
        Self { kind, pane, after }
    }

    pub(crate) fn before(&self, index: usize) -> String {
        format!("{}-before-{}-{index}", self.kind, self.pane)
    }
}

pub(crate) enum KeyUse {
    Pass,
    Moved,
    Remove(Remove),
}

impl Draft {
    pub(crate) fn from_saved(draft: &saved::Draft) -> Self {
        Self {
            after: crate::drafts::words(&draft.text),
            quotes: draft
                .quotes
                .iter()
                .map(|quote| Part {
                    before: crate::drafts::words(&quote.before),
                    quote: quote.quote.clone(),
                })
                .collect(),
            ..Self::default()
        }
    }

    pub(crate) fn saved(&self) -> saved::Draft {
        saved::Draft {
            text: self.after.text.clone(),
            quotes: self
                .quotes
                .iter()
                .map(|part| Quoted {
                    before: part.before.text.clone(),
                    quote: part.quote.clone(),
                })
                .collect(),
        }
    }

    /// Takes the words and quotes `written` holds, after another window or
    /// the app changed them. Every field takes its words again: it keeps its
    /// caret, as far as the new words reach, and whether it has the
    /// keyboard, and drops its undo and any unfinished composition, which
    /// belonged to the words it held. Fields pair up by place: the last
    /// field with the last, and each quote's field with the one at its
    /// index. The last field, the one that offers names, shows the names
    /// `model` knows as chips, as an editor made from kept words does.
    pub(crate) fn follow(&mut self, written: &saved::Draft, model: &alfonso_core::model::Model) {
        let mut fields = std::mem::take(&mut self.quotes).into_iter();
        self.quotes = written
            .quotes
            .iter()
            .map(|quoted| {
                let before = match fields.next() {
                    Some(mut part) => {
                        take_words(&mut part.before, &quoted.before);
                        part.before
                    }
                    None => crate::drafts::words(&quoted.before),
                };
                Part {
                    before,
                    quote: quoted.quote.clone(),
                }
            })
            .collect();
        take_words(&mut self.after, &written.text);
        crate::composer_mentions::chips_again(model, &mut self.after);
        self.deleting_text = false;
        if self.quotes.is_empty() {
            // No quote is left whose opening field could hold the keyboard.
            self.first_focused_in = None;
        }
    }

    /// The last field's index is one past the final quote.
    pub(crate) fn field(&mut self, at: usize) -> &mut TextEdit {
        self.quotes
            .get_mut(at)
            .map_or(&mut self.after, |part| &mut part.before)
    }

    #[cfg(test)]
    pub(crate) fn message(&self) -> String {
        let parts: Vec<_> = self
            .quotes
            .iter()
            .map(|part| (part.before.text.clone(), part.quote.clone()))
            .collect();
        rules::with_quotes(&parts, &self.after.text)
    }

    pub(crate) fn add(&mut self, passage: &str) -> bool {
        let Some(quoted) = Quoted::new(passage, &self.after.text) else {
            return false;
        };
        self.quotes.push(Part {
            before: TextEdit::new(quoted.before),
            quote: quoted.quote,
        });
        self.after.clear();
        self.deleting_text = false;
        true
    }

    /// Removing a quote returns the caret to the seam between its fields.
    pub(crate) fn remove(&mut self, index: usize, keys: &Keys, tx: &mut Tx) -> bool {
        if index >= self.quotes.len() {
            return false;
        }
        let part = self.quotes.remove(index);
        let next = self.field(index);
        let (words, caret) = rules::join_words(&part.before.text, &next.text);
        next.replace_text(words);
        next.set_selection(caret, caret);
        self.focus(keys, index, tx);
        true
    }

    /// The field that has the keyboard: that of a quote by its place, and the
    /// last one behind them.
    pub(crate) fn focused_field(&self) -> Option<usize> {
        let quotes = self.quotes.iter().map(|part| part.before.focused);
        quotes
            .chain([self.after.focused])
            .position(|focused| focused)
    }

    /// Notes that the box goes from the screen while one of its fields has the
    /// keyboard. A field that still says it has it would take the keyboard as
    /// soon as the box is drawn again, wherever that is by then.
    pub(crate) fn let_go_of_keyboard(&mut self) {
        self.after.focused = false;
        for part in &mut self.quotes {
            part.before.focused = false;
        }
        self.first_focused_in = None;
    }

    pub(crate) fn first_focus(&mut self, pane: u64, focused: bool) {
        if focused || self.first_focused_in == Some(pane) {
            self.first_focused_in = focused.then_some(pane);
        }
    }

    fn focus(&mut self, keys: &Keys, index: usize, tx: &mut Tx) {
        if index == self.quotes.len() {
            crate::ui::focus(tx, &keys.after);
        } else {
            if index == 0 {
                // The first field may still be hidden in the current frame.
                self.first_focus(keys.pane, true);
            }
            crate::ui::focus(tx, keys.before(index));
        }
    }

    /// An editor takes its own keys except at a boundary between fields.
    pub(crate) fn key(&mut self, keys: &Keys, ev: &KeyEvent, tx: &mut Tx, files: usize) -> KeyUse {
        if ev.mods != Mods::default() {
            return KeyUse::Pass;
        }
        let last = self.quotes.len();
        let (at, field) = if tx.focus_within(&keys.after) {
            (last, &self.after)
        } else if let Some(at) = (0..last).find(|&at| tx.focus_within(&keys.before(at))) {
            (at, &self.quotes[at].before)
        } else {
            return KeyUse::Pass;
        };
        if ev.key == Key::Backspace {
            if let Some(remove) = rules::backspace_removes(
                &field.text,
                tx.key_repeat(),
                &mut self.deleting_text,
                at,
                last + 1,
                files,
            ) {
                return KeyUse::Remove(remove);
            }
            rules::record_deletion(&field.text, &mut self.deleting_text);
            return KeyUse::Pass;
        }
        self.deleting_text = false;
        if matches!(ev.key, Key::Up | Key::Down)
            && let Some((next, end)) = rules::field_move(
                ev.key == Key::Up,
                at,
                last + 1,
                field.focus,
                field.text.len(),
            )
        {
            let field = self.field(next);
            let caret = if end { field.text.len() } else { 0 };
            field.set_selection(caret, caret);
            self.focus(keys, next, tx);
            return KeyUse::Moved;
        }
        KeyUse::Pass
    }
}

/// Gives `field` the words `words`, as [`Draft::follow`] says.
fn take_words(field: &mut TextEdit, words: &str) {
    let (anchor, focus) = (field.anchor, field.focus);
    // Rune's replacement ends a composition without writing it and starts
    // a new undo history; the caret is then clamped to the new words.
    field.replace_text(words);
    field.set_selection(anchor, focus);
}

impl Keys {
    /// Draws the tray. The host passes what an edit, Return and a card's
    /// remove button do; the cards, fields and buttons are laid out the same
    /// way in a chat and a room.
    pub(crate) fn tray(
        &self,
        s: &App,
        draft: &Draft,
        strip: Color,
        bind: impl Fn(usize, TextArea) -> TextArea,
        first_focus: impl Fn(&mut App, bool) + Clone + 'static,
        remove: impl Fn(&mut App, usize, &mut Tx) + Clone + 'static,
    ) -> El {
        let p = &s.palette;
        let mut tray = col().w_full().gap(S2).pt(5.);
        for (index, part) in draft.quotes.iter().enumerate() {
            if rules::show_before(
                index,
                &part.before.text,
                draft.first_focused_in == Some(self.pane),
            ) {
                let mut field = el().key(self.before(index)).w_full();
                if index == 0 {
                    let first_focus = first_focus.clone();
                    field = field.on_focus_within_change(move |s, focused, _| {
                        first_focus(s, focused);
                    });
                }
                let area = TextArea::new(&part.before)
                    .plain()
                    .width(None)
                    .auto_grow(1, 7)
                    .label("Words before the quote");
                tray = tray.child(field.child(bind(index, area).build(&s.kit)));
            }
            let remove = remove.clone();
            tray = tray.child(
                row()
                    .key(format!("{}-quote-{index}", self.kind))
                    .w_full()
                    .pl(S8)
                    .pr(S4)
                    .py(3.)
                    .gap(S8)
                    .center_y()
                    .child(
                        col()
                            .grow(1.)
                            .min_w(0.)
                            .shrink()
                            .pl(13.)
                            .child(
                                el().pin(Some(0.), Some(0.), None, Some(0.))
                                    .w(3.)
                                    .fill(strip),
                            )
                            .child(
                                text(rules::tray_words(&part.quote))
                                    .font(TextStyle::new(13., REGULAR).lh(13. * LINE_HEIGHT))
                                    .color(p.ink_2)
                                    .w_full()
                                    .min_w(0.)
                                    .shrink()
                                    .wrap_anywhere()
                                    .max_lines(2),
                            ),
                    )
                    .child(
                        row()
                            .key(format!("{}-unquote-{index}", self.kind))
                            .role("button")
                            .label(spoken::about_text(
                                rules::REMOVE_LABEL,
                                &part.quote,
                                sentences::Language::English,
                            ))
                            .focusable(false)
                            .cursor(Cursor::Pointer)
                            .size(22., 22.)
                            .center()
                            .radius(11.)
                            .hover(p.sheet_2)
                            .child(icon(&icons::X, 12., p.ink_3))
                            .on_press(move |s: &mut App, tx: &mut Tx| remove(s, index, tx)),
                    ),
            );
        }
        tray
    }
}
