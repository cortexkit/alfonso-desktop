//! The place's owners, navigation and words, independent of the window.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
};

use super::{count_words, memories::StatusFilter, removed::Removed, simulator::amount};
use crate::{
    panes::projects,
    wire::{
        commands::Subject,
        memories::{
            self, DreamerStatus, Failure, Level, ObservationPage, Owner, Pages, Paging, Read,
            RefusalKind, Stats,
        },
        projects::{Listing, Project},
    },
};

/// The place's name in the rail and its head, and its id in the saved views
/// file. A file saved while it was called Magic Context loses only that
/// place's pane sizes: places are rebuilt from the app's own list.
pub const TITLE: &str = "Memories";
pub const YOU: &str = "You";
pub const NOTICED: &str = "Noticed, not yet reviewed";
pub const FIND_PROJECT: &str = "Find a project";
/// What a workspace's page calls its owner, before its counts.
pub const WORKSPACE: &str = "Workspace";
/// Stands in place of a workspace's list when Magic Context can't list it:
/// an empty list there would say that the workspace has no memories.
pub const WORKSPACE_UNLISTED: &str =
    "This version of Magic Context can't list a workspace's memories.";

/// The line that folds the projects without memories. `unknown` when some
/// of them are projects Magic Context has no chat in: it lists none for
/// those, which doesn't say that they have none.
pub fn empty_projects_words(count: usize, unknown: bool) -> String {
    format!(
        "{count} {} with no {}memories",
        if count == 1 { "project" } else { "projects" },
        if unknown { "known " } else { "" },
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Destination {
    #[default]
    You,
    Project(String),
    /// A group of projects, by its id in the project list.
    Workspace(String),
}

impl Destination {
    pub fn owner(&self) -> Owner {
        match self {
            Self::You => Owner {
                level: Level::Global,
                owner: None,
            },
            Self::Project(id) => Owner {
                level: Level::Project,
                owner: Some(id.clone()),
            },
            Self::Workspace(id) => Owner {
                level: Level::Workspace,
                owner: Some(id.clone()),
            },
        }
    }

    pub fn subject(&self) -> Subject {
        match self {
            Self::You => Subject::Computer {},
            Self::Project(id) => Subject::Project {
                project_id: id.clone(),
            },
            Self::Workspace(id) => Subject::Workspace {
                workspace_id: id.clone(),
            },
        }
    }

    pub fn stats_read(&self) -> Read<Stats> {
        memories::stats(self.owner())
    }

    /// Observations are shown only on You.
    pub fn observations(&self) -> Option<Pages<ObservationPage>> {
        matches!(self, Self::You).then(|| Pages::new(memories::observations(Paging::default())))
    }

    pub fn tabs(&self) -> &'static [Tab] {
        match self {
            // The Simulator and the Dreamer work on one project.
            Self::You | Self::Workspace(_) => &[],
            Self::Project(_) => &Tab::ALL,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Memories,
    /// Which of the project's memories an Alfonso of it gets with its
    /// memory limit, or at another limit.
    Simulator,
    Dreamer,
    /// The notes a removed project left. A project that exists shows its
    /// notes in the panes of its Fonsos.
    Notes,
}

impl Tab {
    pub const ALL: [Self; 3] = [Self::Memories, Self::Simulator, Self::Dreamer];
    /// A removed project's. Nobody works there any more, so there is no
    /// Fonso to simulate and no upkeep to run.
    pub const REMOVED: [Self; 2] = [Self::Memories, Self::Notes];

    pub fn words(self) -> &'static str {
        match self {
            Self::Memories => "Memories",
            Self::Simulator => "Simulator",
            Self::Dreamer => "Dreamer",
            Self::Notes => "Notes",
        }
    }
}

// Actions depend on the item shown and its command list and preview, not on
// how much computer experience the person has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Keep,
    Dismiss,
    Archive,
    Restore,
    Delete,
    Clear,
    Undo,
    RunNow,
    UndoRun,
}

impl Action {
    pub const OBSERVATION: [Self; 2] = [Self::Keep, Self::Dismiss];
    pub const NOTE: [Self; 2] = [Self::Dismiss, Self::Delete];

    pub fn words(self) -> &'static str {
        match self {
            Self::Keep => "Keep",
            Self::Dismiss => "Dismiss",
            Self::Archive => "Archive",
            Self::Restore => "Restore",
            Self::Delete => "Hold to delete",
            Self::Clear => "Clear",
            Self::Undo => "Undo",
            Self::RunNow => "Run now",
            Self::UndoRun => "Undo run",
        }
    }
}

pub fn pending_observations(stats: Option<&Stats>) -> Option<u64> {
    stats
        .filter(|stats| stats.level == Level::Global)?
        .pending_observations
}

pub fn to_review(count: u64) -> String {
    format!("{count} to review")
}

pub fn project_attention(status: &DreamerStatus) -> bool {
    status.tasks.iter().any(|task| {
        task.failures_in_a_row > 0
            || task
                .last
                .as_ref()
                .is_some_and(|last| last.status == "failed")
            || task.waiting_until.is_some()
    })
}

/// Row indexes are shared by drawing, scrolling and keeping nearby reads
/// mounted. Work outside the padded range is skipped before projecting rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sight {
    pub visible: Range<usize>,
    pub padding: usize,
}

impl Sight {
    pub fn range(&self, len: usize) -> Range<usize> {
        let start = self.visible.start.min(len);
        let end = self.visible.end.min(len);
        if start >= end {
            return start..start;
        }
        start.saturating_sub(self.padding)..end.saturating_add(self.padding).min(len)
    }

    pub fn rows<'a, T>(&self, rows: &'a [T]) -> &'a [T] {
        &rows[self.range(rows.len())]
    }
}

struct Section<'a> {
    start: usize,
    workspace_id: Option<&'a str>,
    name: &'a str,
    projects: Vec<(&'a str, &'a Project)>,
}

/// Index the same groups as Projects & Workspaces. Counts and marks are
/// projected only for the rows the view asks for.
pub struct LeftList<'a> {
    sections: Vec<Section<'a>>,
    fold_at: usize,
    empty: Vec<(&'a str, &'a Project)>,
    show_empty: bool,
    unknown: bool,
    query: String,
    removed: Vec<&'a Removed>,
    show_removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeftRow<'a> {
    You {
        to_review: Option<u64>,
    },
    /// A workspace, which opens its own memories; without an id, only the
    /// heading over the projects that are in no workspace.
    Workspace {
        id: Option<&'a str>,
        name: &'a str,
        memories: Option<u64>,
    },
    Project {
        id: &'a str,
        name: &'a str,
        memories: Option<u64>,
        attention: bool,
    },
    EmptyProjects {
        count: usize,
        /// Whether Magic Context doesn't know some of them.
        unknown: bool,
    },
    /// The line that folds the removed projects, under all others.
    RemovedProjects {
        count: usize,
        open: bool,
    },
    Removed(&'a Removed),
}

fn owner_stats<'a>(
    stats: &'a BTreeMap<String, Stats>,
    level: Level,
    id: &str,
) -> Option<&'a Stats> {
    stats.get(id).filter(|s| s.level == level && s.owner == id)
}

fn live(stats: &Stats) -> u64 {
    StatusFilter::Live.owner_count(stats)
}

/// Whether the name `name` answers a search for `query`.
pub fn name_matches(name: &str, query: &str) -> bool {
    name.to_lowercase().contains(&query.trim().to_lowercase())
}

/// The words beside a project's or a workspace's name on its page: whose
/// memories they are, then how many it has, once they are counted.
pub fn owner_words(whose: Option<&str>, stats: Option<&Stats>) -> String {
    let counts = stats.map(|stats| {
        [
            format!("{} live", amount(Some(live(stats)))),
            format!(
                "{} archived",
                amount(Some(StatusFilter::Archived.owner_count(stats)))
            ),
        ]
    });
    whose
        .map(str::to_owned)
        .into_iter()
        .chain(counts.into_iter().flatten())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Whether Magic Context's answer to a workspace's read says it doesn't list
/// workspaces at all. A store it can't open for the moment, or a stale place
/// in a list, is an ordinary failed read, which a later one can put right.
pub fn workspaces_unlisted(failure: &Failure) -> bool {
    matches!(
        failure,
        Failure::Refused {
            kind: RefusalKind::InvalidParams | RefusalKind::ProjectUnknown | RefusalKind::Other(_),
            ..
        }
    )
}

/// Says what the name on a [`WorkspaceLine`] is the name of.
pub const LINE_KIND: &str = "workspace";

/// The line under a project's own memories that leads to those of the
/// workspace it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceLine<'a> {
    pub id: &'a str,
    /// The workspace's name, which stands before [`LINE_KIND`] and gives way
    /// to it where both don't fit.
    pub name: &'a str,
    pub count: String,
    pub spoken: String,
}

/// None while the workspace's memories aren't counted, and when it has no
/// live one: the line would lead to a page with nothing on it.
pub fn workspace_line<'a>(
    listing: &'a Listing,
    project: &str,
    workspaces: &BTreeMap<String, Stats>,
) -> Option<WorkspaceLine<'a>> {
    let id = listing.project(project)?.workspace_id.as_deref()?;
    let workspace = listing.workspace(id)?;
    let count = live(owner_stats(workspaces, Level::Workspace, id)?);
    if count == 0 {
        return None;
    }
    Some(WorkspaceLine {
        id,
        name: &workspace.name,
        spoken: format!(
            "{} {LINE_KIND}, {}",
            workspace.name,
            count_words(count, "memory", "memories")
        ),
        count: amount(Some(count)),
    })
}

impl<'a> LeftList<'a> {
    pub fn new(
        listing: &'a Listing,
        query: &str,
        stats: &BTreeMap<String, Stats>,
        unknown: &BTreeSet<String>,
        workspaces: &BTreeMap<String, Stats>,
        show_empty: bool,
    ) -> Self {
        let mut some_unknown = false;
        let query = query.trim().to_lowercase();
        // The search field stays above the list. Only You precedes the groups.
        let mut fold_at = 1;
        let mut empty = Vec::new();
        let sections = projects::groups(listing, "")
            .into_iter()
            .filter_map(|group| {
                let projects = group
                    .projects
                    .into_iter()
                    .filter_map(|row| {
                        let project = row.project;
                        let id = project.id()?;
                        if !query.is_empty() && !project.name.to_lowercase().contains(&query) {
                            return None;
                        }
                        // A project whose counts haven't been read yet stays in view, so
                        // the read for them goes out.
                        // Archived memories also count as memories here.
                        let known = !unknown.contains(id);
                        some_unknown |= !known;
                        if !known
                            || owner_stats(stats, Level::Project, id).is_some_and(|s| s.total == 0)
                        {
                            empty.push((id, project));
                            return None;
                        }
                        Some((id, project))
                    })
                    .collect::<Vec<_>>();
                let workspace_id = group
                    .group
                    .workspace
                    .and_then(|w| w.workspace_id.as_deref())
                    .filter(|id| !id.is_empty());
                // A workspace can have memories while none of its projects
                // does, so it stands by itself then. One known to have none
                // stays only over its projects, or when its name is typed.
                let alone = workspace_id.is_some_and(|id| {
                    if query.is_empty() {
                        owner_stats(workspaces, Level::Workspace, id).is_none_or(|s| s.total != 0)
                    } else {
                        name_matches(group.group.name(), &query)
                    }
                });
                if projects.is_empty() && !alone {
                    return None;
                }
                let start = fold_at;
                fold_at += 1 + projects.len();
                Some(Section {
                    start,
                    workspace_id,
                    name: group.group.name(),
                    projects,
                })
            })
            .collect();
        Self {
            sections,
            fold_at,
            empty,
            show_empty,
            unknown: some_unknown,
            query,
            removed: Vec::new(),
            show_removed: false,
        }
    }

    /// Adds the removed projects at the list's end, folded unless `open`. A
    /// search leaves those that answer it.
    pub fn with_removed(mut self, removed: &'a [Removed], open: bool) -> Self {
        self.removed = removed
            .iter()
            .filter(|row| self.query.is_empty() || row.answers(&self.query))
            .collect();
        self.show_removed = open;
        self
    }

    /// The first project in the list's order, before those without memories.
    pub fn first_project(&self) -> Option<&'a str> {
        let listed = self.sections.iter().flat_map(|section| &section.projects);
        listed.chain(&self.empty).next().map(|(id, _)| *id)
    }

    /// How many rows a fold takes with `len` projects under its line: none
    /// when it has nothing to fold.
    fn fold_rows(len: usize, open: bool) -> usize {
        match (len, open) {
            (0, _) => 0,
            (_, false) => 1,
            (len, true) => 1 + len,
        }
    }

    /// Where the line that folds the removed projects stands.
    fn removed_at(&self) -> usize {
        self.fold_at + Self::fold_rows(self.empty.len(), self.show_empty)
    }

    pub fn row_count(&self) -> usize {
        self.removed_at() + Self::fold_rows(self.removed.len(), self.show_removed)
    }

    pub fn rows<'b>(
        &'b self,
        sight: &Sight,
        you: Option<&Stats>,
        stats: &'b BTreeMap<String, Stats>,
        workspaces: &'b BTreeMap<String, Stats>,
        dreamer: &'b BTreeMap<String, DreamerStatus>,
    ) -> impl Iterator<Item = (usize, LeftRow<'a>)> + 'b {
        let to_review = pending_observations(you);
        let project_row = move |(id, project): (&'a str, &'a Project)| LeftRow::Project {
            id,
            name: &project.name,
            memories: owner_stats(stats, Level::Project, id).map(live),
            attention: dreamer
                .get(id)
                .is_some_and(|s| s.project == id && project_attention(s)),
        };
        sight.range(self.row_count()).map(move |index| {
            let row = if index == 0 {
                LeftRow::You { to_review }
            } else if index == self.removed_at() {
                LeftRow::RemovedProjects {
                    count: self.removed.len(),
                    open: self.show_removed,
                }
            } else if index > self.removed_at() {
                LeftRow::Removed(self.removed[index - self.removed_at() - 1])
            } else if index == self.fold_at {
                LeftRow::EmptyProjects {
                    count: self.empty.len(),
                    unknown: self.unknown,
                }
            } else if index > self.fold_at {
                project_row(self.empty[index - self.fold_at - 1])
            } else {
                let section =
                    &self.sections[self.sections.partition_point(|s| s.start <= index) - 1];
                if section.start == index {
                    LeftRow::Workspace {
                        id: section.workspace_id,
                        name: section.name,
                        memories: section
                            .workspace_id
                            .and_then(|id| owner_stats(workspaces, Level::Workspace, id))
                            .map(live),
                    }
                } else {
                    project_row(section.projects[index - section.start - 1])
                }
            };
            (index, row)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::Op;
    use serde_json::{Value, json};

    macro_rules! response {
        ($file:literal) => {{
            let fixture: Value = serde_json::from_str(include_str!(concat!(
                "../../../../fixtures/mc-app-read-samples-v26/",
                $file,
                ".json"
            )))
            .unwrap();
            serde_json::to_vec(&fixture["response"]).unwrap()
        }};
    }

    #[test]
    fn you_review_is_observations_and_the_count_is_not_the_length_of_a_page() {
        let you = Destination::You;
        let read = you.stats_read();
        assert_eq!(read.op(), Op::McMemoriesStats);
        assert_eq!(read.params(), &json!({"level":"global"}));
        let stats = read
            .decode(&response!("memories-stats-global"))
            .unwrap()
            .data;
        let mut pages = you.observations().unwrap();
        assert!(
            pages.rows.is_none(),
            "do not show an empty list before the read"
        );
        assert_eq!(pages.next_read().unwrap().op(), Op::McObservationsPage);
        pages.accept(&response!("observations-page")).unwrap();
        let rows = pages.rows.as_deref().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].content, "Uses a Mac.");
        assert_eq!(
            pending_observations(Some(&stats)).map(to_review).as_deref(),
            Some("3 to review")
        );
        assert_eq!(pending_observations(None), None);
        assert!(
            Destination::Project("pj-sample".into())
                .observations()
                .is_none()
        );
    }

    #[test]
    fn place_tabs_and_action_words_do_not_depend_on_settings() {
        assert_eq!(
            (TITLE, YOU, NOTICED),
            ("Memories", "You", "Noticed, not yet reviewed")
        );
        let project = Destination::Project("pj-sample".into());
        assert_eq!(
            project.stats_read().params(),
            &json!({"level":"project","owner":"pj-sample"})
        );
        assert_eq!(
            project
                .tabs()
                .iter()
                .map(|tab| tab.words())
                .collect::<Vec<_>>(),
            ["Memories", "Simulator", "Dreamer"]
        );
        assert!(Destination::You.tabs().is_empty());
        assert_eq!(Action::OBSERVATION.map(Action::words), ["Keep", "Dismiss"]);
        assert_eq!(
            Action::NOTE.map(Action::words),
            ["Dismiss", "Hold to delete"]
        );
        assert_eq!(
            [Action::RunNow, Action::UndoRun, Action::Undo].map(Action::words),
            ["Run now", "Undo run", "Undo"]
        );
    }

    fn recorded_workspace() -> Stats {
        let fixture: Value = serde_json::from_str(fixture!(
            "mc-app-read-samples-v41/memories-stats-workspace.json"
        ))
        .unwrap();
        let read = Destination::Workspace("studio".into()).stats_read();
        assert_eq!(read.params(), &fixture["request"]["params"]);
        read.decode(&serde_json::to_vec(&fixture["response"]).unwrap())
            .unwrap()
            .data
    }

    fn workspace_stats(id: &str, live: u64, archived: u64) -> Stats {
        Stats {
            owner: id.into(),
            total: live + archived,
            by_category: BTreeMap::from([(
                "swe:architecture".into(),
                memories::CategoryCount {
                    active: live.saturating_sub(1),
                    permanent: live.min(1),
                    archived,
                },
            )]),
            ..recorded_workspace()
        }
    }

    fn workshop() -> Listing {
        serde_json::from_value(json!({
            "workspaces": [
                {"workspaceId":"ck","name":"Bakehouse"},
                {"workspaceId":"empty","name":"Empty shelf"},
                {"workspaceId":"alone","name":"Orchard"}
            ],
            "projects": [
                {"projectId":"desk","workspaceId":"ck","name":"bakery-orders"},
                {"projectId":"loose","name":"Loose ends"},
                {"projectId":"lost","workspaceId":"gone","name":"Lost"}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn a_workspace_is_a_destination_with_its_memories_and_no_project_tabs() {
        let place = Destination::Workspace("ck".into());
        assert_eq!(
            serde_json::to_value(place.subject()).unwrap(),
            json!({"kind":"workspace","workspace_id":"ck"})
        );
        assert_eq!(
            place.stats_read().params(),
            &json!({"level":"workspace","owner":"ck"})
        );
        assert!(place.tabs().is_empty());
        assert!(place.observations().is_none());
        assert_eq!(
            owner_words(Some(WORKSPACE), Some(&recorded_workspace())),
            "Workspace · 3 live · 1 archived"
        );
        assert_eq!(
            owner_words(Some(WORKSPACE), Some(&workspace_stats("ck", 1260, 202))),
            "Workspace · 1,260 live · 202 archived"
        );
        assert_eq!(owner_words(Some(WORKSPACE), None), "Workspace");
    }

    #[test]
    fn typing_a_workspaces_name_finds_it_and_an_empty_one_has_no_row_of_its_own() {
        let listing = workshop();
        let workspaces = BTreeMap::from([
            ("ck".into(), workspace_stats("ck", 260, 202)),
            ("empty".into(), workspace_stats("empty", 0, 0)),
            ("alone".into(), workspace_stats("alone", 4, 0)),
        ]);
        let names = |query| {
            let none = BTreeMap::new();
            let list = LeftList::new(&listing, query, &none, &BTreeSet::new(), &workspaces, false);
            let sight = Sight {
                visible: 0..list.row_count(),
                padding: 0,
            };
            list.rows(&sight, None, &none, &workspaces, &BTreeMap::new())
                .filter_map(|(_, row)| match row {
                    LeftRow::Workspace { id, name, memories } => {
                        Some((name.to_owned(), id.is_some(), memories))
                    }
                    LeftRow::Project { name, .. } => Some((name.to_owned(), true, None)),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(""),
            [
                ("Bakehouse".into(), true, Some(260)),
                ("bakery-orders".into(), true, None),
                ("Orchard".into(), true, Some(4)),
                ("No workspace".into(), false, None),
                ("Loose ends".into(), true, None),
            ]
        );
        assert_eq!(names(" BAKEH "), [("Bakehouse".into(), true, Some(260))]);
        assert_eq!(names("empty"), [("Empty shelf".into(), true, Some(0))]);
        assert_eq!(names("workspace"), []);
    }

    #[test]
    fn a_projects_page_leads_to_its_workspace_only_when_that_has_live_memories() {
        let listing = workshop();
        let line = |project, stats: Option<Stats>| {
            let held = stats.map(|stats| (stats.owner.clone(), stats));
            workspace_line(&listing, project, &held.into_iter().collect())
        };
        let ck = |live, archived| Some(workspace_stats("ck", live, archived));
        assert_eq!(
            line("desk", ck(260, 202)),
            Some(WorkspaceLine {
                id: "ck",
                name: "Bakehouse",
                count: "260".into(),
                spoken: "Bakehouse workspace, 260 memories".into(),
            })
        );
        assert_eq!(
            line("desk", ck(1, 0)).unwrap().spoken,
            "Bakehouse workspace, 1 memory"
        );
        assert_eq!(line("desk", None), None, "not counted yet");
        assert_eq!(line("desk", ck(0, 202)), None, "only archived ones");
        assert_eq!(line("loose", ck(260, 0)), None, "in no workspace");
        assert_eq!(line("lost", ck(260, 0)), None, "its workspace isn't listed");
    }

    #[test]
    fn only_a_refusal_of_workspaces_says_they_cant_be_listed() {
        for code in ["invalid_params", "project_unknown", "unsupported_level"] {
            assert!(workspaces_unlisted(&Failure::refusal(code, "")), "{code}");
        }
        for code in ["store_unavailable", "bad_cursor", "reply_too_large"] {
            assert!(!workspaces_unlisted(&Failure::refusal(code, "")), "{code}");
        }
        assert!(!workspaces_unlisted(&Failure::Transport("gone".into())));
    }

    #[test]
    fn the_left_list_groups_projects_under_their_workspace_after_you() {
        let listing: Listing = serde_json::from_value(json!({
            "workspaces": [{"workspaceId":"side","name":"Side projects"}, {"workspaceId":"ck","name":"Bakehouse"}],
            "projects": [
                {"projectId":"pn","workspaceId":"side","name":"field-notes"},
                {"projectId":"mc","workspaceId":"ck","name":"phrasebook"},
                {"projectId":"desk","workspaceId":"ck","name":"bakery-orders"},
                {"projectId":"br","workspaceId":"ck","name":"broca"}
            ]
        })).unwrap();
        let you = Destination::You
            .stats_read()
            .decode(&response!("memories-stats-global"))
            .unwrap()
            .data;
        let base = memories::stats(Owner {
            level: Level::Project,
            owner: Some("pj-sample".into()),
        })
        .decode(&response!("memories-stats"))
        .unwrap()
        .data;
        assert_eq!(base.total, 8);
        let with_live_count = |owner: &str, active: u64| Stats {
            owner: owner.into(),
            total: active + 1 + 2,
            by_category: BTreeMap::from([(
                "swe:architecture".into(),
                memories::CategoryCount {
                    active,
                    permanent: 1,
                    archived: 2,
                },
            )]),
            ..base.clone()
        };
        let stats = BTreeMap::from([
            ("desk".into(), with_live_count("desk", 1283)),
            ("br".into(), with_live_count("br", 1121)),
            (
                "mc".into(),
                Stats {
                    owner: "mc".into(),
                    ..base
                },
            ),
        ]);
        let mut failing = memories::dreamer_status("pj-sample")
            .decode(&response!("dreamer-status"))
            .unwrap()
            .data;
        failing.project = "mc".into();
        let status = BTreeMap::from([("mc".into(), failing)]);
        let workspaces = BTreeMap::from([("ck".into(), workspace_stats("ck", 260, 202))]);
        let left = LeftList::new(&listing, "", &stats, &BTreeSet::new(), &workspaces, false);
        let sight = Sight {
            visible: 0..left.row_count(),
            padding: 0,
        };
        assert_eq!(
            left.rows(&sight, Some(&you), &stats, &workspaces, &status)
                .map(|(_, row)| row)
                .collect::<Vec<_>>(),
            [
                LeftRow::You { to_review: Some(3) },
                LeftRow::Workspace {
                    id: Some("ck"),
                    name: "Bakehouse",
                    memories: Some(260)
                },
                LeftRow::Project {
                    id: "desk",
                    name: "bakery-orders",
                    memories: Some(1284),
                    attention: false
                },
                LeftRow::Project {
                    id: "br",
                    name: "broca",
                    memories: Some(1122),
                    attention: false
                },
                LeftRow::Project {
                    id: "mc",
                    name: "phrasebook",
                    memories: Some(6),
                    attention: true
                },
                LeftRow::Workspace {
                    id: Some("side"),
                    name: "Side projects",
                    memories: None
                },
                LeftRow::Project {
                    id: "pn",
                    name: "field-notes",
                    memories: None,
                    attention: false
                },
            ]
        );
    }

    #[test]
    fn the_left_list_folds_only_projects_confirmed_to_have_no_memories() {
        let listing: Listing = serde_json::from_value(json!({"projects": [
            {"projectId":"unknown","name":"Unread draft"},
            {"projectId":"archived","name":"Archived draft"},
            {"projectId":"empty","name":"Empty draft"},
            {"projectId":"not-a-match","name":"A different project","roots":["/draft"]}
        ]}))
        .unwrap();
        let stats = BTreeMap::from([
            (
                "archived".into(),
                Stats {
                    level: Level::Project,
                    owner: "archived".into(),
                    total: 1,
                    by_category: BTreeMap::from([(
                        "project:rules".into(),
                        memories::CategoryCount {
                            active: 0,
                            permanent: 0,
                            archived: 1,
                        },
                    )]),
                    pending_observations: None,
                },
            ),
            (
                "empty".into(),
                Stats {
                    level: Level::Project,
                    owner: "empty".into(),
                    total: 0,
                    by_category: BTreeMap::new(),
                    pending_observations: None,
                },
            ),
        ]);
        let none = BTreeSet::new();
        let ids = |open, unknown: &BTreeSet<String>| {
            let list = LeftList::new(&listing, " DRAFT ", &stats, unknown, &BTreeMap::new(), open);
            let sight = Sight {
                visible: 0..list.row_count(),
                padding: 0,
            };
            list.rows(&sight, None, &stats, &BTreeMap::new(), &BTreeMap::new())
                .filter_map(|(_, row)| match row {
                    LeftRow::Project { id, .. } => Some(id),
                    LeftRow::EmptyProjects {
                        count: 1,
                        unknown: false,
                    } => Some("fold"),
                    LeftRow::EmptyProjects {
                        count: 2,
                        unknown: true,
                    } => Some("fold of two"),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(false, &none), ["archived", "unknown", "fold"]);
        assert_eq!(ids(true, &none), ["archived", "unknown", "fold", "empty"]);
        // One Magic Context has no chat in folds in with them, and the
        // fold's words then don't say that it has none.
        let no_chat = BTreeSet::from(["unknown".to_owned()]);
        assert_eq!(ids(false, &no_chat), ["archived", "fold of two"]);
        assert_eq!(empty_projects_words(1, false), "1 project with no memories");
        assert_eq!(
            empty_projects_words(2, true),
            "2 projects with no known memories"
        );
    }

    #[test]
    fn the_left_list_marks_failure_and_account_wait_but_not_a_lock() {
        let mut status = memories::dreamer_status("pj-sample")
            .decode(&response!("dreamer-status"))
            .unwrap()
            .data;
        assert!(status.lock.is_some());
        status.tasks[1].failures_in_a_row = 0;
        assert!(
            project_attention(&status),
            "a last failure alone marks the project"
        );
        status.tasks[1].last = None;
        assert!(
            !project_attention(&status),
            "a lock alone does not mark the project"
        );
        status.tasks[0].waiting_until = Some(1_700_000_000_000);
        assert!(
            project_attention(&status),
            "an account wait marks the project"
        );
        status.tasks[0].waiting_until = None;
        status.tasks[0].failures_in_a_row = 2;
        assert!(
            project_attention(&status),
            "successive failures mark the project"
        );
    }

    #[test]
    fn long_lists_index_only_rows_in_or_near_sight() {
        let listing: Listing = serde_json::from_value(json!({
            "workspaces": (0..8).map(|n| json!({"workspaceId": n.to_string(), "name": format!("Workspace {n}")})).collect::<Vec<_>>(),
            "projects": (0..40).map(|n| json!({"projectId":n.to_string(), "workspaceId": (n / 5).to_string(), "name": format!("Project {n:02}")})).collect::<Vec<_>>()
        })).unwrap();
        let left = LeftList::new(
            &listing,
            "",
            &BTreeMap::new(),
            &BTreeSet::new(),
            &BTreeMap::new(),
            false,
        );
        assert_eq!(left.row_count(), 49);
        let sight = Sight {
            visible: 20..23,
            padding: 2,
        };
        let nearby: Vec<_> = left
            .rows(
                &sight,
                None,
                &BTreeMap::new(),
                &BTreeMap::new(),
                &BTreeMap::new(),
            )
            .collect();
        assert_eq!(
            nearby.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
            [18, 19, 20, 21, 22, 23, 24]
        );
        assert_eq!(
            nearby[0].1,
            LeftRow::Project {
                id: "14",
                name: "Project 14",
                memories: None,
                attention: false
            }
        );
        // The same slice-first rule covers histories, observations and other lists.
        let long = (0..500).collect::<Vec<_>>();
        assert_eq!(sight.rows(&long), &[18, 19, 20, 21, 22, 23, 24]);
        assert_eq!(
            Sight {
                visible: 498..501,
                padding: 2
            }
            .rows(&long),
            &[496, 497, 498, 499]
        );
        assert!(
            Sight {
                visible: 501..505,
                padding: 2
            }
            .rows(&long)
            .is_empty()
        );
    }
}
