//! The app as one window draws it. Rune draws each window with the key it
//! opened it under (`Cx::window_key`); `crate::view` turns that key into an
//! [`InWindow`], and every draw beneath reads the window through it, so a
//! draw shows the page, dialogs and picks of the window it draws and never
//! another's.

use std::ops::Deref;

use super::App;
use super::window::{Which, WindowId, WindowState};
use crate::views::View;

/// The shared app, through `Deref`, together with the window being drawn.
/// A closure a draw hands to Rune keeps [`InWindow::id`], not this: it runs
/// later, with the app borrowed again.
#[derive(Clone, Copy)]
pub struct InWindow<'a> {
    app: &'a App,
    id: WindowId,
    window: &'a WindowState,
}

impl<'a> InWindow<'a> {
    /// The window `which` names, as its draw reads it.
    pub(crate) fn new(app: &'a App, which: impl Which) -> Self {
        let id = app.windows.id_of(which);
        Self {
            app,
            id,
            window: app.windows.get(id),
        }
    }

    /// The window being drawn, for a closure or a helper that acts in it
    /// later.
    pub fn id(&self) -> WindowId {
        self.id
    }

    /// The state of the window being drawn.
    pub fn window(&self) -> &'a WindowState {
        self.window
    }

    /// What the window shows: its page with its picks and tabs applied.
    pub fn view(&self) -> &'a View {
        &self.window.view
    }

    /// The pane or group the window zoomed to on the page it shows.
    pub(crate) fn zoom(&self) -> alfonso_core::views::Zoom {
        self.app.zoom_of(self.id)
    }

    /// The part of the page the window draws ([`App::drawn_tree`]).
    pub(crate) fn drawn_tree(&self) -> (&'a crate::views::Node, String, bool) {
        self.app.drawn_tree(self.id)
    }

    /// The Alfonsos the window's page has a group for.
    pub fn shown_agents(&self) -> Vec<&'a str> {
        self.app.shown_agents(self.id)
    }

    /// The Alfonso the rail marks most strongly in this window
    /// ([`App::current_agent`]).
    pub fn current_agent(&self) -> Option<&'a str> {
        self.app.current_agent(self.id)
    }

    /// The group that counts as focused in the window's page.
    pub fn focused_group(&self) -> Option<u64> {
        self.app.focused_group_of(self.id)
    }

    /// The window's Magic Context: the shared replies as its own view
    /// picks from them.
    pub(crate) fn magic(&self) -> super::magic_context::Seen<'a> {
        super::magic_context::Seen {
            held: &self.app.data.magic_context,
            view: &self.window.magic,
        }
    }
}

impl Deref for InWindow<'_> {
    type Target = App;

    fn deref(&self) -> &App {
        self.app
    }
}
