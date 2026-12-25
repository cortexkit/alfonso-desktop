//! The folder picker of an Alfonso a paired computer holds, the Add path of
//! the holder's Folders row: the folder browser (`details_dialog::
//! folder_browser`) opened on the holding computer, with what the picker
//! adds to it: where it was opened and whether that still stands, the
//! holder's workspace folder first on its first page, and when its one Add
//! may go.
//!
//! The browser reads and lists; the picker's Add names the open folder,
//! and only once the holder has listed all of it. While an Add is on its
//! way the person can still move the highlight but opens nothing, and a
//! refusal of the Add stays only as long as the folder it was for shows.
//!
//! Once the holder stops sharing its folders, or the link or binding the
//! picker was opened on is replaced, the picker ends: everything it showed
//! is cleared and it reads and adds nothing more, even when access comes
//! back, until it is opened again. A move to another computer ends it too,
//! keeping what it showed in sight.

use std::time::Instant;

use super::super::elsewhere::ANOTHER_COMPUTER;
use super::super::folder_browser::{Browser, Kind, Listed, Load, Row, View};
use super::super::remote_actions::{Offer, Pair};
use super::super::shown_source::ComputerLink;
use crate::wire::folder_browse::{self as wire, Failure, Page, Place};
use crate::wire::projects::{self, Listing, Project};

/// The picker's title.
pub fn title(computer: &str) -> String {
    format!("Add a folder on {computer}")
}

/// The line under the title.
pub fn subtitle(agent: &str, project: &str) -> String {
    format!("For {agent}\u{2019}s project, {project}")
}

/// What the first page says under its list.
pub fn open_one(project: &str) -> String {
    format!("Open the folder you want to add to {project}.")
}

/// Add while no folder is open, or none can be named.
pub const ADD_FOLDER: &str = "Add folder";
/// Add while its change is on its way.
pub const ADDING: &str = "Adding\u{2026}";

/// Add for the open folder `name`.
pub fn add(name: &str) -> String {
    format!("Add {name}")
}

/// The holder stopped sharing its folders with this computer.
pub fn not_shared(computer: &str) -> String {
    format!("{computer} no longer shares its folders with this computer.")
}

/// The link to the holder was replaced: nothing this picker read or may
/// read counts on the new one.
pub fn reconnected(computer: &str) -> String {
    format!("The connection to {computer} changed. Open the folder picker again.")
}

/// The Alfonso is held somewhere else now.
pub fn moved(agent: &str, to: &str) -> String {
    format!("{agent} moved to {to}. Close the picker and reopen {agent}\u{2019}s details.")
}

/// Where an Alfonso that moved to this computer is.
pub const THIS_COMPUTER: &str = "this computer";

/// What the Folders row's disabled Add folder… says to assistive
/// technology, when its reason has no visible line of its own.
pub fn no_access(computer: &str) -> String {
    format!("{computer} doesn\u{2019}t share folder access with this computer.")
}

/// The same, while the holder's offers on its link aren't known yet.
pub fn checking(computer: &str) -> String {
    format!("Checking folder access on {computer}\u{2026}")
}

/// The same, while a folder change of the project is on its way.
pub const IN_PROGRESS: &str = "A folder change is in progress.";

/// The words for a refused Add. A folder that belongs to another project
/// names it, from the holder's own registry, when it can.
pub fn refusal(
    failure: &projects::Failure,
    registry: Option<&Listing>,
    project: &str,
    computer: &str,
) -> String {
    let owner = |owner: Option<&str>| {
        owner
            .and_then(|id| registry?.project(id))
            .filter(|owner| !owner.name.is_empty())
            .map(|owner| owner.name.clone())
    };
    match failure {
        projects::Failure::RootConflict(id) => match owner(id.as_deref()) {
            Some(name) => {
                format!("This folder belongs to the project {name}. Choose another folder.")
            }
            None => "This folder belongs to another project. Choose another folder.".into(),
        },
        projects::Failure::Refusal(code) if code == "root_conflict" => {
            "This folder belongs to another project. Choose another folder.".into()
        }
        projects::Failure::Refusal(code) if code == "repository_owned" => {
            "Another project already uses this repository. Choose another folder.".into()
        }
        projects::Failure::Refusal(code) if code == "not_found" => {
            format!("{project} is no longer on {computer}.")
        }
        failure => super::refusal_on(failure, registry, true).into_owned(),
    }
}

/// A module's refusal of an Add, typed as the Folders row types one: a
/// folder another project owns names that project when the refusal does.
pub fn add_failure(code: &str, detail: Option<&serde_json::Value>) -> projects::Failure {
    if code == "root_conflict" {
        let owner = detail
            .and_then(|detail| detail.get("project_id"))
            .and_then(serde_json::Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        return projects::Failure::RootConflict(owner);
    }
    projects::Failure::Refusal(code.to_owned())
}

/// Where the picker was opened: what every answer it takes, every read it
/// sends and its Add must still find.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    /// The holding computer, with its computer link generation then.
    pub at: ComputerLink,
    /// That computer's name as the details showed it then, which the
    /// picker keeps in its title wherever the Alfonso goes.
    pub computer: String,
    /// The agent binding the Alfonso was read through then.
    pub binding: u64,
    /// The project the folder is added to.
    pub project: String,
}

/// Who holds the Alfonso now, as the app reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holding<'a> {
    /// A paired computer, read through `binding`, over its computer link
    /// `link` when it has one now.
    Paired {
        pair: &'a Pair,
        name: Option<&'a str>,
        binding: u64,
        link: Option<u64>,
    },
    /// This computer.
    Here,
    /// No computer that can be named.
    Unknown,
}

/// Whether what the picker shows still stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The same holder, link, binding and permission as at its opening.
    Current,
    /// Something it needs isn't known yet: nothing is read or added.
    Checking,
    /// The holder no longer shares its folders with this computer.
    Lost,
    /// The holder is reached over another link or binding now.
    Reconnected,
    /// Another computer holds the Alfonso now, by the name to give it.
    Moved(String),
}

impl Standing {
    /// Whether the picker may read and add.
    pub fn current(&self) -> bool {
        *self == Self::Current
    }

    /// The words that take the list's place, when it no longer stands.
    pub fn words(&self, agent: &str, computer: &str) -> Option<String> {
        match self {
            Self::Current | Self::Checking => None,
            Self::Lost => Some(not_shared(computer)),
            Self::Reconnected => Some(reconnected(computer)),
            Self::Moved(to) => Some(moved(agent, to)),
        }
    }
}

impl Origin {
    /// What stands of the picker, with the Alfonso held as `now` says and
    /// the holder's offer of its folders on its current link `browse`.
    pub fn standing(&self, now: Holding<'_>, browse: Offer) -> Standing {
        match now {
            Holding::Here => return Standing::Moved(THIS_COMPUTER.into()),
            // The holder can no longer be named: its link went, and any it
            // gets later is another one.
            Holding::Unknown => return Standing::Reconnected,
            Holding::Paired {
                pair,
                name,
                binding,
                link,
            } => {
                if pair.fingerprint != self.at.pair.fingerprint
                    || pair.member != self.at.pair.member
                {
                    let name = name.filter(|name| !name.trim().is_empty());
                    return Standing::Moved(name.unwrap_or(ANOTHER_COMPUTER).into());
                }
                if *pair != self.at.pair
                    || binding != self.binding
                    || link != Some(self.at.generation)
                {
                    return Standing::Reconnected;
                }
            }
        }
        match browse {
            Offer::Shared => Standing::Current,
            Offer::Absent => Standing::Lost,
            Offer::Unknown => Standing::Checking,
        }
    }
}

/// The holder's workspace folder for `project`: the root of the project's
/// workspace in the holder's own registry, while that root is approved.
pub fn workspace_row(registry: &Listing, project: &str) -> Option<Row> {
    let workspace_id = registry.project(project)?.workspace_id.as_deref()?;
    let workspace = registry
        .workspaces
        .as_ref()?
        .iter()
        .find(|workspace| workspace.workspace_id.as_deref() == Some(workspace_id))?;
    let root = workspace
        .root
        .clone()
        .flatten()
        .filter(|root| !root.is_empty())?;
    let approved = workspace
        .approval
        .as_ref()
        .is_some_and(|approval| approval.state == projects::ApprovalState::Approved);
    approved.then(|| Row {
        name: workspace.name.clone(),
        opens_name: workspace.name.clone(),
        path: root.clone(),
        opens: root,
        kind: Kind::Workspace,
    })
}

/// Why the picker no longer reads or adds, whatever comes back later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The holder stopped sharing its folders, or the link or binding the
    /// picker was opened on was replaced: nothing it showed is kept.
    Cleared,
    /// The Alfonso moved to the computer named: what the picker showed
    /// stays in sight, and nothing in it acts.
    Moved(String),
}

/// An Add on its way to the holder, by the folder and the page that
/// showed it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adding {
    pub path: String,
    pub visit: u64,
    pub attempt: String,
}

/// The picker. Where a method takes the holder's registry `registry` and a
/// `project`, the first page puts that project's workspace folder from the
/// registry before the holder's places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picker {
    pub origin: Origin,
    /// What the picker lists and reads, and where the person is in it.
    browser: Browser,
    /// What the picker stood on no longer holds; see [`Ended`].
    ended: Option<Ended>,
    adding: Option<Adding>,
    /// The holder's refusal of the last Add.
    refused: Option<projects::Failure>,
}

impl Picker {
    /// A picker opened at `origin`: its first page waits to be read.
    pub fn new(origin: Origin) -> Self {
        Self {
            origin,
            browser: Browser::default(),
            ended: None,
            adding: None,
            refused: None,
        }
    }

    /// What the picker lists and reads, and where the person is in it.
    pub fn browser(&self) -> &Browser {
        &self.browser
    }

    /// Why the picker ended, once it has.
    pub fn ended(&self) -> Option<&Ended> {
        self.ended.as_ref()
    }

    /// What stands of the picker, given what stands of its holder `now`. An
    /// ended picker never stands again: once cleared it says its holder no
    /// longer shares its folders while that holds, and otherwise that the
    /// connection changed; once moved it keeps saying where the Alfonso
    /// went, until it has to be cleared.
    pub fn standing(&self, now: Standing) -> Standing {
        match (&self.ended, now) {
            (None, now) => now,
            (Some(Ended::Cleared), now @ (Standing::Lost | Standing::Moved(_))) => now,
            (Some(Ended::Cleared), _) => Standing::Reconnected,
            (Some(Ended::Moved(_)), now @ (Standing::Lost | Standing::Reconnected)) => now,
            (Some(Ended::Moved(_)), Standing::Moved(to)) => Standing::Moved(to),
            (Some(Ended::Moved(to)), Standing::Current | Standing::Checking) => {
                Standing::Moved(to.clone())
            }
        }
    }

    /// Whether [`Picker::settle`] would change the picker for `now`, asked
    /// before taking the picker to change it, so a picker already ended is
    /// never written again.
    pub fn settles(&self, now: &Standing) -> bool {
        match now {
            Standing::Lost | Standing::Reconnected => self.ended != Some(Ended::Cleared),
            Standing::Moved(_) => self.ended.is_none(),
            Standing::Current | Standing::Checking => false,
        }
    }

    /// Ends the picker once what it stands on, `now`, no longer holds: a
    /// lost permission or a replaced link or binding clears everything it
    /// showed (the folder, its crumbs and rows, the highlight, a typed name
    /// and a refused Add); a move keeps them in sight. Either way a read on
    /// its way is dropped, and a press drawn before counts no more. Returns
    /// whether the picker changed.
    pub fn settle(&mut self, now: &Standing) -> bool {
        if !self.settles(now) {
            return false;
        }
        match now {
            Standing::Moved(to) => {
                self.browser.freeze();
                self.ended = Some(Ended::Moved(to.clone()));
            }
            _ => {
                self.browser.clear();
                self.refused = None;
                self.ended = Some(Ended::Cleared);
            }
        }
        true
    }

    pub fn view(&self) -> &View {
        self.browser.view()
    }

    /// The view's number: a press drawn for one counts only while it shows.
    pub fn visit(&self) -> u64 {
        self.browser.visit()
    }

    /// The holder refused a read as no longer shared.
    pub fn lost(&self) -> bool {
        self.browser.lost()
    }

    pub fn adding(&self) -> Option<&Adding> {
        self.adding.as_ref()
    }

    pub fn refused(&self) -> Option<&projects::Failure> {
        self.refused.as_ref()
    }

    /// The read the picker needs next; none while one is on its way, or
    /// when nothing waits.
    pub fn due(&self) -> Option<wire::Request> {
        self.browser.due()
    }

    /// The read the picker needs next is on its way: the number its answer
    /// must bring back, and the request.
    pub fn start(&mut self) -> Option<(u64, wire::Request)> {
        self.browser.start()
    }

    /// The answer to the first page's read numbered `request`. Returns
    /// whether it landed.
    pub fn finish_places(&mut self, request: u64, result: Result<Vec<Place>, Failure>) -> bool {
        self.browser.finish_places(request, result)
    }

    /// The answer to the folder read numbered `request`. Returns whether
    /// the highlight moved with it, to a row a typed name was seeking, as
    /// `Some(moved)` when it landed.
    pub fn finish_page(&mut self, request: u64, result: Result<Page, Failure>) -> Option<bool> {
        self.browser.finish_page(request, result)
    }

    /// Whether a read is on its way.
    pub fn read_on_its_way(&self) -> bool {
        self.browser.read_on_its_way()
    }

    /// Drops the read on its way, whose answer can't land while another
    /// dialog covers the picker; see [`Browser::retire_read`]. Returns
    /// whether a read was dropped.
    pub fn retire_read(&mut self) -> bool {
        self.browser.retire_read()
    }

    /// The row the first page puts before the holder's places: the
    /// workspace folder of `project` in the holder's registry `registry`,
    /// while the first page is read. No other view has a place for it.
    pub fn lead(&self, registry: Option<&Listing>, project: &str) -> Option<Row> {
        if !matches!(self.browser.view(), View::Places(Load::Read(_))) {
            return None;
        }
        registry.and_then(|registry| workspace_row(registry, project))
    }

    /// The open folder the holder has listed all of, by its name and
    /// canonical path: the only folder Add may name.
    pub fn complete(&self) -> Option<&Listed> {
        self.browser.complete()
    }

    /// Whether the person may open another view now: not while an Add is
    /// on its way, whose folder must stay the one shown.
    fn may_open(&self) -> bool {
        self.adding.is_none()
    }

    /// After a move that may have shown another view: a refused Add was
    /// for the folder shown before, so its refusal goes. Returns `shown`.
    fn moved(&mut self, shown: bool) -> bool {
        if shown {
            self.refused = None;
        }
        shown
    }

    /// Opens the row whose path is `path` among the rows shown now.
    /// Returns whether it opened.
    pub fn open(&mut self, registry: Option<&Listing>, project: &str, path: &str) -> bool {
        let lead = self.lead(registry, project);
        let shown = self.may_open() && self.browser.open(lead.as_ref(), path);
        self.moved(shown)
    }

    /// Opens the highlighted row. Returns whether it opened.
    pub fn open_highlighted(&mut self, registry: Option<&Listing>, project: &str) -> bool {
        let lead = self.lead(registry, project);
        let shown = self.may_open() && self.browser.open_highlighted(lead.as_ref());
        self.moved(shown)
    }

    /// Opens the crumb at `index` of the browser's crumbs; none for the
    /// holder's own, the first page. Returns whether the view changed.
    pub fn open_crumb(&mut self, index: Option<usize>) -> bool {
        let shown = self.may_open() && self.browser.open_crumb(index);
        self.moved(shown)
    }

    /// Goes up a folder: to the one above the open folder, or from a
    /// drive's root to the first page. Returns whether the view changed.
    pub fn up(&mut self) -> bool {
        let shown = self.may_open() && self.browser.up();
        self.moved(shown)
    }

    /// Reads the view again after a read that failed, from the start: a
    /// folder from its first page. Returns whether a read is due again.
    pub fn retry(&mut self) -> bool {
        self.may_open() && self.browser.retry()
    }

    /// Moves the highlight `by` rows through the rows shown now, from the
    /// first or the last row when none is highlighted. Returns the row
    /// highlighted now.
    pub fn step(&mut self, registry: Option<&Listing>, project: &str, by: i32) -> Option<&str> {
        let lead = self.lead(registry, project);
        self.browser.step(lead.as_ref(), by)
    }

    /// Highlights the row whose path is `path`, as a press on it does
    /// before it opens it.
    pub fn highlight_row(&mut self, path: &str) {
        self.browser.highlight_row(path);
    }

    /// Takes the typed `text` at `now` toward the name being typed, and
    /// highlights the first row whose name starts with it. Returns whether
    /// the highlight moved.
    pub fn typed(
        &mut self,
        registry: Option<&Listing>,
        project: &str,
        text: &str,
        now: Instant,
    ) -> bool {
        let lead = self.lead(registry, project);
        self.browser.typed(lead.as_ref(), text, now)
    }

    /// What Add would add for `project`, as the holder's registry lists it,
    /// with the view's number: the open folder, listed whole, not one of
    /// the project's folders already, while the project takes folders and
    /// no Add is on its way. Any other check is the caller's.
    pub fn addable(&self, project: Option<&Project>) -> Option<(&str, u64)> {
        if self.adding.is_some()
            || self.browser.lost()
            || self.ended.is_some()
            || self.refused.as_ref().is_some_and(about_the_folder)
        {
            return None;
        }
        let listed = self.browser.complete()?;
        let project = project.filter(|project| !project.without_folder())?;
        let roots = project.roots.as_deref()?;
        (!roots.contains(&listed.path)).then_some((listed.path.as_str(), self.browser.visit()))
    }

    /// The words Add shows.
    pub fn add_label(&self) -> String {
        if self.adding.is_some() {
            return ADDING.into();
        }
        let open = match self.browser.view() {
            View::Folder(open) => open.listed.as_deref(),
            View::Places(_) => None,
        };
        match open {
            Some(listed) if !listed.name.is_empty() => add(&listed.name),
            _ => ADD_FOLDER.into(),
        }
    }

    /// The Add of the folder at `path`, shown on the view numbered
    /// `visit`, is on its way as `attempt`.
    pub fn start_adding(&mut self, path: &str, visit: u64, attempt: &str) {
        self.adding = Some(Adding {
            path: path.to_owned(),
            visit,
            attempt: attempt.to_owned(),
        });
        self.refused = None;
    }

    /// The Add sent as `attempt` ended without making the change: refused
    /// as `failure`, or never sent for none. Returns whether it was the Add
    /// on its way.
    pub fn add_ended(&mut self, attempt: &str, failure: Option<projects::Failure>) -> bool {
        if self
            .adding
            .take_if(|adding| adding.attempt == attempt)
            .is_none()
        {
            return false;
        }
        self.refused = failure;
        true
    }

    /// The read on its way, by its number, for a test that answers it late.
    #[cfg(any(test, feature = "test-support"))]
    pub fn asked_request(&self) -> Option<u64> {
        self.browser.asked_request()
    }

    /// The highlighted row's path, for a test.
    #[cfg(any(test, feature = "test-support"))]
    pub fn highlight(&self) -> Option<&str> {
        self.browser.highlight()
    }

    /// The crumbs after the holder's name, for a test.
    #[cfg(any(test, feature = "test-support"))]
    pub fn crumbs(&self) -> Vec<wire::Named> {
        self.browser.crumbs()
    }

    /// The open folder's path as the picker shows it, for a test.
    #[cfg(any(test, feature = "test-support"))]
    pub fn shown_path(&self) -> Option<&str> {
        self.browser.shown_path()
    }

    /// The rows shown now, with the holder's registry `registry` for
    /// `project`, for a test.
    #[cfg(any(test, feature = "test-support"))]
    pub fn rows(&self, registry: Option<&Listing>, project: &str) -> Vec<Row> {
        self.browser.rows(self.lead(registry, project).as_ref())
    }

    /// Where the row whose path is `path` stands among the rows shown now,
    /// with the holder's registry `registry` for `project`, for a test.
    #[cfg(any(test, feature = "test-support"))]
    pub fn position(&self, registry: Option<&Listing>, project: &str, path: &str) -> Option<usize> {
        self.browser
            .position(self.lead(registry, project).as_ref(), path)
    }
}

/// Whether a refused Add was refused for the folder itself, so the same
/// folder would be refused again: another project's folder or repository,
/// a project or folder that is gone, or one it can never take. A refusal
/// of the confirmation, or a busy holder, leaves Add to press again.
fn about_the_folder(failure: &projects::Failure) -> bool {
    match failure {
        projects::Failure::RootConflict(_) => true,
        projects::Failure::Refusal(code) => matches!(
            code.as_str(),
            "root_conflict"
                | "repository_owned"
                | "not_found"
                | "project_unknown"
                | "project_rootless"
                | "root_not_found"
                | "not_a_directory"
                | "not_absolute"
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
