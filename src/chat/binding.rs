//! What a Chat pane is bound to: where the level and width it draws at are
//! read and kept, and what the pane's owner adds to its header.
//!
//! The Chat pane, its header and the detail control at the header's end
//! draw the same way whoever owns the chat. The binding decides where a
//! choice of level or width goes, and what, if anything, stands in the
//! header beside the pane's own title and controls. An Alfonso's Chat pane
//! on a page keeps its level and width on the page, as that pane's own
//! setting shared by every window showing the page, and adds nothing to the
//! header.

use std::ops::Deref;
use std::rc::Rc;

use rune::El;

use super::levels::{Detail, Level, ResolvedDetail};
use crate::state::{App, InWindow, WindowId};
use crate::views::{Component, NodeView as _};

/// Where a Chat pane's level and width are read and kept, and what the
/// pane's owner adds to its header.
pub(crate) trait Owner {
    /// The level and width the chat draws at in the window `window`.
    fn drawn(&self, s: &App, window: WindowId) -> ResolvedDetail;

    /// The level and width as the person chose them. A level of none
    /// follows the person's default.
    fn chosen(&self, s: &App, window: WindowId) -> Detail;

    /// Keeps the person's new choice of level and width.
    fn choose(&self, s: &mut App, window: WindowId, detail: Detail);

    /// Picks the level, keeping the width chosen; none follows the
    /// person's default.
    fn set_level(&self, s: &mut App, window: WindowId, level: Option<Level>) {
        let chosen = self.chosen(s, window);
        self.choose(s, window, Detail { level, ..chosen });
    }

    /// Whose work the detail panel says the chat shows, and the level the
    /// chat draws at, read as the panel draws. None once there is no chat
    /// to describe.
    fn described(&self, s: &App, window: WindowId) -> Option<(String, Level)>;

    /// Whether the window `window` still shows the pane's chat, which the
    /// detail panel needs to stay open.
    fn shown(&self, s: &App, window: WindowId) -> bool;

    /// Whether the chat can follow the person's own default level, and its
    /// panel change what the levels show in every chat. A chat that keeps
    /// all it can change to itself offers the four levels and the width
    /// alone.
    fn follows_person(&self) -> bool {
        true
    }

    /// Whether the chat marks what is to be dropped from its context, which
    /// the panel's words for a level name only where it does.
    fn marks_drops(&self) -> bool {
        true
    }

    /// A label standing in the header after the pane's title or tabs and
    /// any count.
    fn label(&self, _s: &InWindow) -> Option<El> {
        None
    }

    /// Controls standing in the header after the pane's own controls.
    fn trailing(&self, _s: &InWindow) -> Option<El> {
        None
    }
}

/// A Chat pane's [`Owner`]. It is cheap to copy, so each press and key
/// handler the pane's drawing sets up keeps one, as does the detail panel
/// while it is open.
#[derive(Clone)]
pub(crate) struct ChatBinding(Rc<dyn Owner>);

impl ChatBinding {
    pub(crate) fn new(owner: impl Owner + 'static) -> Self {
        Self(Rc::new(owner))
    }
}

impl Deref for ChatBinding {
    type Target = dyn Owner;

    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}

/// The binding of Chat pane `pane`, showing the Alfonso `agent` on the page
/// of the window `window`. The pane's drawing and its keys both take it
/// from here, so a level picked by a key goes where one picked by the
/// pointer does.
pub(crate) fn of(window: WindowId, pane: u64, agent: &str) -> ChatBinding {
    #[cfg(test)]
    if let Some(supplied) = tests::supplied(window, pane) {
        return supplied;
    }
    // A page's pane keeps its choice on the page, whichever window shows
    // it; only a binding a test supplies is scoped to one window.
    let _ = window;
    ChatBinding(Rc::new(Page {
        pane,
        agent: agent.to_owned(),
    }))
}

/// An Alfonso's Chat pane on the page a window shows.
struct Page {
    pane: u64,
    /// The Alfonso the pane showed when it was drawn. The header's control
    /// reads the level and width this window's copy of that Alfonso's chat
    /// is drawn at.
    agent: String,
}

impl Owner for Page {
    fn drawn(&self, s: &App, window: WindowId) -> ResolvedDetail {
        s.detail_of(window, self.pane, &self.agent)
    }

    fn chosen(&self, s: &App, window: WindowId) -> Detail {
        s.saved_chat_detail(window, self.pane)
    }

    fn choose(&self, s: &mut App, window: WindowId, detail: Detail) {
        s.set_chat_detail(window, self.pane, detail);
    }

    fn set_level(&self, s: &mut App, window: WindowId, level: Option<Level>) {
        s.set_chat_level(window, self.pane, level);
    }

    fn described(&self, s: &App, window: WindowId) -> Option<(String, Level)> {
        // The Alfonso the pane's group shows as the panel draws, not the one
        // it showed when the panel opened: a switch of Alfonso while the
        // panel stays open names the new one.
        let (_, agent) = s.view_of(window).root.pane_subject(self.pane)?;
        if s.data.archived_place(agent).is_some() {
            return None;
        }
        let name = s.agent(agent)?.name.clone();
        Some((name, s.detail_of(window, self.pane, agent).level))
    }

    fn shown(&self, s: &App, window: WindowId) -> bool {
        s.shown_panes(window)
            .contains(&(self.pane, Component::Chat))
    }
}

#[cfg(test)]
mod tests;
