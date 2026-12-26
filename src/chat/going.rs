//! Going to a message of a chat, one way for everything that leads there: an
//! alert or a notice, a box of the context map, and the doctor's Back.
//!
//! Whoever leads there says where in a [`Request`]. Each pane goes to one
//! place at a time: a later request takes the place of an earlier one. Most
//! are there at once ([`go`]). For a message that isn't held yet the pane
//! keeps looking, and [`poll`] takes it further each time the window has
//! taken in what arrived. While it looks, the pane stays where it is.
//!
//! A search ends when the chat gets there, when there is no such message or
//! the chat can't be read, when another chat takes the pane, and when the
//! person scrolls it themselves ([`scrolled`]). Only a notice's search says
//! why it found nothing, in a line over the chat's rows ([`Goings::note`]).
//!
//! How a message is looked for is [`listed::look`] alone. The reader of a run's
//! transcript (`dialog::run_transcript`), which opens at a message instead of
//! going to one, looks its row up there as well.

use alfonso_core::panes::chat_notice;
use rune::Tx;

pub(crate) mod listed;

use super::pane::rows_key;
use super::subject::Subject;
use crate::shown::Shown;
use crate::source::quick_sessions::area;
use crate::state::{App, Which, WindowId};
use crate::views::NodeView;

/// Where to take a chat, and in which pane.
pub(crate) struct Request {
    pub window: WindowId,
    pub pane: u64,
    /// Whose chat the pane shows.
    pub subject: Subject,
    pub target: Target,
    pub stand: Stand,
    pub ring: Ring,
}

/// What in a chat to go to.
pub(crate) enum Target {
    /// The first row that shows the stored message with this id.
    Message(String),
    /// The message a call sent, by the call's key.
    Call(chat_notice::Target),
    /// A control the keyboard can stop at, by its id. It also names what no
    /// stored message has, such as a button under a message that wasn't sent.
    Stop(String),
}

/// Where the target stands once the chat is there.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stand {
    /// At the top of the pane.
    Top,
    /// Anywhere in sight, moving the chat no further than that takes.
    InSight,
}

/// What becomes of the keyboard's ring in the chat.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ring {
    /// It stays where it is.
    Stays,
    /// It goes to the target, where that is a [`Target::Stop`].
    Moves,
}

/// Each pane of a window that is still on its way to a place in its chat, or
/// says why it didn't get there. A chat pane draws only [`Self::note`] of
/// this, so a change that touches no note marks nothing to be drawn again.
#[derive(Default)]
pub(crate) struct Goings(Vec<Going>);

struct Going {
    /// The page, or the visit to a quick session, and the pane in it. Pages
    /// number their panes alike, so the number alone could name another
    /// page's pane once the person has left this one.
    key: (String, u64),
    request: Request,
    state: State,
}

enum State {
    /// `following` is set once every saved message the target could be in
    /// was looked through, so that it can only be among those still to come.
    /// It is the number of the change looked through last, so nothing is
    /// looked through twice.
    Looking {
        following: Option<u64>,
        search: listed::Search,
    },
    /// The search found nothing, and the pane says so.
    NotThere(Why),
}

/// Why a search found nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// The chat has no such message, or shows none.
    Gone,
    /// It is in a chat the Alfonso had before this one.
    EarlierChat,
    /// The chat couldn't be read.
    Failed,
}

impl Why {
    fn words(self) -> &'static str {
        match self {
            Self::Gone => "Couldn’t find this message in the chat.",
            Self::EarlierChat => "That message is in an earlier chat.",
            Self::Failed => "Couldn’t read this chat to find the message.",
        }
    }
}

/// Where a search stands after one more look.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    /// A row shows the target.
    Here(Here),
    /// Not yet: look again once more of the chat has arrived.
    Looking,
    /// Not in anything saved up to this revision of the transcript. The
    /// message is still to come, at the chat's end.
    Following(u64),
    NotThere(Why),
}

/// The row that shows a target.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Here {
    /// The name the pane's list knows it by.
    pub row: String,
    /// The message to unfold first where `row` is only the line it is folded
    /// under. The message then has a row of its own.
    pub unfold: Option<String>,
    /// The part to unfold in the same way, in a chat that is one list.
    pub part: Option<String>,
}

impl Here {
    fn row(row: impl Into<String>) -> Self {
        Self {
            row: row.into(),
            unfold: None,
            part: None,
        }
    }
}

/// How one step of a search ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The chat is at the target.
    There,
    /// The search ends without a word.
    Over,
    /// It goes on, or found nothing and its pane says so.
    Stays,
}

impl Going {
    /// The call a notice's search looks for.
    fn call(&self) -> Option<&chat_notice::Target> {
        match &self.request.target {
            Target::Call(call) => Some(call),
            _ => None,
        }
    }

    /// The words the pane says while the search has found nothing. Only a
    /// notice promised a message, so only its search explains itself.
    fn note(&self) -> Option<&'static str> {
        match self.state {
            State::NotThere(why) => Some(why.words()),
            State::Looking { .. } => None,
        }
    }

    fn looking(&self) -> bool {
        matches!(self.state, State::Looking { .. })
    }
}

impl Goings {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Why the message a notice came from can't be shown in the chat of
    /// `agent`, and the key of the call that sent it. Every pane on that chat
    /// says it.
    pub(crate) fn note(&self, agent: &str) -> Option<(&'static str, &str)> {
        self.0
            .iter()
            .filter(|going| going.request.subject.key() == agent)
            .find_map(|going| Some((going.note()?, going.call()?.call_key.as_str())))
    }

    /// Lets go of the panes `ends` names. Returns whether a note went.
    fn end(&mut self, ends: impl Fn(&Going) -> bool) -> bool {
        let mut noted = false;
        self.0.retain(|going| {
            let ends = ends(going);
            noted |= ends && going.note().is_some();
            !ends
        });
        noted
    }

    /// The stored message pane `pane` looks for.
    #[cfg(test)]
    pub(crate) fn message(&self, pane: u64) -> Option<&str> {
        self.0.iter().find_map(|going| match &going.request.target {
            Target::Message(message) if going.key.1 == pane => Some(message.as_str()),
            _ => None,
        })
    }
}

/// Has a pane go where `request` says once its window has taken in what
/// arrived.
pub(crate) fn ask(s: &mut App, request: Request) {
    let going = taken(s, request);
    s.windows.get_mut(going.request.window).going.0.push(going);
    s.wake_for_poll();
}

/// Has a pane go where `request` says at once, for a press that shows the
/// chat: waiting for the poll would draw one frame of it somewhere else.
/// Where the target isn't held yet, the poll goes on looking. Returns whether
/// the chat is there.
pub(crate) fn go(s: &mut App, request: Request, tx: &mut Tx) -> bool {
    let mut going = taken(s, request);
    let step = step(s, &mut going, tx);
    if step == Step::Stays {
        let window = s.windows.get_mut(going.request.window);
        Shown::apply(&mut window.going, |goings| {
            let noted = going.note().is_some();
            goings.0.push(going);
            noted
        });
    }
    step == Step::There
}

/// The first pane of the window `which` that shows the chat of `agent`.
pub(crate) fn chat_pane(s: &App, which: impl Which, agent: &str) -> Option<u64> {
    let window = s.windows.id_of(which);
    let panes = s.shown_panes(window).into_iter();
    let mut chats = panes.filter(|(_, component)| component.is_chat());
    chats.find_map(|(pane, _)| shows(s, window, pane, agent).then_some(pane))
}

/// Whether pane `pane` of the page `window` shows is about `agent`.
fn shows(s: &App, window: WindowId, pane: u64, agent: &str) -> bool {
    let subject = s.view_of(window).root.pane_subject(pane);
    subject.is_some_and(|(_, shown)| shown == agent)
}

/// A new search for `request`, whose pane lets go of the one it had.
fn taken(s: &mut App, request: Request) -> Going {
    let key = s.pane_chat_key(request.window, request.pane);
    let window = s.windows.get_mut(request.window);
    Shown::apply(&mut window.going, |goings| {
        goings.end(|going| going.key == key)
    });
    Going {
        key,
        request,
        state: State::Looking {
            following: None,
            search: Default::default(),
        },
    }
}

/// Takes the searches of the window `tx` runs in one step further. Runs in
/// that window's poll, after it has taken in what arrived and its panes have
/// their rows.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if Shown::peek(&s.windows.get(window).going).is_empty() {
        return;
    }
    let goings = std::mem::take(&mut Shown::quiet(&mut s.windows.get_mut(window).going).0);
    for mut going in goings {
        let noted = going.note().is_some();
        let step = step(s, &mut going, tx);
        Shown::apply(&mut s.windows.get_mut(window).going, |goings| match step {
            Step::There => true,
            Step::Over => noted,
            Step::Stays => {
                let changed = going.note().is_some() != noted;
                goings.0.push(going);
                changed
            }
        });
    }
}

/// The person moved pane `pane` of the window `which` by hand: its chat
/// doesn't jump away from where they went. A note stays until it is
/// dismissed.
pub(crate) fn scrolled(s: &mut App, which: impl Which, pane: u64) {
    if Shown::peek(&s.windows.get(which).going).is_empty() {
        return;
    }
    let key = s.pane_chat_key(which, pane);
    Shown::quiet(&mut s.windows.get_mut(which).going)
        .end(|going| going.looking() && going.key == key);
}

/// The window `which` is to show `agent`: a notice's search in the chat of
/// another Alfonso ends, and its note goes.
pub(crate) fn picked(s: &mut App, which: impl Which, agent: &str) {
    Shown::apply(&mut s.windows.get_mut(which).going, |goings| {
        goings.end(|going| going.call().is_some() && going.request.subject.key() != agent)
    });
}

/// Takes away the note about the message that the call `call_key` sent. A
/// press left over from an earlier note must not hide a new one.
pub(crate) fn dismiss(s: &mut App, tx: &mut Tx, call_key: &str) {
    let window = s.windows.get_mut(tx.window_key());
    let mut gone = false;
    Shown::apply(&mut window.going, |goings| {
        gone = goings.end(|going| {
            going.note().is_some() && going.call().is_some_and(|call| call.call_key == call_key)
        });
        gone
    });
    if gone {
        tx.instant();
    }
}

/// Looks once more for what `going` is after, and takes its pane there if
/// a row shows it.
fn step(s: &mut App, going: &mut Going, tx: &mut Tx) -> Step {
    let Request {
        window,
        pane,
        subject,
        target,
        ..
    } = &going.request;
    let (window, pane) = (*window, *pane);
    // Under a quick session the page's searches wait for Back, reading
    // nothing.
    if matches!(subject, Subject::Alfonso(_)) && s.covered(window) {
        return Step::Stays;
    }
    if !still_shown(s, going) {
        return Step::Over;
    }
    let State::Looking { following, search } = &mut going.state else {
        return Step::Stays;
    };
    let following = *following;
    let chat = match subject {
        Subject::Alfonso(agent) => s.data.chat_of(agent),
        Subject::Quick(_) => subject.quick_chat().map(|chat| chat.listed()),
        _ => None,
    };
    let answer = match &chat {
        Some(chat) => {
            let at = listed::At {
                window,
                pane,
                subject,
                chat,
            };
            listed::look(s, &at, target, following, search)
        }
        // Away with its Fonso, and read again once its computer has a link.
        None if matches!(subject, Subject::Alfonso(agent) if s.data.away(agent).is_some())
            && matches!(target, Target::Call(_)) =>
        {
            match s.live.is_some() && s.data.link.is_connected() {
                true => Answer::Looking,
                false => Answer::NotThere(Why::Failed),
            }
        }
        None => look(s, &going.request),
    };
    match answer {
        Answer::Here(here) => {
            land(s, &going.request, here, tx);
            Step::There
        }
        Answer::Looking => Step::Stays,
        Answer::Following(revision) => {
            if let State::Looking { following, .. } = &mut going.state {
                *following = Some(revision);
            }
            // The message will come in at the end, so the chat waits there.
            if following.is_none() {
                let subject = &going.request.subject;
                s.go_to_chat_end(tx, pane, subject.key(), &subject.viewport(pane));
            }
            Step::Stays
        }
        Answer::NotThere(why) if going.call().is_some() => {
            s.go_to_chat_end(tx, pane, subject.key(), &subject.viewport(pane));
            going.state = State::NotThere(why);
            Step::Stays
        }
        Answer::NotThere(_) => Step::Over,
    }
}

/// Whether the pane `going` was asked in still shows the chat it was asked
/// about.
fn still_shown(s: &App, going: &Going) -> bool {
    let Request {
        window,
        pane,
        subject,
        ..
    } = &going.request;
    if s.pane_chat_key(*window, *pane) != going.key {
        return false;
    }
    let Subject::Alfonso(agent) = subject else {
        return area::visit(s, *window).is_some_and(|visit| {
            visit.chat_shown() == Some(*pane) && Subject::quick(&visit.shown.chat) == *subject
        });
    };
    let shows_chat = s
        .shown_panes(*window)
        .iter()
        .any(|(shown, component)| shown == pane && component.is_chat());
    shows_chat
        && shows(s, *window, *pane, agent)
        // A notice made its Alfonso the window's own. Once the person has
        // turned to another, its chat no longer jumps beside them.
        && (going.call().is_none() || *s.windows.get(*window).focus == *agent)
}

/// Puts the chat where `request` wants it, `here` being the row that shows
/// its target.
fn land(s: &mut App, request: &Request, here: Here, tx: &mut Tx) {
    let Request {
        window,
        pane,
        subject,
        target,
        stand,
        ring,
    } = request;
    let (window, pane) = (*window, *pane);
    let mut row = here.row;
    if let Some(part) = &here.part {
        s.edit_chat_reader(window, pane, subject.key(), |reader, parts| {
            if let Some(own) = reader.show_part(part, parts) {
                row = own;
            }
        });
    }
    if let Some(message) = &here.unfold {
        s.edit_chat_reader(window, pane, subject.key(), |reader, parts| {
            if let Some(own) = reader.show_message(message, parts) {
                row = own;
            }
        });
    }
    if *ring == Ring::Moves
        && let Target::Stop(stop) = target
    {
        s.pick_chat_ring(window, pane, subject.key(), Some(stop.clone()));
    }
    let viewport = subject.viewport(pane);
    match (stand, target) {
        (Stand::Top, _) => tx.scroll_key_to(format!("{}/{row}", rows_key(pane)), 0.),
        (Stand::InSight, Target::Stop(stop)) => {
            if let Some(chat) = s.chat_of(window, pane, subject) {
                let positions = &s.windows.get(window).chat_ring_positions;
                chat.show_stop(stop, positions, viewport, tx);
            }
        }
        (Stand::InSight, _) => tx.scroll_into_view_in(viewport, row),
    }
}

/// Looks for `target` in the chat of a Fonso without a session. It has at most a
/// sample's chat, which is all there.
fn look(s: &App, request: &Request) -> Answer {
    let (window, pane) = (request.window, request.pane);
    let row = match &request.target {
        Target::Message(message) => s.row_for(window, pane, &request.subject, message),
        Target::Stop(stop) => {
            let reader = s.chat_of(window, pane, &request.subject);
            reader.and_then(|reader| reader.stop_row(stop).map(str::to_owned))
        }
        Target::Call(_) => return Answer::NotThere(Why::Failed),
    };
    row.map_or(Answer::NotThere(Why::Gone), |row| {
        Answer::Here(Here::row(row))
    })
}

#[cfg(test)]
#[path = "going/tests.rs"]
mod tests;
