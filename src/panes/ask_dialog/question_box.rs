//! The ask's bindings for the shared quote editor.

use alfonso_core::menus::{self, Row, TextAction, TextTarget};
use alfonso_core::panes::ask_dialog::composer;
use alfonso_core::panes::chat_files::removals::Item;
use alfonso_core::panes::room::quote_box::{Remove, chat_source};
use rune::{El, KeyEvent, Tx};
use std::rc::Rc;

use super::closed_draft::{Slot, ToChat};
use super::{ASKED, Dialog, QUESTION, field_editor, photos, send};
use crate::quote_box::{Draft, KeyUse, Keys};
use crate::state::{App, InWindow, Which};

/// The colour of a quote's strip in the open ask, in the question's box and
/// in the thread alike: the accent colour of the agent that asked, or the
/// stronger rule colour when the ask names no agent the app knows.
pub(super) fn strip(s: &App, which: impl Which) -> rune::Color {
    let agent = s
        .windows
        .get(which)
        .dialog
        .as_ref()
        .and_then(|dialog| match dialog {
            Dialog::Ask(opened) => s.agent(&opened.taken.agent),
            _ => None,
        });
    agent.map_or(s.palette.rule_2, |agent| {
        crate::ui::accent(Some(agent), &s.palette).color()
    })
}

pub(super) fn offers_quote(s: &App, which: impl Which) -> bool {
    matches!(&*s.windows.get(which).dialog, Some(Dialog::Ask(opened)) if
        composer::offers_quote(opened.taken.kind, opened.closed.is_some())
            && opened.exchange.over.is_none()
            && s.model.asks.iter().any(|ask| ask.id == opened.id))
}

pub(super) fn quote_target(s: &App, which: impl Which) -> Option<&str> {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    composer::takes_quote(opened.taken.kind, send::can_act(s, which)).then_some(opened.id.as_str())
}

fn quote(s: &mut App, ask: &str, passage: &str, tx: &mut Tx) {
    if quote_target(s, tx.window_key()) != Some(ask) {
        return;
    }
    if field_editor(s, tx.window_key(), ask, ASKED).add(passage) {
        keep(s, ask, tx);
        crate::ui::focus(tx, QUESTION);
    }
}

pub(super) fn quote_selection(s: &mut App, tx: &mut Tx) {
    if let Some(words) = crate::menu::selection(tx)
        && let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog
    {
        quote(s, &opened.id.clone(), &words, tx);
    }
}

/// A selection belongs to this passage only if its text is in the keyed
/// element. Markdown can have several selectable children in one passage.
pub(super) fn selected_in(tx: &Tx, key: &str) -> Option<String> {
    let selection = tx.text_selection()?;
    if !selection
        .texts()
        .iter()
        .all(|part| part.path().split('/').any(|segment| segment == key))
    {
        return None;
    }
    menus::selection(selection.text()).map(str::to_owned)
}

pub(super) fn quote_hit(s: &mut App, tx: &mut Tx, key: &str, whole: &str) {
    if let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog {
        let passage = chat_source(&selected_in(tx, key).unwrap_or_default(), || {
            Some(whole.into())
        });
        quote(s, &opened.id.clone(), &passage, tx);
    }
}

/// A literal passage, such as a person's earlier answer.
pub(super) fn words(s: &App, key: impl Into<String>, words: &str) -> El {
    shown(s, key, words.to_owned(), words)
}

/// A question's words without its Markdown. Whole-passage actions keep the source.
pub(super) fn question_words(s: &App, key: impl Into<String>, source: &str) -> El {
    let words = alfonso_core::panes::notices_panel::words_with_lines(source);
    shown(s, key, words, source)
}

fn shown(s: &App, key: impl Into<String>, words: String, source: &str) -> El {
    // Plain selectable text otherwise uses Rune's faint default highlight.
    // Use the same colour as Markdown, including on a picked option's wash.
    let text = rune::text(words)
        .selectable(true)
        .selection_color(s.kit.selection());
    passage(text, key, source)
}

/// The words on the face of a control that a press acts on, such as an
/// option that answers the ask. They are plain text, not selectable text,
/// so that a press on them is a press on the control like one beside them:
/// selectable text has a gesture of its own for the primary button, and a
/// press that travels across the words selected them and pressed nothing.
/// The words are copied and quoted whole, from the right-click menu and
/// with the middle button.
pub(super) fn face(key: impl Into<String>, words: &str) -> El {
    let key = key.into();
    let whole = Rc::<str>::from(words);
    let (middle, middle_words) = (key.clone(), whole.clone());
    rune::text(alfonso_core::panes::notices_panel::words_with_lines(words))
        .key(key)
        .on_middle_press(move |s: &mut App, tx: &mut Tx| quote_hit(s, tx, &middle, &middle_words))
        .on_secondary_press(move |s: &mut App, point, tx| {
            let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
                return;
            };
            let ask = opened.id.clone();
            let rows = menus::text(
                TextTarget::AskDialog,
                true,
                offers_quote(s, tx.window_key()),
            );
            let whole = whole.clone();
            crate::menu::Opened::show_at(s, tx, point, "Selection commands", rows, move |action| {
                match action {
                    TextAction::Copy => crate::menu::Item::copy(action.label(), whole.to_string()),
                    TextAction::Quote => quote_item(&ask, action, whole.to_string()),
                    _ => unreachable!("ask passage menu command"),
                }
            });
        })
}

/// Binds the secondary and middle presses to the passage under the pointer.
/// A selection elsewhere in the dialog does not replace that passage.
pub(super) fn passage(element: El, key: impl Into<String>, words: &str) -> El {
    let key = key.into();
    let middle = key.clone();
    let whole = Rc::<str>::from(words);
    let middle_words = whole.clone();
    element
        .key(key.clone())
        .on_middle_press(move |s: &mut App, tx: &mut Tx| quote_hit(s, tx, &middle, &middle_words))
        .on_secondary_press(move |s: &mut App, point, tx| {
            let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
                return;
            };
            let ask = opened.id.clone();
            let selected = selected_in(tx, &key);
            let quotes = offers_quote(s, tx.window_key());
            let mut rows = menus::text(TextTarget::AskDialog, selected.is_some(), quotes);
            if selected.is_none() && quotes && !whole.trim().is_empty() {
                rows.push(Row::Command(TextAction::Quote));
            }
            crate::menu::Opened::show_at(s, tx, point, "Selection commands", rows, |action| {
                match action {
                    TextAction::Copy => crate::menu::Item::copy(
                        action.label(),
                        selected.clone().expect("selected text"),
                    ),
                    TextAction::Quote => quote_item(
                        &ask,
                        action,
                        chat_source(selected.as_deref().unwrap_or_default(), || {
                            Some(whole.to_string())
                        }),
                    ),
                    _ => unreachable!("ask passage menu command"),
                }
            });
            if selected.is_some() {
                tx.clear_text_selection();
            }
        })
}

pub(super) fn quote_item(ask: &str, action: TextAction, words: String) -> crate::menu::Item {
    let ask = ask.to_owned();
    crate::menu::Item::action(action.label(), move |s, tx| quote(s, &ask, &words, tx))
}

pub(super) fn keys() -> Keys {
    // Only one ask dialog is mounted in a window.
    Keys::new("ask", 0, QUESTION.into())
}

fn keep(s: &mut App, ask: &str, tx: &Tx) {
    super::keep_field(s, tx.window_key(), ask, ASKED);
}

fn remove(s: &mut App, ask: &str, index: usize, tx: &mut Tx) {
    let draft = field_editor(s, tx.window_key(), ask, ASKED);
    draft.break_typing();
    if let Some(quote) = draft.remove(index, &keys(), tx) {
        let words = draft.saved();
        super::removals_mut(s, ask, ASKED).record(words, Item::Quote(quote));
        keep(s, ask, tx);
    }
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    let id = opened.id.clone();
    for field in [ASKED, super::ANSWER] {
        let (keys, editor) = photos::editor_for_tray(s, &id, field, tx);
        let which = s.windows.id_of(tx.window_key());
        let Some(held) = s
            .windows
            .get(which)
            .boxes
            .ask(&super::draft_at(&id, &editor))
        else {
            continue;
        };
        if !held.draft.has_keyboard(&keys, tx) {
            continue;
        }
        if let Some((step, can_type)) = held.draft.history_key(&keys, ev, tx) {
            let words = held.draft.saved();
            let next = s
                .panes
                .ask_dialog
                .drafts
                .get(&super::draft_at(&id, field))
                .and_then(|shared| shared.removals.next(step, &words, can_type))
                .map(|(id, item)| (id, item.clone()));
            let Some((removal, item)) = next else {
                return false;
            };
            let changed = match item {
                Item::Quote(quote) => {
                    let draft = field_editor(s, which, &id, &editor);
                    let changed = draft.quote_history(step, quote, &keys, tx);
                    if changed.is_some() {
                        keep(s, &id, tx);
                    }
                    changed
                }
                item => photos::file_history(s, &id, field, step, item, tx),
            };
            if let Some(item) = changed {
                let draft = field_editor(s, which, &id, &editor);
                draft.break_typing();
                let words = draft.saved();
                super::removals_mut(s, &id, field).did(step, removal, words, item);
            }
            return true;
        }
        let files = photos::removable_count(s, which, &id, field);
        let draft = field_editor(s, which, &id, &editor);
        return match draft.key(&keys, ev, tx, files) {
            KeyUse::Pass => false,
            KeyUse::Moved => true,
            KeyUse::Remove(Remove::Quote(index)) => {
                remove(s, &id, index, tx);
                true
            }
            KeyUse::Remove(Remove::File(index)) => {
                photos::remove_in_box(s, &id, field, index, tx);
                true
            }
        };
    }
    false
}

/// The quotes over the question's box, from the window's editors `draft`.
/// `to_chat` is what the box was drawn to send once its question closed;
/// Return in a quote's field then sends the whole box there.
pub(super) fn tray(
    s: &InWindow,
    ask: &str,
    draft: &Draft,
    to_chat: Option<&Rc<ToChat>>,
) -> Option<El> {
    if draft.quotes.is_empty() {
        return None;
    }
    let window = s.id();
    let (edit, save, focus, unquote) = (
        ask.to_owned(),
        ask.to_owned(),
        ask.to_owned(),
        ask.to_owned(),
    );
    let strip = strip(s, s.id());
    Some(keys().tray(
        s,
        draft,
        strip,
        |index, area| {
            let (edit, save) = (edit.clone(), save.clone());
            let area = area
                .on_edit(move |s: &mut App| field_editor(s, window, &edit, ASKED).field(index))
                .on_change(move |s, tx| {
                    super::parts::field_changed(s, tx.window_key(), &save, ASKED, None)
                });
            super::parts::message_field(
                area,
                ask.into(),
                Slot::Question,
                Some(index),
                to_chat.cloned(),
            )
        },
        move |s, focused| {
            if s.windows.has(window) {
                field_editor(s, window, &focus, ASKED).first_focus(0, focused);
            }
        },
        move |s, index, tx| remove(s, &unquote, index, tx),
    ))
}
