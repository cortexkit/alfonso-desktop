//! Only the computer that listed a folder can confirm its identity. A path
//! alone does not distinguish an old registration from its replacement.

use crate::panes::projects::Pick;
use crate::wire::{
    Op,
    projects::{ApprovalState, Failure, Listing, PairedStop},
};

/// A project approval names a single root, while a workspace approval
/// names the workspace. Neither is offered on an ambiguous list.
pub fn subject<'a>(
    listing: &'a Listing,
    pick: &Pick,
    root: Option<&str>,
) -> Option<(Op, &'a str, &'a str)> {
    let subject = match pick {
        Pick::Project(id) => {
            let path = root?;
            let mut rows = listing.projects.as_ref()?.iter().filter(|p| {
                p.id() == Some(id.as_str())
                    || p.roots.iter().flatten().any(|r| r == path)
                    || p.root_records.iter().flatten().any(|r| r.root == path)
            });
            let (Some(project), None) = (rows.next(), rows.next()) else {
                return None;
            };
            if project.id() != Some(id.as_str())
                || project.without_folder()
                || project
                    .roots
                    .as_ref()?
                    .iter()
                    .filter(|r| r.as_str() == path)
                    .count()
                    != 1
            {
                return None;
            }
            let mut records = project
                .root_records
                .as_ref()?
                .iter()
                .filter(|r| r.root == path);
            let (Some(record), None) = (records.next(), records.next()) else {
                return None;
            };
            if record.missing()
                || record.needs_binding()
                || record.approval.as_ref()?.state != ApprovalState::Unapproved
            {
                return None;
            }
            (
                Op::ProjectApproveRootConfirmed,
                record.root.as_str(),
                record.registration_epoch.as_deref()?,
            )
        }
        Pick::Workspace(id) => {
            let mut rows = listing
                .workspaces
                .as_ref()?
                .iter()
                .filter(|w| w.workspace_id.as_deref() == Some(id.as_str()));
            let (Some(row), None) = (rows.next(), rows.next()) else {
                return None;
            };
            if row.approval.as_ref()?.state != ApprovalState::Unapproved {
                return None;
            }
            (
                Op::ProjectApproveWorkspaceRootConfirmed,
                row.root.as_ref()?.as_deref()?,
                row.file_id.as_deref()?,
            )
        }
        _ => return None,
    };
    (!subject.1.trim().is_empty() && !subject.2.trim().is_empty()).then_some(subject)
}

/// Success shows only in the refreshed folder list. A missing reply is
/// not a refusal, and must not invite a second approval before a refresh.
pub fn problem(computer: &str, result: &Result<(), PairedStop>) -> Option<String> {
    Some(match result {
        Ok(()) | Err(PairedStop::Cancelled) => return None,
        Err(PairedStop::Unsent) => {
            format!("The approval wasn’t sent to {computer}. Check the folder again.")
        }
        Err(PairedStop::Refused(r)) if r.missing_key => {
            format!("Set up approvals for {computer} in Computers first.")
        }
        Err(PairedStop::Refused(r)) if matches!(&r.failure,Failure::Refusal(code) if code=="operator_approval_stale") => {
            super::folder_changed(computer)
        }
        Err(PairedStop::Refused(r)) => format!("{computer}: {}", r.failure.paired_words()),
        Err(PairedStop::Failed(_)) => format!(
            "Couldn’t confirm the folder approval on {computer}. Check the folder’s status before trying again."
        ),
    })
}
