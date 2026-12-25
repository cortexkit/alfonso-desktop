use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::history::History;
use crate::wire::fleet::Fleet;

use super::{Component, LayoutHistory, Node, Page, Pages, Zoom};

/// A window's preferences for the node ids on one page, never tree defaults.
/// A window file's choices are read as [`super::retired`] reads earlier names.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "super::retired::SavedChoices")]
pub struct PageChoices {
    /// Agent picks by group id, including any not shown before the identity list arrives.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub picks: BTreeMap<u64, String>,
    /// Tab overrides by pane id. A window file's choice of a tab this build
    /// has retired is read as no choice.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub tabs: BTreeMap<u64, Component>,
    /// The panes whose chosen tab, as the window file was read, was one of
    /// the Runs place's, which Analytics stands for in `tabs`. Only the
    /// launch reads it, to open Analytics on its Runs tab; it is never
    /// saved.
    #[serde(skip)]
    pub runs_chosen: BTreeSet<u64>,
}

impl PageChoices {
    /// What a group shows, using its saved default if the pick isn't visible yet.
    pub fn shown_agent<'a>(
        &'a self,
        root: &'a Node,
        group: u64,
        pick_visible: impl FnOnce(&str) -> bool,
    ) -> Option<&'a str> {
        let Node::Group { agent, .. } = root.find(group)? else {
            return None;
        };
        Some(self.effective_agent(group, agent, pick_visible))
    }

    pub(crate) fn effective_agent<'a>(
        &'a self,
        group: u64,
        default: &'a str,
        pick_visible: impl FnOnce(&str) -> bool,
    ) -> &'a str {
        self.picks
            .get(&group)
            .filter(|pick| pick_visible(pick))
            .map_or(default, String::as_str)
    }

    /// What a pane shows, using its saved default if it no longer has the override.
    pub fn shown_tab(&self, root: &Node, pane: u64) -> Option<Component> {
        let Node::Pane {
            component, tabs, ..
        } = root.find(pane)?
        else {
            return None;
        };
        Some(
            self.tabs
                .get(&pane)
                .copied()
                .filter(|tab| tabs.contains(tab))
                .unwrap_or(*component),
        )
    }

    /// Drops choices whose groups, panes or tabs no longer exist. When Runs
    /// and Analytics collapse to one pane, either choice must still override
    /// the page default at startup. `runs_chosen` distinguishes the two.
    pub fn retain_nodes(&mut self, root: &Node) {
        self.picks
            .retain(|id, _| matches!(root.find(*id), Some(Node::Group { .. })));
        self.tabs.retain(|id, tab| match root.find(*id) {
            Some(Node::Pane {
                component, tabs, ..
            }) => tabs.contains(tab) || (*tab == Component::Analytics && component == tab),
            _ => false,
        });
    }

    /// Keeps only picks in a complete identity list, regardless of workspace.
    pub fn retain_picks(&mut self, listed: impl Fn(&str) -> bool) {
        self.picks.retain(|_, agent| listed(agent));
    }

    fn is_empty(&self) -> bool {
        self.picks.is_empty() && self.tabs.is_empty()
    }
}

/// Choices keyed first by page id, then by the node's id on that page.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct WindowChoices(BTreeMap<String, PageChoices>);

impl WindowChoices {
    /// Whether there are any picks or tab overrides to save.
    pub fn is_empty(&self) -> bool {
        self.0.values().all(PageChoices::is_empty)
    }

    /// The choices for a live page, if any were made.
    pub fn get(&self, page: &str) -> Option<&PageChoices> {
        self.0.get(page)
    }

    /// Edits the choices for a live page.
    pub fn for_page(&mut self, page: &str) -> &mut PageChoices {
        self.0.entry(page.to_string()).or_default()
    }

    /// Every live page with choices to save.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &PageChoices)> {
        self.0
            .iter()
            .filter(|(_, choices)| !choices.is_empty())
            .map(|(id, choices)| (id.as_str(), choices))
    }

    /// Stores the choices kept in a window record or returned from a closed page.
    pub fn put_page(&mut self, page: String, choices: PageChoices) {
        if choices.is_empty() {
            self.0.remove(&page);
        } else {
            self.0.insert(page, choices);
        }
    }

    /// Drops choices that do not refer to a live page and a compatible node.
    pub fn retain_live_nodes(&mut self, pages: &Pages) {
        self.0.retain(|id, choices| {
            let Some(page) = pages.get(id) else {
                return false;
            };
            choices.retain_nodes(&page.root);
            !choices.is_empty()
        });
    }

    pub(super) fn retain_picks(&mut self, listed: impl Fn(&str) -> bool) {
        self.0.retain(|_, choices| {
            choices.retain_picks(&listed);
            !choices.is_empty()
        });
    }

    /// Validates saved picks only after a complete identity list has answered.
    pub fn retain_listed_picks(&mut self, fleet: &Fleet) {
        if fleet.read {
            self.retain_picks(|agent| fleet.agents.contains_key(agent));
        }
    }

    pub(super) fn take_page(&mut self, page: &str) -> Option<PageChoices> {
        self.0.remove(page).filter(|choices| !choices.is_empty())
    }

    pub(super) fn copy_page(&mut self, from: &str, to: &str) {
        if let Some(choices) = self.0.get(from).cloned() {
            self.put_page(to.to_string(), choices);
        }
    }
}

/// A pane or gap drag's target page and the window's drag state.
pub struct PageDrag<T> {
    /// The id the drag started on, even if another tab is now shown.
    pub page: String,
    /// Pointer, geometry and other details the window uses to finish the drag.
    pub drag: T,
}

/// Per-window page data. Pane, gap and title drag payloads belong to the caller.
pub struct WindowPages<P = (), G = (), T = ()> {
    /// The page or place the window shows, by id rather than tab position.
    pub shown: String,
    /// Back and Forward through page and dialog changes.
    pub history: History,
    /// Picks and tabs of live pages only.
    pub choices: WindowChoices,
    /// Layout undo and redo for each page.
    pub layouts: HashMap<String, LayoutHistory>,
    /// Pane and group zooms by page.
    pub zooms: HashMap<String, Zoom>,
    /// The last focused group on each page.
    pub last_group: HashMap<String, u64>,
    /// The pages and places this window has shown, the one shown last
    /// first, so a press on an Alfonso that a locked page turns away goes to
    /// the page the person used last ([`super::pick_home`]). Kept for this
    /// run only: a window that opens again starts from the page it shows.
    pub used: Vec<String>,
    /// A pane drag in progress.
    pub pane_drag: Option<PageDrag<P>>,
    /// A split-gap drag in progress.
    pub gap_drag: Option<PageDrag<G>>,
    /// A title-tab drag in progress.
    pub title_drag: Option<T>,
}

impl<P, G, T> WindowPages<P, G, T> {
    /// Starts a window on a page or place, without any local selections yet.
    pub fn new(shown: String) -> Self {
        Self {
            used: vec![shown.clone()],
            shown,
            history: History::default(),
            choices: WindowChoices::default(),
            layouts: HashMap::new(),
            zooms: HashMap::new(),
            last_group: HashMap::new(),
            pane_drag: None,
            gap_drag: None,
            title_drag: None,
        }
    }

    pub(super) fn page_closed(&mut self, id: &str, neighbour: &str) -> Option<PageChoices> {
        if self.shown == id {
            self.shown = neighbour.to_string();
        }
        self.history.forget_view(id);
        self.layouts.remove(id);
        self.zooms.remove(id);
        self.last_group.remove(id);
        self.used.retain(|used| used != id);
        self.cancel_drags(id);
        self.title_drag = None;
        self.choices.take_page(id)
    }

    /// Puts the page or place the window shows first in [`Self::used`],
    /// unless it is first already; true when the order changed.
    pub fn note_shown(&mut self) -> bool {
        if self.used.first() == Some(&self.shown) {
            return false;
        }
        self.used.retain(|used| *used != self.shown);
        self.used.insert(0, self.shown.clone());
        true
    }

    fn cancel_drags(&mut self, page: &str) {
        if self
            .pane_drag
            .as_ref()
            .is_some_and(|drag| drag.page == page)
        {
            self.pane_drag = None;
        }
        if self.gap_drag.as_ref().is_some_and(|drag| drag.page == page) {
            self.gap_drag = None;
        }
    }

    pub(super) fn reconcile(&mut self, page: &Page, other_shape_change: bool) {
        let id = &page.id;
        if other_shape_change {
            self.layouts.remove(id);
            self.cancel_drags(id);
        }
        if let Some(zoom) = self.zooms.get_mut(id) {
            zoom.retain(&page.root);
        }
        if self
            .last_group
            .get(id)
            .is_some_and(|group| !matches!(page.root.find(*group), Some(Node::Group { .. })))
        {
            self.last_group.remove(id);
        }
        if let Some(mut choices) = self.choices.take_page(id) {
            choices.retain_nodes(&page.root);
            self.choices.put_page(id.clone(), choices);
        }
        // A step back to a tab of a pane closed since, or one the pane no
        // longer holds, could show nothing, so history passes it.
        self.history.forget_tabs(id, |pane, shown| {
            matches!(page.root.find(pane), Some(Node::Pane { tabs, .. }) if tabs.len() > 1 && tabs.contains(&shown))
        });
    }

    /// Drops picks that a complete identity list no longer contains. Use this
    /// with the shared pages' closed picks so no later Reopen or undo revives one.
    pub fn retain_picks(&mut self, listed: impl Fn(&str) -> bool) {
        self.choices.retain_picks(&listed);
        for layout in self.layouts.values_mut() {
            layout.retain_picks(&listed);
        }
    }
}

/// Reconciles every window immediately after an edit, including undo and redo.
/// Only shape changes invalidate the other windows' layout history and drags.
pub fn reconcile_page_edit<'a, P: 'a, G: 'a, T: 'a>(
    page: &Page,
    before: &Node,
    acting: u64,
    windows: impl IntoIterator<Item = (u64, &'a mut WindowPages<P, G, T>)>,
) {
    let shape_changed = before.shape() != page.root.shape();
    for (key, window) in windows {
        window.reconcile(page, key != acting && shape_changed);
    }
}
