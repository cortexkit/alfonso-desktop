//! What the Project form for an existing workspace holds for a folder the
//! computer makes, what holds its Add back, and what each answer leaves it
//! with. The form's other choices, an existing folder and no folder, are
//! added as they always were: nothing here sends them.
//!
//! A refusal the person can act on holds Add until the change that answers
//! it: `folder_exists` until the name or the computer changes,
//! `url_not_public` until the address or the Start with choice changes,
//! `installation_not_bound` until the accounts are read again and one is
//! chosen. A key the computer took for another request ends the form. Every
//! other value the person entered stays.

use super::{
    NewSource, Note, StartWith,
    address::{self, AddressRule},
    name::{self, NameField, NameRule},
    vault::{self, Picker},
};
use crate::wire::projects::folder_jobs::{FailReason, Unconfirmed};

/// What holds a form's Add back until a change answers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// `folder_exists`: until the name or the computer changes.
    Exists,
    /// `url_not_public`: until the address or the Start with choice
    /// changes.
    Private,
    /// `installation_not_bound`: until a new read of the accounts answers
    /// and one is chosen.
    Unbound,
    /// The computer took the request's key for another request: the form
    /// has to be opened again.
    KeyConflict,
}

/// Why Add can't be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The choice starts no folder job: the form's existing rules decide.
    NoJob,
    Name(NameRule),
    Address(AddressRule),
    /// No GitHub account and repository chosen.
    Repository,
    Blocked(Block),
}

/// The new folder's part of one open form. The address is kept here, in
/// memory, and nowhere else.
#[derive(Clone, Default)]
pub struct Draft {
    start: Option<StartWith>,
    name: NameField,
    address: String,
    pub github: Picker,
    block: Option<Block>,
}

impl Draft {
    pub fn start(&self) -> StartWith {
        self.start.unwrap_or(super::FIRST)
    }

    /// The person picked `start` from Start with. Another choice drops what
    /// GitHub read and chose, and ends a hold on the address.
    pub fn set_start(&mut self, start: StartWith) {
        if self.start() == start {
            return;
        }
        self.start = Some(start);
        self.github.drop_all();
        if self.block == Some(Block::Private) {
            self.block = None;
        }
        match start {
            StartWith::PublicAddress => self.suggest_from_address(),
            // A repository chosen before was dropped with the rest.
            StartWith::GithubRepository => self.name.suggest(None),
            _ => {}
        }
    }

    pub fn name(&self) -> &NameField {
        &self.name
    }

    /// The person typed in the Name field.
    pub fn edit_name(&mut self, text: impl Into<String>) {
        self.name.edit(text);
        if self.block == Some(Block::Exists) {
            self.block = None;
        }
    }

    /// The address as typed, for the Address field.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The person typed in the Address field.
    pub fn edit_address(&mut self, text: impl Into<String>) {
        self.address = text.into();
        if self.block == Some(Block::Private) {
            self.block = None;
        }
        self.suggest_from_address();
    }

    fn suggest_from_address(&mut self) {
        let suggestion = address::check(&self.address)
            .ok()
            .and_then(|address| name::from_address(&address));
        self.name.suggest(suggestion);
    }

    /// The form's computer changed: what GitHub read and chose is dropped,
    /// and a hold on the name ends.
    pub fn computer_changed(&mut self) {
        self.github.drop_all();
        if self.block == Some(Block::Exists) {
            self.block = None;
        }
    }

    /// The person chose a GitHub account. After `installation_not_bound`,
    /// a choice from a new read ends the hold: that hold dropped every
    /// account read before.
    pub fn choose_account(&mut self, installation_id: u64) -> bool {
        let chosen = self.github.choose_account(installation_id);
        if chosen && self.block == Some(Block::Unbound) {
            self.block = None;
        }
        chosen
    }

    /// The person chose a repository; its name is suggested.
    pub fn choose_repository(&mut self, full_name: &str) -> bool {
        let chosen = self.github.choose_repository(full_name);
        if chosen {
            self.name.suggest(name::from_repository(full_name));
        }
        chosen
    }

    pub fn block(&self) -> Option<Block> {
        self.block
    }

    /// The source Add would send, or what holds it back. A GitHub source
    /// is also read again from the vault before it is sent
    /// ([`Picker::recheck`]).
    pub fn source(&self) -> Result<NewSource, Hold> {
        let start = self.start();
        if !start.makes_folder() {
            return Err(Hold::NoJob);
        }
        if let Some(block) = self.block {
            return Err(Hold::Blocked(block));
        }
        let source = match start {
            StartWith::NewEmptyFolder => NewSource::Empty,
            StartWith::PublicAddress => {
                NewSource::Address(address::check(&self.address).map_err(Hold::Address)?)
            }
            StartWith::GithubRepository => self.github.chosen().ok_or(Hold::Repository)?,
            StartWith::ExistingFolder | StartWith::NoFolder => unreachable!("no folder job"),
        };
        self.name.check().map_err(Hold::Name)?;
        Ok(source)
    }

    /// The notice the form shows for what holds it: a refused name, a
    /// folder that exists, or an address that isn't
    /// public. `name` and `computer` are as the form shows them.
    pub fn note(&self) -> Option<Note> {
        match self.block {
            Some(Block::Exists) => return Some(exists(self.name.text())),
            Some(Block::Private) => return Some(private()),
            Some(Block::Unbound | Block::KeyConflict) | None => {}
        }
        if !self.start().makes_folder() || self.name.text().is_empty() {
            return None;
        }
        self.name.check().err().map(NameRule::note)
    }

    /// The computer refused the Add, with nothing started.
    pub fn refused(&mut self, refusal: Refusal) {
        match refusal {
            Refusal::FolderExists => self.block = Some(Block::Exists),
            Refusal::KeyConflict => self.block = Some(Block::KeyConflict),
            Refusal::GitMissing | Refusal::WorkspaceFolderMissing | Refusal::NotConfirmed(_) => {}
        }
    }

    /// A started job failed for `reason`. The form opens again with every
    /// value kept, and a new Add takes a new key.
    pub fn failed(&mut self, reason: &FailReason) {
        match reason {
            FailReason::UrlNotPublic => self.block = Some(Block::Private),
            FailReason::InstallationNotBound => {
                self.block = Some(Block::Unbound);
                self.github.drop_all();
            }
            _ => {}
        }
    }
}

/// A refusal of `project.folder_add` that started nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// `folder_exists`.
    FolderExists,
    /// `git_missing`: a new Add, once Git is installed, takes a new key.
    GitMissing,
    /// `workspace_folder_missing`: the workspace's folder is read again
    /// ([`super::root::Parent`]).
    WorkspaceFolderMissing,
    /// The key was taken for another request: never sent again.
    KeyConflict,
    /// Nobody confirmed it to the computer: a new Add asks once more.
    NotConfirmed(Unconfirmed),
}

/// The notice for a folder that already exists.
pub fn exists(name: &str) -> Note {
    Note::warning(
        format!("A folder named {name} already exists."),
        "Choose another name, or start with the existing folder.",
    )
}

/// The notice for an address that asked for credentials.
pub fn private() -> Note {
    Note::warning(
        "This address isn\u{2019}t public.",
        "Use a public HTTPS address or choose a repository from the GitHub App.",
    )
}

/// The notice for `git_missing` on `computer`.
pub fn git_missing(computer: &str) -> Note {
    Note::warning(
        format!("Git isn\u{2019}t installed on {computer}."),
        "Install Git, then try again.",
    )
}

/// The words for a key the computer took for another request.
pub const KEY_CONFLICT: &str = "This request no longer matches the project. Open the form again.";

/// The words for a job that failed for `reason` on `computer`.
pub fn failure(reason: FailReason, computer: &str) -> Note {
    match reason {
        FailReason::UrlNotPublic => private(),
        FailReason::RateLimited { retry_after } => rate_limited(retry_after),
        FailReason::InstallationNotBound => Note {
            title: format!("This GitHub account isn\u{2019}t connected on {computer}."),
            body: None,
            warning: true,
        },
        FailReason::Interrupted => Note {
            title: "The copy was interrupted.".into(),
            body: None,
            warning: true,
        },
        FailReason::CloneFailed => Note {
            title: "Couldn\u{2019}t copy the repository.".into(),
            body: None,
            warning: true,
        },
        FailReason::RootKeyExists { .. } => Note::warning(
            "This repository already belongs to a project on your computers.",
            "Open that project and add the folder there.",
        ),
        FailReason::DiskFull => warning("There isn’t enough free disk space for this copy."),
        FailReason::RepositoryNotInInstallation => Note::warning(
            "The GitHub App can’t use this repository.",
            "Give the app access to the repository on GitHub, or choose another repository.",
        ),
        FailReason::PermissionNotAccepted => vault::State::Access {
            login: "this account".into(),
        }
        .note()
        .expect("an access refusal has a notice"),
        FailReason::InstallationSuspended => Note::warning(
            "This GitHub App installation is suspended.",
            "Ask the account owner to restore it on GitHub, or choose another account.",
        ),
        FailReason::AccountSignInRequired => {
            vault::State::SignIn.note().expect("sign-in has a notice")
        }
        FailReason::GithubUnavailable => {
            vault::State::Offline.note().expect("offline has a notice")
        }
        FailReason::HubNotReady | FailReason::HubUnavailable => Note::warning(
            "Your computers couldn’t share this project right now.",
            "Check that they’re connected and try again.",
        ),
        FailReason::ProjectNotFound => {
            warning("The project couldn’t be found. Choose another project.")
        }
        FailReason::CopyLeft { path } => Note::warning(
            format!("The copy is in {path}, but the project couldn’t be made."),
            "Add that folder as a project.",
        ),
        FailReason::Other { message } => Note {
            title: concat!(crate::module_name!(ENTORHINAL), " couldn’t add the folder.").into(),
            body: message.filter(|message| !message.trim().is_empty()),
            warning: true,
        },
    }
}

fn warning(title: &str) -> Note {
    Note {
        title: title.into(),
        body: None,
        warning: true,
    }
}

/// A rate limit may include a delay, or only ask the person to try later.
pub fn rate_limited(retry_after: Option<std::time::Duration>) -> Note {
    Note::warning(
        "GitHub asked us to wait.",
        retry_after.map_or_else(
            || "Try again later.".into(),
            |delay| format!("Try again in {}.", super::cooldown::wait_length(delay)),
        ),
    )
}

/// The line beside the buttons, and the Add button's words, for a folder
/// made from `source` on `computer`; `paired` when that computer isn't
/// this one, where the person confirms the change there.
pub fn foot(source: &NewSource, computer: &str, paired: bool) -> (String, &'static str) {
    let line = match (source.clones(), paired) {
        (false, _) => "Creates an empty Git repository and approves the folder for Fonsos.".into(),
        (true, false) => format!("Clones the repository and approves the folder on {computer}."),
        (true, true) => {
            format!("Verify it\u{2019}s you here to clone the repository on {computer}.")
        }
    };
    let add = if paired {
        "Add project\u{2026}"
    } else {
        "Add and approve"
    };
    (line, add)
}

#[cfg(test)]
mod tests;
