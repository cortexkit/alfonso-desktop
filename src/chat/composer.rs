//! The chat's bindings for the shared quote editor and its message fields.
//!
//! Each binding takes the chat its box writes to ([`ChatRef`]). An
//! Alfonso's chat goes through that Alfonso's own paths, exactly as before;
//! a quick session's chat only through the quick sessions' own, which keep
//! its words per window under the chat's whole key.

use alfonso_core::input::{self, SendKey};
use alfonso_core::panes::chat_files::ChatFiles;
use alfonso_core::panes::chat_files::removals::Item;
use alfonso_core::panes::room::quote_box::{Remove, chat_source};
use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx};
use rune_kit::TextArea;

use super::chat_ref::{ChatRef, Drawn};
use super::pane::attachment_key;
use crate::composer_mentions::BoxAt;
use crate::quote_box::{Draft, KeyUse, Keys};
use crate::source::quick_sessions::chats as quick;
use crate::state::{App, InWindow, Which, WindowId};
use crate::views::NodeView as _;

/// The input gate's name for the composer control that handles Return.
const MESSAGE_BOX: &str = "message-box";

/// The element keys of the fields of the box over `chat`. A window has one
/// box over a quick session at most, and its fields keep their keys while
/// the panes round it are replaced, so they name no pane.
pub(super) fn keys(pane: u64, chat: ChatRef) -> Keys {
    let kind = match chat {
        ChatRef::Agent(_) => "chat",
        ChatRef::Quick(_) => "quick-chat",
    };
    Keys::new(kind, named_pane(pane, chat), chat_words_key(pane, chat))
}

/// The pane the fields of the box over `chat` in pane `pane` are named by.
fn named_pane(pane: u64, chat: ChatRef) -> u64 {
    match chat {
        ChatRef::Agent(_) => pane,
        ChatRef::Quick(_) => 0,
    }
}

pub(crate) fn words_key(pane: u64, agent: &str) -> String {
    BoxAt::Chat {
        pane,
        agent: agent.to_owned(),
    }
    .key()
}

/// The element key of the last field of the box over `chat`: an Alfonso's
/// as [`words_key`] names it, a quick session's by the chat's whole key, so
/// two computers' chats never share one.
pub(crate) fn chat_words_key(pane: u64, chat: ChatRef) -> String {
    match chat {
        ChatRef::Agent(agent) => words_key(pane, agent),
        ChatRef::Quick(key) => format!(
            "quick-chat-words-{:?}",
            (key.computer(), key.runner(), key.harness(), key.session())
        ),
    }
}

/// One field of the box over `chat` as the window `which` edits it: the
/// words before quote `before`, or the last field.
pub(crate) fn draft_field<'a>(
    s: &'a mut App,
    which: impl Which,
    chat: ChatRef,
    before: Option<usize>,
) -> &'a mut TextEdit {
    match chat {
        ChatRef::Agent(agent) => s.chat_draft_field(which, agent, before),
        ChatRef::Quick(key) => quick::field(s, which, key, before),
    }
}

/// The field keyed `key` of a Fonso's message box on the page the window
/// `which` shows, as that window edits it.
pub(crate) fn field_keyed<'a>(
    s: &'a mut App,
    which: impl Which,
    key: &str,
) -> Option<&'a mut TextEdit> {
    let window = s.windows.id_of(which);
    let (agent, before) = s.shown_panes(window).into_iter().find_map(|(pane, _)| {
        let (_, agent) = s.view_of(window).root.pane_subject(pane)?;
        let quotes = s.composer(agent)?.draft.quotes.len();
        let keys = keys(pane, ChatRef::Agent(agent));
        let before = (0..quotes).find(|at| keys.before(*at) == key);
        (before.is_some() || keys.after == key).then(|| (agent.to_owned(), before))
    })?;
    Some(s.chat_draft_field(window, &agent, before))
}

/// Passes on the window `which`'s edit of the box over `chat`.
pub(super) fn keep_draft(s: &mut App, which: impl Which, chat: ChatRef) {
    match chat {
        ChatRef::Agent(agent) => s.keep_chat_draft(which, agent),
        ChatRef::Quick(key) => quick::keep(s, which, key),
    }
}

/// Whether the box over `chat` still writes where it was drawn to.
fn still_shown(s: &App, which: impl Which, chat: ChatRef, shown: &Drawn) -> bool {
    match (chat, shown) {
        (ChatRef::Agent(agent), Drawn::Agent(_, at)) => s.data.chat_at(agent) == *at,
        (ChatRef::Quick(key), Drawn::Quick(at)) => quick::at(s, which, key) == *at,
        _ => false,
    }
}

/// Whether a key set to Interrupt would stop `chat`'s running turn. A quick
/// session's chat is stopped only by its own Stop, so its keys queue there,
/// as they do in any chat whose reply can't be stopped from here.
fn interruptible(s: &App, chat: ChatRef) -> bool {
    match chat {
        ChatRef::Agent(agent) => s.interruptible(agent).is_some(),
        ChatRef::Quick(_) => false,
    }
}

/// Puts words of the chat into its message box as a quote: `clicked`, else
/// what is selected, else the newest reply.
pub(super) fn quote(
    s: &mut App,
    pane: u64,
    to: ChatRef,
    clicked: Option<&str>,
    tx: &mut Tx,
) -> bool {
    let subject = to.subject();
    if matches!(to, ChatRef::Agent(_)) && !takes_words(s, to) {
        return false;
    }
    if s.chat_is_recorded(subject.key())
        || s.chat_reader(tx.window_key(), pane, subject.key())
            .is_none()
    {
        return false;
    }
    let passage = match clicked {
        Some(text) => text.to_owned(),
        None => {
            let selection = tx.text_selection().map_or("", |selected| selected.text());
            chat_source(selection, || {
                s.newest_reply(tx.window_key(), pane, subject.key())
            })
        }
    };
    let which = tx.window_key();
    if draft_mut(s, which, to).is_some_and(|draft| draft.add(&passage)) {
        keep_draft(s, which, to);
        crate::ui::focus(tx, chat_words_key(pane, to));
    }
    true
}

/// Whether the box over `chat` takes words: not once a quick session is gone,
/// whose words are only kept to copy, nor while a Fonso lives where its chat
/// can't be reached, or once its chat never starts any more, whose box isn't
/// there.
pub(crate) fn takes_words(s: &App, chat: ChatRef) -> bool {
    match chat {
        ChatRef::Agent(agent) => s.data.moved_away(agent).is_none() && !never_starts(s, agent),
        ChatRef::Quick(key) => s.data.quick_sessions.chats.sendable(key),
    }
}

/// Whether the chat of `agent` didn't start and nothing tries it again, so
/// that nothing can be sent to it. A chat with messages did start once: a
/// Fonso brought back to a folder it may not use says that its start failed
/// too, and it goes on with a message once the folder is there.
pub(super) fn never_starts(s: &App, agent: &str) -> bool {
    use alfonso_core::panes::chat_start;
    s.data
        .chat_start(agent)
        .is_some_and(chat_start::cannot_start_here)
        && !s
            .data
            .chat_of(agent)
            .is_some_and(|chat| s.data.chat_has_messages(&chat))
}

/// The window `which`'s own editors of the box over `chat`.
fn draft_mut<'a>(s: &'a mut App, which: impl Which, chat: ChatRef) -> Option<&'a mut Draft> {
    match chat {
        ChatRef::Agent(agent) => s
            .chat_box_mut(which, agent)
            .map(|own| &mut own.editor.draft),
        ChatRef::Quick(key) => quick::quoting(s, which, key),
    }
}

/// How many files the window `which`'s box over `chat` holds, with those that
/// aren't ready yet; none for a chat with no box.
fn files_held(s: &App, which: impl Which, chat: ChatRef) -> Option<usize> {
    let count = |files: &ChatFiles| files.staged.len() + files.lost.len() + files.preparing();
    match chat {
        ChatRef::Agent(agent) => s.composer(agent).map(|chat| count(&chat.files)),
        ChatRef::Quick(key) => {
            let chats = &s.data.quick_sessions.chats;
            let draft = chats.draft(s.windows.number(which), key);
            Some(draft.map_or(0, |draft| count(&draft.files)))
        }
    }
}

pub(crate) fn quote_key(s: &mut App, pane: u64, chat: ChatRef, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let layout = matches!(chat, ChatRef::Agent(_)) && s.windows.get(which).layout.on;
    let Some(files) = files_held(s, which, chat) else {
        return false;
    };
    let Some(draft) = draft_mut(s, which, chat) else {
        return false;
    };
    let keys = keys(pane, chat);
    if let Some((step, can_type)) = draft.history_key(&keys, ev, tx) {
        if layout {
            return false;
        }
        let words = draft.saved();
        let next = super::files::history(s, which, chat)
            .and_then(|history| history.next(step, &words, can_type))
            .map(|(id, item)| (id, item.clone()));
        let Some((id, item)) = next else {
            return false;
        };
        let changed = match item {
            Item::Quote(quote) => {
                let draft = draft_mut(s, which, chat).expect("message box has editors");
                let changed = draft.quote_history(step, quote, &keys, tx);
                if changed.is_some() {
                    keep_draft(s, which, chat);
                }
                changed
            }
            item => super::files::file_history(s, chat, step, item, tx),
        };
        if let Some(item) = changed {
            let draft = draft_mut(s, which, chat).expect("message box has editors");
            draft.break_typing();
            let words = draft.saved();
            if let Some(history) = super::files::history_mut(s, which, chat) {
                history.did(step, id, words, item);
            }
        }
        return true;
    }
    match draft.key(&keys, ev, tx, files) {
        KeyUse::Pass => false,
        KeyUse::Moved => true,
        KeyUse::Remove(Remove::Quote(index)) => {
            unquote(s, pane, chat, index, tx);
            true
        }
        KeyUse::Remove(Remove::File(index)) => {
            super::files::unstage(s, pane, chat, index, tx);
            true
        }
    }
}

fn unquote(s: &mut App, pane: u64, chat: ChatRef, index: usize, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    let Some(draft) = draft_mut(s, which, chat) else {
        return;
    };
    draft.break_typing();
    if let Some(quote) = draft.remove(index, &keys(pane, chat), tx) {
        let words = draft.saved();
        if let Some(history) = super::files::history_mut(s, which, chat) {
            history.record(words, Item::Quote(quote));
        }
        keep_draft(s, which, chat);
    }
}

pub(super) fn file_removed(
    s: &mut App,
    pane: u64,
    chat: ChatRef,
    tx: &mut Tx,
) -> Option<alfonso_core::drafts::Draft> {
    let keys = keys(pane, chat);
    let draft = draft_mut(s, tx.window_key(), chat)?;
    draft.break_typing();
    if !draft.has_keyboard(&keys, tx) {
        draft.focus(&keys, draft.quotes.len(), tx);
    }
    Some(draft.saved())
}

/// The quotes over the message box, from this window's editors `draft`.
/// `shown` is where the box was drawn to send.
pub(super) fn tray(
    s: &InWindow,
    pane: u64,
    chat: ChatRef,
    draft: &Draft,
    shown: &Drawn,
) -> Option<El> {
    if draft.quotes.is_empty() {
        return None;
    }
    let window = s.id();
    let (focused_in, removed_from) = (chat.owned(), chat.owned());
    // A quote is of the chat's own words, in the colour of who said them: an
    // Alfonso has one of its own.
    let strip = match chat {
        ChatRef::Agent(agent) => crate::ui::accent(s.agent(agent), &s.palette).color(),
        ChatRef::Quick(_) => s.palette.ink_4,
    };
    let keys = keys(pane, chat);
    let field = named_pane(pane, chat);
    Some(keys.tray(
        s,
        draft,
        strip,
        |index, area| {
            let edited = chat.owned();
            bind(area, window, pane, chat, Some(index), shown.clone()).on_change(
                move |s: &mut App, tx| {
                    s.windows.get_mut(tx.window_key()).work_search.leave();
                    keep_draft(s, tx.window_key(), edited.as_ref());
                },
            )
        },
        move |s, focused| {
            if let Some(draft) = draft_mut(s, window, focused_in.as_ref()) {
                draft.first_focus(field, focused);
            }
        },
        move |s, index, tx| unquote(s, pane, removed_from.as_ref(), index, tx),
    ))
}

/// Binds one field of the chat's message box. Return, ⌘Return and ⌥Return
/// in any field send the whole message, each as the person set it to while
/// a reply runs (Settings, Appearance, Input). Only the last field offers
/// the list of names at an `@`. `before` is the quote a tray field stands
/// above, or `None` for the last field. `shown` is where the box was drawn
/// to send, which a press must still find.
pub(crate) fn bind(
    area: TextArea,
    window: WindowId,
    pane: u64,
    chat: ChatRef,
    before: Option<usize>,
    shown: Drawn,
) -> TextArea {
    let (edit, paste, submit, keys, focus) = (
        chat.owned(),
        chat.owned(),
        chat.owned(),
        chat.owned(),
        chat.owned(),
    );
    let submit_to = shown.clone();
    area.on_edit(move |s: &mut App| draft_field(s, window, edit.as_ref(), before))
        .on_input_paste(move |s: &mut App, content, _| match paste.as_ref() {
            ChatRef::Agent(agent) => super::files::paste(s, agent, content),
            ChatRef::Quick(key) => super::files::paste_quick(s, window, key, content),
        })
        .on_submit(move |s: &mut App, tx| {
            press(
                s,
                pane,
                submit.as_ref(),
                SendKey::Return,
                before,
                &submit_to,
                tx,
            )
        })
        .on_focus_change(move |s: &mut App, focused, tx| {
            super::shortcuts::box_focus(s, pane, focus.as_ref(), focused, tx);
        })
        .on_key(move |s: &mut App, ev, tx| {
            if attachment_key(s, keys.as_ref(), ev, tx) {
                return true;
            }
            if ev.key == Key::Tab && !ev.mods.cmd && !ev.mods.alt && !ev.mods.ctrl && !ev.mods.logo
            {
                // The approval band is above the editor, not in the pane's
                // usual Tab cycle. When absent, keep Tab inside the editor.
                if ev.mods.shift
                    && let ChatRef::Agent(agent) = keys.as_ref()
                    && let Some(header) = s.agent_model(agent).approval_header()
                {
                    crate::ui::focus(tx, super::approval::key(pane, &header.review));
                }
                return true;
            }
            if ev.key == Key::Escape && ev.mods == Mods::default() {
                crate::ui::focus(tx, crate::holder::pane_key(pane));
                return true;
            }
            if ev.key != Key::Enter {
                return false;
            }
            match send_chord(ev.mods) {
                // A held key acts once; its repeats do nothing.
                Some(Chord::Key(key)) => {
                    if !tx.key_repeat() {
                        press(s, pane, keys.as_ref(), key, before, &shown, tx);
                    }
                    true
                }
                // Shift+Return sends while Return starts new lines, and
                // otherwise starts a new line itself, as in any text field.
                Some(Chord::ShiftReturn)
                    if input::shift_return_does(s.input.plain) != input::Does::NewLine =>
                {
                    if !tx.key_repeat() {
                        send(s, pane, keys.as_ref(), true, before, &shown, tx);
                    }
                    true
                }
                _ => false,
            }
        })
}

/// A Return the message box's own handler takes, besides plain Return,
/// which the field hands to its submit.
enum Chord {
    /// ⌘Return or ⌥Return (Ctrl+Enter or Alt+Enter off macOS).
    Key(SendKey),
    ShiftReturn,
}

/// Which sending chord `mods` make with Return. ⌘⇧Return is not one: it
/// is the chat's Send now, which its shortcut keys take first.
fn send_chord(mods: Mods) -> Option<Chord> {
    // Control on macOS and the Windows or Super key elsewhere make other
    // chords.
    let other = if cfg!(target_os = "macos") {
        mods.ctrl
    } else {
        mods.logo
    };
    if other {
        return None;
    }
    match (mods.cmd, mods.alt, mods.shift) {
        (true, false, false) => Some(Chord::Key(SendKey::Command)),
        (false, true, false) => Some(Chord::Key(SendKey::Option)),
        (false, false, true) => Some(Chord::ShiftReturn),
        _ => None,
    }
}

/// What plain Return does in a message box whose words go to a chat that
/// this dialog or pane doesn't show, so no reply can be stopped from it.
pub(crate) fn return_does(s: &App) -> input::Does {
    input::does(s.input.keys().of(SendKey::Return), false)
}

/// The same for Return with another key; none for a key that sends nothing
/// and starts a new line by itself, as in any text field.
pub(crate) fn chord_does(s: &App, ev: &KeyEvent) -> Option<input::Does> {
    if ev.key != Key::Enter {
        return None;
    }
    match send_chord(ev.mods)? {
        Chord::Key(key) => Some(input::does(s.input.keys().of(key), false)),
        Chord::ShiftReturn => match input::shift_return_does(s.input.plain) {
            input::Does::NewLine => None,
            does => Some(does),
        },
    }
}

/// A plain Return reaches the field's submit even when it should insert a line.
pub(crate) fn message_submit(
    s: &mut App,
    tx: &mut Tx,
    act: impl FnOnce(&mut App, input::Does, &mut Tx),
) {
    let does = return_does(s);
    if !tx.key_repeat() || does == input::Does::NewLine {
        act(s, does, tx);
    }
}

/// Take a sending chord before the field edits its text. A held key still
/// belongs to the field, but must not submit again.
pub(crate) fn message_chord(
    s: &mut App,
    ev: &KeyEvent,
    tx: &mut Tx,
    act: impl FnOnce(&mut App, input::Does, &mut Tx),
) -> bool {
    let Some(does) = chord_does(s, ev) else {
        return false;
    };
    if !tx.key_repeat() {
        act(s, does, tx);
    }
    true
}

/// Which key sends and which starts a new line in a box that can't interrupt.
pub(crate) fn message_keys(s: &App) -> (&'static [&'static str], &'static [&'static str]) {
    const RETURN: &[&str] = &["Return"];
    const SHIFT_RETURN: &[&str] = &["Shift", "Return"];
    if return_does(s) == input::Does::NewLine {
        (SHIFT_RETURN, RETURN)
    } else {
        (RETURN, SHIFT_RETURN)
    }
}

pub(crate) fn message_hints(s: &App, send_action: &'static str) -> [crate::dialog::Hint; 2] {
    let (send, newline) = message_keys(s);
    [(send, send_action), (newline, "New line")]
}

/// The same keys written in a sentence or in the window's status bar.
pub(crate) fn message_key_labels(s: &App) -> (&'static str, &'static str) {
    let shifted = if cfg!(target_os = "macos") {
        "Shift+Return"
    } else {
        "Shift+Enter"
    };
    if return_does(s) == input::Does::NewLine {
        (shifted, input::RETURN)
    } else {
        (input::RETURN, shifted)
    }
}

/// Bind a multiline text input that has its own submit, rather than a chat
/// draft. Rune normally calls `changed` after editing. We call it too when
/// plain Return reaches submit but is supposed to insert a line.
pub(crate) fn message_input(
    field: El,
    edit: impl Fn(&mut App) -> &mut TextEdit + Clone + 'static,
    changed: impl Fn(&mut App, &mut Tx) + Clone + 'static,
    submit: impl Fn(&mut App, &mut Tx) + Clone + 'static,
) -> El {
    let (typed, edited) = (edit.clone(), changed.clone());
    let act = move |s: &mut App, does, tx: &mut Tx| {
        if matches!(does, input::Does::Send { .. }) {
            submit(s, tx);
        } else {
            edit(s).insert("\n");
            edited(s, tx);
        }
    };
    let plain = act.clone();
    field
        .on_edit(typed)
        .on_input_change(changed)
        .on_submit(move |s, tx| message_submit(s, tx, &plain))
        .on_input_key(move |s, ev, tx| message_chord(s, ev, tx, &act))
}

/// `key` was pressed in a field of the chat's message box: it does what
/// the person set it to do (Settings, Appearance, Input). While no reply
/// runs every choice but New line sends; a key set to Interrupt where
/// the running reply can't be stopped from here queues.
fn press(
    s: &mut App,
    pane: u64,
    chat: ChatRef,
    key: SendKey,
    before: Option<usize>,
    shown: &Drawn,
    tx: &mut Tx,
) {
    let choice = s.input.keys().of(key);
    match input::does(choice, interruptible(s, chat)) {
        input::Does::Send { steer } => send(s, pane, chat, steer, before, shown, tx),
        // Return set to Interrupt reaches here through the field's submit,
        // which a held Return repeats.
        input::Does::HoldToInterrupt if tx.key_repeat() => {}
        input::Does::HoldToInterrupt => {
            if !still_shown(s, tx.window_key(), chat, shown)
                || (before.is_none() && super::slash::submit(s, pane, chat, tx))
            {
                return;
            }
            if let (ChatRef::Agent(agent), Drawn::Agent(wake_shown, shown)) = (chat, shown) {
                if let Some(over) = super::too_long::agent(s, agent, false) {
                    super::too_long::notice(over, tx);
                    return;
                }
                s.begin_interrupt(pane, agent, key, (*wake_shown, shown), tx);
            }
        }
        input::Does::NewLine => {
            // An open list of commands still takes Return as a pick.
            if before.is_none() && super::slash::submit(s, pane, chat, tx) {
                return;
            }
            draft_field(s, tx.window_key(), chat, before).insert("\n");
            keep_draft(s, tx.window_key(), chat);
        }
    }
}

fn send(
    s: &mut App,
    pane: u64,
    chat: ChatRef,
    steer: bool,
    before: Option<usize>,
    shown: &Drawn,
    tx: &mut Tx,
) {
    if !still_shown(s, tx.window_key(), chat, shown)
        || (before.is_none() && super::slash::submit(s, pane, chat, tx))
    {
        return;
    }
    let (agent, wake_shown, shown) = match (chat, shown) {
        (ChatRef::Agent(agent), Drawn::Agent(wake_shown, shown)) => (agent, *wake_shown, shown),
        (ChatRef::Quick(_), Drawn::Quick(at)) => {
            quick::press_send(s, at, MESSAGE_BOX, tx);
            return;
        }
        _ => return,
    };
    // The tray is empty after a send, so a tray field that had the keyboard
    // is gone: once the message has gone, the box's last field takes it.
    let focus = before.map(|_| words_key(pane, agent));
    s.chat_send_bound(
        agent,
        steer,
        (MESSAGE_BOX, pane),
        (wake_shown, shown),
        tx,
        move |_, tx| {
            if let Some(key) = focus {
                crate::ui::focus(tx, key);
            }
        },
    );
}
