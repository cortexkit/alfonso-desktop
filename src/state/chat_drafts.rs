//! Each Alfonso's unsent chat message, shared by every window, and how each
//! window's own editors over it follow it.
//!
//! The shared draft (`Composer::draft`) is what every window shows and what
//! drafts saving to disk reads. A window edits it through its own editors
//! (`window::boxes`), which keep that window's caret, undo and composition.
//! A window's edit sets the shared draft at once; every other window's
//! editors then catch up with it before that window draws again.

use std::collections::HashMap;
use std::ops::{Deref, DerefMut};

use alfonso_core::drafts::Draft;
use alfonso_core::model::Model;
use alfonso_core::panes::chat_files::after_words;
use rune::{TextEdit, Tx};

use super::App;
use super::window::boxes::{self, ChatBox};
use super::window::{Which, WindowId, Windows};
use crate::chat::pane::Composer;
use crate::shown::{Change, Shown, ShownBy};

/// One window's last message-box field for an Alfonso, changed in place.
/// What it changes reaches the shared draft, and so every other window,
/// when it is dropped.
pub struct ChatDraft<'a> {
    app: &'a mut App,
    window: WindowId,
    agent: String,
}

impl Deref for ChatDraft<'_> {
    type Target = TextEdit;

    fn deref(&self) -> &TextEdit {
        let window = self.app.windows.get(self.window);
        match ShownBy::peek(&window.boxes.chats).get(&self.agent) {
            Some(chat) => &chat.editor.draft.after,
            None => &window.stray_draft,
        }
    }
}

impl DerefMut for ChatDraft<'_> {
    fn deref_mut(&mut self) -> &mut TextEdit {
        self.app.chat_draft_field(self.window, &self.agent, None)
    }
}

impl Drop for ChatDraft<'_> {
    fn drop(&mut self) {
        self.app.publish_chat_draft(self.window, &self.agent);
    }
}

/// [`App::follow_chat_draft`], for a caller that holds other parts of the
/// app borrowed.
pub(super) fn follow_in(
    windows: &mut Windows,
    composers: &ShownBy<String, HashMap<String, Composer>>,
    model: &ShownBy<Option<String>, Model>,
    agent: &str,
) {
    let Some(shared) = ShownBy::peek(composers).get(agent) else {
        return;
    };
    let model = ShownBy::peek(model);
    for window in windows.iter_mut() {
        window.boxes.follow_chat(agent, &shared.draft, model);
    }
}

impl App {
    /// A draft can precede both the session and its runner. Do not turn it
    /// into a queued send when neither has been able to accept a message.
    /// Even a nonempty chat may belong to the previous computer until the
    /// move finishes. Check again at the actual press, not only when drawing.
    pub(super) fn first_message_waits(
        &self,
        agent: &str,
        key: Option<&alfonso_core::wire::transcript::Key>,
    ) -> bool {
        use alfonso_core::wire::transcript::Readable;
        if self.data.arriving(agent).is_some() {
            return true;
        }
        let Some(key) = key else {
            return !self.held_chat(agent).is_some_and(|chat| chat.has_items());
        };
        if self
            .data
            .chat_drawn
            .things(&alfonso_chat::list::screens::Reading::own(key))
            .next()
            .is_some()
        {
            return false;
        }
        self.data.held_chat_list(key).is_none()
            || self.data.fonso_readable(agent, key) != Readable::Ready
            || self.data.chat_is_unlocking(key)
    }

    /// Both the button the window drew and the current runner must allow
    /// this send. A runner can change without changing the session id.
    pub(super) fn can_send_draft(&self, agent: &str, shown: &crate::source::reach::ChatAt) -> bool {
        !self.chat_look(agent).is_some_and(|look| look.draft_only)
            && !self.first_message_waits(agent, shown.key.as_ref())
            && self.data.moved_away(agent).is_none()
    }

    /// What the person has written to `agent` and not sent, as the window
    /// `which` edits it.
    pub fn chat_draft(&mut self, which: impl Which, agent: &str) -> ChatDraft<'_> {
        let window = self.windows.id_of(which);
        self.chat_draft_field(window, agent, None);
        ChatDraft {
            app: self,
            window,
            agent: agent.to_owned(),
        }
    }

    /// One field of `agent`'s message box as the window `which` edits it:
    /// the words before quote `before`, or the last field. The window's
    /// editors are made, or caught up with the shared draft, first. Whoever
    /// changes the words then passes them on with
    /// [`App::keep_chat_draft`]; Rune's edits do, from the field's change
    /// handler.
    pub(crate) fn chat_draft_field(
        &mut self,
        which: impl Which,
        agent: &str,
        before: Option<usize>,
    ) -> &mut TextEdit {
        let Some(shared) = ShownBy::peek(&self.chat_composers).get(agent) else {
            return &mut self.windows.get_mut(which).stray_draft;
        };
        let model = ShownBy::peek(&self.model);
        let chat = self
            .windows
            .get_mut(which)
            .boxes
            .chat_mut(agent, &shared.draft, model);
        match before {
            Some(index) => chat.editor.draft.field(index),
            None => &mut chat.editor.draft.after,
        }
    }

    /// The window `which`'s editors over `agent`'s message, made or caught
    /// up first; none while the Alfonso has no message box, or once the
    /// window has closed.
    pub(crate) fn chat_box_mut(&mut self, which: impl Which, agent: &str) -> Option<&mut ChatBox> {
        let shared = ShownBy::peek(&self.chat_composers).get(agent)?;
        let window = self.windows.live_mut(which)?;
        Some(
            window
                .boxes
                .chat_mut(agent, &shared.draft, ShownBy::peek(&self.model)),
        )
    }

    /// The window `which`'s editors over `agent`'s message as they stand,
    /// for a handler that reads its caret.
    pub(crate) fn chat_editor(&self, which: impl Which, agent: &str) -> Option<&ChatBox> {
        ShownBy::peek(&self.windows.find(which)?.boxes.chats).get(agent)
    }

    /// Passes the window `which`'s edit of `agent`'s message on to the
    /// shared draft and so to every other window, then keeps the draft for
    /// the drafts file.
    pub(crate) fn keep_chat_draft(&mut self, which: impl Which, agent: &str) {
        self.publish_chat_draft(which, agent);
        self.save_chat_draft(agent);
    }

    /// Keeps `agent`'s shared draft for the drafts file.
    pub(crate) fn save_chat_draft(&mut self, agent: &str) {
        if let Some(chat) = ShownBy::peek(&self.chat_composers).get(agent) {
            self.drafts.set(agent, chat.draft.draft().clone());
            let kept = chat.files.kept();
            Shown::quiet(&mut self.drafts).set_files(agent, kept);
        }
    }

    /// Makes the drafts file hold the files in every message box as they stand
    /// now. They join and leave a box in many places, so each frame compares
    /// them rather than every place telling.
    pub(crate) fn keep_chat_files(&mut self) {
        crate::source::quick_sessions::chats::keep_drafts(self);
        let drafts = Shown::peek(&self.drafts);
        let changed: Vec<_> = (ShownBy::peek(&self.chat_composers).iter())
            .filter(|(agent, chat)| {
                let files = &chat.files;
                let none = files.staged.is_empty() && files.lost.is_empty();
                !(none && drafts.files(agent).is_empty())
            })
            .map(|(agent, chat)| (agent.clone(), chat.files.kept()))
            .filter(|(agent, kept)| drafts.files(agent) != kept.as_slice())
            .collect();
        for (agent, kept) in changed {
            Shown::quiet(&mut self.drafts).set_files(&agent, kept);
        }
    }

    /// Sets `agent`'s shared draft to what the window `which`'s editors
    /// hold, and brings every other window's editors along. Returns whether
    /// the words changed.
    pub(crate) fn publish_chat_draft(&mut self, which: impl Which, agent: &str) -> bool {
        let Some(shared) = ShownBy::quiet(&mut self.chat_composers).get_mut(agent) else {
            return false;
        };
        let Some(window) = self.windows.live_mut(which) else {
            return false;
        };
        let Some(chat) = ShownBy::quiet(&mut window.boxes.chats).get_mut(agent) else {
            return false;
        };
        if !chat.editor.publish(&mut shared.draft) {
            return false;
        }
        ShownBy::apply_key(&mut self.chat_composers, agent, |_| true);
        self.follow_chat_draft(agent);
        true
    }

    /// Sets `agent`'s shared draft from outside any one window's editors (a
    /// send empties it, a refused send gives its words back), and brings
    /// every window's editors along. Returns whether the words changed.
    pub(crate) fn set_chat_draft(&mut self, agent: &str, draft: Draft) -> bool {
        let Some(chat) = ShownBy::quiet(&mut self.chat_composers).get_mut(agent) else {
            return false;
        };
        if !chat.draft.set(draft) {
            return false;
        }
        ShownBy::apply_key(&mut self.chat_composers, agent, |_| true);
        self.follow_chat_draft(agent);
        true
    }

    /// Writes `words` into `agent`'s message box, below what the person has
    /// there, with the caret of the window `tx` runs in after them. Words that
    /// stand there last already aren't written again, so a second press adds
    /// nothing. This only writes a draft: nothing is sent, and no gate is
    /// passed.
    pub(crate) fn write_in_chat(&mut self, agent: &str, words: &str, tx: &Tx) {
        // The box may never have been drawn.
        self.keep_composer(agent);
        let Some(chat) = ShownBy::peek(&self.chat_composers).get(agent) else {
            return;
        };
        let mut draft = chat.draft.draft().clone();
        if !draft.text.trim_end().ends_with(words) {
            draft.text = after_words(&draft.text, words);
            self.set_chat_draft(agent, draft);
            self.save_chat_draft(agent);
        }
        let field = self.chat_draft_field(tx.window_key(), agent, None);
        let end = field.text.len();
        field.set_selection(end, end);
    }

    /// Catches every window's editors over `agent`'s message up with the
    /// shared draft.
    pub(crate) fn follow_chat_draft(&mut self, agent: &str) {
        follow_in(&mut self.windows, &self.chat_composers, &self.model, agent);
    }

    /// Whether the window `which` last showed its person `agent`'s message
    /// as it stands now, so a send from there sends what they saw. When it
    /// did not, another window changed the message since: this window
    /// catches up and draws the new words, and the caller sends nothing.
    pub(crate) fn showed_chat_draft(&mut self, which: impl Which, agent: &str) -> bool {
        let Some(shared) = ShownBy::peek(&self.chat_composers).get(agent) else {
            return false;
        };
        let showed = self
            .chat_editor(which, agent)
            .is_some_and(|own| own.editor.showed(&shared.draft));
        if !showed && let Some(window) = self.windows.live_mut(which) {
            let model = ShownBy::peek(&self.model);
            window.boxes.chat_mut(agent, &shared.draft, model);
            window.boxes.redraw_chat(agent);
        }
        showed
    }

    /// Empties `agent`'s message after a send took it at revision `sent`,
    /// unless it changed since, and brings every window's editors along.
    /// Returns whether it did.
    pub(crate) fn consume_chat_draft(&mut self, agent: &str, sent: u64) -> bool {
        let Some(chat) = ShownBy::quiet(&mut self.chat_composers).get_mut(agent) else {
            return false;
        };
        if !chat.draft.consume(sent) {
            return false;
        }
        ShownBy::apply_key(&mut self.chat_composers, agent, |_| true);
        self.follow_chat_draft(agent);
        true
    }

    /// The window's own editors over every shared draft, made for the
    /// drafts it has none for and caught up with the others: its poll runs
    /// this before each draw, so a window that rests while another edits
    /// draws the words as they are. Returns whether a draw shows a change.
    pub(crate) fn sync_boxes(&mut self, which: impl Which) -> bool {
        let shared = ShownBy::peek(&self.chat_composers);
        let model = ShownBy::peek(&self.model);
        let window = self.windows.get_mut(which);
        let mut chats = false;
        ShownBy::apply(&mut window.boxes.chats, |held| {
            let changed = boxes::sync(held, shared, |chat| &chat.draft, model);
            chats = !changed.is_empty();
            Change::Keys(changed)
        });
        let asks = crate::panes::ask_dialog::sync_boxes(self, which);
        let rooms = crate::panes::room_posts::sync_boxes(self, which);
        // An explanation over a model line goes once its pane shows
        // another chat.
        let help = crate::chat::fallback::settle(self, which);
        chats | asks | rooms | help
    }
}
