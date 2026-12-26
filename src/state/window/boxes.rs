//! What one window keeps of the message boxes and dialogs it draws, apart
//! from every other window.
//!
//! An unsent draft (a chat's message box, an ask's fields, a room's message
//! box) is shared: every window shows the same words, quotes and files, and
//! saving drafts to disk reads that shared copy ([`Shared`]). How a window
//! edits those words is its own: Rune's `TextEdit` holds the caret and
//! selection, an input method's unfinished composition and undo, and two
//! windows editing one draft must not share any of them. So each window
//! keeps editors of its own over each draft, here, with the draft's
//! revision it last caught up with.
//!
//! A window's own edit sets the shared draft at once. Another window's
//! editors catch up before that window next draws or edits
//! ([`Editor::follow`]): its poll, which runs before every draw, and every
//! handler that edits a draft, bring them up to the shared words.

use std::cell::Cell;
use std::collections::HashMap;
use std::hash::Hash;

use alfonso_core::drafts::{Follow, Shared};
use alfonso_core::model::Model;

use crate::quote_box::Draft;
use crate::shown::{Shown, ShownBy};

/// The revision of editors the window has not drawn yet. Revisions count
/// from 1, so no draft is ever at it.
const NOT_SHOWN: u64 = 0;

/// One window's editors over one shared draft: the fields of a message box
/// or of an ask, as this window edits them.
pub(crate) struct Editor {
    pub(crate) draft: Draft,
    /// The shared draft's revision these editors last caught up with.
    seen: u64,
    /// The shared draft's revision this window last showed the person: set
    /// when it draws these editors, and when the window's own edit sets the
    /// shared draft, since the person typed what they see. A send from the
    /// window needs it to be the draft's revision now (`Shared::may_send`).
    /// A draw only reads the app, so this is a `Cell`; nothing draws from it.
    shown: Cell<u64>,
}

impl Editor {
    /// Editors over the shared draft's words, with the caret after them,
    /// and the names in them that `model` knows shown as chips. The window
    /// has shown none of it yet.
    pub(crate) fn new(shared: &Shared, model: &Model) -> Self {
        let mut draft = Draft::from_saved(shared);
        crate::composer_mentions::chips_again(model, &mut draft.after);
        Self {
            draft,
            seen: shared.revision(),
            shown: Cell::new(NOT_SHOWN),
        }
    }

    /// The shared draft's revision these editors last caught up with.
    #[cfg(test)]
    pub(crate) fn seen(&self) -> u64 {
        self.seen
    }

    /// Notes that the window draws these editors, which show the shared
    /// draft as of the revision they caught up with.
    pub(crate) fn drew(&self) {
        self.shown.set(self.seen);
    }

    /// A background edit, unlike typing, can arrive just before a queued
    /// press of Send. The person must see its result first.
    pub(crate) fn require_draw(&self) {
        self.shown.set(NOT_SHOWN);
    }

    /// Whether the person in this window saw the shared draft as it is now,
    /// so a send from here sends what they saw.
    pub(crate) fn showed(&self, shared: &Shared) -> bool {
        shared.may_send(self.shown.get())
    }

    /// Brings the editors up to the shared draft. When its words changed
    /// elsewhere, every field takes them again: each keeps its caret where
    /// it was, as far as the new words reach, and drops its undo and any
    /// unfinished composition, which no longer match them. The names in the
    /// words that `model` knows show as chips again. Returns whether
    /// anything a draw shows changed.
    pub(crate) fn follow(&mut self, shared: &Shared, model: &Model) -> bool {
        match shared.follow(self.seen) {
            Follow::Current => false,
            Follow::Note => {
                self.seen = shared.revision();
                false
            }
            Follow::Rebuild => {
                self.draft.follow(shared, model);
                self.seen = shared.revision();
                true
            }
        }
    }

    /// Sets the shared draft to what these editors hold, after this window
    /// edited them. Returns whether the shared words changed.
    pub(crate) fn publish(&mut self, shared: &mut Shared) -> bool {
        // The person edited what this window showed them, unless another
        // window changed the words since this one last drew them. Editors
        // never drawn yet show the shared words as they were made from.
        let saw = self.shown.get() == NOT_SHOWN || shared.may_send(self.shown.get());
        let changed = shared.set(self.draft.saved());
        self.seen = shared.revision();
        if changed && saw {
            self.shown.set(self.seen);
        }
        changed
    }
}

/// A window's editors over the message box of one Alfonso's chat, the
/// chat pane a file is being dragged over in this window, if any, and where
/// the explanation of a fallback round over its model line shows.
pub(crate) struct ChatBox {
    pub(crate) editor: Editor,
    pub(crate) file_over: Option<u64>,
    pub(crate) model_help: Option<crate::chat::fallback::ModelHelp>,
    /// How high the box was last drawn, with the lines over and under it.
    pub(crate) height: Cell<Option<f32>>,
}

impl ChatBox {
    pub(crate) fn new(shared: &Shared, model: &Model) -> Self {
        Self {
            editor: Editor::new(shared, model),
            file_over: None,
            model_help: None,
            height: Cell::new(None),
        }
    }
}

/// What holds a window's [`Editor`] over one shared draft.
pub(crate) trait Holds {
    fn made(shared: &Shared, model: &Model) -> Self;
    fn editor(&mut self) -> &mut Editor;
}

impl Holds for Editor {
    fn made(shared: &Shared, model: &Model) -> Self {
        Self::new(shared, model)
    }

    fn editor(&mut self) -> &mut Editor {
        self
    }
}

impl Holds for ChatBox {
    fn made(shared: &Shared, model: &Model) -> Self {
        Self::new(shared, model)
    }

    fn editor(&mut self) -> &mut Editor {
        &mut self.editor
    }
}

/// The editor under `key`, made from the shared draft if the window has
/// none yet, and caught up with it.
pub(crate) fn editor<'a, K: Eq + Hash + Clone, T: Holds>(
    held: &'a mut HashMap<K, T>,
    key: &K,
    shared: &Shared,
    model: &Model,
) -> &'a mut T {
    held.entry(key.clone())
        .and_modify(|held| {
            held.editor().follow(shared, model);
        })
        .or_insert_with(|| T::made(shared, model))
}

/// Makes an editor for each shared draft the window has none for, catches
/// up the others, and lets go of those whose draft is gone. Returns the
/// keys whose editors changed in a way a draw shows.
pub(crate) fn sync<K: Eq + Hash + Clone, T: Holds, V>(
    held: &mut HashMap<K, T>,
    shared: &HashMap<K, V>,
    of: impl Fn(&V) -> &Shared,
    model: &Model,
) -> Vec<K> {
    let mut changed = Vec::new();
    held.retain(|key, _| {
        let kept = shared.contains_key(key);
        if !kept {
            changed.push(key.clone());
        }
        kept
    });
    for (key, value) in shared {
        let shared = of(value);
        match held.get_mut(key) {
            Some(held) => {
                if held.editor().follow(shared, model) {
                    changed.push(key.clone());
                }
            }
            None => {
                held.insert(key.clone(), T::made(shared, model));
                changed.push(key.clone());
            }
        }
    }
    changed
}

// Each field is a cell of its own, so a draw that reads one kind of box is
// built again only when that kind changes.
#[derive(Default)]
pub struct Boxes {
    /// This window's editors over each Alfonso's unsent message, by the
    /// Alfonso's id.
    pub(crate) chats: ShownBy<String, HashMap<String, ChatBox>>,
    /// This window's editors over the ask fields' drafts, by ask id and
    /// field.
    pub(crate) asks: Shown<HashMap<(String, String), Editor>>,
    /// This window's editors over each room's unposted draft, by room id.
    pub(crate) rooms: Shown<HashMap<String, Editor>>,
    /// The width this window last drew its ask dialog at, which the
    /// dialog's keys and columns size from. A draw writes it, so it is a
    /// `Cell` that only reads take a dependency on.
    pub(crate) ask_width: Shown<Cell<f32>>,
    /// What this window's document reader keeps between draws.
    pub(crate) document: Shown<crate::panes::document::Seen>,
}

impl Boxes {
    /// The window's editors over `agent`'s unsent message, to draw.
    pub(crate) fn chat(&self, agent: &str) -> Option<&ChatBox> {
        ShownBy::of(&self.chats, agent).get(agent)
    }

    /// The window's editors over `agent`'s unsent message, to edit: made
    /// from the shared draft if the window has none yet, and caught up with
    /// it first.
    pub(crate) fn chat_mut(&mut self, agent: &str, shared: &Shared, model: &Model) -> &mut ChatBox {
        ShownBy::apply_key(&mut self.chats, agent, |held| {
            editor(held, &agent.to_owned(), shared, model);
            true
        });
        ShownBy::quiet(&mut self.chats)
            .get_mut(agent)
            .expect("made above")
    }

    /// Catches the window's editors over `agent`'s message up with the
    /// shared draft, if the window has any.
    pub(crate) fn follow_chat(&mut self, agent: &str, shared: &Shared, model: &Model) {
        ShownBy::apply_key(&mut self.chats, agent, |held| {
            held.get_mut(agent)
                .is_some_and(|held| held.editor.follow(shared, model))
        });
    }

    /// Has every pane that draws the window's message box for `agent` draw
    /// it again, so the person sees the words as they now are.
    pub(crate) fn redraw_chat(&mut self, agent: &str) {
        ShownBy::apply_key(&mut self.chats, agent, |_| true);
    }

    /// Has the window's ask fields drawn again.
    pub(crate) fn redraw_asks(&mut self) {
        Shown::apply(&mut self.asks, |_| true);
    }

    /// Has the window's room message boxes drawn again.
    pub(crate) fn redraw_rooms(&mut self) {
        Shown::apply(&mut self.rooms, |_| true);
    }

    /// The window's editors over one ask field, to draw.
    pub(crate) fn ask(&self, key: &(String, String)) -> Option<&Editor> {
        self.asks.get(key)
    }

    /// The window's editors over one ask field, to edit.
    pub(crate) fn ask_mut(
        &mut self,
        key: &(String, String),
        shared: &Shared,
        model: &Model,
    ) -> &mut Editor {
        editor(&mut self.asks, key, shared, model)
    }

    /// Catches the window's editors over one ask field up, if it has any.
    pub(crate) fn follow_ask(&mut self, key: &(String, String), shared: &Shared, model: &Model) {
        Shown::apply(&mut self.asks, |held| {
            held.get_mut(key)
                .is_some_and(|held| held.follow(shared, model))
        });
    }

    /// The window's editors over a room's draft, to draw.
    pub(crate) fn room(&self, room: &str) -> Option<&Editor> {
        self.rooms.get(room)
    }

    /// The window's editors over a room's draft, to edit.
    pub(crate) fn room_mut(&mut self, room: &str, shared: &Shared, model: &Model) -> &mut Editor {
        editor(&mut self.rooms, &room.to_owned(), shared, model)
    }

    /// Catches the window's editors over a room's draft up, if it has any.
    pub(crate) fn follow_room(&mut self, room: &str, shared: &Shared, model: &Model) {
        Shown::apply(&mut self.rooms, |held| {
            held.get_mut(room)
                .is_some_and(|held| held.follow(shared, model))
        });
    }
}

#[cfg(test)]
impl Boxes {
    pub(crate) fn cell_versions(
        &self,
        touch: bool,
    ) -> impl IntoIterator<Item = crate::shown_fields::CellVersion> {
        crate::shown_fields::snapshot!(Boxes, self, touch, chats, asks, rooms, ask_width, document,)
    }
}
