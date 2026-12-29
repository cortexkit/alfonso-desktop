//! The foot of a quick session's chat once the session is gone: a notice
//! that this is the last copy, and the box with what the person wrote in
//! this window, which can be selected and copied but not changed or sent.
//!
//! It stands where the pane's message box does ([`super::quick`]), which
//! draws it once the window's look says the session is gone.

use alfonso_chat::list::screens::Reading;
use alfonso_core::wire::quick_chat::QuickChatKey;
use rune::{El, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};
use rune_kit::TextArea;

use super::chat_ref::ChatRef;
use super::composer::chat_words_key;
use crate::icons;
use crate::palette::Palette;
use crate::source::quick_sessions::chats::send::SEND;
use crate::source::quick_sessions::chats::{self as quick, Outcome, QuickDraft};
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{RADIUS_CARD, RADIUS_CONTROL, S6, TEXT};

/// The keys of the foot's parts. Its words keep the key of the box they were
/// written in, so the keyboard stays in them when the session goes.
pub(crate) const NOTICE: &str = "quick-deleted-notice";
pub(crate) const BOX: &str = "quick-deleted-box";
pub(crate) const NOTE: &str = "quick-deleted-note";

/// What the notice says, and what it adds while the page still has the
/// chat's messages and while the box holds a message.
pub(crate) const DELETED: &str = "This session was deleted.";
pub(crate) const LAST_COPY: &str = "This is the last copy of the chat.";
pub(crate) const KEPT: &str = "Your message is still here to copy.";
/// What the box says of a message the deletion ended: one that never went,
/// and one that may have arrived.
pub(crate) const NOT_SENT: &str = "Not sent. The session was deleted first.";
pub(crate) const MAY_HAVE_ARRIVED: &str =
    "This message may have arrived before the session was deleted.";

/// A notice's room inside and above it, as the page's notice of a computer
/// that can't be reached has.
const NOTICE_X: f32 = 13.;
const NOTICE_Y: f32 = 11.;
const NOTICE_ABOVE: f32 = 14.;
const NOTICE_LINE: f32 = 18.;
const NOTICE_WORDS: TextStyle = TEXT.lh(NOTICE_LINE);
/// The box's room, corners and Send, as the message box they stand for has.
const BOX_ABOVE: f32 = 15.;
const BOX_RADIUS: f32 = 14.;
const BOX_X: f32 = 14.;
const BOX_TOP: f32 = 13.;
const BOX_BOTTOM: f32 = 9.;
const BOX_WORDS_LEAST: f32 = 42.;
const BOX_ROW: f32 = 30.;
const ARROW: f32 = 29.;
const ARROW_ICON: f32 = 16.;
const FILE_HEIGHT: f32 = 28.;
const FILE_X: f32 = 11.;

/// A quiet notice saying `words`, as wide as what holds it.
pub(crate) fn notice(p: &Palette, words: String) -> El {
    row()
        .w_full()
        .mt(NOTICE_ABOVE)
        .px(NOTICE_X)
        .py(NOTICE_Y)
        .radius(RADIUS_CARD)
        .fill(p.neutral_wash)
        .role("status")
        .child(
            text(words)
                .font(NOTICE_WORDS)
                .color(p.ink_2)
                .wrap()
                .grow(1.)
                .shrink()
                .min_w(0.),
        )
}

/// The foot of `chat` in pane `pane` of window `s`, whose session is gone.
pub(super) fn foot(s: &InWindow, pane: u64, chat: &QuickChatKey) -> El {
    let chats = &s.data.quick_sessions.chats;
    let p = &s.palette;
    let draft = chats.draft(s.windows.number(s.id()), chat);
    let kept = draft.is_some_and(QuickDraft::has_message);
    let own = Reading::own(&chat.listed());
    let copy = s.data.chat_drawn.things(&own).next().is_some();
    let mut words = DELETED.to_owned();
    for (says, more) in [(copy, LAST_COPY), (kept, KEPT)] {
        if says {
            words = format!("{words} {more}");
        }
    }
    col()
        .w_full()
        .child(notice(p, words).key(NOTICE))
        .child(locked(s, pane, chat, draft))
        .children(note(p, draft))
}

/// The box as the person left it: its words and the names of its files,
/// with Send in its place, taking no press.
fn locked(s: &InWindow, pane: u64, chat: &QuickChatKey, draft: Option<&QuickDraft>) -> El {
    let p = &s.palette;
    let window = s.id();
    let empty = crate::quote_box::Draft::default();
    let words = draft.map_or(&empty, |draft| &draft.words);
    let (edited, typed) = (chat.clone(), chat.clone());
    let area = TextArea::new(&words.after)
        .plain()
        .auto_grow(1, alfonso_core::panes::message_box::grows_to(None))
        .width(None)
        .label("Message")
        .placeholder("Message")
        // The words can be selected and copied, never changed.
        .read_only(true)
        .on_edit(move |s: &mut App| quick::field(s, window, &edited, None))
        .on_focus_change(move |s: &mut App, focused, tx| {
            super::shortcuts::box_focus(s, pane, ChatRef::Quick(&typed), focused, tx);
        })
        .on_key(move |_: &mut App, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::default() {
                return false;
            }
            match ev.key {
                // As in every chat's box, Escape leaves it for the rows.
                Key::Escape => crate::ui::focus(tx, crate::holder::pane_key(pane)),
                // Return sends nothing, and reaches nothing behind the box.
                Key::Enter => {}
                _ => return false,
            }
            true
        })
        .build(&s.kit)
        .key(chat_words_key(pane, ChatRef::Quick(chat)));
    // A voice message being recorded for these words still shows its strip,
    // so it can be ended.
    let spot = super::quick::voice_spot(window, chat);
    let area = crate::voice::strip(s, &spot).unwrap_or(area);
    let files = draft.map_or(&[][..], |draft| &draft.files.staged);
    let files = (!files.is_empty()).then(|| {
        row()
            .w_full()
            .gap(S6)
            .pb(S6)
            .flex_wrap()
            .children(files.iter().map(|file| {
                row()
                    .h(FILE_HEIGHT)
                    .px(FILE_X)
                    .min_w(0.)
                    .center_y()
                    .radius(RADIUS_CONTROL)
                    .fill(p.sheet_2)
                    .child(
                        text(file.name.clone())
                            .font(TEXT)
                            .color(p.ink_2)
                            .min_w(0.)
                            .shrink()
                            .truncate(),
                    )
            }))
    });
    let send = row()
        .key(SEND)
        .role("button")
        .label("Send")
        .focusable(false)
        .disabled(true)
        .size(ARROW, ARROW)
        .center()
        .radius(ARROW / 2.)
        .fill(p.sheet_3)
        .child(icon(&icons::ARROW_UP, ARROW_ICON, p.ink_4));
    col()
        .key(BOX)
        .w_full()
        .mt(BOX_ABOVE)
        .pt(BOX_TOP)
        .px(BOX_X)
        .pb(BOX_BOTTOM)
        .radius(BOX_RADIUS)
        .fill(p.sheet)
        .border(1., p.rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .children(files)
        .child(el().w_full().min_h(BOX_WORDS_LEAST).child(area))
        .child(
            row()
                .w_full()
                .h(BOX_ROW)
                .center_y()
                .child(el().grow(1.))
                .child(send),
        )
}

/// What became of the message last pressed for from this box, while the box
/// still says so.
fn note(p: &Palette, draft: Option<&QuickDraft>) -> Option<El> {
    let words = match draft?.outcome.as_ref()? {
        Outcome::Refused(reason) => format!("Not sent: {reason}"),
        Outcome::TooLong(over) => over.not_sent(),
        Outcome::NotSent => NOT_SENT.to_owned(),
        Outcome::PossiblyReceived => MAY_HAVE_ARRIVED.to_owned(),
    };
    Some(
        text(words)
            .key(NOTE)
            .font(TEXT)
            .color(p.ink_3)
            .role("status")
            .wrap()
            .w_full()
            .min_w(0.)
            .pt(S6)
            .px(BOX_X),
    )
}
