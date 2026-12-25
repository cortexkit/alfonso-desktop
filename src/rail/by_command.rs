//! What the window's command list offers of quick sessions and the rail's two
//! lists. On a page, Tab steps only through the page's panes, so the list is
//! how a person at the keyboard reaches them from there: a new quick session,
//! and the Sessions list, or the Fonsos again.
//!
//! Each is offered only where the rail itself offers it: a new session where
//! the New menu has its line, the lists where the rail's switch has both.
//! Going to a list opens a collapsed rail, shows the list and gives the
//! keyboard to its first row, from where the arrows and Return go on. The
//! Sessions list is often read only once it shows, so until its first row is
//! there the keyboard waits on the switch ([`follow`]).

use rune::Tx;

use super::head::{FONSOS, SESSIONS};
use super::{order, sessions};
use crate::icons;
use crate::shown::Shown;
use crate::source::quick_sessions::readiness::entry_ready;
use crate::state::{App, Which};

/// What the rows say.
pub(crate) const NEW_SESSION: &str = "New quick session\u{2026}";
pub(crate) const SHOW_SESSIONS: &str = "Show Sessions";
pub(crate) const SHOW_FONSOS: &str = "Show Fonsos";

/// A row of the command list that acts on the rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    NewSession,
    ShowSessions,
    ShowFonsos,
}

impl Command {
    /// The one that starts something new, where window `which` offers it.
    pub(crate) fn new_session(s: &App, which: impl Which) -> Option<Self> {
        entry_ready(s, which).then_some(Self::NewSession)
    }

    /// The one that shows the other of window `which`'s two lists, where the
    /// rail's switch offers both.
    pub(crate) fn other_list(s: &App, which: impl Which) -> Option<Self> {
        let choice = &s.windows.get(which).quick_sessions;
        if choice.sessions {
            Some(Self::ShowFonsos)
        } else {
            choice.offered.then_some(Self::ShowSessions)
        }
    }

    pub(crate) fn words(self) -> &'static str {
        match self {
            Self::NewSession => NEW_SESSION,
            Self::ShowSessions => SHOW_SESSIONS,
            Self::ShowFonsos => SHOW_FONSOS,
        }
    }

    pub(crate) fn icon(self) -> &'static rune::Icon {
        match self {
            Self::NewSession => super::quick_area::new_icon(),
            Self::ShowSessions => &icons::MESSAGE_SQUARE,
            Self::ShowFonsos => &icons::USERS,
        }
    }

    /// Does what the row says in the window `tx` runs in. Whether it may is
    /// asked again: the window can have stopped offering it since the row was
    /// drawn.
    pub(crate) fn run(self, s: &mut App, tx: &mut Tx) {
        match self {
            Self::NewSession => super::quick_area::start(s, tx),
            Self::ShowSessions => show(s, true, tx),
            Self::ShowFonsos => show(s, false, tx),
        }
    }
}

/// Shows the Sessions list, or the Fonsos, in the rail of the window `tx`
/// runs in, and gives the list the keyboard.
fn show(s: &mut App, sessions: bool, tx: &mut Tx) {
    let which = s.windows.id_of(tx.window_key());
    if sessions && !Shown::peek(&s.windows.get(which).quick_sessions).offered {
        return;
    }
    let list = &s.windows.get(which).rail_list;
    let fonso = order(&s.model, Some(list))
        .first()
        .map(|agent| format!("rail-{}", agent.id));
    let window = s.windows.get_mut(which);
    if !*Shown::peek(&window.rail_open) {
        *window.rail_open = true;
    }
    if Shown::peek(&window.quick_sessions).sessions != sessions {
        window.quick_sessions.sessions = sessions;
    }
    Shown::quiet(&mut window.quick_sessions).to_first_row = sessions.then(|| Waiting {
        from: tx.focused().map(str::to_owned),
    });
    let to = match fonso.filter(|_| !sessions) {
        Some(row) => row,
        None if sessions => SESSIONS.to_owned(),
        None => FONSOS.to_owned(),
    };
    crate::ui::focus_when_shown(tx, to);
    tx.instant();
    s.wake_for_poll();
}

/// The keyboard waits for the Sessions list to have a first row.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Waiting {
    /// Where the keyboard was as the list was asked for. It moves to the
    /// list's switch only as the window is next drawn, after the first poll,
    /// so until then being here is no sign that the person went elsewhere.
    from: Option<String>,
}

/// Gives the keyboard to the first row of the Sessions list in the window
/// `tx` runs in, once a person who asked for the list by a command waits for
/// it and it has one. The wait ends as soon as the keyboard is anywhere else,
/// the list goes, or a dialog opens. Returns whether it moved the keyboard.
pub(crate) fn follow(s: &mut App, tx: &mut Tx) -> bool {
    let key = tx.window_key();
    if !s.windows.has(key) {
        return false;
    }
    let window = s.windows.get(key);
    let choice = Shown::peek(&window.quick_sessions);
    let Some(waiting) = &choice.to_first_row else {
        return false;
    };
    let on_switch = tx.focused() == Some(SESSIONS);
    let waits = choice.sessions
        && *Shown::peek(&window.rail_open)
        && Shown::peek(&window.dialog).is_none()
        && (on_switch || tx.focused() == waiting.from.as_deref());
    let first = waits.then(|| sessions::first_row(s, key)).flatten();
    let still = (waits && first.is_none()).then(|| Waiting {
        from: if on_switch {
            Some(SESSIONS.to_owned())
        } else {
            waiting.from.clone()
        },
    });
    // No draw reads it.
    Shown::quiet(&mut s.windows.get_mut(key).quick_sessions).to_first_row = still;
    let Some(row) = first else {
        return false;
    };
    sessions::give_keyboard(&row, tx);
    true
}
