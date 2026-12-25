use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use alfonso_core::{
    magic_context::{
        dispatch::Target,
        dreamer,
        memories::{BulkBar, Edit, PageRows, PageStore, StatusFilter},
        place::{
            Destination, LeftList, LeftRow, Sight, WorkspaceLine, workspace_line,
            workspaces_unlisted,
        },
    },
    wire::{
        commands::AppPreviewRequest,
        memories::{
            DreamerStatus, Memory, MemoryDetail, MemoryPage, Observation, RunDetail, RunPage, Stats,
        },
        projects::Listing,
    },
};
use rune::TextEdit;

use super::{App, Which, window::MagicView};
use crate::shown::Shown;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Slot {
    Detail,
    Bulk,
    Observation(u64),
    Task(usize),
    Run(u64),
    Note(u64),
}

/// The fields of one memory as a window's person has them, and the memory as
/// it was last read, from which they differ where something isn't saved.
pub(crate) struct Draft {
    /// The memory's number.
    pub id: u64,
    pub says: TextEdit,
    pub importance: TextEdit,
    /// The category picked, while it is another than the memory's.
    pub category: Option<String>,
    read: Read,
}

/// What a memory's fields said when it was last read.
struct Read {
    says: String,
    importance: String,
    category: String,
}

impl Read {
    fn of(memory: &Memory) -> Self {
        Self {
            says: memory.content.clone(),
            importance: memory
                .importance
                .map_or_else(String::new, |n| n.to_string()),
            category: memory.category.clone(),
        }
    }
}

impl Draft {
    pub(crate) fn new(memory: &Memory) -> Self {
        let read = Read::of(memory);
        Self {
            id: memory.id,
            says: TextEdit::new(&read.says),
            importance: TextEdit::new(&read.importance),
            category: None,
            read,
        }
    }

    /// Takes a newer reading of the memory. A field the person changed stays;
    /// one they left alone follows it.
    pub(crate) fn follow(&mut self, memory: &Memory) {
        let now = Read::of(memory);
        // A field that already reads as it should keeps its caret.
        if self.says.text == self.read.says && self.says.text != now.says {
            self.says = TextEdit::new(&now.says);
        }
        if self.importance.text == self.read.importance && self.importance.text != now.importance {
            self.importance = TextEdit::new(&now.importance);
        }
        self.category = self
            .category
            .take()
            .filter(|picked| *picked != now.category);
        self.read = now;
    }

    /// Whether what it says is another than the memory's.
    fn says_anew(&self) -> bool {
        self.says.text != self.read.says
    }

    /// Whether the importance typed is another than the memory's.
    fn weighs_anew(&self) -> bool {
        self.importance.text.trim() != self.read.importance
    }

    /// Whether anything of it isn't saved.
    pub(crate) fn unsaved(&self) -> bool {
        self.says_anew() || self.weighs_anew() || self.category.is_some()
    }

    /// The edit that saves everything that differs. None while nothing does,
    /// and while something typed can't be saved: no words at all, which Magic
    /// Context would read as no change, or an importance that isn't a number
    /// up to 100.
    pub(crate) fn edit(&self) -> Option<Edit<'_>> {
        let mut edit = Edit {
            category: self.category.as_deref(),
            ..Edit::default()
        };
        if self.says_anew() {
            edit.words = Some(self.says.text.as_str()).filter(|words| !words.trim().is_empty());
            edit.words?;
        }
        if self.weighs_anew() {
            let typed = self.importance.text.trim().parse::<u8>().ok();
            edit.importance = typed.filter(|importance| *importance <= 100);
            edit.importance?;
        }
        (edit != Edit::default()).then_some(edit)
    }

    pub(crate) fn undo_says(&mut self) {
        self.says = TextEdit::new(&self.read.says);
    }

    pub(crate) fn undo_importance(&mut self) {
        self.importance = TextEdit::new(&self.read.importance);
    }

    /// Puts everything back to what is saved.
    pub(crate) fn undo(&mut self) {
        self.undo_says();
        self.undo_importance();
        self.category = None;
    }
}

/// What Magic Context last said, kept for every window under the query each
/// reply answers. What one window shows of it (its project or workspace, tab, search,
/// picks and the rows in sight) is that window's [`MagicView`].
#[derive(Default)]
pub(crate) struct Place {
    pub you: Option<Stats>,
    pub project_stats: BTreeMap<String, Stats>,
    pub workspace_stats: BTreeMap<String, Stats>,
    /// The workspaces Magic Context refused the counts of because it lists
    /// no workspace's memories. A later read of one that answers takes it
    /// out.
    pub workspaces_unlisted: BTreeSet<String>,
    pub dreamer: BTreeMap<String, DreamerStatus>,
    /// The projects whose dreamer status Magic Context answered
    /// `project_unknown` for: it has no chat in them, so it keeps no
    /// dreamer for them and there is no status to wait for. A later status
    /// read of the project that answers takes it out.
    pub dreamer_unknown: BTreeSet<String>,
    /// The runs a project's Dreamer tab lists, with the older runs it read
    /// on as the tab scrolled, by project.
    pub runs: BTreeMap<String, RunPage>,
    /// The Simulator tab's rankings, what each picked Alfonso has now, and
    /// the words of the memories its list shows.
    pub simulator: alfonso_core::magic_context::simulator::Held,
    /// An opened run's detail, by project and then run.
    pub run_details: BTreeMap<String, BTreeMap<u64, RunDetail>>,
    /// An opened memory's detail, by memory.
    pub details: BTreeMap<u64, MemoryDetail>,
    pub pane_runs: BTreeMap<String, RunPage>,
    pub pane_memories: BTreeMap<PaneQuery, BTreeMap<String, MemoryPage>>,
    pub run_memories: BTreeMap<u64, Option<Memory>>,
    pub observations: Option<Vec<Observation>>,
    pub observations_next: Option<String>,
    pub read_failed: bool,
    /// The memory list's pages, by query, and what the last bulk run did.
    pub pages: PageStore,
}

/// A project tab's own part of one window's view: the task it shows the
/// runs of, the run it opened and the reasons it unfolded there, how its
/// runs list read past the pages held, and the rows in sight of its two
/// lists.
#[derive(Default)]
pub(crate) struct ProjectTabs {
    /// The task picked, by its id. None shows the opened run's task, or the
    /// first task ([`dreamer::picked_task`]).
    pub task: Option<String>,
    pub run: Option<u64>,
    pub run_reasons: BTreeSet<usize>,
    pub older: dreamer::OlderRuns,
    /// The rows in sight of the list of runs.
    pub sight: Range<usize>,
    /// The rows in sight of the list of tasks.
    pub task_sight: Range<usize>,
}

impl ProjectTabs {
    /// Shows the runs of the task `id` in place of `shown`'s: the run
    /// opened there closes, and the new list reads its older pages afresh.
    /// Says whether the task changed.
    pub fn pick_task(&mut self, id: &str, shown: Option<&str>) -> bool {
        if shown == Some(id) {
            return false;
        }
        self.task = Some(id.to_owned());
        self.run = None;
        self.run_reasons.clear();
        self.older = dreamer::OlderRuns::Unread;
        self.sight = 0..0;
        true
    }
}

#[derive(Clone, Copy)]
pub(crate) enum TabLine {
    /// The heading over the tasks, with the link to Settings.
    Tasks,
    /// While the tasks are not read yet.
    TasksReading,
    /// A task the dreamer status lists, by where it stands there.
    Task(usize),
    /// A task only past runs name, by where it stands among those.
    PastTask(usize),
    Runs,
    /// While the runs are not read yet.
    RunsReading,
    Run(usize),
    Changed,
    Change(u64),
    Dropped,
    Reason(usize),
    Models,
    MoreRuns,
}

#[derive(Clone)]
pub(crate) enum PaneLine {
    Category(String, u64, bool),
    Memory(String, usize, u64),
    More(String, String),
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct PaneQuery {
    pub project: String,
    pub archived: bool,
    pub text: String,
}

impl PaneQuery {
    pub fn live(project: &str) -> Self {
        Self {
            project: project.into(),
            archived: false,
            text: String::new(),
        }
    }

    pub fn status(&self) -> StatusFilter {
        if self.archived {
            StatusFilter::Archived
        } else {
            StatusFilter::Live
        }
    }
}

pub(crate) struct PaneFilter {
    pub project: String,
    pub archived: bool,
    pub search: TextEdit,
    pub categories: BTreeMap<String, bool>,
    pub sight: Range<usize>,
}

impl PaneFilter {
    pub fn new(project: &str) -> Self {
        Self {
            project: project.into(),
            archived: false,
            search: TextEdit::default(),
            categories: BTreeMap::new(),
            sight: 0..1,
        }
    }

    pub fn query(&self) -> PaneQuery {
        PaneQuery {
            project: self.project.clone(),
            archived: self.archived,
            text: self.search.text.clone(),
        }
    }
}

#[derive(Clone)]
pub(crate) enum Line {
    Category(String, u64),
    Memory(String, usize, u64),
    More(String, u64),
}

impl Line {
    pub fn category(&self) -> &str {
        match self {
            Self::Category(category, _)
            | Self::Memory(category, _, _)
            | Self::More(category, _) => category,
        }
    }
}

impl Place {
    pub fn pane_lines(&self, filter: &PaneFilter) -> Vec<PaneLine> {
        let query = filter.query();
        let Some(stats) = self.project_stats.get(&query.project) else {
            return Vec::new();
        };
        let mut lines = Vec::new();
        for (category, count) in &stats.by_category {
            let count = query.status().category_count(count);
            if count == 0 {
                continue;
            }
            let open = filter
                .categories
                .get(category)
                .copied()
                .unwrap_or(lines.is_empty() || !query.text.is_empty());
            lines.push(PaneLine::Category(category.clone(), count, open));
            if !open {
                continue;
            }
            let page = self
                .pane_memories
                .get(&query)
                .and_then(|pages| pages.get(category));
            if let Some(page) = page {
                lines.extend(
                    page.memories
                        .iter()
                        .enumerate()
                        .map(|(at, memory)| PaneLine::Memory(category.clone(), at, memory.id)),
                );
                if let Some(cursor) = &page.next {
                    lines.push(PaneLine::More(category.clone(), cursor.clone()));
                }
            }
        }
        lines
    }
}

/// One window's Magic Context: the shared replies as that window's own
/// view picks from them.
#[derive(Clone, Copy)]
pub(crate) struct Seen<'a> {
    pub held: &'a Place,
    pub view: &'a MagicView,
}

impl<'a> Seen<'a> {
    pub fn project(&self) -> Option<&'a str> {
        self.view.project()
    }

    pub fn stats(&self) -> Option<&'a Stats> {
        match &self.view.destination {
            Destination::You => self.held.you.as_ref(),
            Destination::Project(id) => self.held.project_stats.get(id),
            Destination::Workspace(id) => self.held.workspace_stats.get(id),
        }
    }

    /// Whether the page shows a workspace that Magic Context refuses to list,
    /// by its counts or by a page of its memories.
    pub fn workspace_unlisted(&self) -> bool {
        self.view
            .workspace()
            .is_some_and(|id| self.held.workspaces_unlisted.contains(id))
            || (self.view.workspace().is_some()
                && self.categories().any(|(category, _)| {
                    self.page(Some(category))
                        .and_then(PageRows::failure)
                        .is_some_and(workspaces_unlisted)
                }))
    }

    /// The line under the shown project's categories that leads to its
    /// workspace. It waits for the project's own counts, so that it doesn't
    /// stand at the top of the list until the categories push it down.
    pub fn workspace_line<'b>(&self, listing: Option<&'b Listing>) -> Option<WorkspaceLine<'b>> {
        let project = self.project()?;
        self.stats()?;
        workspace_line(listing?, project, &self.held.workspace_stats)
    }

    /// The detail of the memory this window opened, once read.
    pub fn detail(&self) -> Option<&'a MemoryDetail> {
        self.held.details.get(&self.view.open_id()?)
    }

    /// The runs the shown project's Dreamer tab lists, once read.
    pub fn runs(&self) -> Option<&'a RunPage> {
        self.held.runs.get(self.project()?)
    }

    /// The shown project's dreamer status, once read.
    pub fn dreamer(&self) -> Option<&'a DreamerStatus> {
        self.held.dreamer.get(self.project()?)
    }

    /// The task whose runs the Dreamer tab shows, by its id.
    pub fn picked_task(&self) -> Option<&'a str> {
        self.project()?;
        dreamer::picked_task(
            self.view.tabs.task.as_deref(),
            self.view.tabs.run,
            self.dreamer(),
            self.runs(),
        )
    }

    /// The tasks only past runs name, after those the status lists.
    pub fn past_tasks(&self) -> Vec<&'a str> {
        dreamer::past_tasks(self.dreamer(), self.runs())
    }

    /// How many runs of the picked task the Dreamer tab holds.
    pub fn task_run_count(&self) -> usize {
        match (self.runs(), self.picked_task()) {
            (Some(page), Some(task)) => dreamer::task_runs(page, task).count(),
            _ => 0,
        }
    }

    /// What the end of the picked task's runs does about the next page;
    /// None once no older page remains.
    pub fn older_runs(&self) -> Option<dreamer::MoreRuns> {
        let next = self.runs()?.next.as_deref()?;
        Some(dreamer::more_runs(
            &self.view.tabs.older,
            next,
            self.task_run_count(),
            self.held.read_failed,
        ))
    }

    /// The detail of the run this window opened, once read.
    pub fn run_detail(&self) -> Option<&'a RunDetail> {
        self.held
            .run_details
            .get(self.project()?)?
            .get(&self.view.tabs.run?)
    }

    pub fn page(&self, category: Option<&str>) -> Option<&'a PageRows> {
        self.view.memories.page(&self.held.pages, category)
    }

    pub fn bulk_bar(&self) -> Option<BulkBar<'a>> {
        self.view.memories.bulk_bar(&self.held.pages)
    }

    pub fn task_action(&self, at: usize) -> Option<(Target, AppPreviewRequest)> {
        let project = self.project()?;
        let status = self.held.dreamer.get(project)?;
        let task = status.tasks.get(at)?;
        if status
            .lock
            .as_ref()
            .is_some_and(|lock| lock.task == task.task)
        {
            return None;
        }
        let argument = task.kind.as_deref().filter(|kind| !kind.is_empty())?;
        Some(dreamer::run_now(project, argument))
    }

    pub fn held_memory(&self, project: &str, id: u64) -> Option<&'a Memory> {
        let matches = |memory: &&Memory| {
            memory.id == id
                && memory.owner == project
                && memory.level == alfonso_core::wire::memories::Level::Project
        };
        self.detail()
            .map(|detail| &detail.memory)
            .filter(matches)
            .or_else(|| self.memory_row(id).filter(matches))
            .or_else(|| {
                self.held
                    .pane_memories
                    .iter()
                    .filter(|(query, _)| query.project == project)
                    .flat_map(|(_, pages)| pages.values())
                    .flat_map(|page| &page.memories)
                    .find(matches)
            })
            .or_else(|| self.held.run_memories.get(&id)?.as_ref().filter(matches))
    }

    fn memory_row(&self, id: u64) -> Option<&'a Memory> {
        self.categories().find_map(|(category, _)| {
            self.page(Some(category))?
                .rows()?
                .iter()
                .find(|row| row.id == id)
        })
    }

    pub fn categories(&self) -> impl Iterator<Item = (&'a str, u64)> + use<'a> {
        let key = self.view.memories.key();
        self.stats()
            .into_iter()
            .flat_map(|stats| &stats.by_category)
            .filter_map(move |(category, count)| {
                let count = key.status.category_count(count);
                (count != 0 && key.category.as_ref().is_none_or(|pick| pick == category))
                    .then_some((category.as_str(), count))
            })
    }

    pub fn lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        for (category, count) in self.categories() {
            lines.push(Line::Category(category.to_owned(), count));
            if self.view.closed.contains(category) {
                continue;
            }
            if let Some(page) = self.page(Some(category)) {
                lines.extend(
                    page.rows()
                        .unwrap_or(&[])
                        .iter()
                        .enumerate()
                        .map(|(at, row)| Line::Memory(category.to_owned(), at, row.id)),
                );
                if page.continues() {
                    lines.push(Line::More(category.to_owned(), count));
                }
            }
        }
        lines
    }

    pub fn left_list<'b>(&self, listing: &'b Listing) -> LeftList<'b> {
        LeftList::new(
            listing,
            &self.view.project_search.text,
            &self.held.project_stats,
            &self.held.workspace_stats,
            self.view.show_empty_projects,
        )
    }

    /// The projects and the workspaces whose rows are in sight in the open
    /// menu.
    pub fn visible_owners(&self, listing: &Listing) -> [Vec<String>; 2] {
        let [mut projects, mut workspaces] = [Vec::new(), Vec::new()];
        if self.view.project_cursor.is_none() {
            return [projects, workspaces];
        }
        let left = self.left_list(listing);
        let rows = left.rows(
            &Sight {
                visible: self.view.left_sight.clone(),
                padding: 0,
            },
            self.held.you.as_ref(),
            &self.held.project_stats,
            &self.held.workspace_stats,
            &self.held.dreamer,
        );
        for (_, row) in rows {
            match row {
                LeftRow::Project { id, .. } => projects.push(id.to_owned()),
                LeftRow::Workspace { id: Some(id), .. } => workspaces.push(id.to_owned()),
                _ => {}
            }
        }
        [projects, workspaces]
    }
}

impl App {
    /// The Magic Context of the window `which`.
    pub(crate) fn magic_context(&self, which: impl Which) -> Seen<'_> {
        Seen {
            held: &self.data.magic_context,
            view: &self.windows.get(which).magic,
        }
    }

    /// Changes the window `which`'s own Magic Context view. A pick or a
    /// change of what its list shows can also dismiss the last bulk run's
    /// outcome, which every window shares; the shared cell is written only
    /// when that happened, so other windows' panes are not built again for
    /// one window's change.
    pub(crate) fn change_magic<R>(
        &mut self,
        which: impl Which,
        change: impl FnOnce(&mut MagicView, &mut PageStore) -> R,
    ) -> R {
        let windows = &mut self.windows;
        let mut result = None;
        Shown::apply(&mut self.data.magic_context, |held| {
            let before = held.pages.revision();
            result = Some(change(&mut windows.get_mut(which).magic, &mut held.pages));
            held.pages.revision() != before
        });
        result.expect("the change ran")
    }
}
