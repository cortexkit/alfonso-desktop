//! What a typed letter does in a chat or a room after a click.
//!
//! A pane that has the keyboard takes single letters as commands. A click
//! gives a pane the keyboard too, and nothing on the screen shows it, so a
//! person who clicks on an answer and types means the message box. While the
//! pointer gave the keyboard (`pointer_led`, which Rune's focus rings follow
//! as well), a typed character therefore goes into the pane's message box,
//! and the keyboard with it. Tab, an arrow and the like, and Escape make the
//! letters commands again.
//!
//! It holds for each pane with a message box: a Fonso's chat, a quick
//! session's and a room. A room opened as a dialog keeps its letters until
//! the person clicks in it, as the click that opened it was made elsewhere.

use std::borrow::Cow;

use rune::{El, Ime, Key, KeyEvent, Mods, TextEdit, Tx, el};

use super::chat_ref::{ChatRef, OwnedChatRef};
use crate::composer_mentions::{self as mentions, BoxAt};
use crate::dialog::room::{self as room_dialog, PANE as DIALOG};
use crate::holder::pane_key;
use crate::panes::room_posts;
use crate::shown::{Change, Shown, ShownBy};
use crate::source::quick_sessions::area;
use crate::state::{App, InWindow, WindowId};
use crate::views::{Component, NodeView as _};
use crate::voice::VoiceBox;

/// The message box of a pane, by what it writes to.
enum MessageBox {
    Chat(OwnedChatRef),
    /// A room's, by the room's id.
    Room(String),
}

/// The message box in pane `pane` of the window `window`: none where the
/// pane has none, or where another notice stands in its place.
fn box_in(s: &App, window: WindowId, pane: u64) -> Option<MessageBox> {
    let room = || {
        let room = room_posts::host_room(s, window, pane)?;
        room_posts::can_write(s, window, pane).then(|| MessageBox::Room(room.id.clone()))
    };
    if pane == DIALOG {
        room_dialog::opened(s, window)?;
        return room();
    }
    if let Some(visit) = area::visit(s, window) {
        // Not while the chat's pane shows another of its tabs.
        let drawn = visit.chat_shown() == Some(pane) && s.windows.get(window).quick_look.is_some();
        return drawn.then(|| MessageBox::Chat(ChatRef::Quick(&visit.shown.chat).owned()));
    }
    if s.covered(window) || crate::panes::start::shows(s, window).is_some() {
        return None;
    }
    let root = &s.view_of(window).root;
    let (_, component) = root.panes().into_iter().find(|(id, _)| *id == pane)?;
    match component {
        Component::Chat => {
            let (_, agent) = root.pane_subject(pane)?;
            (s.has_chat_composer(agent)
                && s.data.archived_place(agent).is_none()
                && s.data.moved_away(agent).is_none())
            .then(|| MessageBox::Chat(ChatRef::Agent(agent).owned()))
        }
        Component::Room => room(),
        _ => None,
    }
}

impl MessageBox {
    /// Whether the box takes words now: not one whose words are only kept to
    /// copy, nor one a voice message records in.
    fn takes_words(&self, s: &App, window: WindowId, pane: u64) -> bool {
        match self {
            Self::Chat(chat) => {
                let chat = chat.as_ref();
                let spot = super::shortcuts::voice_spot(window, pane, chat);
                super::composer::takes_words(s, chat) && s.voice.held(&spot.at).is_none()
            }
            Self::Room(room) => s
                .voice
                .held(&VoiceBox::Room { room: room.clone() })
                .is_none(),
        }
    }

    /// Edits the box's last field with `put`, as a key typed there would.
    fn edit(&self, s: &mut App, window: WindowId, pane: u64, put: impl FnOnce(&mut TextEdit)) {
        let at = match self {
            Self::Chat(OwnedChatRef::Agent(agent)) => BoxAt::Chat {
                pane,
                agent: agent.clone(),
            },
            Self::Room(room) => BoxAt::Room {
                pane,
                room: room.clone(),
            },
            Self::Chat(chat) => {
                let chat = chat.as_ref();
                put(super::composer::draft_field(s, window, chat, None));
                super::composer::keep_draft(s, window, chat);
                return;
            }
        };
        mentions::type_into(s, window, &at, put);
    }

    /// Gives the box's last field the keyboard.
    fn focus(&self, pane: u64, tx: &mut Tx) {
        let key = match self {
            Self::Chat(chat) => super::composer::chat_words_key(pane, chat.as_ref()),
            Self::Room(room) => room_posts::words_key(pane, room),
        };
        crate::ui::focus(tx, key);
    }
}

/// Whether what is typed in pane `pane` goes into its message box: the pane
/// has one, and the pointer led to where the keyboard is.
fn typed_in(s: &App, window: WindowId, pane: u64) -> Option<MessageBox> {
    let clicked = pane != DIALOG || room_posts::dialog_clicked(s, window);
    box_in(s, window, pane).filter(|_| clicked && *s.windows.get(window).pointer_led)
}

/// [`typed_in`], for what names the keys of pane `pane`.
pub(crate) fn types(s: &InWindow, pane: u64) -> bool {
    typed_in(s, s.id(), pane).is_some()
}

/// The pane of the window `tx` runs in, or its room dialog, that has the
/// keyboard itself, not a control inside it.
fn keyboard_pane(s: &App, window: WindowId, tx: &Tx) -> Option<u64> {
    if s.windows.get(window).dialog.is_some() {
        let on_dialog = tx.focused() == Some(room_posts::focus_key(DIALOG).as_str());
        return (on_dialog && room_dialog::opened(s, window).is_some()).then_some(DIALOG);
    }
    let pane = match area::visit(s, window) {
        Some(visit) => visit.focused(),
        None => *s.windows.get(window).focused_pane,
    }?;
    (tx.focused() == Some(pane_key(pane).as_str())).then_some(pane)
}

/// Whether words are selected in pane `pane`, which `q` then quotes.
pub(crate) fn selected(s: &App, window: WindowId, pane: u64) -> bool {
    *s.windows.get(window).chat_selected == Some(pane)
}

/// A key while a pane has the keyboard from a click, before any of the
/// pane's or the window's commands: a typed character goes to the end of
/// what the message box holds, and the box has the keyboard for the rest.
/// While the box takes no words, the character is lost there and still runs
/// no command. Returns whether it took the key.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    // The characters a text field would type: with Shift, and with the key
    // that types a third sign on the person's keyboard, but not a chord.
    if !matches!(ev.key, Key::Text(_)) || ev.is_command_chord() || ev.mods.logo {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    let Some(pane) = keyboard_pane(s, window, tx) else {
        return false;
    };
    let Some(message_box) = typed_in(s, window, pane) else {
        return false;
    };
    let own = s.windows.get(window);
    let page = pane != DIALOG && !s.covered(window);
    if own.menu.is_some() || page && (own.layout.on || *own.pane_letters) {
        return false;
    }
    let quotes = matches!(&ev.key, Key::Text(typed) if typed == "q") && ev.mods == Mods::default();
    if quotes && selected(s, window, pane) {
        return false;
    }
    if message_box.takes_words(s, window, pane) {
        message_box.edit(s, window, pane, |edit| {
            edit.set_caret(edit.text.len());
            edit.key(ev, None);
        });
        message_box.focus(pane, tx);
    }
    true
}

/// What an input method composes while a pane has the keyboard from a
/// click, which [`caret`] turns on for it. The composition shows in the
/// message box as it goes ([`drawn`]). The box gets the words and the
/// keyboard only once it is done: moving the keyboard any earlier ends a
/// composition, and with it the first characters.
pub(crate) fn composed(s: &mut App, ev: &Ime, tx: &mut Tx) -> bool {
    if !matches!(ev, Ime::Preedit(..) | Ime::Commit(_)) || !s.windows.has(tx.window_key()) {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    if Shown::peek(&s.windows.get(window).composed).is_some() {
        *s.windows.get_mut(window).composed = None;
    }
    let Some(pane) = keyboard_pane(s, window, tx) else {
        return false;
    };
    let Some(message_box) =
        typed_in(s, window, pane).filter(|held| held.takes_words(s, window, pane))
    else {
        return false;
    };
    match ev {
        Ime::Preedit(words, ..) if !words.is_empty() => {
            *s.windows.get_mut(window).composed = Some((pane, words.clone()));
        }
        Ime::Commit(words) if !words.is_empty() => {
            message_box.edit(s, window, pane, |edit| {
                edit.set_caret(edit.text.len());
                edit.ime(ev);
            });
            message_box.focus(pane, tx);
        }
        _ => {}
    }
    true
}

/// The words the message box of pane `pane` shows: those it holds, `held`,
/// with what an input method is composing for it after them ([`composed`]).
pub(crate) fn drawn<'a>(s: &InWindow, pane: u64, held: &'a TextEdit) -> Cow<'a, TextEdit> {
    if *ShownBy::of(&s.window().typed_here, &pane) != Some(pane) {
        return Cow::Borrowed(held);
    }
    match &*s.window().composed {
        Some((of, words)) if *of == pane && types(s, pane) => {
            let mut shown = held.clone();
            shown.set_caret(shown.text.len());
            shown.insert(words);
            Cow::Owned(shown)
        }
        _ => Cow::Borrowed(held),
    }
}

/// Notes in the window which pane's message box takes what is typed now
/// ([`caret`]). Returns whether that changed.
pub(crate) fn keep_typed_here(s: &mut App, window: WindowId) -> bool {
    let pane = if room_dialog::opened(s, window).is_some() {
        Some(DIALOG)
    } else {
        match area::visit(s, window) {
            Some(visit) => visit.focused(),
            None => *s.windows.get(window).focused_pane,
        }
    };
    let here = pane.filter(|&pane| {
        typed_in(s, window, pane).is_some_and(|held| held.takes_words(s, window, pane))
    });
    let target = &mut s.windows.get_mut(window).typed_here;
    let before = *ShownBy::peek(target);
    if before == here {
        return false;
    }
    // Only the two boxes gaining or losing the composition caret change.
    // Other panes can even show this same chat, with their own detail level.
    ShownBy::apply(target, |held| {
        *held = here;
        Change::Keys(before.into_iter().chain(here).collect())
    });
    true
}

/// Where an input method composes the first characters typed after a click,
/// a mark without a size in the message box of pane `pane`. Without it the
/// system hands over the plain letters of the keys, and an accent key typed
/// first gives nothing. Not there while letters are the pane's commands,
/// which an input method would compose instead.
pub(crate) fn caret(s: &InWindow, pane: u64) -> Option<El> {
    (*ShownBy::of(&s.window().typed_here, &pane) == Some(pane)).then(|| {
        el().key(format!("typed-here-{pane}"))
            .absolute(14., 12.)
            .size(1., 18.)
            .a11y_hidden()
            .ime_cursor()
    })
}

/// Whether `ev` is Escape in a pane with a message box that has the keyboard
/// from a click: the person then has the pane's letters as commands, as when
/// a key gave the pane the keyboard. Not in a dialog, which Escape closes.
pub(crate) fn lets_go(s: &App, ev: &KeyEvent, tx: &Tx) -> bool {
    if ev.key != Key::Escape || ev.mods != Mods::default() || !s.windows.has(tx.window_key()) {
        return false;
    }
    let window = s.windows.id_of(tx.window_key());
    keyboard_pane(s, window, tx)
        .is_some_and(|pane| pane != DIALOG && typed_in(s, window, pane).is_some())
}

/// Takes the letters out of `hints`, the keys the status bar names while
/// pane `pane` has the keyboard, where they would be typed.
pub(crate) fn keep_commands(s: &InWindow, pane: u64, hints: &mut Vec<(String, &'static str)>) {
    if types(s, pane) {
        let quotes = selected(s, s.id(), pane);
        hints.retain(|(key, _)| {
            !alfonso_core::pane_keys::types(key) || quotes && key.as_str() == "q"
        });
    }
}
