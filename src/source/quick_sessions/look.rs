//! What a window draws of its quick session outside the chat's rows: who
//! the session is, whether its computer can be reached, what the message box
//! offers and how Stop stands.
//!
//! None of what this is worked out from (the list engine, the chats' own
//! stores, the links) is tracked by the window's drawing, so the pass works
//! it out for every window and writes it to that window's own cell only when
//! it differs. The message box and its Stop are the ordinary chat's, so what
//! they draw is the ordinary chat's own [`ChatLook`], filled in from the
//! quick session.

use alfonso_chat::list::screens::Reading;
use alfonso_chat::list::shown::Edge;
use alfonso_core::attachments::Staged;
use alfonso_core::wire::stop::StopControl;

use super::area::visit::Updated;
use super::chats::{self, Outcome, send, stop};
use super::{App, Shown, Which, area, proof};
use crate::chat::files::picture_key;
use crate::state::{ChatLook, StopLook};

/// What a chat with nothing to show and no way to read it says, as its
/// header does while no name was ever verified for it.
pub(crate) const UNAVAILABLE: &str = "Session unavailable";

/// What one window draws of the quick session it shows.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct QuickLook {
    pub(crate) chat: ChatLook,
    /// Whether the row the window opened the session from is proved.
    pub(crate) proved: bool,
    /// Whether the session's computer can't be reached.
    pub(crate) away: bool,
    /// Whether the session was deleted. The pane keeps its last copy over
    /// the notice that says so ([`crate::chat::quick_deleted`]).
    pub(crate) gone: bool,
    /// Whether the session's model can be changed from here
    /// ([`super::models::offered`]).
    pub(crate) changes_model: bool,
    /// What the box says of its last message, or of a file it left out, or
    /// else of the persona the session started with.
    pub(crate) note: Option<String>,
    /// How often the box's words or files changed.
    revision: u64,
    /// The box's field that has the keyboard, the last one behind those over
    /// its quotes. The drawing kept from before says that the field doesn't
    /// have it, and Rune would take the keyboard away again.
    field: Option<usize>,
    /// How many of the box's pictures are ready to show. The small copy each
    /// is shown by is made after the file joins the box.
    pictures: usize,
    /// The places of the box's files that aren't ready yet.
    waiting: Vec<u64>,
}

/// Works out what every window draws of its quick session. Returns whether
/// any window draws something else now.
pub(crate) fn refresh(s: &mut App) -> bool {
    s.windows
        .ids()
        .into_iter()
        .fold(false, |changed, window| refresh_window(s, window) | changed)
}

/// Works out what window `which` draws of its quick session. Returns whether
/// it draws something else now.
pub(crate) fn refresh_window(s: &mut App, which: impl Which) -> bool {
    let look = look(s, which);
    let window = s.windows.get_mut(which);
    if *Shown::peek(&window.quick_look) == look {
        return false;
    }
    *window.quick_look = look;
    true
}

fn look(s: &App, which: impl Which) -> Option<QuickLook> {
    let visit = area::visit(s, which)?;
    let chat = &visit.shown.chat;
    let window = s.windows.number(which);
    let host = &s.data.quick_sessions;
    let proved = proof::proved(s, &visit.shown);
    let away = chats::away(s, chat);
    let draft = host.chats.draft(window, chat);
    let listed = chat.listed();
    let now = s.data.chat_now(&listed);
    let own = Reading::own(&listed);
    let drawn = &s.data.chat_drawn;
    let holds_rows = drawn.things(&own).next().is_some();
    let follow = s.data.held_chat_list(&listed);
    let is_refused = follow.is_some_and(|follow| follow.refused().is_some());
    let reads = proved && !away;
    let details = host.chats.details(chat).filter(|_| reads);
    let is_reached = reads && host.chats.sendable(chat);
    // Why nothing of the chat itself is there.
    let edge = drawn.edge_above(&own).unwrap_or_default();
    let nothing = || {
        if !is_reached {
            return UNAVAILABLE.to_owned();
        }
        s.data.chat_list_words(&listed).unwrap_or_else(|| {
            let says = match edge {
                Edge::Whole => "No messages yet.",
                _ => "Reading the chat\u{2026}",
            };
            says.to_owned()
        })
    };
    let notice = (!holds_rows).then(nothing);
    // The same words over rows as in a Fonso's chat: why nothing new comes, or
    // that the messages under them are only the person's own.
    let trouble = is_refused
        .then(|| s.data.chat_list_words(&listed))
        .flatten()
        .or_else(|| (edge == Edge::Unknown).then(nothing))
        .or_else(|| s.data.chat_still_words(&listed))
        .filter(|_| holds_rows && reads);
    let shows = s.chats_beside.of(&own).is_some_and(|beside| beside.shows);
    let sendable = reads
        && host.chats.sendable(chat)
        && details.is_some_and(chats::details::Details::starts_turns)
        && !send::unfit(s, which, chat)
        && !draft.is_some_and(chats::QuickDraft::possibly_received)
        && !host.chats.sending(window, chat);
    Some(QuickLook {
        chat: ChatLook {
            notice,
            not_readable: false,
            trouble,
            loading_history: now.as_ref().is_some_and(|now| now.intake) && !shows,
            draft_only: !sendable,
            stop: stop_look(s, which, chat, proved),
            steers: false,
            takes_steer: false,
            takes_files: details.is_some_and(chats::details::Details::takes_files),
            running: now.as_ref().is_some_and(|now| now.busy()),
            // The chat is stopped only by its own Stop, so no key set to
            // Interrupt does it.
            interruptible: false,
        },
        proved,
        away,
        gone: !host.chats.sendable(chat),
        changes_model: super::models::offered(s, &visit.shown),
        note: draft
            .and_then(note)
            .or_else(|| visit.updated.as_ref().map(updated_words)),
        revision: host.chats.revision(window, chat).revision,
        field: draft.and_then(|draft| draft.words.focused_field()),
        pictures: draft.map_or(0, |draft| {
            let ready = |file: &&Staged| s.chat_files.picture(picture_key(file)).is_some();
            draft.files.staged.iter().filter(ready).count()
        }),
        waiting: draft.map_or_else(Vec::new, |draft| {
            draft.files.waiting().map(|(place, _)| place).collect()
        }),
    })
}

/// What the box says of a persona that was updated just before the session
/// started.
pub(crate) fn updated_words(updated: &Updated) -> String {
    format!(
        "{} changed from version {} to {} before this session started.",
        updated.persona, updated.version.reviewed, updated.version.started
    )
}

/// What the box says under it of its last message, or of a file it left out.
fn note(draft: &chats::QuickDraft) -> Option<String> {
    // A press lets go of why a file was left out, so what is still held came
    // after the last message ended.
    if let Some(left_out) = &draft.files.note {
        return Some(left_out.clone());
    }
    Some(match &draft.outcome {
        Some(Outcome::Refused(reason)) => format!("Not sent: {reason}"),
        Some(Outcome::TooLong(over)) => over.not_sent(),
        Some(Outcome::NotSent) => {
            "Not sent. The words are still here; Send sends them again.".to_owned()
        }
        Some(Outcome::PossiblyReceived) => {
            "This message may have arrived, so it won\u{2019}t be sent again as it is.".to_owned()
        }
        None => return None,
    })
}

/// How Stop stands in Send's place in window `which`: a draft brings Send
/// back, as in any chat.
fn stop_look(
    s: &App,
    which: impl Which,
    chat: &alfonso_core::wire::quick_chat::QuickChatKey,
    proved: bool,
) -> StopLook {
    let window = s.windows.number(which);
    let drafted = s
        .data
        .quick_sessions
        .chats
        .draft(window, chat)
        .is_some_and(chats::QuickDraft::has_message);
    let offered = proved && stop::offered(s, chat).is_some();
    let asked = stop::asked(s, chat);
    let control = if drafted {
        None
    } else if matches!(asked, Some(stop::Asking::Stopping)) {
        Some(StopControl::Stopping)
    } else {
        offered.then_some(StopControl::Ready)
    };
    StopLook {
        control,
        progress: stop::progress(s, which, chat),
        interrupting: None,
        hint: None,
        failed: match asked {
            Some(stop::Asking::Failed { reason, maybe_sent }) => Some(if *maybe_sent {
                format!("The stop may not have arrived: {reason}. Press Stop to try again.")
            } else {
                format!("Not stopped: {reason}.")
            }),
            _ => None,
        },
        run: None,
    }
}
