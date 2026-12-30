//! The chat's commands on the platform's shortcut key (⌘ on macOS, Ctrl
//! elsewhere). They work while the chat's message box has the keyboard,
//! where the chat's letter keys type, as well as in the chat itself. Core
//! names the chord for each command and the keys the status bar shows while
//! the person types; the chat's own key path carries each command out.

use alfonso_core::pane_keys::Hint;
use alfonso_core::panes::chat_ring::{self, Chord, Kind, Typing};
use rune::{El, Key, KeyEvent, Tx};

use super::chat_ref::{ChatRef, OwnedChatRef};
use crate::shown::Shown;
use crate::source::quick_sessions::area;
use crate::state::{App, InWindow, WindowId};
use crate::views::{Component, NodeView as _};

/// Takes a shortcut-key chord that names one of the chat's commands while a
/// Chat pane or its message box has the keyboard, and carries the command
/// out there. Nothing is sent again on a held key: Send now ignores a
/// repeat, as the chat's own `s` does.
pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let mods = ev.mods;
    // Control with ⌘ on macOS (⌃⌘D looks a word up) and the Windows or
    // Super key with Ctrl elsewhere make other chords.
    let other = if cfg!(target_os = "macos") {
        mods.ctrl
    } else {
        mods.logo
    };
    let window = s.windows.get(tx.window_key());
    if !mods.cmd || mods.alt || other {
        return false;
    }
    // Under a quick session the page's layout mode and its pane letters wait
    // as they are, and take no keys.
    if !s.covered(tx.window_key()) && (window.layout.on || *window.pane_letters) {
        return false;
    }
    let chord = match ev.key {
        Key::Command(letter) => Chord::Char(letter.to_ascii_lowercase()),
        Key::Enter => Chord::Return,
        _ => return false,
    };
    let Some(command) = chat_ring::command(chord, mods.shift, tx.key_base()) else {
        return false;
    };
    let Some((pane, chat)) = keyboard_in(s, tx) else {
        return false;
    };
    let chat = chat.as_ref();
    if let ChatRef::Agent(agent) = chat
        && s.data.archived_place(agent).is_some()
    {
        return false;
    }
    // In the message box the model's chord records a voice message where
    // the box offers one; from the chat itself it still opens the picker.
    if command == chat_ring::Key::Model && in_box(s, pane, chat, tx) {
        let which = s.windows.id_of(tx.window_key());
        if let Some(spot) = voice_offered(s, which, pane, chat) {
            if !tx.key_repeat() {
                crate::voice::press(s, &spot, tx);
            }
            return true;
        }
    }
    // The chord is the chat's even when its command finds nothing to act
    // on: the message box would take ⌘⇧Return as ⌘Return and send the
    // draft after the turn.
    super::pane::press(s, pane, chat, command, ev, tx);
    true
}

/// Where the chat's message box in pane `pane` of the window `which`
/// records a voice message.
pub(super) fn voice_spot(which: WindowId, pane: u64, chat: ChatRef) -> crate::voice::Spot {
    let agent = match chat {
        ChatRef::Agent(agent) => agent,
        ChatRef::Quick(chat) => return super::quick::voice_spot(which, chat),
    };
    crate::voice::Spot {
        at: crate::voice::VoiceBox::Chat {
            agent: agent.to_owned(),
        },
        alfonso: Some(agent.to_owned()),
        prefix: format!("chat-{pane}"),
        field: super::composer::words_key(pane, agent),
    }
}

/// [`voice_spot`], where the box offers a voice message now.
fn voice_offered(s: &App, which: WindowId, pane: u64, chat: ChatRef) -> Option<crate::voice::Spot> {
    let offered = match chat {
        ChatRef::Agent(_) => {
            super::composer::takes_words(s, chat)
                && crate::voice::offered(s, &voice_spot(which, pane, chat))
        }
        ChatRef::Quick(chat) => super::quick::voice_offered(s, which, chat),
    };
    offered.then(|| voice_spot(which, pane, chat))
}

/// The Chat pane of the window `tx` runs in that holds the keyboard itself
/// or in its message box, with the chat it shows. While a quick session
/// covers the page, that is the session's own.
fn keyboard_in(s: &App, tx: &Tx) -> Option<(u64, OwnedChatRef)> {
    let here = |pane: u64, chat: ChatRef| {
        tx.focused() == Some(crate::holder::pane_key(pane).as_str()) || in_box(s, pane, chat, tx)
    };
    if s.covered(tx.window_key()) {
        let visit = area::visit(s, tx.window_key())?;
        let (pane, chat) = (visit.chat_pane(), ChatRef::Quick(&visit.shown.chat));
        return here(pane, chat).then(|| (pane, chat.owned()));
    }
    let root = &s.view_of(tx.window_key()).root;
    root.panes().into_iter().find_map(|(pane, component)| {
        if component != Component::Chat {
            return None;
        }
        let (_, agent) = root
            .pane_subject(pane)
            .filter(|(_, agent)| !agent.is_empty())?;
        let chat = ChatRef::Agent(agent);
        here(pane, chat).then(|| (pane, chat.owned()))
    })
}

/// The Chat pane of a Fonso, in the window `tx` runs in, whose message box
/// holds the keyboard, with that Fonso.
pub(crate) fn typing_in(s: &App, tx: &Tx) -> Option<(u64, String)> {
    let (pane, chat) = keyboard_in(s, tx)?;
    match chat.as_ref() {
        chat @ ChatRef::Agent(agent) if in_box(s, pane, chat, tx) => Some((pane, agent.to_owned())),
        _ => None,
    }
}

/// Whether one of the message box's fields holds the keyboard: its last
/// field, or one standing above a quote.
fn in_box(s: &App, pane: u64, chat: ChatRef, tx: &Tx) -> bool {
    field_in_use(s, pane, chat, tx).is_some()
}

/// The key of the message box's field that holds the keyboard, if one does.
pub(super) fn field_in_use(s: &App, pane: u64, chat: ChatRef, tx: &Tx) -> Option<String> {
    let quotes = match chat {
        ChatRef::Agent(agent) => s.composer(agent).map_or(0, |chat| chat.draft.quotes.len()),
        ChatRef::Quick(chat) => s
            .windows
            .has(tx.window_key())
            .then(|| s.windows.number(tx.window_key()))
            .and_then(|window| s.data.quick_sessions.chats.draft(window, chat))
            .map_or(0, |draft| draft.words.quotes.len()),
    };
    let keys = super::composer::keys(pane, chat);
    std::iter::once(keys.after.clone())
        .chain((0..quotes).map(|at| keys.before(at)))
        .find(|field| tx.focus_within(field))
}

/// Records which Chat pane's message box holds the keyboard of the window
/// `tx` runs in, as one of its fields gains or loses it.
pub(super) fn box_focus(s: &mut App, pane: u64, chat: ChatRef, focused: bool, tx: &Tx) {
    // A window that has just closed has no box to ask.
    if s.windows.find(tx.window_key()).is_some() {
        let typing = focused || in_box(s, pane, chat, tx);
        record_typing(s, pane, typing, tx);
    }
}

/// Records whether the message box of pane `pane`, a chat's or a room's,
/// holds the keyboard of the window `tx` runs in. Focus moving between two
/// boxes can be heard in either order, so a box clears only its own pane. A
/// window that has just closed keeps nothing.
pub(crate) fn record_typing(s: &mut App, pane: u64, typing: bool, tx: &Tx) {
    let Some(window) = s.windows.find(tx.window_key()) else {
        return;
    };
    let held = *Shown::peek(&window.chat_typing);
    let now = if typing {
        Some(pane)
    } else if held == Some(pane) {
        None
    } else {
        held
    };
    if now != held {
        *s.windows.get_mut(tx.window_key()).chat_typing = now;
    }
}

/// Records whether words are selected in a writable chat ([`note_selection`]).
pub(super) fn watch_selection(viewport: El, pane: u64) -> El {
    viewport.on_selection_change(move |s: &mut App, change, tx| {
        note_selection(s, pane, change.selection(), tx);
    })
}

/// Records whether `selection`, what is selected in the chat or room of pane
/// `pane`, holds words, so the status bar can tell whether Quote has words to
/// take. The selection is the window's own.
pub(crate) fn note_selection(
    s: &mut App,
    pane: u64,
    selection: Option<&rune::TextSelection>,
    tx: &mut Tx,
) {
    let words = selection.is_some_and(|selected| !selected.text().trim().is_empty());
    let Some(window) = s.windows.live_mut(tx.window_key()) else {
        return;
    };
    let held = *Shown::peek(&window.chat_selected);
    let now = if words {
        Some(pane)
    } else if held == Some(pane) {
        None
    } else {
        held
    };
    if now == held {
        tx.live_only();
    } else {
        *window.chat_selected = now;
    }
}

/// The keys the status bar names while the person types in this chat's
/// message box. Each command is named only where pressing it would act, as
/// the chat's own key path decides. A quick session's box lists no commands
/// and no names, so it names neither key.
pub(crate) fn hints<'a>(s: &InWindow, pane: u64, chat: impl Into<ChatRef<'a>>) -> Vec<Hint> {
    let chat = chat.into();
    let subject = chat.subject();
    let reader = s.chat_reader(s.id(), pane, subject.key());
    let ringed_message = reader
        .and_then(|chat| chat.ringed_kind())
        .is_some_and(|kind| matches!(kind, Kind::Message));
    let (box_there, look, model) = match chat {
        ChatRef::Agent(agent) => (
            s.has_chat_composer(agent),
            s.chat_look(agent),
            super::pane::model_picker(s, s.id(), pane, agent)
                && voice_offered(s, s.id(), pane, chat).is_none(),
        ),
        ChatRef::Quick(_) => (
            true,
            s.window().quick_look.as_ref().map(|look| &look.chat),
            super::quick::changes_model(s, s.id())
                && voice_offered(s, s.id(), pane, chat).is_none(),
        ),
    };
    // Quote takes the selected words, else the ringed message, else the
    // newest reply; a recorded chat takes no quotes. Whether the box is
    // there is read without following its draft, so a letter typed in it
    // builds the bar no more than it did.
    let quote = box_there
        && super::composer::takes_words(s, chat)
        && reader.is_some()
        && !s.chat_is_recorded(subject.key())
        && (*s.window().chat_selected == Some(pane)
            || ringed_message
            || s.has_reply(s.id(), pane, subject.key()));
    let mut hints = chat_ring::typing_hints(
        cfg!(target_os = "macos"),
        Typing {
            draft_only: look.is_some_and(|look| look.draft_only),
            send_now: reader.and_then(|chat| chat.sendable_now()).is_some(),
            quote,
            model,
            running: look.is_some_and(|look| look.running),
            interruptible: look.is_some_and(|look| look.interruptible),
            keys: s.input.keys(),
        },
    );
    if matches!(chat, ChatRef::Quick(_)) {
        hints.retain(|(key, _)| !matches!(*key, "/" | "@"));
    }
    hints
}
