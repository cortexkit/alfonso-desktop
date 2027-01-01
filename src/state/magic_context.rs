use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use alfonso_core::{
    magic_context::{
        changed::{self, Newer, Said, same_text},
        dispatch::Target,
        dreamer,
        memories::{BulkBar, Edit, KindCount, NO_HITS, PageRows, PageStore, Paged, StatusFilter},
        place::{
            Destination, LeftList, LeftRow, Sight, Tab, WorkspaceLine, workspace_line,
            workspaces_unlisted,
        },
        removed::{Found, Removed, leftovers::LocalReview},
    },
    panes::notes::List as NoteList,
    wire::{
        commands::AppPreviewRequest,
        memories::{
            DreamerStatus, Memory, MemoryDetail, Note, Observation, RunDetail, RunPage, Stats,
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
    /// The note opened on a removed project's page.
    ProjectNote,
    Leftovers,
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
    /// What the memory said when it was last read.
    read: Said,
    /// What it said when the person began to change its text. The text they
    /// began from stays here while somebody else changes the memory.
    opened: Said,
    /// The text the last save sent: read back, it is no change of somebody
    /// else's.
    sent: Option<String>,
    /// What the memory said when the person began, and their own words,
    /// before its newer text took their place: undoing that brings both back.
    replaced: Option<(Said, String)>,
    /// The importance a save has just brought to Magic Context, until the
    /// memory is read again.
    saved_importance: Option<String>,
}

impl Draft {
    pub(crate) fn new(memory: &Memory) -> Self {
        let read = Said::of(memory);
        Self {
            id: memory.id,
            says: TextEdit::new(&read.text),
            importance: TextEdit::new(&read.importance),
            category: None,
            opened: read.clone(),
            read,
            sent: None,
            replaced: None,
            saved_importance: None,
        }
    }

    /// Takes a newer reading of the memory. A field the person changed stays;
    /// one they left alone follows it, and keeps the keyboard if it has it.
    pub(crate) fn follow(&mut self, memory: &Memory) {
        let now = Said::of(memory);
        let kept = self.says_anew();
        let reads_now = same_text(&self.says.text, &now.text);
        let own = (self.sent.as_ref()).is_some_and(|sent| same_text(sent, &now.text));
        if !kept || reads_now || own {
            self.opened = now.clone();
        }
        // A field that already reads as it should keeps its caret.
        if !kept && !reads_now {
            self.says.replace_text(&now.text);
        }
        // Magic Context can keep another importance than the one it was sent:
        // a memory about safety never matters less than 80.
        let typed = self.importance.text.trim();
        let saved = self.saved_importance.take().is_some_and(|it| it == typed);
        if (saved || !self.weighs_anew()) && typed != now.importance {
            self.importance.replace_text(&now.importance);
        }
        self.category = self
            .category
            .take()
            .filter(|picked| *picked != now.category);
        self.read = now;
    }

    /// Whether the text is another than the memory's. One typed back to what
    /// it was when the memory was opened is no change, though the memory was
    /// changed since: [`Self::settle`] then gives the field the newer text.
    fn says_anew(&self) -> bool {
        !same_text(&self.says.text, &self.read.text) && !self.left_alone()
    }

    fn left_alone(&self) -> bool {
        same_text(&self.says.text, &self.opened.text)
    }

    /// The memory's newer text, while it stands beside the person's own.
    pub(crate) fn newer(&self) -> Option<Newer<'_>> {
        changed::newer(&self.says.text, &self.opened, &self.read)
    }

    /// Puts the memory's newer text into the field in place of the person's
    /// own words, which one Undo brings back.
    pub(crate) fn use_newer(&mut self) {
        let opened = std::mem::replace(&mut self.opened, self.read.clone());
        self.replaced = Some((opened, self.says.text.clone()));
        self.says.replace_text_recorded(&self.read.text);
    }

    /// Whether [`Self::settle`] has anything to do. `typing` says that the
    /// keyboard is in the text.
    pub(crate) fn unsettled(&self, typing: bool) -> bool {
        let undone = (self.replaced.as_ref()).is_some_and(|(_, own)| *own == self.says.text);
        let behind = self.left_alone() && !same_text(&self.says.text, &self.read.text);
        undone || (behind && !typing)
    }

    /// Brings the text and what it began from together again: words brought
    /// back by Undo stand beside the newer text once more, and a text the
    /// person typed back to what it was takes the newer one, though never
    /// under their hands.
    pub(crate) fn settle(&mut self, typing: bool) {
        if !self.unsettled(typing) {
            return;
        }
        match self.replaced.take() {
            Some((opened, own)) if own == self.says.text => self.opened = opened,
            _ => self.undo_says(),
        }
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
            edit.words = Some(self.says.text.trim()).filter(|words| !words.is_empty());
            edit.words?;
        }
        if self.weighs_anew() {
            let typed = self.importance.text.trim().parse::<u8>().ok();
            edit.importance = typed.filter(|importance| *importance <= 100);
            edit.importance?;
        }
        (edit != Edit::default()).then_some(edit)
    }

    /// A save sent `text` on its way.
    pub(crate) fn sent(&mut self, text: &str) {
        self.sent = Some(text.to_owned());
    }

    /// A save brought `importance` to Magic Context.
    pub(crate) fn saved(&mut self, importance: Option<u64>) {
        self.saved_importance = importance.map(|importance| importance.to_string());
    }

    /// Whether a save waits for the memory to be read again.
    pub(crate) fn awaits_reading(&self) -> bool {
        self.saved_importance.is_some()
    }

    pub(crate) fn undo_says(&mut self) {
        self.says.replace_text(&self.read.text);
        self.opened = self.read.clone();
        self.replaced = None;
    }

    pub(crate) fn undo_importance(&mut self) {
        self.importance.replace_text(&self.read.importance);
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
    /// The projects Magic Context answered `project_unknown` for when asked
    /// for their counts: it has no chat in them and lists none of their
    /// memories, which doesn't say that they have none. A later answer takes
    /// one out.
    pub unknown_projects: BTreeSet<String>,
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
    pub pane_memories: BTreeMap<PaneQuery, BTreeMap<String, Paged>>,
    pub run_memories: BTreeMap<u64, Option<Memory>>,
    pub observations: Option<Vec<Observation>>,
    pub observations_next: Option<String>,
    pub read_failed: bool,
    /// Why the last read failed, as a sentence. Only a paired computer's
    /// reads say; see [`Self::there`].
    pub why_failed: Option<String>,
    /// What each paired computer's Magic Context said, by the computer and
    /// the link it was read over, as a Notes pane names them
    /// ([`crate::magic_context::notes::place`]). What was read over a link
    /// moves to the one that takes its place. A memory's number means
    /// another memory on another computer, so nothing of theirs is kept
    /// among this computer's.
    pub there: BTreeMap<String, Place>,
    /// The memory list's pages, by query, and what the last bulk run did.
    pub pages: PageStore,
    /// The removed projects that left something on this computer.
    pub removed: Found,
    pub leftovers: BTreeMap<String, LeftoversPage>,
    /// Every note of a removed project whose notes a window shows, by
    /// project.
    pub project_notes: BTreeMap<String, NoteList>,
}

#[derive(Default)]
pub(crate) struct LeftoversPage {
    pub review: Option<LocalReview>,
    pub busy: bool,
    pub deleting: bool,
    pub notice: Option<String>,
    pub kept_shared: bool,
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
    /// The previous detail still drawn under its own row while another run loads.
    pub run_in_view: Option<(RunDetail, BTreeSet<usize>)>,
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
        self.run_in_view = None;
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
    Category(String, KindCount, bool),
    Memory(String, usize, u64),
    /// While the kind's first page is on its way.
    Reading(String),
    /// The end of a kind that goes on after a cursor.
    More(String, String, KindCount),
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
    /// The paired computer its list is read from, named with the link, or
    /// none for this computer.
    pub place: Option<String>,
    /// The memory shown whole in the list, where its own page can't open:
    /// that page shows this computer's memories only.
    pub whole: Option<u64>,
    pub archived: bool,
    /// The search field, as the person types in it.
    pub search: TextEdit,
    /// The words the list is searched for: the field's, once the person
    /// stopped typing.
    pub text: String,
    pub categories: BTreeMap<String, bool>,
    pub sight: Range<usize>,
}

impl PaneFilter {
    pub fn new(project: &str) -> Self {
        Self {
            project: project.into(),
            place: None,
            whole: None,
            archived: false,
            search: TextEdit::default(),
            text: String::new(),
            categories: BTreeMap::new(),
            sight: 0..1,
        }
    }

    pub fn query(&self) -> PaneQuery {
        PaneQuery {
            project: self.project.clone(),
            archived: self.archived,
            text: self.text.clone(),
        }
    }
}

#[derive(Clone)]
pub(crate) enum Line {
    Category(String, KindCount),
    Memory(String, usize, u64),
    /// While the kind's first page is on its way.
    Reading(String),
    /// Room kept for a category that did not have to be read before the first view.
    Room(String, u64),
    More(String, KindCount, bool),
}

impl Line {
    pub fn category(&self) -> &str {
        match self {
            Self::Category(category, _)
            | Self::Memory(category, _, _)
            | Self::Reading(category)
            | Self::Room(category, _)
            | Self::More(category, _, _) => category,
        }
    }
}

impl Place {
    /// What Magic Context said on this computer, or on the paired one
    /// `place` names.
    pub fn at(&self, place: Option<&str>) -> Option<&Place> {
        match place {
            None => Some(self),
            Some(place) => self.there.get(place),
        }
    }

    pub fn at_mut(&mut self, place: Option<&str>) -> &mut Place {
        match place {
            None => self,
            Some(place) => self.there.entry(place.to_owned()).or_default(),
        }
    }

    /// The kinds a Memories pane's list can have memories of, each with how
    /// many the project has.
    pub fn pane_kinds(&self, query: &PaneQuery) -> impl Iterator<Item = (&str, u64)> {
        let status = query.status();
        self.project_stats
            .get(&query.project)
            .into_iter()
            .flat_map(|stats| &stats.by_category)
            .map(move |(category, count)| (category.as_str(), status.category_count(count)))
            .filter(|(_, count)| *count != 0)
    }

    /// What a Memories pane's list says in place of its `lines`, once the
    /// project's counts are read.
    pub fn pane_without_lines(&self, query: &PaneQuery) -> Option<&'static str> {
        let pages = self.pane_memories.get(query);
        without_lines(!query.text.is_empty(), self.read_failed, || {
            self.pane_kinds(query)
                .all(|(category, _)| pages.is_some_and(|pages| pages.contains_key(category)))
        })
    }

    pub fn pane_lines(&self, filter: &PaneFilter) -> Vec<PaneLine> {
        let query = filter.query();
        let searching = !query.text.is_empty();
        let pages = self.pane_memories.get(&query);
        let mut lines = Vec::new();
        for (category, count) in self.pane_kinds(&query) {
            let page = pages.and_then(|pages| pages.get(category));
            let rows = page.map(Paged::rows);
            let next = page.and_then(Paged::next);
            let count = KindCount::of(
                count,
                searching,
                rows.map(<[_]>::len),
                next.is_some(),
                false,
            );
            let Some(count) = count else {
                continue;
            };
            let open = filter
                .categories
                .get(category)
                .copied()
                .unwrap_or(lines.is_empty() || searching);
            let category = category.to_owned();
            lines.push(PaneLine::Category(category.clone(), count, open));
            if !open {
                continue;
            }
            let Some(rows) = rows else {
                // The line under the pane says when it couldn't be read.
                if !self.read_failed {
                    lines.push(PaneLine::Reading(category));
                }
                continue;
            };
            lines.extend(
                rows.iter()
                    .enumerate()
                    .map(|(at, memory)| PaneLine::Memory(category.clone(), at, memory.id)),
            );
            if let Some(cursor) = next {
                lines.push(PaneLine::More(category, cursor.to_owned(), count));
            }
        }
        lines
    }
}

/// What a list of memories without a line says: that there are none, that
/// none has the words searched for once every kind has answered
/// (`answered`), or that it still reads. Nothing after a failed read, which
/// says so itself.
fn without_lines(
    searching: bool,
    failed: bool,
    answered: impl FnOnce() -> bool,
) -> Option<&'static str> {
    if !searching {
        Some("No memories")
    } else if answered() {
        Some(NO_HITS)
    } else {
        (!failed).then_some("Reading…")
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

    /// The removed project whose page this is.
    pub fn removed(&self) -> Option<&'a Removed> {
        self.held.removed.get(self.project()?)
    }

    pub fn tabs(&self) -> &'static [Tab] {
        if self.removed().is_some() {
            &Tab::REMOVED
        } else {
            self.view.destination.tabs()
        }
    }

    /// The notes the Notes tab lists, once read.
    pub fn notes(&self) -> Option<&'a NoteList> {
        self.held.project_notes.get(self.project()?)
    }

    /// The note this window opened there, while the list has it.
    pub fn note(&self) -> Option<&'a Note> {
        let open = self.view.notes.open?;
        self.notes()?.rows().iter().find(|note| note.id == open)
    }

    pub fn stats(&self) -> Option<&'a Stats> {
        match &self.view.destination {
            Destination::You => self.held.you.as_ref(),
            Destination::Project(id) => self.held.project_stats.get(id),
            Destination::Workspace(id) => self.held.workspace_stats.get(id),
        }
    }

    /// Whether the page shows a project Magic Context has no chat in, whose
    /// memories it therefore doesn't list.
    pub fn project_unknown(&self) -> bool {
        self.project()
            .is_some_and(|id| self.held.unknown_projects.contains(id))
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

    /// The drawn detail, its disclosures, and whether it is still the chosen run.
    pub fn drawn_run(&self) -> Option<(&'a RunDetail, &'a BTreeSet<usize>, bool)> {
        if let Some(detail) = self.run_detail() {
            return Some((detail, &self.view.tabs.run_reasons, true));
        }
        self.view.tabs.run.as_ref()?;
        let (detail, reasons) = self.view.tabs.run_in_view.as_ref()?;
        Some((detail, reasons, false))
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
                    .flat_map(Paged::rows)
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
        self.memory_categories(self.view.memories.key())
    }

    pub fn memory_categories<'k>(
        &self,
        key: &'k alfonso_core::magic_context::memories::PageKey,
    ) -> impl Iterator<Item = (&'a str, u64)> + use<'a, 'k> {
        self.stats()
            .into_iter()
            .flat_map(|stats| &stats.by_category)
            .filter_map(move |(category, count)| {
                let count = key.status.category_count(count);
                (count != 0 && key.category.as_ref().is_none_or(|pick| pick == category))
                    .then_some((category.as_str(), count))
            })
    }

    /// Whether the list shows only memories with the words searched for.
    pub fn searching(&self) -> bool {
        !self.view.memories.key().text.is_empty()
    }

    /// The list's lines. While it is searched a kind has none until its
    /// first page brought a memory: the counts say nothing about the words.
    pub fn lines(&self) -> Vec<Line> {
        let searching = self.searching();
        let mut lines = Vec::new();
        for (category, all) in self.categories() {
            let page = self.page(Some(category));
            let rows = page.and_then(PageRows::rows);
            let more = page.is_some_and(PageRows::continues);
            let failed = page.is_some_and(|page| page.failure().is_some());
            let count = KindCount::of(all, searching, rows.map(<[_]>::len), more, failed);
            let Some(count) = count else {
                continue;
            };
            lines.push(Line::Category(category.to_owned(), count));
            if self.view.closed.contains(category) {
                continue;
            }
            let room = self.view.memory_rooms.get(category).copied().unwrap_or(0);
            match rows {
                Some(rows) => lines.extend(
                    rows.iter()
                        .enumerate()
                        .map(|(at, row)| Line::Memory(category.to_owned(), at, row.id)),
                ),
                None if !failed && room == 0 => lines.push(Line::Reading(category.to_owned())),
                None => {}
            }
            let room = room.saturating_sub(rows.map_or(0, |rows| rows.len() as u64));
            if more {
                lines.push(Line::More(category.to_owned(), count, room != 0));
            }
            let room = room.saturating_sub(u64::from(more));
            if room != 0 {
                lines.push(Line::Room(category.to_owned(), room));
            }
        }
        lines
    }

    /// What the list says in place of its lines when it has none, once the
    /// counts are read.
    pub fn without_lines(&self) -> Option<&'static str> {
        self.stats()?;
        without_lines(self.searching(), false, || {
            self.categories().all(|(category, _)| {
                self.page(Some(category))
                    .is_some_and(|page| page.rows().is_some())
            })
        })
    }

    pub fn left_list<'b>(&self, listing: &'b Listing) -> LeftList<'b>
    where
        'a: 'b,
    {
        self.projects(listing, &self.view.project_search.text)
            .with_removed(self.held.removed.listed(), self.view.shows_removed())
    }

    /// The first project of the menu, whatever was typed into its search.
    pub fn first_project<'b>(&self, listing: &'b Listing) -> Option<&'b str> {
        self.projects(listing, "").first_project()
    }

    fn projects<'b>(&self, listing: &'b Listing, query: &str) -> LeftList<'b> {
        LeftList::new(
            listing,
            query,
            &self.held.project_stats,
            &self.held.unknown_projects,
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
