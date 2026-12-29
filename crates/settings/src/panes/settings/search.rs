//! Finding Settings' pages and settings by their words. A search gives
//! destinations, never controls: each match says where it leads, the
//! parents above it and, where it can be told safely, a few words about
//! its current value. Finding a match changes nothing, and nothing found
//! can be edited, reviewed or discarded from the search itself.
//!
//! Only the words that describe a destination are searched: titles,
//! descriptions, the names of its parents and public identifiers. A
//! setting's value, a list's items, a path, raw JSON and a credential are
//! never searched. A map's key is searched only where the map's keys are
//! known to be models (by the schema's mark or by the map's path, see
//! [`Models::Keys`](crate::wire::settings::Models::Keys)), or, in AI
//! Model Routing, the one module that provides routing, where its top-level
//! `/providers` map names a provider and its top-level `/models` map names
//! a model exactly as the model catalog lists them. No other map's keys
//! are searched, and nothing stored under such a key is either: an account
//! id or a project's id never reaches a search. A map marked `project_ref`
//! is omitted entirely; its settings belong to a selected project's page.
//!
//! Every depth is searched, whatever the switch shows: a match deeper than
//! the switch is revealed where it leads, and the switch stays where it is.
//! A search reads the settings of the window's own scope: what that scope
//! can't change says which scope can, and only the person moves there.

use std::collections::{BTreeMap, BTreeSet};

use super::Page;
use super::navigation::Anchor;
use super::words;
use crate::input::SendKey;
use crate::wire::settings::Level;

mod index;
#[cfg(test)]
mod tests;

pub use index::{AppValues, Catalog, Sources, index, index_visible};

/// The words a search looks for: what was typed without the spaces
/// around it, in lower case. None when nothing is left to look for.
pub fn query(typed: &str) -> Option<String> {
    let query = typed.trim().to_lowercase();
    (!query.is_empty()).then_some(query)
}

/// Where a match leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goal {
    /// A whole page: one of Settings' own pages, or a module's page.
    Page(Page),
    /// One control on the Appearance & input page.
    Control(Control),
    /// One setting, or one entry of a map, of a module, by its pointer
    /// escaped as a JSON pointer.
    Setting { module: String, path: String },
}

/// A control on the Appearance & input page that a search can lead to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Theme,
    Accent,
    AppIcon,
    /// The choice of what one sending key does while a reply runs.
    Key(SendKey),
    Microphone,
}

impl Control {
    fn name(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Accent => "accent",
            Self::AppIcon => "app-icon",
            Self::Key(SendKey::Return) => "return",
            Self::Key(SendKey::Command) => "command-return",
            Self::Key(SendKey::Option) => "option-return",
            Self::Microphone => "microphone",
        }
    }
}

impl Goal {
    /// The match as a window holds it while the match is picked, so going
    /// back to the search finds it picked again. A setting is held by its
    /// module and pointer; a module's page by its module alone. One of
    /// Settings' own pages, or a control on one, has no module: its path
    /// names it after a `#`, which no setting's pointer starts with.
    pub fn anchor(&self) -> Anchor {
        let (module, path) = match self {
            Self::Setting { module, path } => (module.clone(), path.clone()),
            Self::Page(Page::Module(id) | Page::Values(id, _)) => (id.clone(), String::new()),
            Self::Page(page) => (String::new(), format!("#{}", page_name(page))),
            Self::Control(control) => (String::new(), format!("#appearance/{}", control.name())),
        };
        Anchor { module, path }
    }
}

fn page_name(page: &Page) -> &'static str {
    match page {
        Page::Appearance => "appearance",
        Page::Safety => "safety",
        Page::Approval => "approval",
        Page::Spending => "spending",
        Page::Setup => "setup",
        Page::ComputerPermissions => "computer-permissions",
        Page::Updates => "updates",
        Page::Module(_) | Page::Values(..) => "module",
        Page::Check(_) => "check",
        Page::Licenses | Page::License { .. } => "licenses",
    }
}

/// Which scopes, by kind, can change a setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Eligible {
    pub everywhere: bool,
    pub workspace: bool,
    pub project: bool,
}

impl Eligible {
    /// Whether `level` is a scope of a kind that can change the setting.
    pub fn allows(self, level: &Level) -> bool {
        match level {
            Level::User => self.everywhere,
            Level::Workspace(_) => self.workspace,
            Level::Project(_) => self.project,
        }
    }
}

/// Whether the window's scope can change what a match leads to, and if
/// not, which scope can.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The window's scope changes it, or it isn't a module's setting.
    Here,
    /// Only Everywhere changes it. The match opens there only when the
    /// person follows its link to Everywhere.
    Everywhere,
    /// Other scopes change it: `why` names them, and the match opens only
    /// once the person has picked one of the `eligible` scopes.
    Choose {
        why: &'static str,
        eligible: Eligible,
    },
    /// No scope can change it here: only why.
    Nowhere(&'static str),
}

/// One match: what it is called, its parents from the page down, where it
/// leads, and whether the window's scope can change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub title: String,
    pub trail: Vec<String>,
    pub goal: Goal,
    pub reach: Reach,
    /// A few words about its current value at the window's scope, only
    /// where they can be told without showing what the person stored: a
    /// switch's state, a declared choice's name, a number, or how many
    /// items or keys it holds. None otherwise.
    pub summary: Option<String>,
}

/// What a search could not look through yet, or at all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Coverage {
    /// The module list couldn't be read, and why: only Settings' own
    /// pages are searched.
    pub unavailable: Option<String>,
    /// Some settings are still being read, so more may match.
    pub reading: bool,
    /// Some settings couldn't be read, so some matches may be missing.
    pub incomplete: bool,
    /// The model catalog couldn't be read, so provider and model names
    /// weren't checked.
    pub names_unchecked: bool,
}

/// What a search found for the words typed, and what it needs read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Results {
    pub found: Vec<Found>,
    pub coverage: Coverage,
    /// The modules whose settings at the window's scope the search needs
    /// read to search them fully.
    pub wanted: BTreeSet<String>,
}

impl Results {
    /// The lines the search page shows over its matches, or in their
    /// place: why the matches may be incomplete, and that nothing matches
    /// only when everything was searched.
    pub fn notes(&self) -> Vec<String> {
        let coverage = &self.coverage;
        let mut lines = Vec::new();
        if let Some(why) = &coverage.unavailable {
            lines.push(format!("{} {why}", words::SEARCH_UNAVAILABLE));
        }
        if coverage.reading {
            lines.push(words::SEARCH_READING.into());
        }
        if coverage.incomplete {
            lines.push(words::SEARCH_INCOMPLETE.into());
        } else if coverage.names_unchecked {
            lines.push(words::SEARCH_NAMES_UNCHECKED.into());
        }
        if lines.is_empty() && self.found.is_empty() {
            lines.push(words::NO_MATCHES.into());
        }
        lines
    }
}

/// One destination with the words it is found by, in lower case.
struct Entry {
    found: Found,
    /// Its title and public identifiers: a match here comes first.
    own: String,
    /// Its description and its parents' names.
    more: String,
    /// The module whose settings must be read before this destination is
    /// known to show: one shown only while another setting has a value.
    pending: Option<String>,
}

impl Entry {
    /// `found` with the words it is found by: its title and `ids`, then
    /// `description` and the names of its parents. The kind of page a
    /// page's match names under its title ("Module") is no parent's name
    /// and isn't searched.
    fn new(found: Found, description: Option<&str>, ids: &[&str], pending: Option<String>) -> Self {
        let own = std::iter::once(found.title.as_str())
            .chain(ids.iter().copied())
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        let parents = match found.goal {
            Goal::Page(_) => String::new(),
            _ => found.trail.join(" / "),
        };
        let more = description
            .into_iter()
            .chain(std::iter::once(parents.as_str()))
            .collect::<Vec<_>>()
            .join("\n")
            .to_lowercase();
        Self {
            found,
            own,
            more,
            pending,
        }
    }
}

/// Every destination a window's search can find, built once for the
/// settings as they are read and searched for each query typed.
pub struct Index {
    entries: Vec<Entry>,
    coverage: Coverage,
    wanted: BTreeSet<String>,
    /// The modules whose settings at the window's scope aren't read, each
    /// with whether reading them failed.
    unread: BTreeMap<String, bool>,
}

impl Index {
    /// The destinations `query` matches: those whose title or identifier
    /// holds it first, then those whose description or parents do, each
    /// group in page order.
    pub fn find(&self, query: &str) -> Results {
        let mut coverage = self.coverage.clone();
        let mut wanted = self.wanted.clone();
        let mut first = Vec::new();
        let mut then = Vec::new();
        for entry in &self.entries {
            let tier = if entry.own.contains(query) {
                &mut first
            } else if entry.more.contains(query) {
                &mut then
            } else {
                continue;
            };
            if let Some(module) = &entry.pending {
                if self.unread.get(module).copied().unwrap_or_default() {
                    coverage.incomplete = true;
                } else {
                    coverage.reading = true;
                    wanted.insert(module.clone());
                }
                continue;
            }
            tier.push(entry.found.clone());
        }
        first.append(&mut then);
        Results {
            found: first,
            coverage,
            wanted,
        }
    }
}
