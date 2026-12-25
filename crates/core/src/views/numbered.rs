use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Deref;

use serde::{Deserialize, Serialize};

use crate::panes::rail::RailList;

use super::interaction::{add_group_with_id, drop_pane_with_id};
use super::pages::{CLOSED_KEPT, make_page, page_number};
use super::{
    Axis, ClosePage, Component, Dragged, Landing, Node, PageChoices, PageInfo, SavedView,
    WindowPages, close_page, insert_page, move_page_to, unique_title,
};

/// A saved view and the next id reserved for a pane or group added to it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Page {
    #[serde(flatten)]
    view: SavedView,
    /// A legacy file lacks this; restore starts above the ids in its root.
    #[serde(default)]
    next_node_id: u64,
}

impl Page {
    /// Starts numbering a view above the ids already in its tree.
    pub fn from_view(view: SavedView) -> Self {
        Self {
            next_node_id: view.root.max_id().saturating_add(1),
            view,
        }
    }

    /// The next id for a pane or group, even after the highest node was removed.
    pub fn next_node_id(&self) -> u64 {
        self.next_node_id.max(self.root.max_id().saturating_add(1))
    }

    fn seed_node_id(&mut self) {
        self.next_node_id = self.next_node_id();
    }

    /// Installs a root from an edit, template or layout history, without renumbering it.
    pub fn install_root(&mut self, root: Node, customized: bool) {
        self.edit_root(|current| *current = root);
        self.view.customized = customized;
    }

    /// Changes a root in place, keeping the counter above both the old and new trees.
    /// Edits that add nodes should use the page's split, tab, group and drop methods.
    pub fn edit_root<T>(&mut self, edit: impl FnOnce(&mut Node) -> T) -> T {
        self.seed_node_id();
        let result = edit(&mut self.view.root);
        self.seed_node_id();
        result
    }

    /// Keeps the title typed for this page.
    pub fn set_title(&mut self, title: String) {
        self.view.title = Some(title);
    }

    /// Locks or unlocks the page's Alfonsos ([`SavedView::locked`]).
    pub fn set_locked(&mut self, locked: bool) {
        self.view.locked = locked;
    }

    /// Splits a pane, giving the new empty pane a fresh id.
    pub fn split_pane(&mut self, pane: u64, axis: Axis) -> Option<u64> {
        let id = self.next_node_id();
        id.checked_add(1)?;
        self.edit_root(|root| root.split(pane, axis, id))
            .then_some(())?;
        self.view.customized = true;
        Some(id)
    }

    /// Gives a tab a pane of its own to the right, with a fresh id.
    pub fn take_out_tab(&mut self, pane: u64, tab: Component) -> Option<u64> {
        let id = self.next_node_id();
        id.checked_add(1)?;
        self.edit_root(|root| root.take_out(pane, tab, Axis::Row, id))
            .then_some(())?;
        self.view.customized = true;
        Some(id)
    }

    /// Adds a group with fresh ids for the group and its copied panes.
    pub fn add_group(&mut self, from: u64, agent: &str, axis: Axis) -> Option<u64> {
        let id = self.next_node_id();
        let group = self.edit_root(|root| add_group_with_id(root, from, agent, axis, id))?;
        self.view.customized = true;
        Some(group)
    }

    /// Finishes a drop against the current tree. A tab taken out into a pane
    /// or an empty pane left behind a moved pane gets a fresh id.
    pub fn drop_pane(&mut self, dragged: Dragged, target: u64, landing: Landing) -> Option<u64> {
        let id = self.next_node_id();
        id.checked_add(1)?;
        let mut root = self.root.clone();
        let pane = drop_pane_with_id(&mut root, dragged, target, landing, id)?;
        self.install_root(root.showing_as(&self.root), true);
        Some(pane)
    }
}

impl Deref for Page {
    type Target = SavedView;

    fn deref(&self) -> &SavedView {
        &self.view
    }
}

impl PageInfo for Page {
    fn id(&self) -> &str {
        self.view.id()
    }

    fn title(&self) -> &str {
        self.view.title()
    }

    fn is_page(&self) -> bool {
        self.view.is_page()
    }
}

#[derive(Debug, Deserialize, PartialEq)]
struct ClosedPage {
    page: Page,
    at: usize,
    #[serde(skip)]
    choices: HashMap<u64, PageChoices>,
}

/// The shared pages, places and id counters kept in `views.json`.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
pub struct Pages {
    views: Vec<Page>,
    /// A legacy file lacks this; restore starts above all its live and closed page ids.
    #[serde(default)]
    next_page_id: u64,
    /// Old files can name closed pages that must count as already issued.
    /// Reopen is session-only, so new files save the counter but not this list.
    #[serde(default, skip_serializing)]
    closed_pages: Vec<ClosedPage>,
    /// A file predating page commands gets the first pages that it did not save.
    #[serde(default)]
    pages: bool,
    /// The first window's focus, used by records that did not save their own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focus: Option<String>,
    /// The first window's rail state; older files open with a narrow rail.
    #[serde(default)]
    pub rail_open: bool,
    /// The workspace an earlier build's first window showed; read only in a
    /// file without [`Self::rail_list`], and never written.
    #[serde(default, skip_serializing)]
    scope: Option<String>,
    /// The first window's rail list ([`super::saved_rail`]), which records
    /// that did not save their own take. Read it with [`Self::rail_list`].
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "super::saved_rail"
    )]
    rail_list: Option<RailList>,
    /// Rail height, or the default height in files that did not save it.
    /// Written by an earlier app, and kept as it was read: the line is now
    /// kept as [`Self::rail_place_rows`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_places: Option<u32>,
    /// The first window's place rows on the rail, More's row included, as
    /// the person left the line between them and the Alfonsos; none where
    /// every place fits. Records that did not save their own take it, and
    /// files written before the line could be moved lack it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rail_place_rows: Option<u32>,
    /// By page, the panes whose shown tab, as the file was read, was one of
    /// the Runs place's components and is Analytics now. Only the launch
    /// reads it, to open Analytics on its Runs tab when a window starts on
    /// such a pane ([`Self::starts_on_retired_runs`]); it is never saved.
    #[serde(skip)]
    runs_shown: BTreeMap<String, BTreeSet<u64>>,
}

impl Pages {
    /// Decodes a views file and seeds counters before any old layouts are replaced.
    pub fn from_text(text: &str) -> serde_json::Result<Self> {
        Self::read_text(text).map(|(saved, _)| saved)
    }

    /// Decodes a views file as [`Self::from_text`] does. The second value
    /// says whether the file named a component this build has retired, whose
    /// panes and tabs were left out, so the file can be written without them.
    pub fn read_text(text: &str) -> serde_json::Result<(Self, bool)> {
        let mut saved: Self = serde_json::from_str(text)?;
        // An earlier build's workspace stands for its list at once, so a file
        // written back before the app saves its windows, as one with a
        // retired pane is, keeps the choice under `rail_list`.
        if saved.scope.is_some() {
            let list = saved.rail_list();
            saved.set_rail_list(list);
        }
        // Files without counters can have their largest id on a retired pane.
        saved.seed_counters();
        saved.closed_pages.clear();
        let pruned =
            super::retired::prune(text, saved.views.iter_mut().map(|page| &mut page.view.root))?;
        for (at, pane) in pruned.runs_shown {
            if let Some(page) = saved.views.get(at) {
                let page = page.id.clone();
                saved.runs_shown.entry(page).or_default().insert(pane);
            }
        }
        Ok((saved, pruned.changed))
    }

    /// Whether a window that starts on `page` with its `choices` shows a
    /// pane or tab that was one of the Runs place's components as the views
    /// and window files were read: the window's chosen tab where the pane
    /// holds it, otherwise the tab the pane shows. A tab of Analytics the
    /// files named themselves, a hidden tab and another page's panes don't
    /// count.
    pub fn starts_on_retired_runs(&self, page: &str, choices: Option<&PageChoices>) -> bool {
        let Some(view) = self.get(page) else {
            return false;
        };
        let shown = self.runs_shown.get(page);
        view.root.panes().into_iter().any(|(pane, _)| {
            let chosen = choices.filter(|choices| {
                choices
                    .tabs
                    .get(&pane)
                    .is_some_and(|tab| holds(&view.root, pane, *tab))
            });
            match chosen {
                Some(choices) => choices.runs_chosen.contains(&pane),
                None => shown.is_some_and(|panes| panes.contains(&pane)),
            }
        })
    }

    /// The text to write to `views.json`.
    pub fn to_text(&self) -> serde_json::Result<String> {
        serde_json::to_string_pretty(self)
    }

    /// Opens the saved views against the current templates, keeping their counters.
    pub fn initial(saved: Option<Self>) -> Self {
        let mut saved = saved.unwrap_or_else(|| Self {
            views: Vec::new(),
            next_page_id: 1,
            closed_pages: Vec::new(),
            pages: false,
            focus: None,
            rail_open: false,
            scope: None,
            rail_list: None,
            rail_places: None,
            rail_place_rows: None,
            runs_shown: BTreeMap::new(),
        });
        saved.seed_counters();
        saved.closed_pages.clear();
        let mut counters = HashMap::new();
        let views = std::mem::take(&mut saved.views)
            .into_iter()
            .map(|page| {
                counters.insert(page.view.id.clone(), page.next_node_id);
                page.view
            })
            .collect::<Vec<_>>();
        saved.views = super::saved::initial_views_from(saved.pages, &views)
            .into_iter()
            .map(|view| {
                let mut page = Page::from_view(view);
                if let Some(counter) = counters.get(&page.id) {
                    page.next_node_id = page.next_node_id.max(*counter);
                }
                page
            })
            .collect();
        // Only a page keeps the person's panes; a pane that no longer holds
        // Analytics was given its template's panes again.
        let runs_shown = std::mem::take(&mut saved.runs_shown);
        saved.runs_shown = runs_shown
            .into_iter()
            .filter_map(|(id, panes)| {
                let page = saved.views.iter().find(|page| page.id == id)?;
                let panes: BTreeSet<u64> = panes
                    .into_iter()
                    .filter(|pane| page.is_page() && holds(&page.root, *pane, Component::Analytics))
                    .collect();
                (!panes.is_empty()).then_some((id, panes))
            })
            .collect();
        saved.pages = true;
        saved
    }

    fn seed_counters(&mut self) {
        for page in self
            .views
            .iter_mut()
            .chain(self.closed_pages.iter_mut().map(|closed| &mut closed.page))
        {
            page.seed_node_id();
            if let Some(id) = page_number(&page.id) {
                self.next_page_id = self.next_page_id.max(id.saturating_add(1));
            }
        }
        self.next_page_id = self.next_page_id.max(1);
    }

    /// The live views, in tab order and then the places.
    pub fn views(&self) -> &[Page] {
        &self.views
    }

    /// The first window's rail list, which a window opens with when its
    /// record saved none: the list saved under `rail_list`, or else the one
    /// an earlier build's `scope` stands for ([`super::saved_rail::legacy`]),
    /// which is every workspace in a file that saved neither.
    pub fn rail_list(&self) -> RailList {
        self.rail_list
            .clone()
            .unwrap_or_else(|| super::saved_rail::legacy(self.scope.as_deref()))
    }

    /// Keeps `list` as the first window's rail list, to be written in place
    /// of an earlier build's `scope`.
    pub fn set_rail_list(&mut self, list: RailList) {
        self.scope = None;
        self.rail_list = Some(list);
    }

    pub(super) fn live_mut(&mut self) -> &mut [Page] {
        &mut self.views
    }

    /// The number reserved for the next new page or duplicate.
    pub fn next_page_id(&self) -> u64 {
        self.next_page_id
    }

    /// Whether there is a closed page for Reopen to open again.
    pub fn can_reopen(&self) -> bool {
        !self.closed_pages.is_empty()
    }

    /// Finds a live view by id, regardless of tab order.
    pub fn get(&self, id: &str) -> Option<&Page> {
        self.views.iter().find(|view| view.id == id)
    }

    /// Finds a live view to edit by id, regardless of tab order.
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Page> {
        self.views.iter_mut().find(|view| view.id == id)
    }

    /// Creates a page after the shown page, or after the last tab from a place.
    /// Returns its id so the calling window can show it.
    pub fn new_page(&mut self, shown: &str, template: &str) -> Option<String> {
        let id = self.next_page_id;
        let next = id.checked_add(1)?;
        let page = make_page(&self.views, template, || format!("page-{id}"))?;
        self.next_page_id = next;
        Some(self.insert(Page::from_view(page), shown, None))
    }

    /// Creates a page from `template` after the shown page, as
    /// [`Self::new_page`] does, titled `title`, or `title 2` and on when a
    /// page has that title already ([`unique_title`]).
    pub fn new_page_titled(&mut self, shown: &str, template: &str, title: &str) -> Option<String> {
        let title = unique_title(&self.views, title);
        let id = self.new_page(shown, template)?;
        self.get_mut(&id)?.set_title(title);
        Some(id)
    }

    /// Copies the page's layout under a fresh id. Only the calling window gets
    /// a copy of its picks and tabs; the other windows see the tree defaults.
    pub fn duplicate<P, G, T>(
        &mut self,
        source: &str,
        window: &mut WindowPages<P, G, T>,
    ) -> Option<String> {
        let mut page = self.get(source)?.clone();
        if !page.is_page() {
            return None;
        }
        let id = self.next_page_id;
        self.next_page_id = id.checked_add(1)?;
        page.view.title = Some(unique_title(&self.views, &format!("{} copy", page.title())));
        page.view.id = format!("page-{id}");
        let id = self.insert(page, source, None);
        window.choices.copy_page(source, &id);
        window.shown.clone_from(&id);
        Some(id)
    }

    fn insert(&mut self, page: Page, shown: &str, at: Option<usize>) -> String {
        let mut active = self.views.iter().position(|v| v.id == shown).unwrap_or(0);
        let id = page.id.clone();
        insert_page(&mut self.views, &mut active, page, at);
        id
    }

    /// Closes a page and moves any window showing it to the same neighbouring
    /// tab. Keeps each window's choices with the closed entry until it falls out.
    pub fn close<'a, P: 'a, G: 'a, T: 'a>(
        &mut self,
        page: &str,
        windows: impl IntoIterator<Item = (u64, &'a mut WindowPages<P, G, T>)>,
    ) -> ClosePage<String> {
        let Some(mut active) = self.views.iter().position(|v| v.id == page) else {
            return ClosePage::NotPage;
        };
        let (page, at) = match close_page(&mut self.views, &mut active) {
            ClosePage::NotPage => return ClosePage::NotPage,
            ClosePage::Last => return ClosePage::Last,
            ClosePage::Closed(page, at) => (page, at),
        };
        let next = &self.views[active].id;
        let choices = windows
            .into_iter()
            .filter_map(|(key, window)| {
                window
                    .page_closed(&page.id, next)
                    .map(|choices| (key, choices))
            })
            .collect();
        let id = page.id.clone();
        self.closed_pages.push(ClosedPage { page, at, choices });
        self.closed_pages
            .drain(..self.closed_pages.len().saturating_sub(CLOSED_KEPT));
        ClosePage::Closed(id, at)
    }

    /// Reopens the last closed tab under its original id and gives each window
    /// its own choices back. Only the acting window switches to it.
    pub fn reopen<'a, P: 'a, G: 'a, T: 'a>(
        &mut self,
        acting: u64,
        windows: impl IntoIterator<Item = (u64, &'a mut WindowPages<P, G, T>)>,
    ) -> Option<String> {
        let mut closed = self.closed_pages.pop()?;
        let page = self.insert(closed.page, "", Some(closed.at));
        for (key, window) in windows {
            if let Some(choices) = closed.choices.remove(&key) {
                window.choices.put_page(page.clone(), choices);
            }
            if key == acting {
                window.shown.clone_from(&page);
            }
        }
        Some(page)
    }

    /// Moves a tab by id. No window's selection or history depends on tab order.
    pub fn reorder<'a, P: 'a, G: 'a, T: 'a>(
        &mut self,
        page: &str,
        to: usize,
        acting: u64,
        windows: impl IntoIterator<Item = (u64, &'a mut WindowPages<P, G, T>)>,
    ) -> bool {
        let Some(from) = self.views.iter().position(|v| v.id == page) else {
            return false;
        };
        let mut active = from;
        if !move_page_to(&mut self.views, &mut active, from, to) {
            return false;
        }
        for (key, window) in windows {
            if key != acting {
                window.title_drag = None;
            }
        }
        true
    }

    /// Resets the page and clears its picks and tabs in every window. Only the
    /// acting window can undo a shape-changing Reset; other windows' layout
    /// history and pane and gap drags on that page are invalidated immediately.
    pub fn reset<'a, P: 'a, G: 'a, T: 'a>(
        &mut self,
        id: &str,
        acting: u64,
        pick_visible: impl Fn(&str) -> bool,
        group_candidates: &[String],
        windows: impl IntoIterator<Item = (u64, &'a mut WindowPages<P, G, T>)>,
    ) -> bool {
        let Some(page) = self.get_mut(id) else {
            return false;
        };
        let windows: Vec<_> = windows.into_iter().collect();
        let Some((_, window)) = windows.iter().find(|(key, _)| *key == acting) else {
            return false;
        };
        let empty = PageChoices::default();
        let choices = window.choices.get(id).unwrap_or(&empty);
        let Some(before) = page.reset(choices, pick_visible, group_candidates) else {
            return false;
        };
        let changed = before.root.shape() != page.root.shape();
        let mut before = Some(before);
        for (key, window) in windows {
            window.choices.take_page(id);
            window.reconcile(page, key != acting && changed);
            if key == acting && changed {
                window
                    .layouts
                    .entry(id.to_string())
                    .or_default()
                    .record(before.take().expect("one acting window"), page);
            }
        }
        true
    }

    /// Drops closed-page picks for agents missing from a complete identity list.
    pub fn retain_closed_picks(&mut self, listed: impl Fn(&str) -> bool) {
        for closed in &mut self.closed_pages {
            for choices in closed.choices.values_mut() {
                choices.retain_picks(&listed);
            }
        }
    }
}

/// Whether pane `pane` of `root` shows `held` or holds it among its tabs.
/// Tabs alike that a saved file held are one tab once it is read, so a
/// tab a window chose can be the pane's only one.
fn holds(root: &Node, pane: u64, held: Component) -> bool {
    matches!(
        root.find(pane),
        Some(Node::Pane { component, tabs, .. })
            if *component == held || tabs.contains(&held)
    )
}
