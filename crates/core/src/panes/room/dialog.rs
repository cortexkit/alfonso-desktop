//! What a room opens at and what its dialog adds to the shared posts.

use crate::wire::rooms::{Room, RoomFeed, Rooms};

/// Shortcuts for reading room posts, separate from typing in the message box.
pub const READ_HINTS: &[(&[&str], &str)] = &[
    (&["Page Up", "Page Down", "Space"], "Scroll a page"),
    (&["Home", "End"], "First or latest post"),
    (&["m"], "Fold or unfold posts"),
    (&["f", "Shift+f"], "Pick a link"),
    (&["↑", "↓", "j", "k"], "Earlier and later posts"),
];
pub const WRITE_HINTS: &[(&[&str], &str)] = &[
    (&["a"], "Agree"),
    (&["q"], "Quote"),
    (&["r", "Return"], "Write"),
];

/// The keys of [`READ_HINTS`] and [`WRITE_HINTS`] that still act while the
/// letters go into the message box, as they do after a click in the dialog.
pub const CLICKED_HINTS: &[(&[&str], &str)] = &[
    (&["Page Up", "Page Down"], "Scroll a page"),
    (&["Home", "End"], "First or latest post"),
    (&["↑", "↓"], "Earlier and later posts"),
    (&["Return"], "Write"),
];
/// What `q` still does then, while words are selected.
pub const QUOTE_HINT: (&[&str], &str) = (&["q"], "Quote");

/// The line that says whom the post woke and when, as the chat's own card
/// for that post words it. The dialog repeats that line and does not make
/// its own from a name and a time, so the two can never disagree.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Woke {
    pub line: String,
}

/// Facts needed to reopen a dialog, not the scroll or draft it has now.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Open {
    pub room: String,
    pub at: Option<u64>,
    pub woke: Option<Woke>,
    pub fallback: Option<String>,
}

impl Open {
    pub fn ring(&self, moved: bool) -> Option<u64> {
        self.at.filter(|_| !moved)
    }

    pub fn wake_line(&self, post: u64) -> Option<String> {
        let woke = self.woke.as_ref().filter(|_| self.at == Some(post))?;
        Some(woke.line.clone())
    }

    /// “Open in Rooms” needs a room the Rooms page can still select.
    pub fn in_rooms<'a>(&'a self, rooms: &Rooms) -> Option<(&'a str, Option<u64>)> {
        rooms
            .rows
            .contains_key(&self.room)
            .then_some((&self.room, self.at))
    }
}

/// The dialog omits the lifecycle state beside the room's kind and count.
pub fn detail(room: &Room) -> String {
    let kind = if room.mode == "meeting" {
        "Meeting"
    } else {
        "Channel"
    };
    let members = match room.member_count {
        Some(1) => "1 member".into(),
        Some(count) => format!("{count} members"),
        None => "— members".into(),
    };
    format!("{kind} · {members}")
}

/// Why the room can't be shown, when it can't. The dialog then shows the
/// card's own text under this line. It is for a room the app can't read,
/// not for a missing post or a read that has not answered yet.
///
/// `listed` says the room list holds the room; a room that a finished list
/// read doesn't hold can't be read either.
pub fn unreadable<'a>(rooms: &'a Rooms, listed: bool, feed: &'a RoomFeed) -> Option<&'a str> {
    if !listed && rooms.read {
        Some(super::UNREADABLE_ROOM)
    } else if !listed {
        rooms.failed.as_deref()
    } else {
        feed.read.as_ref()?.as_ref().err().map(String::as_str)
    }
}

#[cfg(test)]
mod tests;
