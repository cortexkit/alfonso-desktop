//! The workspace folder a new project folder goes inside. A workspace whose
//! folder is an explicit null has none ([`Root::Missing`]); one whose reply
//! left the folder out, or that a failed read didn't list, is unknown
//! ([`Root::Unknown`]), and an unknown folder never lets a folder job start.
//!
//! When Add finds no folder, or the computer refuses with
//! `workspace_folder_missing`, the folder is read again first: only an
//! explicit null in that fresh read asks for one ([`Parent`]). Setting it is
//! a change of its own, through the existing operation that sets a
//! workspace's folder (`project.set_workspace_root`, or its paired form),
//! with its own review, and the folder is read a last time
//! just before it is sent. It never starts the folder job, is never sent
//! twice, and stays when the person cancels the project.

use super::{Note, StartWith};
use crate::wire::projects::{Listing, Workspace};

/// A workspace's folder, as the computer's list gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root<'a> {
    /// Not known: the reply left it out, or no read listed the workspace.
    Unknown,
    /// An explicit null: the workspace has no folder.
    Missing,
    Present(&'a str),
}

impl<'a> Root<'a> {
    pub fn of(workspace: &'a Workspace) -> Self {
        match &workspace.root {
            None => Self::Unknown,
            Some(None) => Self::Missing,
            Some(Some(root)) if !root.trim().is_empty() => Self::Present(root),
            Some(Some(_)) => Self::Unknown,
        }
    }

    /// The folder of the workspace `workspace_id` in `listing`; unknown
    /// when the listing doesn't name it exactly once.
    pub fn in_listing(listing: &'a Listing, workspace_id: &str) -> Self {
        let mut rows = listing
            .workspaces
            .iter()
            .flatten()
            .filter(|row| row.workspace_id.as_deref() == Some(workspace_id));
        match (rows.next(), rows.next()) {
            (Some(row), None) => Self::of(row),
            _ => Self::Unknown,
        }
    }

    /// Whether a folder job may start in this workspace.
    pub fn authorizes_job(self) -> bool {
        matches!(self, Self::Present(_))
    }
}

/// What Add does first for a project that starts with `start` in a
/// workspace whose folder is `root`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    /// The form's other rules decide: an existing folder and no folder are
    /// added as they always were, whatever the workspace's folder.
    Form,
    /// The workspace's folder is known: the new folder may go inside it.
    Job,
    /// The list said the workspace has no folder: read it again before
    /// asking for one ([`Parent::refresh`]). Nothing is sent.
    Refresh,
    /// The workspace's folder isn't known: nothing can be sent.
    Held,
}

pub fn first(start: StartWith, root: Root<'_>) -> First {
    if !start.makes_folder() {
        return First::Form;
    }
    match root {
        Root::Present(_) => First::Job,
        Root::Missing => First::Refresh,
        Root::Unknown => First::Held,
    }
}

/// The Workspace row's label while a folder is asked for.
pub const WORKSPACE: &str = "Workspace";
/// The Workspace row before a folder is chosen.
pub const NO_FOLDER_SELECTED: &str = "No folder selected";
/// The note beside the form's buttons while a folder is asked for.
pub const CHOOSE_FIRST: &str = "Choose a workspace folder first.";

/// The notice that asks for the folder of `workspace` on `computer`.
pub fn ask(workspace: &str, computer: &str) -> Note {
    Note::plain(
        format!("Choose a folder for {workspace} on {computer}"),
        Some(
            "New project folders will go inside it. This saves the workspace folder even if you cancel this project."
                .into(),
        ),
    )
}

/// Where giving the workspace a folder stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The workspace's folder is being read again. `read` numbers the read
    /// the app sent for it: only that read's answer counts.
    Refreshing { read: u64 },
    /// The fresh read found no folder: the form asks for one.
    Choosing,
    /// A folder was chosen; the change waits for its own review.
    Review { folder: String },
    /// The review was confirmed: the folder is read a last time.
    FinalCheck { folder: String, read: u64 },
    /// The folder change was sent, once.
    Writing { folder: String },
    /// The change was made: the folder is read again for the form.
    Rereading { read: u64 },
    /// Back to the form, with the folder as read last. Add isn't pressed
    /// on the person's behalf.
    Back,
}

/// What the last read or answer leaves the form showing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    /// Nothing changes yet.
    Wait,
    /// Ask for the folder: show [`ask`].
    Ask,
    /// Send the workspace folder change for `folder`, once.
    Write { folder: String },
    /// Read the workspace's folder again, numbered `read`.
    Read { read: u64 },
    /// Back to the form.
    Form,
}

/// Giving a workspace a folder before a new project folder can go inside
/// it. The person is asked for a folder once, when the fresh read finds
/// none: the app opens this computer's picker, or the paired computer's
/// folder browser, as its existing workspace folder controls do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parent {
    step: Step,
    prompt_owed: bool,
}

impl Parent {
    /// Add found no folder, or the computer refused with
    /// `workspace_folder_missing`: the app reads the list again as `read`.
    pub fn refresh(read: u64) -> Self {
        Self {
            step: Step::Refreshing { read },
            prompt_owed: false,
        }
    }

    pub fn step(&self) -> &Step {
        &self.step
    }

    /// Whether the folder picker opens now. `true` once, when the fresh
    /// read first finds no folder; never again on its own.
    pub fn take_prompt(&mut self) -> bool {
        std::mem::take(&mut self.prompt_owed)
    }

    /// The list read numbered `read` answered with the workspace's folder
    /// `root`. Any other read, a late one among them, is dropped.
    pub fn read(&mut self, read: u64, root: Root<'_>) -> Then {
        match &self.step {
            Step::Refreshing { read: asked } if *asked == read => {
                if root == Root::Missing {
                    self.step = Step::Choosing;
                    self.prompt_owed = true;
                    Then::Ask
                } else {
                    self.back()
                }
            }
            Step::FinalCheck {
                folder,
                read: asked,
            } if *asked == read => {
                if root == Root::Missing {
                    let folder = folder.clone();
                    self.step = Step::Writing {
                        folder: folder.clone(),
                    };
                    Then::Write { folder }
                } else {
                    self.back()
                }
            }
            Step::Rereading { read: asked } if *asked == read => self.back(),
            _ => Then::Wait,
        }
    }

    /// Any other list read while the folder is being chosen or reviewed: a
    /// folder that appeared, or became unknown, ends the change unsent.
    pub fn listed(&mut self, root: Root<'_>) -> Then {
        match self.step {
            Step::Choosing | Step::Review { .. } if root != Root::Missing => self.back(),
            _ => Then::Wait,
        }
    }

    /// The person chose `folder`.
    pub fn chose(&mut self, folder: String) -> bool {
        if matches!(self.step, Step::Choosing | Step::Review { .. }) {
            self.step = Step::Review { folder };
            self.prompt_owed = false;
            true
        } else {
            false
        }
    }

    /// The person confirmed the folder change's own review: the app reads
    /// the folder a last time, as `read`.
    pub fn confirm(&mut self, read: u64) -> Then {
        let Step::Review { folder } = &self.step else {
            return Then::Wait;
        };
        self.step = Step::FinalCheck {
            folder: folder.clone(),
            read,
        };
        Then::Read { read }
    }

    /// The folder change's answer. Made: the app reads the folder again as
    /// `read`, then the form shows it. Not made: back to choosing, with the
    /// words the Projects page already shows for that refusal; nothing is
    /// sent again.
    pub fn written(&mut self, made: bool, read: u64) -> Then {
        if !matches!(self.step, Step::Writing { .. }) {
            return Then::Wait;
        }
        if made {
            self.step = Step::Rereading { read };
            Then::Read { read }
        } else {
            self.step = Step::Choosing;
            Then::Wait
        }
    }

    /// Cancel: back to the form. A folder change already made stays; the
    /// folder job doesn't start.
    pub fn cancel(&mut self) -> Then {
        self.back()
    }

    fn back(&mut self) -> Then {
        self.step = Step::Back;
        self.prompt_owed = false;
        Then::Form
    }
}

#[cfg(test)]
mod tests;
