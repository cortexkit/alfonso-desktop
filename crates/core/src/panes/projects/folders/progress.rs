//! The words a folder job's progress shows, from its last status read:
//! its title, the phase its state alone names, the count of objects
//! received while both counts make sense, and what done and cancelled say.
//! Nothing is inferred from the bytes received or from time passing.

use super::{NewSource, Note};
use crate::panes::import049::thousands;
use crate::wire::projects::folder_jobs::{Contents, JobState, JobStatus};

/// The title of a job that hasn't ended: "Cloning {name}" for either kind
/// of repository, "Creating {name}" for an empty folder.
pub fn title(source: &NewSource, name: &str) -> String {
    if source.clones() {
        format!("Cloning {name}")
    } else {
        format!("Creating {name}")
    }
}

/// The line under the title: the workspace, then the computer.
pub fn subtitle(workspace: &str, computer: &str) -> String {
    format!("{workspace} \u{b7} {computer}")
}

/// The label of the row that names what the folder is made from: the
/// repository for a clone, the name for an empty folder.
pub fn source_label(source: &NewSource) -> &'static str {
    if source.clones() {
        "Repository"
    } else {
        "Name"
    }
}

/// The phase a state names, while the job hasn't ended.
pub fn phase(state: &JobState) -> Option<&'static str> {
    Some(match state {
        JobState::Preparing => "Preparing\u{2026}",
        JobState::Cloning => "Cloning\u{2026}",
        JobState::CheckingOut => "Checking out files\u{2026}",
        JobState::Registering { .. } => "Registering project\u{2026}",
        JobState::Done(_) | JobState::Failed(_) | JobState::Cancelled => return None,
    })
}

/// The line for a job registering a folder it made whose change to the
/// project list hasn't settled yet (`hub_write_unsettled`).
pub const UNSETTLED: &str = "The folder was created. Waiting for registration.";

/// The line under the phase of a job in `state`, where it has one: only a
/// registration that hasn't settled says more than its phase.
pub fn state_line(state: &JobState) -> Option<&'static str> {
    matches!(state, JobState::Registering { unsettled: true }).then_some(UNSETTLED)
}

/// The words over the bar while objects are received.
pub const RECEIVING: &str = "Receiving objects";

/// The count of objects received, while cloning with both counts and a
/// total above zero that the count doesn't pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Received {
    pub objects: u64,
    pub total: u64,
}

impl Received {
    pub fn of(status: &JobStatus) -> Option<Self> {
        if status.state != JobState::Cloning {
            return None;
        }
        let (objects, total) = (status.counts.objects?, status.counts.total_objects?);
        (total > 0 && objects <= total).then_some(Self { objects, total })
    }

    /// How much of the bar is filled, from 0 to 1.
    pub fn ratio(self) -> f32 {
        (self.objects as f64 / self.total as f64) as f32
    }

    /// "600 of 1,000".
    pub fn words(self) -> String {
        format!("{} of {}", thousands(self.objects), thousands(self.total))
    }
}

/// The line beside Cancel while a clone runs.
pub const COPY_FOOT: &str = "The project appears when the copy finishes.";
/// The hold that cancels a clone.
pub const CANCEL_CLONE: &str = "Cancel clone";
/// While a cancel waits for the job's end.
pub const WAITING_FOR_CANCEL: &str = "Waiting for cancellation\u{2026}";
/// After a cancel whose answer was lost.
pub const CANCEL_UNCONFIRMED: &str = "Couldn\u{2019}t confirm cancellation.";
/// After a status read that failed: the progress shown stays.
pub const PROGRESS_FAILED: &str = "Couldn\u{2019}t update progress.";
/// After an Add whose answer never came or couldn't be read.
pub const NOT_HEARD: &str = "We haven\u{2019}t heard back yet.";
pub const TRY_AGAIN: &str = "Try again";

/// The title of a job done.
pub const DONE: &str = "Project added";
/// The button that opens the project a job added.
pub const VIEW_PROJECT: &str = "View project";
/// After a job done, when the list read for it didn't show the project.
pub const LIST_NOT_UPDATED: &str =
    "The project was added, but the list couldn\u{2019}t be updated.";

/// The line beside View project.
pub fn created_on(computer: &str) -> String {
    format!("The folder was created on {computer}.")
}

/// The notice of a job done whose folder holds contents the person
/// downloads with Git; none when it holds neither kind.
pub fn contents(contents: Option<Contents>) -> Option<Note> {
    let Contents {
        has_submodules,
        has_lfs,
    } = contents?;
    let body = match (has_submodules, has_lfs) {
        (true, true) => {
            "The folder contains links to submodules and pointers to large files. Use Git to download their contents."
        }
        (true, false) => {
            "The folder contains links to submodules. Use Git to download their contents."
        }
        (false, true) => {
            "The folder contains pointers to large files. Use Git to download their contents."
        }
        (false, false) => return None,
    };
    Some(Note::warning("Some files weren\u{2019}t downloaded", body))
}

/// The title of a job cancelled.
pub fn cancelled_title(source: &NewSource) -> &'static str {
    if source.clones() {
        "Clone cancelled"
    } else {
        "Creation cancelled"
    }
}

/// The notice of a job cancelled on `computer`.
pub fn cancelled(source: &NewSource, computer: &str) -> Note {
    Note::plain(
        "No project was added.",
        source
            .clones()
            .then(|| format!("The clone stopped on {computer}.")),
    )
}

/// The button that leaves a job cancelled.
pub const BACK_TO_FORM: &str = "Back to form";

#[cfg(test)]
mod tests;
