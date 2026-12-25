//! A new project in an existing workspace whose folder the computer makes:
//! an empty folder, or a clone of a repository from GitHub or from a public
//! address. These are the rules the Projects form follows for it, apart from
//! drawing: what the Start with choice offers ([`StartWith`]), which folder
//! names ([`name`]) and addresses ([`address`]) may be sent, the GitHub
//! picker's reads ([`vault`]) and GitHub's requests to wait ([`cooldown`]),
//! the workspace folder a new folder goes in ([`root`]), what the form holds
//! and what each answer leaves it with ([`draft`]), how a started job is
//! followed to its end ([`jobs`]), and the words for its progress
//! ([`progress`]).
//!
//! Nothing here sends or reads. The app hands in what it holds and what came
//! back, and sends what these rules return, each once.
//!
//! The form that makes a new workspace with its first project keeps its own
//! folder choice and its "This project has no folder" tick: none of this
//! applies to it ([`start_choices`]).

use std::fmt;

pub mod address;
pub mod cooldown;
pub mod draft;
pub mod jobs;
pub mod name;
pub mod progress;
pub mod root;
pub mod vault;

use crate::wire::projects::folder_jobs::Source;

use self::address::Address;

/// What a new project in an existing workspace starts with, as the form's
/// Start with choice lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartWith {
    /// A folder that is already there, registered as the form always has.
    ExistingFolder,
    /// A new, empty folder the computer makes.
    NewEmptyFolder,
    /// A clone of a repository chosen from a GitHub account connected to
    /// this computer's vault.
    GithubRepository,
    /// A clone of a public repository at an `https://` address.
    PublicAddress,
    /// No folder, ever: the project is made without one, as before.
    NoFolder,
}

impl StartWith {
    /// In the order the choice lists them: the existing folder first and
    /// the project with no folder last, after a rule.
    pub const ALL: [Self; 5] = [
        Self::ExistingFolder,
        Self::NewEmptyFolder,
        Self::GithubRepository,
        Self::PublicAddress,
        Self::NoFolder,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ExistingFolder => "Existing folder",
            Self::NewEmptyFolder => "New empty folder",
            Self::GithubRepository => "GitHub repository",
            Self::PublicAddress => "Public HTTPS address",
            Self::NoFolder => "No folder",
        }
    }

    /// Whether the computer makes the folder, in a job. Only then does the
    /// project's kind wait until it is added ([`KIND_AFTER`]); an existing
    /// folder and no folder choose their kind as they always have.
    pub fn makes_folder(self) -> bool {
        matches!(
            self,
            Self::NewEmptyFolder | Self::GithubRepository | Self::PublicAddress
        )
    }

    /// Whether the menu draws a rule above this choice.
    pub fn after_rule(self) -> bool {
        self == Self::NoFolder
    }
}

/// The form a project is added from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A new workspace with its first project.
    NewWorkspace,
    /// A new project in a workspace that is already there.
    ExistingWorkspace,
}

/// The choices the form's Start with lists, in order. The new workspace's
/// form has no Start with: its first project keeps the folder choice and
/// the no-folder tick it always had, and starts no folder job.
pub fn start_choices(form: Form) -> &'static [StartWith] {
    match form {
        Form::NewWorkspace => &[],
        Form::ExistingWorkspace => &StartWith::ALL,
    }
}

/// What Start with shows when the form opens.
pub const FIRST: StartWith = StartWith::ExistingFolder;

/// The label beside the choice.
pub const START_WITH: &str = "Start with";

/// The Kind row of a project whose folder the computer makes: no kind is
/// sent with it, and the person chooses one once it is added.
pub const KIND_AFTER: &str = super::paired::KIND_LATER;

/// What a new folder holds, ready to send: only a name the rules allow and
/// an address that passed [`address::check`] get this far.
#[derive(Clone, PartialEq, Eq)]
pub enum NewSource {
    Empty,
    /// A repository `owner/name` through the GitHub account connected as
    /// `installation_id`. Nothing else about the account or the repository
    /// is sent.
    Github {
        installation_id: u64,
        repository: String,
    },
    Address(Address),
}

impl NewSource {
    /// The installation that authorizes a GitHub App clone, if any.
    pub fn installation(&self) -> Option<u64> {
        match self {
            Self::Github {
                installation_id, ..
            } => Some(*installation_id),
            _ => None,
        }
    }

    /// The source as `project.folder_add` sends it.
    pub fn wire(&self) -> Source<'_> {
        match self {
            Self::Empty => Source::Empty,
            Self::Github {
                installation_id,
                repository,
            } => Source::Github {
                installation_id: *installation_id,
                repository,
            },
            Self::Address(address) => Source::Url(address.as_str()),
        }
    }

    /// Whether the folder is a clone of a repository.
    pub fn clones(&self) -> bool {
        !matches!(self, Self::Empty)
    }

    /// The repository a clone is made from, as its progress shows it:
    /// `owner/name` for GitHub, the address as it was checked for a public
    /// clone. `None` for an empty folder, which shows its name instead.
    pub fn repository(&self) -> Option<&str> {
        match self {
            Self::Empty => None,
            Self::Github { repository, .. } => Some(repository),
            Self::Address(address) => Some(address.as_str()),
        }
    }
}

// An address is kept in memory only, so it is never spelled out where a
// value might be printed for a log.
impl fmt::Debug for NewSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("Empty"),
            Self::Github {
                installation_id, ..
            } => write!(f, "Github {{ installation_id: {installation_id}, .. }}"),
            Self::Address(address) => write!(f, "{address:?}"),
        }
    }
}

/// A notice in the form: a bold first line and,
/// where there is more to say, a line under it. `warning` notices are drawn
/// in the warning colours.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub title: String,
    pub body: Option<String>,
    pub warning: bool,
}

impl Note {
    fn warning(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: Some(body.into()),
            warning: true,
        }
    }

    fn plain(title: impl Into<String>, body: Option<String>) -> Self {
        Self {
            title: title.into(),
            body,
            warning: false,
        }
    }
}

/// Where a new folder goes, as its Folder row shows it: the workspace's
/// folder exactly as the computer spells it, then the new name. Paths are
/// never joined through this computer's own rules, which may not be the
/// rules of the computer that makes the folder: the separator between them
/// is the one the workspace folder's own spelling uses, and none when it
/// already ends with one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Destination<'a> {
    pub root: &'a str,
    pub separator: &'static str,
    pub name: &'a str,
}

pub fn destination<'a>(root: &'a str, name: &'a str) -> Destination<'a> {
    let separator = if root.ends_with(['/', '\\']) {
        ""
    } else if root.contains('\\') && !root.contains('/') {
        "\\"
    } else {
        "/"
    };
    Destination {
        root,
        separator,
        name,
    }
}

#[cfg(test)]
mod tests;
