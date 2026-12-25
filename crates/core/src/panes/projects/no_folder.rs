//! A project made with no folder: for work that isn't code or files, such as
//! a personal assistant's. Entorhinal registers one with `roots: []`, marks
//! it `rootless` in the list, and refuses every way of giving it a folder
//! later (`project_rootless`), so both places that make a project say so
//! before it is made. This module holds the words the Projects place's form
//! and page show for one, the kind it starts on, and its refusals in words
//! that name what they are about.

use super::FolderKind;
pub use crate::wire::projects::kinds::PERSONAL;
use crate::wire::projects::{Failure, kinds::Kind};

/// The tick under a new project's folder.
pub const CHECK: &str = "This project has no folder";
/// The form's folder, ticked, and the page's line under the project's name.
pub const NO_FOLDER: &str = "No folder";
/// The note beside the form's button, ticked.
pub const FORM_NOTE: &str = "A project made without a folder can\u{2019}t get one later.";
/// Where a project's page lists its folders.
pub const PAGE_NOTE: &str = "Made without a folder, for work that isn\u{2019}t code or files. It can\u{2019}t get one later: make a separate project for a folder.";
/// The Kind row's reason while no kind is made for a project with no
/// folder.
pub const NO_KIND_REASON: &str =
    "No kind: none is made for a project without a folder yet. Pick one if it fits.";
/// The Kind row's reason once the kinds offer the personal one.
pub const PERSONAL_REASON: &str = "Personal, because the project has no folder.";

/// The kind a new project with no folder starts on: the personal kind once
/// the kinds Entorhinal lists offer it, and no kind until then.
pub fn starting_kind(kinds: Option<&[Kind]>) -> FolderKind {
    if kinds.is_some_and(|kinds| kinds.iter().any(|kind| kind.domain == PERSONAL)) {
        FolderKind {
            domain: Some(PERSONAL),
            reason: PERSONAL_REASON,
        }
    } else {
        FolderKind {
            domain: None,
            reason: NO_KIND_REASON,
        }
    }
}

/// The form's button for a project with no folder: nothing is approved
/// when the new workspace has no folder of its own either, so it only adds.
pub fn add_button(workspace: bool) -> &'static str {
    if workspace {
        "Add workspace"
    } else {
        "Add project"
    }
}

/// The words for a refusal of adding the project named `project` with no
/// folder, without saying that nothing was added, which each place says in
/// its own way. `workspace` is the workspace the project of that id is in
/// already, when the registry says, and `computers` the names of the
/// computers a `peer_build_too_old` refusal lists, where the app knows
/// them. `None` for a refusal any write can meet, worded as everywhere.
pub fn refusal(
    failure: &Failure,
    project: &str,
    workspace: Option<&str>,
    computers: &[String],
) -> Option<String> {
    Some(match failure {
        Failure::PeerTooOld(_) => {
            let (who, runs) = match computers {
                [] => ("One of your computers".to_owned(), "runs"),
                [one] => (one.clone(), "runs"),
                [first @ .., last] => (format!("{} and {last}", first.join(", ")), "run"),
            };
            format!(
                "{who} {runs} an older CortexKit that doesn\u{2019}t know projects without a folder. Update CortexKit there, then add the project."
            )
        }
        Failure::Refusal(code) if code == "project_id_occupied" => format!(
            "A project named \u{201c}{project}\u{201d} already exists. Use it, or choose another name."
        ),
        Failure::Refusal(code) if code == "workspace_conflict" => format!(
            "\u{201c}{project}\u{201d} is already a project in {}. Choose another name.",
            workspace.unwrap_or("another workspace")
        ),
        _ => return None,
    })
}

/// The words under the Projects place's form for a refusal of adding a
/// project with no folder that [`refusal`] words; `None` for any other,
/// which the form words as it words every refusal.
pub fn form_refusal(
    failure: &Failure,
    project: &str,
    workspace: Option<&str>,
    computers: &[String],
) -> Option<String> {
    refusal(failure, project, workspace, computers)
        .map(|words| format!("{words} Nothing was added."))
}

#[cfg(test)]
mod tests;
