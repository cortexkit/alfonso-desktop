//! A removal names a registration, never a path. Use the complete registry,
//! not the filtered cards, to check that the preview still describes it.

use super::Pick;
use crate::wire::projects::{
    Listing,
    removal::{Code, Failure, Plan, Registration, Target},
};

pub mod choices;
pub mod editor;
pub mod outcome;
pub mod results;
pub mod served;

pub const VERIFY: &str = "This computer asks you to verify it’s you.";

/// Only delivery records can be selected. A message still waiting to send
/// stays in the outbox even if the person removes the project and its chats.
#[derive(Debug, PartialEq, Eq)]
pub struct Delivery {
    pub checkbox: Option<String>,
    pub notice: Option<String>,
}

pub fn delivery(sends: &crate::wire::projects::removal::selection::records::Sends) -> Delivery {
    let checkbox =
        (sends.records != 0).then(|| number(sends.records, "delivery record", "delivery records"));
    let notice = (sends.held != 0).then(|| {
        let subject = number(sends.held, "message is", "messages are");
        format!("{subject} still waiting to send. Removing the project doesn’t cancel delivery.")
    });
    Delivery { checkbox, notice }
}

pub fn subject(pick: &Pick) -> Option<Target> {
    match pick {
        Pick::Project(id) if !id.trim().is_empty() => Some(Target::Project(id.clone())),
        Pick::Workspace(id) if !id.trim().is_empty() => Some(Target::Workspace(id.clone())),
        _ => None,
    }
}

pub fn matches(list: &Listing, pick: &Pick, name: &str) -> bool {
    let (Some(projects), Some(workspaces)) = (&list.projects, &list.workspaces) else {
        return false;
    };
    match pick {
        Pick::Project(id) => {
            let mut rows = projects.iter().filter(|p| p.id() == Some(id.as_str()));
            rows.next().is_some_and(|p| p.name == name) && rows.next().is_none()
        }
        Pick::Workspace(id) => {
            let mut rows = workspaces
                .iter()
                .filter(|w| w.workspace_id.as_ref() == Some(id));
            rows.next().is_some_and(|w| w.name == name) && rows.next().is_none()
        }
        _ => false,
    }
}

/// A project added to the workspace, a moved project or a rename means a
/// different question, even if the original id is still selected.
pub fn agrees(plan: &Plan, list: &Listing) -> bool {
    match &plan.registration {
        Registration::Project { project, workspace } => {
            let Some(p) = list.project(&project.project_id) else {
                return false;
            };
            p.name == project.name
                && p.workspace_id.as_ref() == workspace.as_ref().map(|w| &w.workspace_id)
                && workspace.as_ref().is_none_or(|w| {
                    matches(list, &Pick::Workspace(w.workspace_id.clone()), &w.name)
                })
        }
        Registration::Workspace {
            workspace,
            projects,
            total,
        } => {
            let Some(rows) = list.projects.as_ref() else {
                return false;
            };
            matches(
                list,
                &Pick::Workspace(workspace.workspace_id.clone()),
                &workspace.name,
            ) && rows
                .iter()
                .filter(|p| p.workspace_id.as_ref() == Some(&workspace.workspace_id))
                .count() as u64
                == *total
                && projects.iter().all(|p| {
                    list.project(&p.project_id).is_some_and(|r| {
                        r.name == p.name && r.workspace_id.as_ref() == Some(&workspace.workspace_id)
                    })
                })
        }
    }
}

/// Avoid promising a file deletion or counting a folder on a computer that
/// has not reported it. The preview, not the screen's folder list, is final.
pub fn consequences(plan: &Plan) -> Vec<String> {
    named_consequences(plan, &[])
}

/// Only name computers when the whole membership is known. The registration
/// preview may leave out computers that don't hold any folders.
fn named_consequences(plan: &Plan, computers: &[&str]) -> Vec<String> {
    let scope = match computers {
        [] if !plan.shared => "on this computer only".into(),
        [] | [_, _, _, _, ..] => "on all your computers".into(),
        names => format!("on {}", crate::phrases::and_list(names)),
    };
    let mut lines = Vec::new();
    match &plan.registration {
        Registration::Project { .. } => {
            lines.push(format!("This removes the project from CortexKit {scope}. Its folders and files stay on disk."));
        }
        Registration::Workspace { total, .. } => {
            lines.push(format!("This removes the workspace from CortexKit {scope}. All folders and files stay on disk."));
            lines.push(match total {
                0 => "This workspace has no projects.".to_owned(),
                1 => "Its project stays in CortexKit under No workspace.".to_owned(),
                n => format!("All {n} projects stay in CortexKit under No workspace."),
            });
        }
    }
    for effect in &plan.effects {
        let count = effect.count.unwrap_or(0);
        let line = match effect.code {
            Code::RegistrationRemoved
            | Code::FoldersKept
            | Code::WorkspaceRemoved
            | Code::ProjectsUnplaced
            | Code::WorkspaceFolderKept
            // Only the names of retired Fonsos stay listed. Their chats were
            // deleted when they were retired.
            | Code::RetiredAlfonsosKept => continue,
            Code::WorkspaceKept => {
                let Registration::Project { workspace: Some(w), .. } = &plan.registration else {
                    continue;
                };
                format!("The workspace “{}” stays.", w.name)
            }
            Code::ProjectKindCleared => "The project’s kind is cleared.".into(),
            Code::MemoryPackCleared => "The project’s memory pack selection is cleared.".into(),
            Code::CatalogUsesRemoved => format!(
                "Catalog stops listing this project as a user of {}.",
                number(count, "package", "packages")
            ),
            Code::FolderApprovalsRemoved if count == 1 => {
                "One folder approval on this computer ends.".into()
            }
            Code::FolderApprovalsRemoved => {
                format!("{count} folder approvals on this computer end.")
            }
            Code::ProjectExpertiseCleared => {
                "Your expertise setting for this project is cleared.".into()
            }
            Code::WorkspaceFolderApprovalRemoved => {
                "The workspace folder’s approval is cleared.".into()
            }
            Code::WorkspaceExpertiseCleared => {
                "Your expertise setting for this workspace is cleared.".into()
            }
        };
        lines.push(line);
    }
    // The preview reports folders, not backup membership as a separate effect.
    // Say what follows from having folders after listing the service's effects.
    if matches!(plan.registration, Registration::Project { .. })
        && plan.computers.iter().any(|pc| pc.folders > 0)
    {
        lines
            .push("Future backups no longer include these folders as part of this project.".into());
    }
    lines
}

/// What a removal that offers no choice about it leaves behind. Magic Context
/// keeps it under the project's id, which no later project gets. `listed`
/// says that the Memories place shows what removed projects left.
pub fn left_behind(plan: &Plan, listed: bool) -> Option<String> {
    let stays =
        "Its memories, notes and chat summaries stay where they are. No Fonso uses them any more.";
    matches!(plan.registration, Registration::Project { .. }).then(|| {
        if listed {
            format!("{stays} {}", crate::magic_context::removed::FOUND_UNDER)
        } else {
            stays.to_owned()
        }
    })
}

fn number(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn problem(failure: &Failure, sent: bool) -> &'static str {
    match failure {
        Failure::InUse(_) => {
            "A Fonso still works here. Move or retire it before removing this registration."
        }
        Failure::NoAnswer | Failure::Unreadable if sent => {
            "The removal could not be confirmed. Check the list before trying again."
        }
        Failure::NoAnswer | Failure::Unreadable => {
            "The removal details are unavailable. Nothing was removed."
        }
        Failure::CannotAsk => {
            "This computer couldn’t ask you to verify it’s you. Nothing was removed."
        }
        Failure::Refused(code) => match code.as_str() {
            "not_found" => "This item is no longer in the list.",
            "folder_job_running" => {
                "A folder is still being added. Wait for it to finish before trying again."
            }
            "operator_approval_stale" => {
                "The details changed. Review them again before removing anything."
            }
            "operator_declined" => "Removal cancelled. Nothing was removed.",
            "operator_summary_too_long" => {
                "This computer can’t name every affected computer when you verify it’s you. Nothing was removed."
            }
            "operator_presence_unavailable" => {
                "This computer couldn’t ask you to verify it’s you. Nothing was removed."
            }
            code if crate::wire::not_offered(code) => {
                "Update Fonsos and Projects to remove this item."
            }
            _ => "Fonsos and Projects refused the removal. Nothing was removed.",
        },
    }
}

fn problem_with_prompt(
    failure: &Failure,
    sent: bool,
    prompt: Option<&crate::wire::settings::lifecycle::OperatorPrompt>,
) -> String {
    let first = problem(failure, sent);
    if matches!(failure, Failure::CannotAsk)
        || matches!(failure, Failure::Refused(code) if code == crate::wire::projects::PRESENCE_UNAVAILABLE)
    {
        return crate::wire::projects::cannot_ask_words(first, prompt).into_owned();
    }
    first.into()
}

#[cfg(test)]
mod consequence_tests;

#[cfg(test)]
mod delivery_tests {
    use super::*;
    use serde_json::{Value, json};

    fn shown(held: u64, records: u64) -> Delivery {
        let mut reply: Value =
            serde_json::from_str(fixture!("phone-reader-project-removal-v1/01-preview.json"))
                .unwrap();
        let sends = &mut reply["result"]["groups"][1];
        sends["held"] = json!(held);
        sends["records"] = json!(records);
        delivery(&serde_json::from_value(sends.take()).unwrap())
    }

    #[test]
    fn messages_still_waiting_have_a_notice_but_never_a_checkbox() {
        let single =
            "1 message is still waiting to send. Removing the project doesn’t cancel delivery.";
        for records in [0, 2] {
            let rows = shown(1, records);
            assert_eq!(rows.notice.as_deref(), Some(single));
            assert_eq!(
                rows.checkbox.as_deref(),
                (records == 2).then_some("2 delivery records")
            );
        }
        assert_eq!(shown(2, 3), Delivery {
            checkbox: Some("3 delivery records".into()),
            notice: Some("2 messages are still waiting to send. Removing the project doesn’t cancel delivery.".into()),
        });
        assert_eq!(
            shown(0, 1),
            Delivery {
                checkbox: Some("1 delivery record".into()),
                notice: None
            }
        );
        assert_eq!(
            shown(0, 0),
            Delivery {
                checkbox: None,
                notice: None
            }
        );
    }
}
