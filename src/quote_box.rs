//! The fields around quoted passages, shared by chat and room message boxes.
//!
//! A quoted passage shows as a card over the message box, with a field after
//! it for what the person writes about it. The stack of cards and fields is
//! the tray; the pane that owns the message box, a chat or a room, is its
//! host. The box's own field is always the last one, under the tray.

use std::collections::VecDeque;

use alfonso_core::drafts as saved;
use alfonso_core::panes::chat_files::removals::{Item, Quote, Step};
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
    quote_edits: VecDeque<(u64, QuoteEdit)>,
}

pub(crate) struct Part {
    pub(crate) before: TextEdit,
    pub(crate) quote: String,
}

/// A quote changes the shape of the box. This window can keep the editors
/// that were on the other side of that change, with their own typing history.
enum QuoteEdit {
    Split(Box<(TextEdit, TextEdit)>),
    Joined(Box<TextEdit>),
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
        self.quote_edits.clear();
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
    pub(crate) fn remove(&mut self, index: usize, keys: &Keys, tx: &mut Tx) -> Option<Quote> {
        self.remove_quote(index, None, keys, tx)
    }

    fn remove_quote(
        &mut self,
        index: usize,
        redo: Option<u64>,
        keys: &Keys,
        tx: &mut Tx,
    ) -> Option<Quote> {
        if index >= self.quotes.len() {
            return None;
        }
        let kept = redo.and_then(|id| self.take_quote_edit(id));
        let part = self.quotes.remove(index);
        let next = self.field(index);
        let right = next.clone();
        let (words, caret) = rules::join_words(&part.before.text, &next.text);
        if let Some(QuoteEdit::Joined(mut joined)) =
            kept.filter(|edit| matches!(edit, QuoteEdit::Joined(joined) if joined.text == words))
        {
            joined.focused = next.focused;
            *next = *joined;
        } else if next.text != words {
            next.replace_text(words);
        }
        next.set_selection(caret, caret);
        self.focus(keys, index, tx);
        let mut quote = Quote::new(
            index,
            Quoted {
                before: part.before.text.clone(),
                quote: part.quote,
            },
            right.text.clone(),
        );
        if let Some(id) = redo {
            quote.id = id;
        }
        self.keep_quote_edit(quote.id, QuoteEdit::Split(Box::new((part.before, right))));
        Some(quote)
    }

    fn keep_quote_edit(&mut self, id: u64, edit: QuoteEdit) {
        self.quote_edits.push_back((id, edit));
        if self.quote_edits.len() > alfonso_core::panes::chat_files::removals::COUNT {
            self.quote_edits.pop_front();
        }
    }

    fn take_quote_edit(&mut self, id: u64) -> Option<QuoteEdit> {
        let at = self.quote_edits.iter().position(|(key, _)| *key == id)?;
        self.quote_edits.remove(at).map(|(_, edit)| edit)
    }

    pub(crate) fn quote_history(
        &mut self,
        step: Step,
        quote: Quote,
        keys: &Keys,
        tx: &mut Tx,
    ) -> Option<Item> {
        let at = quote.index;
        if step == Step::Redo {
            if self.quotes.get(at)?.quote != quote.quoted.quote {
                return None;
            }
            return self
                .remove_quote(at, Some(quote.id), keys, tx)
                .map(Item::Quote);
        }
        let at = at.min(self.quotes.len());
        let kept = self.take_quote_edit(quote.id);
        let next = self.field(at);
        let (before, right) = quote.split(&next.text);
        let joined = next.clone();
        let before = match kept {
            Some(QuoteEdit::Split(old)) if old.0.text == before && old.1.text == right => {
                let (mut old_before, mut old_right) = *old;
                old_before.focused = false;
                old_right.focused = next.focused;
                *next = old_right;
                old_before
            }
            _ => {
                if next.text != right {
                    next.replace_text(&right);
                }
                crate::drafts::words(&before)
            }
        };
        self.quotes.insert(
            at,
            Part {
                before,
                quote: quote.quoted.quote.clone(),
            },
        );
        self.keep_quote_edit(quote.id, QuoteEdit::Joined(Box::new(joined)));
        self.focus(keys, at + 1, tx);
        tx.announce(
            "The quote is back in your message",
            rune::LiveRegion::Polite,
        );
        Some(Item::Quote(Quote { index: at, ..quote }))
    }

    pub(crate) fn history_key(&self, keys: &Keys, ev: &KeyEvent, tx: &Tx) -> Option<(Step, bool)> {
        let step = match ev.edit_command()? {
            'z' if ev.mods.shift => Step::Redo,
            'z' => Step::Undo,
            'y' if !cfg!(target_os = "macos") => Step::Redo,
            _ => return None,
        };
        let at = self.key_field(keys, tx)?;
        let field = self.quotes.get(at).map_or(&self.after, |part| &part.before);
        if field.preedit().is_some() {
            return None;
        }
        let (undo, redo) = field.history_len();
        Some((
            step,
            match step {
                Step::Undo => undo,
                Step::Redo => redo,
            } != 0,
        ))
    }

    pub(crate) fn break_typing(&mut self) {
        for field in self
            .quotes
            .iter_mut()
            .map(|part| &mut part.before)
            .chain([&mut self.after])
        {
            field.break_history_group();
        }
        self.deleting_text = false;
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

    pub(crate) fn focus(&mut self, keys: &Keys, index: usize, tx: &mut Tx) {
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

    fn key_field(&self, keys: &Keys, tx: &Tx) -> Option<usize> {
        if tx.focus_within(&keys.after) {
            Some(self.quotes.len())
        } else {
            (0..self.quotes.len()).find(|&at| tx.focus_within(&keys.before(at)))
        }
    }

    pub(crate) fn has_keyboard(&self, keys: &Keys, tx: &Tx) -> bool {
        self.key_field(keys, tx).is_some()
    }

    /// An editor takes its own keys except at a boundary between fields.
    pub(crate) fn key(&mut self, keys: &Keys, ev: &KeyEvent, tx: &mut Tx, files: usize) -> KeyUse {
        if ev.mods != Mods::default() {
            return KeyUse::Pass;
        }
        let last = self.quotes.len();
        let Some(at) = self.key_field(keys, tx) else {
            return KeyUse::Pass;
        };
        let field = self.quotes.get(at).map_or(&self.after, |part| &part.before);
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
                    .child(crate::ui::pressable(
                        row()
                            .key(format!("{}-unquote-{index}", self.kind))
                            .role("button")
                            .label(spoken::about_text(
                                rules::REMOVE_LABEL,
                                &part.quote,
                                sentences::Language::English,
                            ))
                            .focusable(true)
                            .preserve_focus_on_press(true)
                            .cursor(Cursor::Pointer)
                            .size(22., 22.)
                            .center()
                            .radius(11.)
                            .hover(p.sheet_2)
                            .child(icon(&icons::X, 12., p.ink_3)),
                        move |s: &mut App, tx: &mut Tx| remove(s, index, tx),
                    )),
            );
        }
        tray
    }
}
