//! Importing from Magic Context 0.49: the sheet that brings a person's chats
//! and project knowledge from the 0.49 plugin's old store into the stack.
//! The old setup is only read and keeps working; each chat picked continues
//! here as a copy, with its whole history, as an Alfonso of its own.
//!
//! The sheet has five steps, each a page of it: what Magic Context's scan
//! found ([`found`]), the chats to bring ([`chats`]), one page per project
//! with its workspace, its head and each Alfonso's name, model and avatar
//! ([`setup`]), a review ([`review`]), and the run Prefrontal makes of it
//! ([`run`]). Nothing is made before the one press on Import ([`launch`]),
//! which also installs the programs the chats run in when CortexKit can
//! ([`programs`]). Where a Fonso has no model to start on, its project's page
//! says why and helps ([`no_model`]). A project can also come with its memories and notes alone
//! ([`memories`]), with their numbers where Magic Context gives them
//! ([`counts`]). A folder that can't be a project as it stands goes into
//! another one ([`places`]).
//! The app draws the pages (`src/dialog/import049/`) and runs the calls.

use std::collections::BTreeMap;

use chrono::Datelike;
use subc_client_rs::CatalogList;

use crate::clock::Zone;
use crate::wire::fleet::Fleet;
use crate::wire::mc_import::{OH_MY_PI, OPENCODE2, PI};
use crate::wire::projects::Listing;

pub mod chats;
pub mod counts;
pub mod found;
pub mod gone;
pub mod launch;
pub mod memories;
pub mod no_model;
pub mod places;
pub mod programs;
pub mod review;
pub mod run;
pub mod setup;

#[cfg(test)]
mod tests;

pub use crate::wire::import_run::ChatRef;

pub const TITLE: &str = "Import from Magic Context 0.49";
/// Where Settings and the Projects place offer the sheet.
pub const OPEN: &str = "Import from Magic Context 0.49\u{2026}";
pub const SUBTITLE: &str = "Your old setup keeps working. Each chat you bring continues here as a copy, with its whole history.";
pub const WIDTH: f32 = 1040.;

pub const BACK: &str = "Back";
pub const CLOSE: &str = "Close";
pub const DONE: &str = "Done";
pub const TRY_AGAIN: &str = "Try again";
/// On a press that would send something while the app has no connection.
pub const NOT_CONNECTED: &str = "Alfonso isn’t connected to CortexKit right now, so nothing was sent. Try again once it is back.";
pub const OPEN_ALFONSO: &str = "Open";
pub const OPEN_CATALOG: &str = "Open the Catalog";
pub const ANOTHER_AVATAR: &str = "Another avatar";

/// The five steps, as the sheet's head names them.
pub const STEPS: [&str; 5] = ["Found", "Chats", "Projects", "Review", "Import"];

/// Where the sheet stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Found,
    Chats,
    /// One project's page, by its place among the projects picked.
    Project(usize),
    Review,
    Import,
}

impl Stage {
    /// Its place among [`STEPS`].
    pub fn step(self) -> usize {
        match self {
            Self::Found => 0,
            Self::Chats => 1,
            Self::Project(_) => 2,
            Self::Review => 3,
            Self::Import => 4,
        }
    }
}

/// One shortcut the foot names: its keys and what they do.
pub type Hint = (&'static [&'static str], &'static str);

const MOVE: Hint = (&["\u{2191}", "\u{2193}"], "Move");
const NEXT_CONTROL: Hint = (&["Tab"], "Next control");

/// The keys the foot names on each page, before Esc, which the sheet's frame
/// always names last. `menu` is whether a workspace menu is open
/// over a project's page; `row` is what Return does on the run's row that
/// holds the keyboard, when it does anything.
pub fn hints(stage: Stage, menu: bool, row: Option<&'static str>) -> Vec<Hint> {
    match stage {
        Stage::Chats => vec![MOVE, (&["Space"], "Pick"), NEXT_CONTROL],
        Stage::Project(_) if menu => vec![MOVE, (&["Return"], "Pick")],
        Stage::Import => {
            let mut hints = vec![MOVE];
            if let Some(does) = row {
                hints.push((&["Return"], does));
            }
            hints
        }
        Stage::Found | Stage::Project(_) | Stage::Review => vec![NEXT_CONTROL],
    }
}

/// What Esc does on a page: closes the menu open over it, else the sheet.
pub fn escape(menu: bool) -> &'static str {
    if menu { "Close the menu" } else { CLOSE }
}

/// A harness as the sheet names it. OpenCode's two releases are told apart:
/// only OpenCode 2's chats can come.
pub fn harness_words(harness: &str) -> String {
    match harness {
        OPENCODE2 => "OpenCode 2".into(),
        PI => "Pi".into(),
        OH_MY_PI => "Oh My Pi".into(),
        other => crate::model::harness_name(other),
    }
}

/// The harness an imported chat's Alfonso runs on, as routing lists models
/// for it, and the runner that lists them: Thalamus's runner hosts OpenCode 2
/// and Pi chats, and an Oh My Pi chat becomes a Model Runner session.
pub fn runner_of(harness: &str) -> Option<(&'static str, &'static str)> {
    match harness {
        OPENCODE2 => Some(("thalamus-harness", OPENCODE2)),
        PI => Some(("thalamus-harness", PI)),
        OH_MY_PI => Some(("broca", "broca")),
        _ => None,
    }
}

/// The chooser names the source chat. The setup and review describe where
/// it will continue, which can be a different program.
fn continues_in(source: &str) -> String {
    harness_words(runner_of(source).map_or(source, |(_, program)| program))
}

/// Whether the module in `catalog` that `which` names by its id declares
/// `capability`.
fn declares(catalog: &CatalogList, which: impl Fn(&str) -> bool, capability: &str) -> bool {
    catalog
        .modules
        .iter()
        .filter(|module| which(&module.module_id))
        .filter_map(|module| module.capabilities.as_ref())
        .any(|held| held.provides.iter().any(|one| one == capability))
}

/// "1 chat", "14 chats": a count with its noun.
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!(
        "{} {}",
        thousands(n as u64),
        if n == 1 { one } else { many }
    )
}

/// A number with a comma between each three digits: "4,380".
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// When a chat was last active: minutes and hours while recent, then
/// "Today", "Yesterday", the days within the week, and its date.
pub fn last_active(now: i64, then: i64, zone: Zone) -> String {
    let minutes = (now - then).max(0) / 60_000;
    let (Some(at), Some(today)) = (zone.at(then), zone.at(now)) else {
        return String::new();
    };
    let days = (today.date_naive() - at.date_naive()).num_days();
    match days {
        0 if minutes < 1 => "Just now".into(),
        0 if minutes < 60 => format!("{minutes} min ago"),
        0 if minutes < 4 * 60 => format!("{} h ago", minutes / 60),
        0 => "Today".into(),
        1 => "Yesterday".into(),
        days if days < 7 && days > 1 => format!("{days} days ago"),
        _ if at.year() == today.year() => at.format("%-d %b").to_string(),
        _ => at.format("%-d %b %Y").to_string(),
    }
}

/// A folder as the person reads it: the home folder as `~`.
pub fn folder_words(folder: &str, home: Option<&str>) -> String {
    match home.map(|home| home.trim_end_matches(['/', '\\'])) {
        Some(home) if !home.is_empty() && folder == home => "~".into(),
        Some(home) if !home.is_empty() => folder
            .strip_prefix(home)
            .filter(|rest| rest.starts_with(['/', '\\']))
            .map_or_else(|| folder.to_owned(), |rest| format!("~{rest}")),
        _ => folder.to_owned(),
    }
}

/// A folder's last part, which names a project made for it.
pub fn folder_name(folder: &str) -> String {
    folder
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|name| !name.is_empty())
        .unwrap_or(folder)
        .to_owned()
}

/// Whether `folder` is `root` or lies inside it, by the rules of the system
/// the paths are from.
fn inside(folder: &str, root: &str) -> bool {
    // No project holds a whole disk.
    crate::paths::depth_of(root, folder).is_some() && !root.trim_end_matches(['/', '\\']).is_empty()
}

/// A project the registry lists, with whom the fleet says heads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownProject {
    pub id: String,
    pub name: String,
    pub workspace: Option<String>,
    pub roots: Vec<String>,
    /// The name of the project's head, when it has one.
    pub head: Option<String>,
}

impl KnownProject {
    /// The project's folder that holds `folder` most closely.
    pub fn root_of(&self, folder: &str) -> Option<&str> {
        self.roots
            .iter()
            .filter(|root| inside(folder, root))
            .max_by_key(|root| root.len())
            .map(String::as_str)
    }
}

/// A workspace the registry lists, with how many projects sit in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownWorkspace {
    pub id: String,
    pub name: String,
    pub projects: usize,
}

/// What the app knows besides the scan: the projects and workspaces the
/// registry lists, the fleet's Alfonsos by id, and the home folder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Known {
    pub projects: Vec<KnownProject>,
    pub workspaces: Vec<KnownWorkspace>,
    pub agents: BTreeMap<String, String>,
    pub home: Option<String>,
}

impl Known {
    /// Reads the registry's listing and the fleet: a project's head is the
    /// one the Projects place shows ([`super::projects::tree`]).
    pub fn read(listing: Option<&Listing>, fleet: &Fleet, home: Option<String>) -> Self {
        let projects: Vec<_> = listing
            .and_then(|listing| listing.projects.as_ref())
            .into_iter()
            .flatten()
            .filter_map(|project| {
                Some(KnownProject {
                    id: project.id()?.to_owned(),
                    name: project.name.clone(),
                    workspace: project.workspace_id.clone().filter(|id| !id.is_empty()),
                    roots: super::projects::folders(project)
                        .into_iter()
                        .map(|folder| folder.path.to_owned())
                        .collect(),
                    head: super::projects::tree(fleet, project)
                        .and_then(|tree| tree.head)
                        .map(|head| head.display_name.clone()),
                })
            })
            .collect();
        let workspaces = listing
            .and_then(|listing| listing.workspaces.as_ref())
            .into_iter()
            .flatten()
            .filter_map(|space| {
                let id = space.workspace_id.clone().filter(|id| !id.is_empty())?;
                Some(KnownWorkspace {
                    projects: projects
                        .iter()
                        .filter(|project| project.workspace.as_deref() == Some(id.as_str()))
                        .count(),
                    name: space.name.clone(),
                    id,
                })
            })
            .collect();
        let agents = fleet
            .agents
            .values()
            .map(|agent| (agent.agent_id.clone(), agent.display_name.clone()))
            .collect();
        Self {
            projects,
            workspaces,
            agents,
            home,
        }
    }

    /// The project a chat's folder belongs to: the one whose folder holds
    /// it most closely.
    pub fn project_of(&self, folder: &str) -> Option<&KnownProject> {
        self.projects
            .iter()
            .filter_map(|project| {
                let root = project.root_of(folder)?;
                Some((root.len(), project))
            })
            .max_by_key(|(length, _)| *length)
            .map(|(_, project)| project)
    }

    pub fn project(&self, id: &str) -> Option<&KnownProject> {
        self.projects.iter().find(|project| project.id == id)
    }

    pub fn workspace(&self, id: &str) -> Option<&KnownWorkspace> {
        self.workspaces.iter().find(|space| space.id == id)
    }
}
