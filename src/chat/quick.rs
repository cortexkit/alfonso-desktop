//! What a quick session puts into the ordinary Chat pane.
//!
//! A quick session's chat is drawn, typed in and read with the same pane,
//! header, rows and message box as an Alfonso's. This file is only what
//! differs behind them: where the level and width are kept, the session's
//! name in the header, and what the message box writes to. It draws no
//! control the ordinary chat has.
//!
//! The level is the session's own, shared by every window that shows it
//! (`source::quick_sessions::chats`). The width belongs to the window's visit
//! to the session, and goes with it. Neither is written to a page or to the
//! person's settings.

use std::rc::Rc;

use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::{Message, Role};
use rune::{Cursor, El, HasPopup, Key, KeyEvent, Mods, Phase, Tx, col, row};

use super::binding::{ChatBinding, Owner};
use super::chat_ref::{ChatRef, Drawn};
use super::draw::Tones;
use super::levels::{Detail, Level, ResolvedDetail};
use super::pane::{MessageBox, StopHold};
use crate::icons;
use crate::source::quick_sessions::area::{self, visit::At, visit::Visit};
use crate::source::quick_sessions::chats::send::SEND;
use crate::source::quick_sessions::chats::stop::{self, Input, STOP};
use crate::source::quick_sessions::chats::{self as quick, Head};
use crate::source::quick_sessions::deletes::{self, Asked};
use crate::source::quick_sessions::look::UNAVAILABLE;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{CAPTION, RADIUS_CONTROL, S8, S12, TEXT};
use crate::ui::{SEMIBOLD, icon, label};

/// The keys of what the quick session adds to the pane.
pub(crate) const IDENTITY: &str = "quick-chat-identity";
pub(crate) const MORE: &str = "quick-chat-more";
pub(crate) const ALERT: &str = "quick-chat-alert";
pub(crate) const CHECK_AGAIN: &str = "quick-chat-check-again";
pub(crate) const NOTE: &str = "quick-chat-note";

/// What the pane says while the chat's owner can't be reached, and its
/// button.
pub(crate) fn away_words(computer: &str) -> String {
    format!("{computer} can\u{2019}t be reached. This is the last copy of the chat.")
}
pub(crate) const CHECK_AGAIN_WORDS: &str = "Check again";
/// Said after the session's name while the row it came from isn't proved.
pub(crate) const LAST_KNOWN: &str = " \u{b7} Last known";
/// The button for the session's own actions.
pub(crate) const ACTIONS: &str = "Session actions";
/// Whose work the detail panel says the chat shows.
const WHOSE: &str = "this session";

/// The room at each end of the line above the message box, the same as the
/// box's own notes have.
const ALERT_INSET: f32 = 14.;

/// How much sooner than what stands beside it a part gives way. Against a
/// neighbour's 1, it narrows to nothing before the neighbour loses a letter.
const FIRST: f32 = 10_000.;

/// The session's actions button in the header: its room, within a header 32
/// points high, and its icon.
const MORE_SIDE: f32 = 24.;
const MORE_ICON: f32 = 15.;

/// The binding of the Chat pane drawn under `pane` in window `window`'s
/// visit to `chat`.
pub(crate) fn binding(visit: &Visit, pane: u64) -> ChatBinding {
    ChatBinding::new(Session {
        chat: visit.shown.chat.clone(),
        visit: visit.serial(),
        pane,
    })
}

/// The binding of pane `pane` in window `window`'s visit, while that is the
/// visit's Chat pane.
pub(crate) fn binding_in(s: &App, window: impl Which, pane: u64) -> Option<ChatBinding> {
    area::visit(s, window)
        .filter(|visit| visit.chat_pane() == pane)
        .map(|visit| binding(visit, pane))
}

/// A quick session's Chat pane in one visit.
struct Session {
    chat: QuickChatKey,
    visit: u64,
    pane: u64,
}

impl Session {
    /// The visit the pane was drawn in, while `window` still shows it with
    /// that pane.
    fn visit<'a>(&self, s: &'a App, window: WindowId) -> Option<&'a Visit> {
        area::visit(s, window)
            .filter(|visit| visit.serial() == self.visit && visit.holds(self.pane))
    }
}

impl Owner for Session {
    fn drawn(&self, s: &App, window: WindowId) -> ResolvedDetail {
        ResolvedDetail {
            level: s.data.quick_sessions.chats.level_of(&self.chat),
            width: self
                .visit(s, window)
                .map(|visit| visit.width)
                .unwrap_or_default(),
        }
    }

    fn chosen(&self, s: &App, window: WindowId) -> Detail {
        let ResolvedDetail { level, width } = self.drawn(s, window);
        Detail {
            level: Some(level),
            width,
        }
    }

    fn choose(&self, s: &mut App, window: WindowId, detail: Detail) {
        if self.visit(s, window).is_none() {
            return;
        }
        if let Some(level) = detail.level {
            quick::set_level(s, window, &self.chat, level);
        }
        area::change(s, window, |visit| {
            std::mem::replace(&mut visit.width, detail.width) != detail.width
        });
        s.sync_chat_panes(window);
    }

    fn described(&self, s: &App, window: WindowId) -> Option<(String, Level)> {
        self.visit(s, window)?;
        Some((WHOSE.to_owned(), self.drawn(s, window).level))
    }

    fn shown(&self, s: &App, window: WindowId) -> bool {
        self.visit(s, window)
            .is_some_and(|visit| visit.chat_shown() == Some(self.pane))
    }

    fn follows_person(&self) -> bool {
        false
    }

    fn label(&self, s: &InWindow) -> Option<El> {
        Some(identity(s, self.visit(s, s.id())?))
    }

    fn trailing(&self, s: &InWindow) -> Option<El> {
        Some(more(s, self.visit(s, s.id())?))
    }

    fn marks_drops(&self) -> bool {
        false
    }
}

/// The session's name and actions for the header of pane `pane` of the
/// visit drawn, where that pane is the one to name it: the Chat's pane while
/// another of its tabs shows, or a pane zoomed to on its own. The Chat has
/// them from its own binding.
pub(crate) fn header_parts(s: &InWindow, pane: u64) -> Option<(El, El)> {
    let visit = area::visit(s, s.id()).filter(|visit| visit.named_in() == pane)?;
    Some((identity(s, visit), more(s, visit)))
}

/// Shows message `message` of the session in its Chat, for a control made at
/// `at` in `pane` of the visit window `tx` shows: brings the Chat into sight
/// there and puts the row that has the message at its top. A row of work
/// folded away with it opens; work the chat's level hides is stood for by the
/// nearest row drawn of the same turn. A message the chat no longer holds
/// moves nothing. No other window and no setting changes. Returns whether
/// the control still counted.
pub(crate) fn reveal(s: &mut App, at: At, pane: u64, message: &str, tx: &mut Tx) -> bool {
    let which = s.windows.id_of(tx.window_key());
    let Some(chat_pane) = area::bring_chat(s, which, at, pane) else {
        return false;
    };
    s.sync_chat_panes(which);
    let Some(chat) = area::visit(s, which).map(|visit| visit.shown.chat.clone()) else {
        return true;
    };
    let turn = turn_of(s, &chat, message);
    let subject = super::subject::Subject::quick(&chat);
    let mut row = None;
    if let Some(Turn { own, others }) = turn {
        s.edit_chat_reader(which, chat_pane, subject.key(), |reader| {
            row = own.iter().find_map(|message| reader.show_message(message));
            if row.is_none() {
                let mut near = others.iter().filter_map(|other| reader.row_for(other));
                row = near.next().map(str::to_owned);
            }
        });
    }
    if let Some(row) = row {
        tx.scroll_key_to(format!("rows-{chat_pane}/{row}"), 0.);
    }
    tx.instant();
    true
}

/// The messages of one turn, by which of them can show another in the Chat.
struct Turn {
    /// The message itself, and for what a call gave back, the message that
    /// made the call: the Chat shows both in the call's row.
    own: Vec<String>,
    /// The others, nearest first: those after it, since work leads to the
    /// answer, and then those before it, back to the person's own.
    others: Vec<String>,
}

/// The turn of message `message` in `chat`, or none once the chat doesn't
/// hold it.
fn turn_of(s: &App, chat: &QuickChatKey, message: &str) -> Option<Turn> {
    let transcript = s.data.quick_sessions.chats.transcripts.of(chat)?;
    let messages = &transcript.messages;
    let at = messages.iter().position(|row| row.message_id == message)?;
    let asks = |row: &Message| row.role == Role::User;
    let mut before: Vec<&Message> = Vec::new();
    if !asks(&messages[at]) {
        for row in messages[..at].iter().rev() {
            before.push(row);
            if asks(row) {
                break;
            }
        }
    }
    let call = before
        .iter()
        .find(|row| row.role != Role::Tool)
        .filter(|row| messages[at].role == Role::Tool && !asks(row));
    let own = [&messages[at]].into_iter().chain(call.copied());
    let after = messages[at + 1..].iter().take_while(|row| !asks(row));
    let id = |row: &Message| row.message_id.clone();
    Some(Turn {
        own: own.map(id).collect(),
        others: after.chain(before.iter().copied()).map(id).collect(),
    })
}

/// Who the session is, after the pane's title: its own title and the
/// computer that owns it. The title gives way first in a narrow header,
/// then the computer's name, and never the words saying that what is shown
/// is only the last that was known. A session without a project says so
/// after its computer. The folder and the persona are said with it to a
/// screen reader and on hover, and shown as well once a key brings the
/// keyboard to the pane itself.
fn identity(s: &InWindow, visit: &Visit) -> El {
    let p = &s.palette;
    let part = |words: String| label(words, CAPTION.size, SEMIBOLD, p.ink_4).nowrap();
    // The list is asked again here, not only what the pass last saw: the
    // name must never be shown as current once the row stops proving it.
    let proved = s
        .window()
        .quick_look
        .as_ref()
        .is_some_and(|look| look.proved)
        && quick::proved(s, &visit.shown);
    let Some(known) = &visit.known else {
        return part(UNAVAILABLE.to_owned())
            .key(IDENTITY)
            .min_w(0.)
            .shrink_by(FIRST)
            .truncate()
            .label(UNAVAILABLE);
    };
    let whole = spoken(known, proved);
    let on_pane = visit.rooted() == Some(visit.named_in()) && !*s.window().pointer_led;
    row()
        .key(IDENTITY)
        .min_w(0.)
        .shrink_by(FIRST)
        .role("label")
        .label(whole.clone())
        .help(whole)
        .help_open(on_pane)
        .child(
            // The dot after the title goes with it.
            row()
                .min_w(0.)
                .shrink_by(FIRST)
                .clip_rounded(0.)
                .a11y_hidden()
                .child(
                    part(known.title.clone())
                        .shrink_by(FIRST)
                        .min_w(0.)
                        .truncate(),
                )
                .child(part(" \u{b7} ".to_owned())),
        )
        .child(
            part(if known.own_folder {
                format!("{} \u{b7} {}", known.computer, known.place())
            } else {
                known.computer.clone()
            })
            .min_w(0.)
            .shrink()
            .truncate()
            .a11y_hidden(),
        )
        .children((!proved).then(|| part(LAST_KNOWN.to_owned()).a11y_hidden()))
}

/// The session's whole identity in words.
pub(crate) fn spoken(known: &Head, proved: bool) -> String {
    let mut words = format!(
        "{} \u{b7} {} \u{b7} {} \u{b7} {}",
        known.title,
        known.computer,
        known.place(),
        known.persona
    );
    if !proved {
        words.push_str(LAST_KNOWN);
    }
    words
}

/// The button for the session's actions, which hang under it
/// ([`crate::rail::panel`]). There is nothing to do with a session that is
/// gone, whose row isn't proved or whose computer can't be reached, so there
/// it takes no press.
fn more(s: &InWindow, visit: &Visit) -> El {
    let p = &s.palette;
    let button = row()
        .key(MORE)
        .role("button")
        .label(ACTIONS)
        .size(MORE_SIDE, MORE_SIDE)
        .center();
    let look = s.window().quick_look.as_ref();
    if !look.is_some_and(|look| look.proved) || !deletes::offered(s, s.id(), &visit.shown) {
        return button
            .focusable(false)
            .disabled(true)
            .child(icon(&icons::ELLIPSIS, MORE_ICON, p.ink_4).a11y_hidden());
    }
    let pressed = Asked {
        shown: visit.shown.clone(),
        at: visit.at(),
    };
    let keyed = pressed.clone();
    button
        .radius(RADIUS_CONTROL)
        .hover(p.sheet_2)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .has_popup(HasPopup::Menu)
        .expanded(s.window().rail_panel.opened_by(MORE))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            crate::rail::panel::toggle_actions(s, &pressed, tx);
        })
        // Return, Space or Down opens the menu from the keyboard, as on a
        // picker's button.
        .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            let opens = matches!(&ev.key, Key::Enter | Key::Down)
                || matches!(&ev.key, Key::Text(space) if space == " ");
            if ev.mods != Mods::default() || !opens {
                return false;
            }
            if !tx.key_repeat() {
                crate::rail::panel::toggle_actions(s, &keyed, tx);
            }
            true
        })
        .child(icon(&icons::ELLIPSIS, MORE_ICON, p.ink_2).a11y_hidden())
}

/// The line over the message box while the session's computer can't be
/// reached, with Check again, which reads the same chat again and writes
/// nothing.
pub(super) fn alert(s: &InWindow, c: &Tones) -> Option<El> {
    if !s.window().quick_look.as_ref()?.away {
        return None;
    }
    let computer = area::visit(s, s.id())
        .and_then(|visit| visit.known.as_ref())
        .map_or("The computer", |known| &known.computer);
    let words = away_words(computer);
    let again = crate::ui::action::compact(s, CHECK_AGAIN_WORDS, None, true, |s, tx| {
        quick::check_again(s, tx.window_key());
        tx.instant();
    })
    .key(CHECK_AGAIN);
    Some(
        row()
            .key(ALERT)
            .w_full()
            .gap(S12)
            .center_y()
            .px(ALERT_INSET)
            .pb(S8)
            .role("status")
            .label(words.clone())
            .child(
                super::files::words(words, TEXT.size, crate::ui::REGULAR, c.ink_3)
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .wrap_anywhere(),
            )
            .child(again),
    )
}

/// Where window `which`'s box over `chat` takes voice messages: that
/// window's own words for that very chat, biased toward no Alfonso's words,
/// so only this computer's recognizer serves it, as in a room.
pub(crate) fn voice_spot(which: WindowId, chat: &QuickChatKey) -> crate::voice::Spot {
    crate::voice::Spot {
        at: crate::voice::VoiceBox::Quick {
            window: which,
            chat: chat.clone(),
        },
        alfonso: None,
        prefix: "quick-chat".to_owned(),
        field: super::composer::chat_words_key(0, ChatRef::Quick(chat)),
    }
}

/// Whether window `which`'s box over `chat` offers a voice message now: not
/// while nothing typed there could be sent for want of the session.
pub(crate) fn voice_offered(s: &App, which: WindowId, chat: &QuickChatKey) -> bool {
    reached(s, which) && crate::voice::offered(s, &voice_spot(which, chat))
}

/// Whether window `which`'s session is proved and its computer can be
/// reached, so that something may be asked of it.
pub(crate) fn reached(s: &App, which: impl Which) -> bool {
    s.windows
        .get(which)
        .quick_look
        .as_ref()
        .is_some_and(|look| look.proved && !look.away)
}

/// The message box of window `s`'s visit, drawn by [`super::pane`] as every
/// chat's is: the window's own words for the session, over the session's own
/// sends, files, Stop and voice.
pub(super) fn composer(s: &InWindow, pane: u64, side: f32, column: f32, c: &Tones) -> Option<El> {
    let visit = area::visit(s, s.id())?;
    let look = s.window().quick_look.as_ref()?;
    let chat = &visit.shown.chat;
    let below = |inside: El| {
        row()
            .w_full()
            .justify_center()
            .pb(S12)
            .child(inside.w_full().max_w(column).px(side))
    };
    // A session that was deleted keeps what the person wrote, to copy.
    if look.gone {
        return Some(below(super::quick_deleted::foot(s, pane, chat)));
    }
    let which = s.id();
    let window = s.windows.number(which);
    let empty = crate::quote_box::Draft::default();
    let draft = s.data.quick_sessions.chats.draft(window, chat);
    let words = draft.map_or(&empty, |draft| &draft.words);
    let files = draft.map_or(&[][..], |draft| &draft.files);
    let at = quick::at(s, which, chat);
    let drawn_key = at.drawn_key();
    let model = visit.known.as_ref().and_then(|known| {
        let named = alfonso_core::panes::model_dialog::chat_model(
            Some(&known.model),
            None,
            "",
            &s.data.model_names,
        )?;
        let speed = crate::source::stats_reads::quick_place(&s.data, chat)
            .and_then(|place| super::speed::beside(s, pane, place, (Some(&known.model), None), c));
        Some(std::iter::once(super::pane::model_label(named, c)).chain(speed))
    });
    let (dropped, pressed) = (chat.clone(), at.clone());
    let refused = refused(s, chat, files);
    let note = look.note.clone();
    let field = "Message".to_owned();
    let prompt = super::pane::prompt(
        s,
        pane,
        MessageBox {
            chat: ChatRef::Quick(chat),
            shown: Drawn::Quick(at),
            draft: words,
            drafted: draft.is_some_and(quick::QuickDraft::has_message),
            file_over: draft.is_some_and(|draft| draft.file_over),
            look: &look.chat,
            away: false,
            spoken: field.clone(),
            field,
            wake_note: None,
            tray: super::files::tray(s, ChatRef::Quick(chat), files, 0),
            under: model.into_iter().flatten().collect(),
            spot: voice_spot(which, chat),
            voice: reached(s, which),
            send_key: SEND,
            send: (
                drawn_key,
                Rc::new(move |s, tx| {
                    quick::press_send(s, &pressed, SEND, tx);
                }),
            ),
            send_after: None,
            stop_key: STOP,
            stop: Box::new(|| stop_hold(s, visit, chat, pane)),
            attach: Rc::new(attach),
            file_hover: Box::new(file_hover),
            file_drop: Box::new(move |s, paths, tx| {
                let which = s.windows.id_of(tx.window_key());
                if quick::files::offered(s, which, &dropped) {
                    quick::files::add(s, which, &dropped, paths);
                }
            }),
            notes: refused
                .into_iter()
                .map(|words| (NOTE_FILE, words, c.danger))
                .chain(look.chat.stop.failed.iter().map(|reason| {
                    (
                        "stop-failed",
                        reason.clone(),
                        s.palette.write_failure(reason),
                    )
                }))
                .chain(note.map(|words| (NOTE, words, c.ink_3)))
                .collect(),
        },
        c,
        None,
    );
    Some(below(
        col()
            // Always there, so the box keeps its place among the parts
            // whether or not the line shows.
            .child(
                col()
                    .key("quick-chat-alert-slot")
                    .w_full()
                    .min_w(0.)
                    .children(alert(s, c)),
            )
            .child(prompt),
    ))
}

/// The key of the note on a file the chat's model doesn't take.
const NOTE_FILE: &str = "chat-file-note";

/// What the box says of files the chat's model doesn't take.
fn refused(
    s: &App,
    chat: &QuickChatKey,
    files: &[alfonso_core::attachments::Staged],
) -> Vec<String> {
    let accepts = s
        .data
        .quick_sessions
        .chats
        .transcripts
        .of(chat)
        .and_then(|transcript| transcript.accepts.as_deref());
    files
        .iter()
        .filter(|file| !accepts.is_some_and(|accepts| quick::send::accepted(file, accepts)))
        .map(|file| format!("{} \u{b7} the model can\u{2019}t take this file", file.name))
        .collect()
}

/// Opens the file picker for the session window `tx` shows.
pub(super) fn attach(s: &mut App, tx: &mut Tx) {
    let chat = area::visit(s, tx.window_key()).map(|visit| visit.shown.chat.clone());
    if let Some(chat) = chat {
        quick::files::pick(s, &chat, tx);
    }
}

fn file_hover(s: &mut App, over: bool, tx: &mut Tx) {
    let which = tx.window_key();
    if !s.windows.has(which) {
        return;
    }
    let Some(chat) = area::visit(s, which).map(|visit| visit.shown.chat.clone()) else {
        return;
    };
    let over = over && quick::files::offered(s, which, &chat);
    let window = s.windows.number(which);
    s.data
        .quick_sessions
        .chats
        .draft_mut(window, &chat)
        .file_over = over;
}

/// What holding Stop does, while it can be held.
fn stop_hold(s: &App, visit: &Visit, chat: &QuickChatKey, pane: u64) -> StopHold {
    let run = stop::offered(s, chat);
    let from = |keyboard: &str| stop::From {
        mounted: visit.mounted(pane),
        keyboard: keyboard.to_owned(),
    };
    let (pointer, keys) = (
        (chat.clone(), run.clone(), from(STOP)),
        (chat.clone(), run, from(STOP)),
    );
    StopHold {
        drag: Rc::new(move |s, drag, tx| match drag.phase {
            Phase::Down => {
                if let Some(run) = &pointer.1 {
                    stop::down(s, &pointer.0, run, &pointer.2, Input::Pointer, tx);
                }
            }
            Phase::Up => stop::up(s, tx),
            Phase::Move => {}
        }),
        keyboard: Some(Rc::new(move |s, ev, tx| {
            let input = match &ev.key {
                rune::Key::Enter => Input::Return,
                rune::Key::Text(space) if space == " " => Input::Space,
                _ => return false,
            };
            if ev.mods == rune::Mods::default()
                && !tx.key_repeat()
                && let Some(run) = &keys.1
            {
                stop::down(s, &keys.0, run, &keys.2, input, tx);
            }
            true
        })),
    }
}

/// Return held on the chat's Working line stops the turn, as in any chat:
/// begins the hold of the session window `tx` shows, whose Chat pane `pane`
/// has the keyboard.
pub(super) fn hold_from_ring(s: &mut App, pane: u64, tx: &mut Tx) {
    let Some(visit) = area::visit(s, tx.window_key()) else {
        return;
    };
    let chat = visit.shown.chat.clone();
    let from = stop::From {
        mounted: visit.mounted(pane),
        keyboard: crate::holder::pane_key(pane),
    };
    if let Some(run) = stop::offered(s, &chat) {
        stop::down(s, &chat, &run, &from, Input::Return, tx);
    }
}

/// What a chat with no rows to show says, and why.
pub(super) fn nothing_yet(s: &InWindow) -> El {
    let why = s
        .window()
        .quick_look
        .as_ref()
        .and_then(|look| look.chat.notice.clone())
        .unwrap_or_else(|| "Reading the chat\u{2026}".into());
    super::pane::says(s, why)
}
