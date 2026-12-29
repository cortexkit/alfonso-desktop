//! The sandbox a program runs in: the ones this computer offers, the one
//! picked with its folders, and the words for them.
//!
//! What this computer offers comes from the adapter that runs the programs
//! ([`crate::wire::mcp_adapter::Choices`]), never from the system this app
//! runs on. [`Offered`] holds the newest answer; until there is one, nothing
//! may be saved, and an answer that is missing never reads as "no sandbox".
//!
//! [`Sandbox`] is what is picked. Only the person's press changes it
//! ([`Sandbox::choose`]), apart from the first pick of a new program, which
//! the first readable answer makes ([`Offered::first_pick`]). Until the person
//! has picked one, that first pick is made again when the program typed
//! becomes one that needs another ([`Container`]). A picked sandbox that stops
//! being available stays picked, and holds the save back until the person
//! picks another.
//!
//! The page that changes a sandbox works on a copy of it and puts it back on
//! Done, so Cancel leaves everything as it was.

use super::container::{Container, Engine, Reach};
use super::entry::{folder_ok, same_folder};
use super::{Asked, Latest, Reading};
use crate::wire::mcp_adapter::{Access, Choice, Choices, List};

/// The adapter's reason for a sandbox on a computer whose system has none.
const RUNS_AS_YOU_REASON: &str = "windows_runs_as_you";

/// Why nothing can be reviewed while no sandbox can be read.
pub const UNCHECKED: &str = "Couldn\u{2019}t check which sandboxes this computer offers.";
/// What the form says while no sandbox is picked, which only the person can
/// do once the usual one isn't available.
pub const PICK_ONE: &str = "Choose a sandbox.";
/// On a computer that offers no sandbox: what running without one means.
pub const RUNS_AS_YOU: &str = "This computer doesn\u{2019}t limit the program. It can read and change files and use the internet with your permissions.";
/// On a computer that offers a sandbox: what picking none means.
pub const NO_SANDBOX: &str =
    "The program can read and change files and use the internet with your permissions.";
/// The same for a container that is given something of the computer.
const DOCKER_OPENED: &str =
    "This Docker command gives the server access to parts of your computer.";
const PODMAN_OPENED: &str =
    "This Podman command gives the server access to parts of your computer.";
/// Said once under the two limited sandboxes where one is picked, and once
/// on the review of a program that gets one ([`browser_note`]).
pub const NO_BROWSER: &str = "With a limited sandbox, the program can\u{2019}t open your browser. If it signs in through the browser, it has to run without a sandbox.";
/// A limited sandbox with no folder, on the page that picks folders.
pub const NO_FOLDERS: &str = "No folders selected. The program starts in its temporary folder.";
/// The same where the form and the review show the working folder.
pub const TEMPORARY_FOLDER: &str = "The program starts in its temporary folder.";

/// What the sandbox `access` is called for a program that is `container`.
/// Without a sandbox of ours, a container that is given nothing of the computer
/// still isolates the server. Any other command of Docker or Podman runs as
/// the person, as every program without a sandbox does.
pub fn title_for(access: Access, container: Option<Container>) -> &'static str {
    match container.filter(|container| access == Access::Full && container.apart()) {
        Some(container) => match container.engine {
            Engine::Docker => "Isolated (Docker)",
            Engine::Podman => "Isolated (Podman)",
        },
        None => title(access),
    }
}

/// The line under that choice where the container keeps the server apart, in
/// place of the warning that a program without a sandbox runs as the person
/// ([`Offered::notice`]).
pub fn kept_apart(access: Access, container: Option<Container>) -> Option<&'static str> {
    let container = container.filter(|container| access == Access::Full && container.apart())?;
    Some(match container.engine {
        Engine::Docker => "Docker keeps this server apart from your computer.",
        Engine::Podman => "Podman keeps this server apart from your computer.",
    })
}

/// What a sandbox is called.
pub fn title(access: Access) -> &'static str {
    match access {
        Access::Full => "No sandbox \u{b7} runs as you",
        Access::FoldersInternet => "Write to selected folders \u{b7} internet on",
        Access::FoldersOffline => "Write to selected folders \u{b7} internet off",
    }
}

/// What a program in a limited sandbox can read. None without a sandbox,
/// where the notice says it all ([`Offered::notice`]).
pub fn can_read(access: Access) -> Option<&'static str> {
    access
        .limited()
        .then_some("Everything except keys, logins and CortexKit\u{2019}s data.")
}

/// What a program in a limited sandbox can write to.
pub fn can_write(access: Access, folders: &[String]) -> Option<String> {
    access.limited().then(|| {
        if folders.is_empty() {
            "Its temporary folder and package cache only.".to_owned()
        } else {
            format!(
                "{}, its temporary folder and its package cache.",
                folders.join(", ")
            )
        }
    })
}

/// What a program in a limited sandbox can do on the internet.
pub fn internet(access: Access) -> Option<&'static str> {
    match access {
        Access::Full => None,
        Access::FoldersInternet => {
            Some("On. The program can send files it reads over the internet.")
        }
        Access::FoldersOffline => Some("Off. The program can\u{2019}t connect to the internet."),
    }
}

/// The review's line about the browser, for a program in a limited sandbox.
pub fn browser_note(access: Access) -> Option<&'static str> {
    access.limited().then_some(NO_BROWSER)
}

/// Why a sandbox isn't available, by the adapter's code for it. A code this
/// app doesn't know, or none, gets the general sentence.
pub fn unavailable(reason: Option<&str>) -> &'static str {
    match reason {
        Some(RUNS_AS_YOU_REASON) => RUNS_AS_YOU,
        Some("launcher_missing") => {
            "A part of CortexKit that this sandbox needs is missing. Update CortexKit, then try again."
        }
        Some("bubblewrap_missing") => "Install bubblewrap on this computer to use this sandbox.",
        Some("bubblewrap_too_old") => {
            "Bubblewrap on this computer is too old for this sandbox. It needs version 0.8.0 or newer."
        }
        Some("user_namespaces_blocked") => {
            "This computer\u{2019}s system settings block this sandbox."
        }
        Some("landlock_unavailable") => {
            "This computer\u{2019}s system doesn\u{2019}t support this sandbox."
        }
        Some("network_off_unenforceable") => {
            "This computer can\u{2019}t keep the program off the internet."
        }
        _ => "This computer can\u{2019}t use this sandbox right now.",
    }
}

/// The sandbox picked for a program, and the folders it may write to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sandbox {
    picked: Option<Access>,
    /// Kept while the pick has no sandbox, so the person who picks a limited
    /// one again finds them there.
    folders: Vec<String>,
}

impl Sandbox {
    /// The sandbox picked, or none while the person has yet to pick one.
    pub fn picked(&self) -> Option<Access> {
        self.picked
    }

    pub fn folders(&self) -> &[String] {
        &self.folders
    }

    /// The person picked `access`. Only a sandbox this computer offers now
    /// can be picked. True when the pick changed.
    pub fn choose(&mut self, access: Access, offered: &Offered) -> bool {
        if self.picked == Some(access) || !offered.available(access) {
            return false;
        }
        self.picked = Some(access);
        true
    }

    /// The first pick of a new program, which no person made, or the one of an
    /// installed server as its settings have it.
    pub(super) fn start_with(&mut self, access: Option<Access>) {
        self.picked = access;
    }

    /// The person added `folder`, exactly as chosen or typed. A folder that
    /// is there already is kept once. False when nothing was added; a path
    /// that may be no folder ([`folder_ok`]) never is.
    pub fn add_folder(&mut self, folder: &str) -> bool {
        if !folder_ok(folder) || self.folders.iter().any(|held| same_folder(held, folder)) {
            return false;
        }
        self.folders.push(folder.to_owned());
        true
    }

    /// The person removed the folder at `index`.
    pub fn remove_folder(&mut self, index: usize) -> bool {
        if index >= self.folders.len() {
            return false;
        }
        self.folders.remove(index);
        true
    }

    /// Whether the program starts in its temporary folder: a limited sandbox
    /// with no folder, whatever working folder is typed.
    pub fn starts_in_temporary_folder(&self) -> bool {
        self.picked.is_some_and(Access::limited) && self.folders.is_empty()
    }
}

/// The sandboxes this computer offers, as the adapter last said.
#[derive(Debug, Default)]
pub struct Offered {
    latest: Latest<Choices>,
}

impl Offered {
    /// A read of the adapter's list is being sent
    /// ([`crate::wire::mcp_adapter::list`]): when the dialog opens, after
    /// each event of the adapter's watch, and on Try again.
    pub fn ask(&mut self) -> Asked {
        self.latest.ask()
    }

    /// The read `asked` answered with `list`, or failed (none). An answer
    /// without readable choices is a failed read too. True when what the
    /// pages show changed.
    pub fn answered(&mut self, asked: Asked, list: Option<&List>) -> bool {
        self.latest
            .answer(asked, list.and_then(|list| list.choices.clone()))
    }

    /// The daemon link changed: the choices must be read again.
    pub fn link_changed(&mut self) {
        self.latest.retire();
    }

    pub fn reading(&self) -> Reading {
        self.latest.reading()
    }

    /// The choices, when they could be read.
    pub fn choices(&self) -> Option<&Choices> {
        self.latest.value()
    }

    /// Whether this computer offers `access` now. False while nothing can be
    /// read.
    pub fn available(&self, access: Access) -> bool {
        self.choices()
            .is_some_and(|choices| *choices.of(access) == Choice::Available)
    }

    /// Why `access` can't be picked now, for a sandbox the adapter says is
    /// not available.
    pub fn why_not(&self, access: Access) -> Option<&'static str> {
        match self.choices()?.of(access) {
            Choice::Available => None,
            Choice::Unavailable { reason } => Some(unavailable(reason.as_deref())),
        }
    }

    /// Whether this computer has no sandbox at all, so a program always runs
    /// as the person and there is nothing to pick.
    pub fn only_without(&self) -> bool {
        self.available(Access::Full)
            && self.choices().is_some_and(|choices| {
                Access::ALL
                    .into_iter()
                    .filter(|access| access.limited())
                    .all(|access| {
                        matches!(choices.of(access), Choice::Unavailable { reason: Some(reason) }
                            if reason == RUNS_AS_YOU_REASON)
                    })
            })
    }

    /// Whether the form offers to change the sandbox `picked`: always, unless
    /// it is the only thing this computer can do.
    pub fn changeable(&self, picked: Option<Access>) -> bool {
        picked != Some(Access::Full) || !self.only_without()
    }

    /// The sandbox a new program starts with: writing to selected folders
    /// with the internet on. Where that isn't available the person picks,
    /// and gets no other one unasked, except on a computer with no sandbox
    /// at all, where there is nothing to pick. A `container` can start in none,
    /// so its program starts without one.
    pub fn first_pick(&self, container: Option<Container>) -> Option<Access> {
        if container.is_some() && self.available(Access::Full) {
            Some(Access::Full)
        } else if self.available(Access::FoldersInternet) {
            Some(Access::FoldersInternet)
        } else if self.only_without() {
            Some(Access::Full)
        } else {
            None
        }
    }

    /// The warning beside a program that runs without a sandbox: for a
    /// `container` that is given something of the computer that very fact, and
    /// none for one that keeps the server apart ([`kept_apart`]).
    pub fn notice(&self, access: Access, container: Option<Container>) -> Option<&'static str> {
        if access == Access::Full
            && let Some(container) = container
        {
            match (container.reach, container.engine) {
                (Reach::Apart, _) => return None,
                (Reach::Opened, Engine::Docker) => return Some(DOCKER_OPENED),
                (Reach::Opened, Engine::Podman) => return Some(PODMAN_OPENED),
                (Reach::NoContainer, _) => {}
            }
        }
        match access {
            Access::Full if self.only_without() => Some(RUNS_AS_YOU),
            Access::Full => Some(NO_SANDBOX),
            _ => None,
        }
    }
}
