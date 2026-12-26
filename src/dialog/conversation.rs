//! The reader for a conversation between two Alfonsos. Its pages and its
//! one outstanding call live only as long as this opening of the dialog.

use std::{cell::Cell, rc::Rc};

use alfonso_core::history::Shown as Reading;
use alfonso_core::panes::conversation::{Conversation, Opening, Wake};
use rune::{Key, KeyEvent, Mods, Tx};

use super::{Dialog, Frame};
use crate::state::{InWindow, Which};
use crate::{shown::Shown, source::conversation_reads::Pending, state::App};

mod draw;
pub(crate) mod scenes;
#[cfg(test)]
mod tests;

/// How wide the dialog is where the window has the room.
pub(super) const WIDTH: f32 = 720.;

const VIEWPORT: &str = "conversation-viewport";
const LIST: &str = "conversation-messages";

pub struct Opened {
    opening: Opening,
    thread: Shown<Conversation>,
    pending: Option<Pending>,
    reached_edge: Rc<Cell<Option<Edge>>>,
    picture: bool,
}

#[derive(Clone, Copy)]
enum Edge {
    Top,
    Bottom,
}

impl Opened {
    pub(super) fn reading(&self) -> Reading {
        Reading::Conversation(self.opening.clone())
    }

    fn land(&self, tx: &mut Tx) {
        match self.thread.position() {
            Some(0) => tx.scroll_to_y(VIEWPORT, 0.),
            Some(index) => {
                let id = &self.thread.messages()[index].id;
                tx.scroll_center_in_instant(VIEWPORT, format!("{LIST}/{id}"));
            }
            None => {}
        }
    }
}

pub(crate) fn open(
    s: &mut App,
    with: &str,
    of: &str,
    at: Option<&str>,
    woke: Option<Wake>,
    fallback: Option<&str>,
    tx: &mut Tx,
) {
    let opening = Opening {
        other: with.to_owned(),
        own: of.to_owned(),
        at: at.map(str::to_owned),
        woke,
        fallback: fallback.map(str::to_owned),
        sent: false,
    };
    reopen(s, &opening, tx);
}

/// Opens the conversation of `of` with `with` at a message `of` sent, whose
/// words are `text`. `at` is the message's id when the chat holds it.
pub(crate) fn open_sent(
    s: &mut App,
    with: &str,
    of: &str,
    at: Option<&str>,
    text: &str,
    tx: &mut Tx,
) {
    let opening = Opening {
        other: with.to_owned(),
        own: of.to_owned(),
        at: at.map(str::to_owned),
        woke: None,
        fallback: Some(text.to_owned()),
        sent: true,
    };
    reopen(s, &opening, tx);
}

pub(crate) fn reopen(s: &mut App, opening: &Opening, tx: &mut Tx) {
    let mut thread = Conversation::new(opening.at.clone());
    if let (true, Some(text)) = (opening.sent, &opening.fallback) {
        thread = thread.finding(&opening.own, text);
    }
    s.open_dialog(
        tx.window_key(),
        Dialog::Conversation(Box::new(Opened {
            thread: thread.into(),
            opening: opening.clone(),
            pending: None,
            reached_edge: Rc::default(),
            picture: false,
        })),
    );
    tx.instant();
    crate::ui::focus(tx, super::SURFACE);
}

fn active(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::Conversation(opened)) => Some(opened),
        _ => None,
    }
}

fn active_quiet(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match Shown::quiet(&mut s.windows.get_mut(which).dialog) {
        Some(Dialog::Conversation(opened)) => Some(opened),
        _ => None,
    }
}

pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some(Dialog::Conversation(opened)) =
        Shown::quiet(&mut s.windows.get_mut(tx.window_key()).dialog)
    else {
        return false;
    };
    if opened.picture {
        return false;
    }
    let mut changed = false;
    if let Some(answer) = opened.pending.as_ref().and_then(Pending::answer) {
        opened.pending = None;
        let land = opened.thread.complete(answer);
        if land {
            opened.land(tx);
        }
        changed = true;
    }
    match opened.reached_edge.take() {
        Some(Edge::Top) if opened.thread.has_older() => {
            opened.thread.older();
            changed = true;
        }
        Some(Edge::Bottom) if opened.thread.has_later() => {
            opened.thread.later();
            changed = true;
        }
        _ => {}
    }
    if opened.pending.is_some() {
        return changed;
    }
    let Some(read) = opened.thread.reading().cloned() else {
        return changed;
    };
    #[cfg(test)]
    if let Some(source) = &mut s.conversation_reads {
        opened.pending = Some(source.start(&opened.opening, read));
        return changed;
    }
    if let Some(pending) = s
        .live
        .as_ref()
        .and_then(|live| live.conversation_page(&opened.opening, read))
    {
        opened.pending = Some(pending);
    } else {
        opened.thread.complete(Err(Pending::unavailable()));
        changed = true;
    }
    changed
}

pub(super) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    draw::surface(s, opened, window)
}

fn step(s: &mut App, earlier: bool, tx: &mut Tx) {
    let Some(opened) = active_quiet(s, tx.window_key()) else {
        return;
    };
    let mut stepped = false;
    Shown::apply(&mut opened.thread, |thread| {
        stepped = thread.step(earlier);
        stepped
    });
    if stepped {
        if let Some(id) = opened.thread.selected() {
            tx.scroll_into_view_in(VIEWPORT, format!("{LIST}/{id}"));
        }
    } else if earlier && opened.thread.has_older() {
        opened.thread.older();
    } else if !earlier && opened.thread.has_later() {
        opened.thread.later();
    } else {
        tx.live_only();
    }
}

pub(super) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match &ev.key {
        Key::Up => step(s, true, tx),
        Key::Down => step(s, false, tx),
        Key::Text(letter) if letter == "c" => {
            if let Some(text) =
                active(s, tx.window_key()).and_then(|o| o.thread.copies().map(str::to_owned))
            {
                crate::panes::document::copy_text(s, text, tx);
            }
            tx.live_only();
        }
        Key::Text(letter) if letter == "r" => {
            if !tx.key_repeat()
                && let Some(opened) = active_quiet(s, tx.window_key())
                && opened.thread.reading().is_none()
            {
                opened.thread.refresh();
            } else {
                tx.live_only();
            }
        }
        _ => return false,
    }
    true
}
