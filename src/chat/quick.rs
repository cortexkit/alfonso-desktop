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

use alfonso_core::gate::Press;
use alfonso_core::panes::model_dialog::{ChatModel, SESSION_HINT, chat_model_name};
use alfonso_core::panes::model_gone::Gone;
use alfonso_core::wire::head_model::Selection;
use alfonso_core::wire::quick_chat::QuickChatKey;
use rune::{Cursor, El, HasPopup, Key, KeyEvent, Mods, Phase, Tx, col, row};

use super::binding::{ChatBinding, Owner};
use super::chat_ref::{ChatRef, Drawn};
use super::draw::Tones;
use super::going::{Request, Ring, Stand, Target};
use super::levels::{Detail, Level, ResolvedDetail};
use super::pane::{MessageBox, StopHold};
use crate::dialog::choose_model;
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
pub(crate) const NAME_BUTTON: &str = "quick-chat-name";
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
/// there and puts the row that has the message at its top, once the chat is read
/// back that far. A row of work folded away with it opens; work the chat's level
/// hides is stood for by the nearest row above it, or else the one below. A
/// message the chat no longer has moves nothing. No other window and no setting changes. Returns whether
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
    let request = Request {
        window: which,
        pane: chat_pane,
        subject: super::subject::Subject::quick(&chat),
        target: Target::Message(message.to_owned()),
        stand: Stand::Top,
        ring: Ring::Stays,
    };
    super::going::go(s, request, tx);
    tx.instant();
    true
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
    let part = |words: String| label(words, CAPTION.size, SEMIBOLD, p.ink_3).nowrap();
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
    let computer = known.computer(s);
    let whole = spoken(known, &crate::ui::computer_spoken(s, &computer), proved);
    let on_pane = visit.rooted() == Some(visit.named_in()) && !*s.window().pointer_led;
    let name_style = rune::TextStyle::new(CAPTION.size, SEMIBOLD);
    let field = crate::rail::session_name::field(s, &visit.shown.row, false, name_style);
    let title = field.unwrap_or_else(|| {
        use crate::source::quick_sessions::rename;
        let title = match rename::look(s, &visit.shown.row) {
            Some(crate::source::quick_sessions::rename::Look::Saving(name)) => {
                part(name.clone()).opacity(0.65)
            }
            _ => part(known.title.clone()),
        }
        .truncate();
        if proved && rename::offers(s, &visit.shown.row) && !rename::saving(s, &visit.shown.row) {
            let asked = asked(visit);
            title
                .key(NAME_BUTTON)
                .role("button")
                .label(format!("Rename {}", known.title))
                .focusable(true)
                .press_on_return()
                .on_press(move |s: &mut App, tx: &mut rune::Tx| {
                    crate::rail::session_name::start(s, &asked, tx)
                })
        } else {
            title.a11y_hidden()
        }
    });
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
                .child(title.shrink_by(FIRST).min_w(0.))
                .child(part(" \u{b7} ".to_owned()).a11y_hidden()),
        )
        .child(
            crate::ui::computer_name(
                s,
                &if known.own_folder {
                    format!("{computer} \u{b7} {}", known.place())
                } else {
                    computer
                },
                part,
            )
            .a11y_hidden(),
        )
        .children((!proved).then(|| part(LAST_KNOWN.to_owned()).a11y_hidden()))
}

/// The session's whole identity in words.
pub(crate) fn spoken(known: &Head, computer: &str, proved: bool) -> String {
    let mut words = format!(
        "{} \u{b7} {} \u{b7} {} \u{b7} {}",
        known.title,
        computer,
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
    let pressed = asked(visit);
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
    let known = area::visit(s, s.id()).and_then(|visit| visit.known.as_ref());
    let ended = known.and_then(|shown| {
        let machine = shown.owner.as_str();
        s.data
            .links
            .ended_on(machine, s.data.machines().id_of(machine))
    });
    if ended.is_none() && !s.window().quick_look.as_ref()?.away {
        return None;
    }
    let computer = known.map_or_else(|| "The computer".to_owned(), |known| known.computer(s));
    let (words, again) = if let Some(id) = ended {
        use alfonso_core::panes::computers::{PAIR_AGAIN, pairing_ended};
        let id = id.to_owned();
        (
            pairing_ended(&computer),
            crate::ui::action::compact(s, PAIR_AGAIN, None, true, move |s, tx| {
                crate::panes::computers::open_pair_again(s, &id, tx);
            })
            .key("quick-chat-pair-again"),
        )
    } else {
        (
            away_words(&computer),
            crate::ui::action::compact(s, CHECK_AGAIN_WORDS, None, true, |s, tx| {
                quick::check_again(s, tx.window_key());
                tx.instant();
            })
            .key(CHECK_AGAIN),
        )
    };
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
    let none = alfonso_core::panes::chat_files::ChatFiles::default();
    let files = draft.map_or(&none, |draft| &draft.files);
    let at = quick::at(s, which, chat);
    let drawn_key = at.drawn_key();
    let model = visit.known.as_ref().and_then(|known| {
        let running = crate::dialog::model_moment::running_model(s, &chat.listed());
        let named = alfonso_core::panes::model_dialog::chat_model(
            Some(running.as_ref().unwrap_or(&known.model)),
            None,
            "",
            &s.data.model_names,
        )?;
        if let Some(gone) = s.data.session_model_gone(chat) {
            let line = gone_model(s, visit, &known.model, gone, c);
            return Some(std::iter::once(line).chain(None));
        }
        let speed = crate::source::stats_reads::quick_place(&s.data, chat)
            .and_then(|place| super::speed::beside(s, pane, place, (Some(&known.model), None), c));
        Some(std::iter::once(model(s, pane, visit, named, c)).chain(speed))
    });
    let (dropped, pressed) = (chat.clone(), at.clone());
    let refused = refused(s, chat, &files.staged);
    let note = look.note.clone();
    let field = "Message".to_owned();
    let spoken = if s.data.quick_sessions.chats.sending(window, chat) {
        "Message, sending".to_owned()
    } else {
        field.clone()
    };
    let prompt = super::pane::prompt(
        s,
        pane,
        MessageBox {
            chat: ChatRef::Quick(chat),
            shown: Drawn::Quick(at),
            draft: words,
            drafted: files.lost.is_empty() && draft.is_some_and(quick::QuickDraft::has_message),
            waits_for_file: draft.is_some_and(quick::QuickDraft::waits_for_file),
            too_long: (!draft
                .is_some_and(|draft| matches!(draft.outcome, Some(quick::Outcome::TooLong(_)))))
            .then(|| quick::send::too_long(s, which, chat))
            .flatten(),
            file_over: draft.is_some_and(|draft| draft.file_over),
            look: &look.chat,
            away: false,
            spoken,
            field,
            wake_note: None,
            tray: super::files::tray(
                s,
                pane,
                ChatRef::Quick(chat),
                &files.staged,
                &files.lost,
                files.waiting(),
            ),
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
                    super::files::add_quick(s, which, &dropped, paths);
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
            .children(crate::dialog::model_moment::quick_row(s))
            .child(prompt),
    ))
}

/// The session's model under its message box: a button that opens the model
/// picker, as a Fonso's is, where the model can be changed from here, and
/// else only its name.
fn model(s: &InWindow, pane: u64, visit: &Visit, named: ChatModel, c: &Tones) -> El {
    let line = super::pane::model_label(named, super::fallback::room(pane), c);
    if !changes_model(s, s.id()) {
        return line;
    }
    let asked = asked(visit);
    super::pane::model_button(line.help(SESSION_HINT), c, move |s, tx| {
        open_picker(s, &asked, tx);
    })
}

/// The same while that model can't be used.
fn gone_model(s: &InWindow, visit: &Visit, model: &Selection, gone: Gone, c: &Tones) -> El {
    let name = chat_model_name(Some(model), None, "", &s.data.model_names).unwrap_or_default();
    let asked = asked(visit);
    super::pane::gone_model(s, &name, gone, changes_model(s, s.id()), c, move |s, tx| {
        open_picker(s, &asked, tx)
    })
}

/// Opens the model picker over the session `asked` names. Once it closes, the
/// keyboard is back where it is now: in a field of the message box, which a
/// press on the model leaves where it was, or on a control of the chat.
fn open_picker(s: &mut App, asked: &Asked, tx: &mut Tx) {
    let Some(pane) = area::visit(s, tx.window_key()).map(Visit::chat_pane) else {
        return;
    };
    let chat = ChatRef::Quick(&asked.shown.chat);
    let from = super::shortcuts::field_in_use(s, pane, chat, tx)
        .or_else(|| tx.focused().map(str::to_owned))
        .unwrap_or_else(|| crate::holder::pane_key(pane));
    choose_model::open_session(s, asked, from, tx);
}

/// The session a window shows, and the visit a control in it was drawn in.
fn asked(visit: &Visit) -> Asked {
    Asked::visit(visit.shown.clone(), visit.at())
}

/// Whether the model of the session window `which` shows can be changed from
/// there now.
pub(super) fn changes_model(s: &App, which: impl Which) -> bool {
    let look = s.windows.get(which).quick_look.as_ref();
    look.is_some_and(|look| look.changes_model)
}

/// Opens the model picker over the session window `tx` shows, by its key.
pub(super) fn open_model(s: &mut App, tx: &mut Tx) {
    if let Some(asked) = area::visit(s, tx.window_key()).map(asked) {
        open_picker(s, &asked, tx);
    }
}

/// The key of the note on a file the chat's model doesn't take.
const NOTE_FILE: &str = "chat-file-note";

/// What the box says of files the chat's model doesn't take.
fn refused(
    s: &App,
    chat: &QuickChatKey,
    files: &[alfonso_core::attachments::Staged],
) -> Vec<String> {
    let accepts = s.data.chat_accepts(&chat.listed());
    files
        .iter()
        .filter(|file| !accepts.is_some_and(|accepts| quick::send::accepted(file, accepts)))
        .map(|file| alfonso_core::panes::chat_files::quick_file_refusal(&file.name))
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
                    let press = Press::of_pointer(false, drag.clicks as usize);
                    let began = (Input::Pointer, press);
                    stop::down(s, &pointer.0, run, &pointer.2, began, tx);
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
                let began = (input, s.key_press(tx));
                stop::down(s, &keys.0, run, &keys.2, began, tx);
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
        let began = (Input::Return, s.key_press(tx));
        stop::down(s, &chat, &run, &from, began, tx);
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
