//! The page each window shows, as that window shows it. The pages and their
//! trees are shared by every window; a window adds its own picks of an
//! Alfonso for a group and of a tab for a pane. Each window keeps a copy of
//! its page with those choices applied ([`WindowState::view`]), so everything
//! that reads a group's Alfonso or a pane's tab reads what that window
//! shows. The copy is made again after every change to the shared page or to
//! the window's choices, and written only when it differs, so a pick in one
//! window rebuilds nothing in another.
//!
//! [`WindowState::view`]: super::window::WindowState::view

use alfonso_core::model::Model;
use alfonso_core::views::{
    LayoutSnapshot, Page, Pages, PickHome, every_page_locked_notice, locked_notice,
    reconcile_page_edit,
};
use rune::Tx;

use super::App;
use super::window::{ShownPages, Which, WindowId};
use crate::shown::{Shown, ShownBy};
use crate::views::{self, NodeView as _, Reach, View};

/// Whether a window's pick of `agent` shows yet. A pick kept from before
/// the fleet listed its Alfonso waits, with the group showing the page's own
/// Alfonso, until the fleet lists it again.
pub(crate) fn pick_shows(model: &Model, agent: &str) -> bool {
    model.agent(agent).is_some()
}

/// The page or place a window shows, with its picks and tabs applied.
pub(super) fn shown_as(pages: &Pages, window: &ShownPages, model: &Model) -> View {
    let page = pages
        .get(&window.shown)
        .unwrap_or_else(|| &pages.views()[0]);
    let mut view = View::clone(page);
    if let Some(choices) = window.choices.get(&page.id) {
        for (group, _) in page.root.groups() {
            if let Some(agent) =
                choices.shown_agent(&page.root, group, |agent| pick_shows(model, agent))
            {
                view.root.set_agent(group, agent);
            }
        }
        for (pane, _) in page.root.panes() {
            if let Some(tab) = choices.shown_tab(&page.root, pane) {
                view.root.show_tab(pane, tab);
            }
        }
    }
    view
}

#[cfg(test)]
impl App {
    /// What the first window shows, for a test that opens one window.
    pub(crate) fn view(&self) -> &View {
        self.view_of(super::window::FIRST)
    }

    /// The first window's zoom, for a test that opens one window.
    pub(crate) fn zoom(&self) -> alfonso_core::views::Zoom {
        self.zoom_of(super::window::FIRST)
    }
}

impl App {
    /// What the window `which` shows: its page with its picks and tabs
    /// applied.
    pub(crate) fn view_of(&self, which: impl Which) -> &View {
        &self.windows.get(which).view
    }

    /// The shared pages, then the places, in the order they are reached.
    pub fn views(&self) -> &[Page] {
        self.pages.views()
    }

    /// Where the page the window `which` shows stands among the views.
    pub(crate) fn shown_index(&self, which: impl Which) -> usize {
        let shown = &self.windows.get(which).pages.shown;
        self.views()
            .iter()
            .position(|view| view.id == *shown)
            .unwrap_or(0)
    }

    /// The shared page or place a window shows, which a layout edit changes.
    pub(crate) fn page_of(&self, which: impl Which) -> &Page {
        let shown = &self.windows.get(which).pages.shown;
        self.pages
            .get(shown)
            .unwrap_or_else(|| &self.pages.views()[0])
    }

    /// Makes each window's copy of its page again, after a change to the
    /// shared pages, to a window's choices or page, or to the fleet. A copy
    /// that came out the same is left alone, so nothing that draws it is
    /// built again.
    pub(crate) fn refresh_views(&mut self) {
        let pages = Shown::peek(&self.pages);
        let model = ShownBy::peek(&self.model);
        for window in self.windows.iter_mut() {
            let view = shown_as(pages, Shown::peek(&window.pages), model);
            if *Shown::peek(&window.view) != view {
                *window.view = view;
            }
            // Nothing draws the order the window used its pages in, so
            // noting the page it shows now rebuilds nothing.
            Shown::quiet(&mut window.pages).note_shown();
        }
        // A quick session is drawn in panes taken from the page under it.
        crate::source::quick_sessions::area::follow_pages(self);
    }

    /// Changes the shared page `id` from the window `key` runs in. Before
    /// any window draws again, each window's own data for the page is made
    /// right: its zooms, group cursor, picks and tabs keep only what the
    /// page still has, and when the page's shape changed every other
    /// window's undo and drags on it end, since its undo would put back a
    /// whole layout over this edit. The acting window gets an undo step
    /// when `undo` is on and the shape changed. An edit that changed nothing
    /// writes nothing.
    pub(crate) fn edit_page<T>(
        &mut self,
        key: impl Which,
        id: &str,
        undo: bool,
        edit: impl FnOnce(&mut Page) -> Option<T>,
    ) -> Option<T> {
        let page = Shown::quiet(&mut self.pages).get_mut(id)?;
        let before = LayoutSnapshot::new(page);
        let was = (page.title.clone(), page.customized, page.locked);
        let result = edit(page);
        if page.root == before.root && (page.title.clone(), page.customized, page.locked) == was {
            return result;
        }
        let acting = self.windows.number(key);
        let page = self.pages.get_mut(id).expect("the page was just edited");
        reconcile_page_edit(page, &before.root, acting, self.windows.pages_mut());
        if undo {
            self.windows
                .get_mut(key)
                .pages
                .layouts
                .entry(id.to_string())
                .or_default()
                .record(before, page);
        }
        self.settle_windows(key);
        result
    }

    /// Changes the page the first window shows, for a scene or a test that
    /// sets up the one window it opens before anything is pressed. It is an
    /// edit from the first window, as [`Self::edit_page`] makes one, with no
    /// undo step.
    pub(crate) fn edit_shown<T>(&mut self, edit: impl FnOnce(&mut Page) -> T) -> T {
        let first = self.windows.first_id();
        let id = self.windows.get(first).pages.shown.clone();
        let mut out = None;
        self.edit_page(first, &id, false, |page| {
            out = Some(edit(page));
            Some(())
        });
        out.expect("the first window shows a page that exists")
    }

    /// Puts `root` in place of the tree of the page the first window shows,
    /// for a scene or a test, as [`Self::edit_shown`] does.
    pub(crate) fn set_shown_root(&mut self, root: crate::views::Node) {
        self.edit_shown(|page| page.edit_root(|held| *held = root));
    }

    /// Opens `pages` in place of the ones held, as a start from a views file
    /// does. A window showing a page they lack shows the first instead.
    #[cfg(test)]
    pub(crate) fn replace_pages(&mut self, pages: Pages) {
        *self.pages = pages;
        let first = self.pages.views()[0].id.clone();
        for window in self.windows.iter_mut() {
            if self.pages.get(&window.pages.shown).is_none() {
                window.pages.shown.clone_from(&first);
            }
        }
        self.refresh_views();
    }

    /// Registers a second window for a test, keyed `key`, on the first
    /// window's page with its rail, rail list and Alfonso, and none of its
    /// picks, tabs, history or dialogs.
    #[cfg(test)]
    pub(crate) fn open_test_window(&mut self, key: &str) {
        let first = self.windows.first_window();
        let opening = super::window::Opening {
            view: View::clone(Shown::peek(&first.view)),
            rail_open: *first.rail_open,
            rail_place_rows: first.rail_split.rows,
            rail_list: first.rail_list.clone(),
            focus: first.focus.clone(),
            alone: None,
            looks_only: first.gate.looks_only(),
        };
        self.windows
            .register(key, super::window::WindowState::new(opening));
        self.refresh_views();
    }

    /// The Alfonsos the view the window `which` shows has a group for.
    pub fn shown_agents(&self, which: impl Which) -> Vec<&str> {
        self.view_of(which)
            .root
            .group_subjects()
            .into_iter()
            .map(|(_, agent)| agent)
            .filter(|agent| !agent.is_empty())
            .collect()
    }

    /// The Alfonso the rail marks most strongly: the one the focused pane's
    /// group is about, or with no pane in focus the one in focus, when the
    /// view shows it, in the window `which`.
    pub fn current_agent(&self, which: impl Which) -> Option<&str> {
        let shown = self.shown_agents(which);
        let window = self.windows.get(which);
        let of_pane = window
            .focused_pane
            .and_then(|pane| window.view.root.pane_subject(pane))
            .map(|(_, agent)| agent);
        let current = of_pane.unwrap_or(&window.focus);
        shown.contains(&current).then_some(current)
    }

    /// Shows the view `id` in the first window, for a scene or a test that
    /// sets up the one window it opens. Nothing of another view's layout
    /// carries over.
    pub fn show_view(&mut self, id: &str) {
        self.show_view_in(self.windows.first_id(), id);
    }

    /// Shows the view `id` in the window `which`.
    pub(crate) fn show_view_in(&mut self, which: impl Which, id: &str) {
        if self.pages.get(id).is_some() && self.windows.get(which).pages.shown != id {
            self.windows.get_mut(which).pages.shown = id.to_string();
            self.refresh_views();
            self.windows.get_mut(which).leave_view();
        }
    }

    /// Shows a view from a window control or key. The old pane is gone, so
    /// the keyboard goes back to the window unless the new place has its own keys.
    pub(crate) fn press_view(&mut self, id: &str, tx: &mut Tx) {
        if self.pages.get(id).is_some() && self.windows.get(tx.window_key()).pages.shown != id {
            crate::panes::sign_ins::leave(self, alfonso_core::sign_ins::state::Close::Place, tx);
        }
        self.open_view(id, tx);
    }

    /// Shows a view without using a press to cancel anything in the old view.
    pub fn open_view(&mut self, id: &str, tx: &mut Tx) {
        // Even the tab under a quick session is a destination. An obsolete
        // button for a page that no longer exists must leave the session alone.
        if self.pages.get(id).is_some() {
            crate::source::quick_sessions::area::leave(self, tx.window_key());
        }
        if self.windows.get(tx.window_key()).pages.shown == id {
            self.uncover(false, tx);
            return;
        }
        self.show_view_in(tx.window_key(), id);
        if self.windows.get(tx.window_key()).pages.shown != id {
            return;
        }
        let view = self.view_of(tx.window_key());
        if matches!(
            view.template_name(),
            views::SETTINGS_PLACE | alfonso_core::magic_context::place::TITLE
        ) && let Some((pane, _)) = view.root.panes().first()
        {
            crate::ui::focus(tx, crate::holder::pane_key(*pane));
        } else {
            tx.blur();
        }
    }

    /// Shows the view named by a window control, by its saved key.
    pub fn open_view_keyed(&mut self, key: &str, tx: &mut Tx) {
        let key = views::place_key(key);
        if self.pages.get(key).is_some() {
            self.open_view(key, tx);
        }
    }

    /// Shows the page made from the template `template` ("Fleet"), wherever
    /// the person keeps it among the tabs, in the first window, for a scene
    /// or a test that sets up the one window it opens.
    pub fn show_page(&mut self, template: &str) {
        let page = self
            .views()
            .iter()
            .find(|view| view.reach() == Some(Reach::Tab) && view.template_name() == template)
            .map(|view| view.id.clone());
        if let Some(id) = page {
            self.show_view(&id);
        }
    }

    /// Uses the navigation press before a command or history move changes views.
    pub(crate) fn press_leaving_view(&mut self, key: &str, tx: &mut Tx) {
        let key = views::place_key(key);
        if self.pages.get(key).is_some() && self.windows.get(tx.window_key()).pages.shown != key {
            crate::panes::sign_ins::leave(self, alfonso_core::sign_ins::state::Close::Place, tx);
        }
    }

    /// Shows the view whose key is `key`, if there is one, in the first
    /// window, for a scene or a test that sets up the one window it opens.
    pub fn show_view_keyed(&mut self, key: &str) {
        self.show_view(views::place_key(key));
    }

    /// The group that counts as focused in the view showing: the one the
    /// focused pane sits in; else the one the keyboard was last in; else
    /// the one showing the Alfonso in focus, as when the window has just
    /// opened; else the view's first. This is in the page the window
    /// `which` shows.
    pub(crate) fn focused_group_of(&self, which: impl Which) -> Option<u64> {
        let window = self.windows.get(which);
        alfonso_core::views::focused_group(
            &window.view.root,
            *window.focused_pane,
            window.pages.last_group.get(&window.view.id).copied(),
            Some(&window.focus),
        )
    }

    /// Shows `agent`, as a press on it in the rail does: in the focused
    /// group of the view showing, or, when another group already shows it,
    /// by moving focus to that group. From a view without groups, such as
    /// Fleet or a place, the first page with a group that isn't locked opens
    /// first. A locked page in front keeps its Alfonsos: the press opens
    /// another page, or a new one, and the window says so
    /// ([`alfonso_core::views::pick_home`]). A quick session standing over the
    /// page is left first, as for a press on a page: under it the pick would
    /// change a page the person can't see.
    pub fn show_alfonso(&mut self, agent: &str, tx: &mut Tx) {
        let window = self.windows.id_of(tx.window_key());
        crate::source::quick_sessions::area::leave(self, window);
        crate::notices_panel::chat::cancel_for_pick(self, window, agent);
        self.windows.get_mut(window).work_search.leave();
        if let Some((page, line)) = self.pick_page(window, agent) {
            self.open_view(&page, tx);
            if let Some(line) = line {
                crate::pages::notify(self, line, tx);
            }
        }
        let typed_in = crate::chat::shortcuts::typing_in(self, tx);
        // The keyboard goes to the group's first pane; the pane says so
        // itself when it has it (`pane_focus`).
        if let Some(pane) = self.pick_in_view(window, agent) {
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        } else if let Some((pane, before)) = typed_in
            && let Some((_, now)) = self.view_of(window).root.pane_subject(pane)
            && now == agent
            && before != agent
        {
            // Each Fonso's message box is a field of its own. The one that had
            // the keyboard goes, and Rune would hand it to the button beside
            // it, which the next Return would press.
            if let Some(own) = self.chat_box_mut(window, &before) {
                own.editor.draft.let_go_of_keyboard();
            }
            crate::ui::focus_when_shown(tx, crate::chat::composer::words_key(pane, agent));
        }
        *self.windows.get_mut(window).focus = agent.to_string();
        self.uncover(false, tx);
    }

    /// A press on `agent` in the rail of the scene's window, as
    /// [`Self::show_alfonso`] makes it, for a picture that has no keyboard
    /// to move. Returns the notice the window would show.
    pub(crate) fn scene_show_alfonso(&mut self, agent: &str) -> Option<String> {
        let window = self.windows.first_id();
        let line = self.pick_page(window, agent).and_then(|(page, line)| {
            self.show_view_in(window, &page);
            line
        });
        self.pick_in_view(window, agent);
        *self.windows.get_mut(window).focus = agent.to_string();
        line
    }

    /// The page a press on `agent` in the window `which` goes to before it
    /// picks, when it isn't the page in front, with the notice that says
    /// why when a locked page turned it away. A page made for the press is
    /// made here; showing it is the caller's.
    fn pick_page(&mut self, which: WindowId, agent: &str) -> Option<(String, Option<String>)> {
        match self.pick_home(which, agent) {
            PickHome::Here => None,
            PickHome::Page { id, locked } => {
                let title = |id: &str| self.pages.get(id).map_or("", |page| page.title());
                let line = locked.map(|locked| {
                    locked_notice(title(&locked), self.agent_name(agent), title(&id))
                });
                Some((id, line))
            }
            PickHome::NewPage => {
                let id = self.make_page_for(which, agent)?;
                Some((id, Some(every_page_locked_notice(self.agent_name(agent)))))
            }
        }
    }

    /// Shows `agent` in the view the window `which` shows: a group already
    /// showing it becomes the window's group on the page, and its first
    /// pane, returned, takes the keyboard; else the focused group shows it,
    /// unless the page's Alfonsos are locked. [`Self::pick_page`] normally
    /// moves such a press to another page first; if it couldn't make one,
    /// the press lands here and a locked page's groups stay unchanged.
    fn pick_in_view(&mut self, which: WindowId, agent: &str) -> Option<u64> {
        let showing = self
            .view_of(which)
            .root
            .group_subjects()
            .into_iter()
            .find(|(_, shown)| *shown == agent)
            .map(|(group, _)| group);
        match showing {
            Some(group) => {
                let view = self.view_of(which).id.clone();
                self.windows
                    .get_mut(which)
                    .pages
                    .last_group
                    .insert(view, group);
                self.view_of(which)
                    .root
                    .group_panes(group)
                    .first()
                    .map(|(pane, _)| *pane)
            }
            None => {
                if let Some(group) = self.focused_group_of(which)
                    && !self.page_of(which).locked
                {
                    self.pick_agent(which, group, agent);
                }
                None
            }
        }
    }

    /// Where a press on `agent` in the rail of the window `which` shows it:
    /// core's rule over the shared pages, which of them are locked, the
    /// order this window used them in, and whether a group of the page in
    /// front already shows the Alfonso.
    fn pick_home(&self, which: impl Which, agent: &str) -> PickHome {
        let window = self.windows.get(which);
        let front_shows = self
            .view_of(which)
            .root
            .group_subjects()
            .iter()
            .any(|(_, shown)| *shown == agent);
        alfonso_core::views::pick_home(
            self.views(),
            &window.pages.shown,
            &window.pages.used,
            front_shows,
        )
    }

    /// What the window's notices call `agent`: its name, or its id while the
    /// fleet doesn't list it.
    fn agent_name<'a>(&'a self, agent: &'a str) -> &'a str {
        self.agent(agent).map_or(agent, |found| found.name.as_str())
    }

    /// Makes a page from core's template for a press that every locked
    /// page turned away, after the page the window `which` shows, titled
    /// after `agent`, with its group about `agent`, and returns its id. It
    /// is not locked, and it is saved like any new page.
    fn make_page_for(&mut self, which: WindowId, agent: &str) -> Option<String> {
        let shown = self.windows.get(which).pages.shown.clone();
        let title = self.agent_name(agent).to_string();
        let id =
            self.pages
                .new_page_titled(&shown, alfonso_core::views::NEW_PAGE_TEMPLATE, &title)?;
        // The new page's group is about the Alfonso picked; any other group
        // a template has takes the rail's next Alfonsos, as a new page's do.
        let candidates: Vec<String> = std::iter::once(agent.to_string())
            .chain(self.group_candidates())
            .collect();
        self.edit_page(which, &id, false, |page| {
            page.edit_root(|root| root.fill_agents(&candidates))
                .then_some(())
        });
        crate::pages::save(self);
        Some(id)
    }

    /// Before a press on `agent` changes the view: leaving the view showing
    /// ends what the sign-ins place had open.
    pub(crate) fn press_leaving_for_alfonso(&mut self, agent: &str, tx: &mut Tx) {
        if self.pick_home(tx.window_key(), agent) != PickHome::Here {
            crate::panes::sign_ins::leave(self, alfonso_core::sign_ins::state::Close::Place, tx);
        }
    }

    pub(crate) fn press_alfonso(&mut self, agent: &str, tx: &mut Tx) {
        self.press_leaving_for_alfonso(agent, tx);
        self.show_alfonso(agent, tx);
    }

    /// Shows the next of this pane's tabs in the window `key`, if its header
    /// has tabs to show.
    pub(crate) fn next_pane_tab(&mut self, key: impl Which, pane: u64) -> bool {
        let Some((shown, tabs)) = self.view_of(key).root.pane_tabs(pane) else {
            return false;
        };
        let Some(at) = tabs.iter().position(|tab| *tab == shown) else {
            return false;
        };
        let Some(next) = alfonso_core::window_keys::step(tabs.len(), Some(at), 1) else {
            return false;
        };
        let tab = tabs[next];
        self.show_tab(key, pane, tab)
    }

    /// Shows `tab` in pane `pane` of the page the window `key` shows, in that
    /// window only: the tab the page holds stays the one every other window
    /// shows. A tab the pane doesn't hold, or the one already shown, changes
    /// nothing.
    pub(crate) fn show_tab(&mut self, key: impl Which, pane: u64, tab: views::Component) -> bool {
        let id = self.windows.get(key).pages.shown.clone();
        let Some(views::Node::Pane {
            component, tabs, ..
        }) = self.pages.get(&id).and_then(|page| page.root.find(pane))
        else {
            return false;
        };
        let shown = self
            .view_of(key)
            .root
            .pane_tabs(pane)
            .map(|(shown, _)| shown);
        if !tabs.contains(&tab) || shown == Some(tab) {
            return false;
        }
        let differs = *component != tab;
        let choices = self.windows.get_mut(key).pages.choices.for_page(&id);
        if differs {
            choices.tabs.insert(pane, tab);
        } else {
            choices.tabs.remove(&pane);
        }
        self.refresh_views();
        true
    }

    /// Shows `agent` in group `group` of the page the window `key` shows, in
    /// that window only: the Alfonso the page holds for the group stays the
    /// one every other window shows, and the one this window shows again
    /// once its pick is let go.
    pub(crate) fn pick_agent(&mut self, key: impl Which, group: u64, agent: &str) -> bool {
        let id = self.windows.get(key).pages.shown.clone();
        let Some(views::Node::Group { agent: held, .. }) =
            self.pages.get(&id).and_then(|page| page.root.find(group))
        else {
            return false;
        };
        let wanted = (held != agent).then(|| agent.to_string());
        let picked = self.windows.get(key).pages.choices.get(&id);
        if picked.and_then(|choices| choices.picks.get(&group)) == wanted.as_ref() {
            return false;
        }
        let choices = self.windows.get_mut(key).pages.choices.for_page(&id);
        match wanted {
            Some(agent) => choices.picks.insert(group, agent),
            None => choices.picks.remove(&group),
        };
        self.refresh_views();
        true
    }

    /// The Alfonso each group of `page` shows in the window `which`.
    pub(crate) fn groups_shown(&self, which: impl Which, page: &Page) -> Vec<(u64, String)> {
        let choices = self.windows.get(which).pages.choices.get(&page.id);
        page.root
            .groups()
            .into_iter()
            .map(|(group, held)| {
                let shown = choices
                    .and_then(|choices| {
                        choices
                            .shown_agent(&page.root, group, |agent| pick_shows(&self.model, agent))
                    })
                    .map_or(held, str::to_string);
                (group, shown)
            })
            .collect()
    }

    /// Makes every other window right after the shared pages changed from
    /// the window `acting`, before any of them draws or is saved again; the
    /// acting window's handler moves its own keyboard. A window whose page
    /// went away (another window closed it) leaves it as a window leaving its
    /// own page does, and its menu and any command it held for that page
    /// close; a window whose focused pane left its page gives the pane up; a
    /// Rename open on a page that is gone closes without writing; a menu
    /// bound to a page or pane that is gone closes. Only what needs the
    /// window's own `Tx`, the keyboard, waits for that window's next poll.
    pub(crate) fn settle_windows(&mut self, acting: impl Which) {
        let acting = self.windows.number(acting);
        let pages = Shown::peek(&self.pages);
        for (number, window) in self.windows.numbered_mut() {
            if number == acting {
                continue;
            }
            let shown = pages.get(&window.pages.shown);
            let moved = Shown::peek(&window.view).id != window.pages.shown;
            let gone_pane = window
                .focused_pane
                .is_some_and(|pane| shown.is_none_or(|page| page.root.find(pane).is_none()));
            if moved {
                window.leave_view();
                if window.menu.is_some() {
                    *window.menu = None;
                }
                if window
                    .pending_command
                    .as_ref()
                    .is_some_and(|(pending, _)| pending.binds_page())
                {
                    *window.pending_command = None;
                }
            } else if gone_pane {
                *window.focused_pane = None;
            }
            if moved || gone_pane {
                window.blur_due = true;
            }
            if window
                .menu
                .as_ref()
                .and_then(|menu| menu.bound.as_ref())
                .is_some_and(|(page, node)| {
                    pages
                        .get(page)
                        .is_none_or(|page| node.is_some_and(|node| page.root.find(node).is_none()))
                })
            {
                *window.menu = None;
            }
            let renaming_gone = matches!(
                &*window.dialog,
                Some(crate::dialog::Dialog::RenamePage(opened)) if pages.get(opened.page()).is_none()
            );
            if renaming_gone {
                *window.dialog = window.covered_dialogs.pop().map(|(dialog, _)| dialog);
            }
        }
        self.refresh_views();
    }

    /// After the fleet's identity list changed. Once a complete list has
    /// come, a pick of an Alfonso it lacks is dropped from every window, from
    /// closed pages and from Reset's undo steps, so neither Reopen nor undo
    /// brings it back; a failed or unchanged read removes nothing. Then each
    /// window shows a pick only while the fleet lists its Alfonso.
    pub(crate) fn follow_fleet(&mut self) {
        let listed = Shown::version(&self.data.fleet);
        if self.fleet_seen != listed {
            self.fleet_seen = listed;
            let fleet = Shown::peek(&self.data.fleet);
            if fleet.read {
                let holds = |agent: &str| fleet.agents.contains_key(agent);
                // Closed pages are drawn nowhere, so their picks change quietly;
                // a window's pages are written only when a pick it held went.
                Shown::quiet(&mut self.pages).retain_closed_picks(holds);
                for window in self.windows.iter_mut() {
                    Shown::apply(&mut window.pages, |pages| {
                        let before = pages.choices.clone();
                        pages.retain_picks(holds);
                        pages.choices != before
                    });
                }
            }
        }
        self.refresh_views();
    }
}
