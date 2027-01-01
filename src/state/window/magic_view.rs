//! What one window shows of the Magic Context page and of its panes.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use alfonso_core::{
    magic_context::{
        dispatch::{ColumnChange, Dispatch, OpenItem},
        memories::{MemoryView, PageKey, PageStore, StatusFilter},
        place::{Destination, Tab},
        simulator::{Query, Section, Who},
    },
    wire::memories::{Memory, MemoryDetail, Observation},
};
use rune::TextEdit;

use crate::state::magic_context::{Draft, PaneFilter, Place, ProjectTabs, Slot};

/// One window's own part of the Simulator tab: who the list is for, the
/// limit picked, the number field's words, the sections unfolded and the
/// lines in sight.
#[derive(Default)]
pub(crate) struct SimulatorView {
    /// `None` until the person picks: the project's first Alfonso then, or
    /// no Alfonso when the project has none.
    pub who: Option<Who>,
    /// The limit typed in the field; `None` for the limit that applies to
    /// the project now.
    pub limit: Option<u32>,
    /// The number field's words while the person types in it.
    pub field: TextEdit,
    /// Whether the field holds the person's typing rather than the limit.
    pub typing: bool,
    /// Words the person left the field with that aren't a limit Magic
    /// Context takes. While the field still holds them it says so under
    /// it, and the list stays at the last limit that was one.
    pub rejected: Option<String>,
    pub unfolded: BTreeSet<Section>,
    pub sight: Range<usize>,
    /// The ranking this window last showed. It stays on screen while the
    /// newest one is read, so typing a new limit doesn't empty the list at
    /// every digit.
    pub landed: Option<Query>,
    pub(crate) rank_wait: Option<RankingWait>,
    /// The list row that last held the keyboard, which Tab comes back to.
    pub row: Option<String>,
}

/// A pending limit for the same project and Fonso has a ranking to keep in view.
pub(crate) struct RankingWait {
    pub(crate) query: Query,
    pub(crate) since: f64,
    pub(crate) faded: bool,
    pub(crate) named: bool,
}

impl SimulatorView {
    /// Picks who the list is for. A new pick starts with its sections
    /// folded.
    pub fn pick(&mut self, who: Who) {
        if self.who.as_ref() != Some(&who) {
            self.who = Some(who);
            self.unfolded.clear();
            self.sight = 0..0;
            self.rank_wait = None;
        }
    }

    /// Moves the limit; `None` goes back to the one that applies now.
    pub fn set_limit(&mut self, limit: Option<u32>) {
        if self.limit != limit {
            self.limit = limit;
        }
    }
}

/// One window's own part of a removed project's Notes tab.
#[derive(Default)]
pub(crate) struct NotesView {
    /// The note open beside the list.
    pub open: Option<u64>,
    /// The row the keyboard has reached.
    pub reached: Option<u64>,
    /// The rows in sight, which decide when the list reads on.
    pub sight: Range<usize>,
}

/// One window's own view of Magic Context: the project, the workspace
/// or You it shows, the tab, the search and filters, what it picked and opened, and which rows
/// are in its sight. Two windows on the page each show their own; Magic
/// Context's replies are kept once for both in the shared [`Place`]. It is made
/// with the window and goes with it.
pub(crate) struct MagicView {
    pub destination: Destination,
    pub tab: Tab,
    pub memories: MemoryView,
    /// A filter has been chosen but the list still shows the previous one.
    pub(crate) memory_filter: Option<MemoryFilter>,
    /// Counts for categories outside the first view when the list changed.
    /// Their row space stays put as those categories are read on scroll.
    pub(crate) memory_rooms: BTreeMap<String, u64>,
    pub search: TextEdit,
    pub project_search: TextEdit,
    /// The highlighted option's key, not its position: reading the counts
    /// can move a project into the empty group. None closes the menu.
    pub project_cursor: Option<String>,
    pub show_empty_projects: bool,
    /// Whether the person unfolded the removed projects.
    pub show_removed: bool,
    /// Whether they folded what the search now typed found among those. A
    /// search shows its finds unfolded, whatever the list was before.
    pub folded_in_search: bool,
    pub notes: NotesView,
    pub tabs: ProjectTabs,
    pub simulator: SimulatorView,
    /// Each Memories pane's filter, by the page it is on and its id there.
    pub pane_filters: BTreeMap<(String, u64), PaneFilter>,
    /// The category the person chose to keep each noticed memory in.
    pub keep_in: BTreeMap<u64, String>,
    /// The opened memory's fields.
    pub draft: Option<Draft>,
    /// The fields of the memories the person changed and left without saving,
    /// by memory. They stay over another memory, project or page, until they
    /// are saved, taken back or the memory is gone.
    unsaved: BTreeMap<u64, Draft>,
    /// Each write control's command list, previews and pending run. A
    /// control acts in the window it was pressed in, so its previews and
    /// its run belong to that window.
    pub commands: BTreeMap<Slot, Dispatch>,
    pub closed: BTreeSet<String>,
    /// Only this window's open memory can disclose its earlier revisions.
    pub history_open: Option<u64>,
    pub history_sight: Range<usize>,
    pub observation_sight: Range<usize>,
    pub left_sight: Range<usize>,
    pub memory_sight: Range<usize>,
    /// How many half-card heights the scrolling viewport can show.
    pub memory_viewport: usize,
    pub row_focus: Option<u64>,
    pub range_from: Option<u64>,
    pub scene_focus: bool,
}

pub(crate) struct MemoryFilter {
    pub key: PageKey,
    pub since: Option<f64>,
    pub faded: bool,
}

impl Default for MagicView {
    fn default() -> Self {
        Self {
            destination: Destination::You,
            tab: Tab::Memories,
            memories: MemoryView::new(PageKey::new(Destination::You.owner())),
            memory_filter: None,
            memory_rooms: BTreeMap::new(),
            search: Default::default(),
            project_search: Default::default(),
            project_cursor: None,
            show_empty_projects: false,
            show_removed: false,
            folded_in_search: false,
            notes: Default::default(),
            tabs: Default::default(),
            simulator: Default::default(),
            pane_filters: Default::default(),
            keep_in: Default::default(),
            draft: None,
            unsaved: Default::default(),
            commands: Default::default(),
            closed: Default::default(),
            history_open: None,
            history_sight: 0..0,
            observation_sight: 0..3,
            left_sight: 0..0,
            memory_sight: 0..12,
            memory_viewport: 24,
            row_focus: None,
            range_from: None,
            scene_focus: false,
        }
    }
}

impl MagicView {
    pub fn project(&self) -> Option<&str> {
        match &self.destination {
            Destination::You | Destination::Workspace(_) => None,
            Destination::Project(id) => Some(id),
        }
    }

    pub fn workspace(&self) -> Option<&str> {
        match &self.destination {
            Destination::Workspace(id) => Some(id),
            Destination::You | Destination::Project(_) => None,
        }
    }

    pub fn select(&mut self, destination: Destination, pages: &mut PageStore) {
        if self.destination == destination {
            return;
        }
        self.memories.show(PageKey::new(destination.owner()), pages);
        self.memory_filter = None;
        self.memory_rooms.clear();
        self.destination = destination;
        self.tab = Tab::Memories;
        self.tabs = ProjectTabs::default();
        self.notes = NotesView::default();
        self.simulator = SimulatorView::default();
        self.search = TextEdit::default();
        self.closed.clear();
        self.close();
        self.reset_list();
    }

    pub fn select_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.tabs = ProjectTabs::default();
        }
    }

    fn searches_projects(&self) -> bool {
        !self.project_search.text.trim().is_empty()
    }

    /// Whether the menu shows the removed projects under their line.
    pub fn shows_removed(&self) -> bool {
        if self.searches_projects() {
            !self.folded_in_search
        } else {
            self.show_removed
        }
    }

    pub fn toggle_removed(&mut self) {
        if self.searches_projects() {
            self.folded_in_search = !self.folded_in_search;
        } else {
            self.show_removed = !self.show_removed;
        }
    }

    pub fn toggle_run(&mut self, id: u64) {
        self.tabs.run = (self.tabs.run != Some(id)).then_some(id);
        self.tabs.run_reasons.clear();
        self.tabs.run_in_view = None;
    }

    /// Whether the window shows `project`'s Dreamer tab.
    pub fn shows_runs(&self, project: &str) -> bool {
        self.tab == Tab::Dreamer && self.project() == Some(project)
    }

    pub fn filter(
        &mut self,
        status: StatusFilter,
        category: Option<String>,
        pages: &mut PageStore,
    ) {
        let key = PageKey {
            owner: self.destination.owner(),
            status,
            category,
            text: self.search.text.clone(),
        };
        if self.chosen_memories() == &key {
            return;
        }
        if self.memories.key() == &key {
            self.memory_filter = None;
        } else if self.memories.has_memories(pages) {
            self.memory_filter = Some(MemoryFilter {
                key,
                since: None,
                faded: self.memory_faded(),
            });
        } else {
            self.memory_rooms.clear();
            self.publish_memories(key, pages);
        }
    }

    pub fn chosen_memories(&self) -> &PageKey {
        self.memory_filter
            .as_ref()
            .map_or_else(|| self.memories.key(), |filter| &filter.key)
    }

    pub fn memory_faded(&self) -> bool {
        self.memory_filter
            .as_ref()
            .is_some_and(|filter| filter.faded)
    }

    pub fn publish_memories(&mut self, key: PageKey, pages: &mut PageStore) {
        self.memory_filter = None;
        self.memories.show(key, pages);
        self.reset_list();
    }

    fn reset_list(&mut self) {
        self.row_focus = None;
        self.range_from = None;
        self.memory_sight = 0..12;
    }

    /// Opens a memory in the detail column, with the changes left there
    /// before. Its detail may be read already for another window, and then
    /// its edits start from it at once.
    pub fn open(&mut self, id: u64, held: &Place) {
        if self.open_id() != Some(id) && self.memories.open(id) {
            self.set_aside();
            let read = held.details.get(&id).map(|detail| &detail.memory);
            self.draft = match self.unsaved.remove(&id) {
                Some(mut draft) => {
                    if let Some(read) = read {
                        draft.follow(read);
                    }
                    Some(draft)
                }
                None => read.map(Draft::new),
            };
            self.history_open = None;
            self.history_sight = 0..0;
        }
    }

    pub fn open_id(&self) -> Option<u64> {
        match self.memories.detail_read()?.0 {
            OpenItem::Memory { id, .. } => Some(*id),
            _ => None,
        }
    }

    pub fn close(&mut self) {
        self.memories.close();
        self.history_open = None;
        self.history_sight = 0..0;
        self.set_aside();
    }

    /// Takes the fields off the detail column, and keeps them when they hold
    /// a change.
    fn set_aside(&mut self) {
        if let Some(draft) = self.draft.take().filter(Draft::unsaved) {
            self.unsaved.insert(draft.id, draft);
        }
    }

    /// A save of memory `id` was applied, with the importance it sent, if
    /// it did: the memory can have been closed since.
    pub fn saved(&mut self, id: u64, importance: Option<u64>) {
        let open = self.draft.as_mut().filter(|draft| draft.id == id);
        if let Some(draft) = open.or_else(|| self.unsaved.get_mut(&id)) {
            draft.saved(importance);
        }
    }

    /// A save of memory `id` sent `text` on its way.
    pub fn sent(&mut self, id: u64, text: &str) {
        let open = self.draft.as_mut().filter(|draft| draft.id == id);
        if let Some(draft) = open.or_else(|| self.unsaved.get_mut(&id)) {
            draft.sent(text);
        }
    }

    /// Whether the opened memory's fields wait for the next reading of it,
    /// even one that says what the last one did.
    pub fn awaits_reading(&self) -> bool {
        self.draft.as_ref().is_some_and(Draft::awaits_reading)
    }

    /// Whether memory `id` holds changes that aren't saved.
    pub fn holds_unsaved(&self, id: u64) -> bool {
        let open = self.draft.as_ref();
        self.unsaved.contains_key(&id)
            || open.is_some_and(|draft| draft.id == id && draft.unsaved())
    }

    /// Whether any memory of this window holds changes that aren't saved.
    pub fn any_unsaved(&self) -> bool {
        !self.unsaved.is_empty() || self.draft.as_ref().is_some_and(Draft::unsaved)
    }

    /// Takes what a list just read of `memories` into the changes left on
    /// them, so one that was saved after its memory closed is no longer one.
    /// Returns whether any went.
    pub fn follow_list(&mut self, memories: &[Memory]) -> bool {
        let before = self.unsaved.len();
        for memory in memories {
            if let Some(draft) = self.unsaved.get_mut(&memory.id) {
                draft.follow(memory);
            }
        }
        self.unsaved.retain(|_, draft| draft.unsaved());
        self.unsaved.len() < before
    }

    /// Whether [`Self::follow_list`] has anything to look at.
    pub fn follows_lists(&self) -> bool {
        !self.unsaved.is_empty()
    }

    /// The memories `change` names are gone, and with them what was changed
    /// in them, and every change to them that was sent and got no answer.
    pub fn forget_gone(&mut self, change: &ColumnChange) -> bool {
        for dispatch in self.commands.values_mut() {
            dispatch.forget_gone(change);
        }
        let gone: &[u64] = match change {
            ColumnChange::DeletedMemories { ids, .. } => ids,
            ColumnChange::Missing(OpenItem::Memory { id, .. }) => std::slice::from_ref(id),
            ColumnChange::Missing(_) => &[],
        };
        let before = self.unsaved.len();
        self.unsaved.retain(|id, _| !gone.contains(id));
        self.draft = self.draft.take().filter(|draft| !gone.contains(&draft.id));
        self.unsaved.len() < before
    }

    /// Takes a new reading of the opened memory. An edit the person has made
    /// stays; a field they left alone follows the new reading.
    pub fn accept_detail(&mut self, detail: &MemoryDetail) {
        match &mut self.draft {
            Some(draft) => draft.follow(&detail.memory),
            None => self.draft = Some(Draft::new(&detail.memory)),
        }
    }

    pub fn keep_category<'a>(&'a self, observation: &'a Observation) -> Option<&'a str> {
        self.keep_in
            .get(&observation.id)
            .or(observation.proposed_category.as_ref())
            .map(String::as_str)
    }
}
