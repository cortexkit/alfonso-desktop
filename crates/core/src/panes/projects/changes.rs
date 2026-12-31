//! Renaming a project, moving it to another workspace, and setting a
//! workspace's folder: the words the place shows for them and the choices
//! it offers.

use std::borrow::Cow;

use crate::wire::projects::{Failure, Listing, Project};

/// The More menu's command that turns a project's name into a field.
pub const RENAME: &str = "Rename\u{2026}";

/// The line under the rename field: a rename keeps everything but the name.
pub const RENAME_NOTE: &str =
    "Only the name changes. Its folders, Fonsos and memories stay as they are.";

/// The folder menu's command that opens the system's folder picker. The
/// folder picked is set as soon as the picker closes.
pub const CHOOSE_FOLDER: &str = "Choose a folder\u{2026}";

/// The folder menu's command that leaves a workspace with no folder.
pub const NO_FOLDER: &str = "Use no folder";

/// The line under "Use no folder" in the folder menu.
pub const NO_FOLDER_NOTE: &str = "The workspace keeps its projects. Nothing on disk is deleted.";

/// The line on the page of the projects in no workspace. Moving one out of
/// every workspace isn't offered, so the way in is the project's More menu.
pub const UNPLACED_NOTE: &str =
    "These projects belong to no workspace. To put one in a workspace, open it and choose Move to.";

/// A row of a project list with no Alfonso working in the project.
pub const NO_ALFONSO: &str = "No Fonso";

/// A workspace a project can move to, from its More menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveChoice {
    pub workspace: String,
    /// The menu's words for it, "Move to" and the workspace's name.
    pub words: String,
}

/// The workspaces `project` can move to, in the order the place lists
/// workspaces: every listed workspace with an id, but the one the project
/// is in. A project with no id can't move. Leaving every workspace isn't
/// offered: Entorhinal can't move a project out of its workspace yet.
pub fn move_choices(list: &Listing, project: &Project) -> Vec<MoveChoice> {
    if project.id().is_none() {
        return Vec::new();
    }
    let present = project.workspace_id.as_deref();
    let mut choices: Vec<_> = list
        .workspaces
        .iter()
        .flatten()
        .filter_map(|workspace| {
            let id = workspace
                .workspace_id
                .as_deref()
                .filter(|id| !id.is_empty())?;
            (Some(id) != present).then_some((workspace.name.as_str(), id))
        })
        .collect();
    choices.sort_by(|(a, a_id), (b, b_id)| {
        super::name_order(a)
            .cmp(&super::name_order(b))
            .then_with(|| a_id.cmp(b_id))
    });
    choices
        .into_iter()
        .map(|(name, id)| MoveChoice {
            workspace: id.to_owned(),
            words: format!("Move to {name}"),
        })
        .collect()
}

/// The name a rename sends: what was typed, without the spaces around it,
/// when that leaves something and isn't the name the project has. `None`
/// while there is nothing to send.
pub fn new_name<'a>(present: &str, typed: &'a str) -> Option<&'a str> {
    let name = typed.trim();
    (!name.is_empty() && name != present).then_some(name)
}

/// The words for a move Entorhinal refused. A name clash says which of the
/// project's Alfonsos can't go along and where, by the names the place
/// holds for them (`alfonso` and `workspace`); without both, it falls back
/// to the words of the refusal alone.
pub fn move_refused(
    failure: &Failure,
    alfonso: Option<&str>,
    workspace: Option<&str>,
) -> Cow<'static, str> {
    match (failure, alfonso, workspace) {
        (Failure::NameConflict(_), Some(alfonso), Some(workspace)) => format!(
            "{alfonso} can’t move with it: {workspace} already has a Fonso with that name. Rename one of them first."
        )
        .into(),
        _ => failure.words().into(),
    }
}

/// A move can name its first two blocked reporting links. The registry only
/// supplies head ids; names come from the fleet, never from those ids.
pub struct ReportingNames<'a> {
    pub head: &'a str,
    pub lead: Option<&'a str>,
    pub workspace: Option<&'a str>,
}

pub fn supervisor_move_refused<'a>(
    heads: &[String],
    names: impl Fn(&str) -> Option<ReportingNames<'a>>,
) -> String {
    let mut lines = heads.iter().take(2).map(|id| match names(id) {
        Some(ReportingNames { head, lead, workspace }) => {
            let link = match (lead, workspace) {
                (Some(lead), Some(workspace)) => format!("{head} reports to {lead} in {workspace}."),
                (Some(lead), None) => format!("{head} reports to {lead} outside the destination workspace."),
                (None, _) => format!("{head} reports to a Fonso outside this workspace."),
            };
            format!("{link} Change that first, at Place in {head}’s details.")
        }
        None => "A project head’s reporting link would cross workspaces. Change who that head reports to first.".into(),
    }).collect::<Vec<_>>();
    match heads.len().saturating_sub(2) {
        0 => {}
        1 => lines.push("1 more Fonso has a reporting link to change.".into()),
        count => lines.push(format!(
            "{count} more Fonsos have reporting links to change."
        )),
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::wire::projects::NameClash;

    #[test]
    fn projects_supervisor_link_guidance_uses_names_and_caps_the_list() {
        let heads = ["head-1", "head-2", "head-3", "head-4"].map(str::to_owned);
        let words = supervisor_move_refused(&heads, |id| match id {
            "head-1" => Some(ReportingNames {
                head: "Mae",
                lead: Some("Alma"),
                workspace: Some("Bakehouse"),
            }),
            "head-2" => Some(ReportingNames {
                head: "Clio",
                lead: None,
                workspace: None,
            }),
            _ => panic!("details after the second head should not be needed"),
        });
        assert_eq!(
            words,
            "Mae reports to Alma in Bakehouse. Change that first, at Place in Mae’s details.\nClio reports to a Fonso outside this workspace. Change that first, at Place in Clio’s details.\n2 more Fonsos have reporting links to change."
        );
    }

    fn listing() -> Listing {
        serde_json::from_value(json!({
            "workspaces": [
                {"workspaceId": "wk-studio", "name": "Studio", "root": null},
                {"workspaceId": "wk-annex", "name": "annex", "root": null},
                {"workspaceId": "wk-b", "name": "Bench", "root": null},
                {"workspaceId": "", "name": "Without an id", "root": null},
                {"name": "No id at all", "root": null},
            ],
            "projects": [
                {"projectId": "pj-atlas", "name": "Atlas", "workspaceId": "wk-studio"},
                {"projectId": "pj-notes", "name": "Field Notes", "workspaceId": null},
                {"name": "Nameless", "workspaceId": "wk-studio"},
            ],
        }))
        .unwrap()
    }

    #[test]
    fn projects_move_offers_every_other_workspace_with_an_id_in_name_order() {
        let list = listing();
        let words = |id: &str| -> Vec<String> {
            let project = list.project(id).unwrap();
            move_choices(&list, project)
                .into_iter()
                .map(|choice| choice.words)
                .collect()
        };
        assert_eq!(
            words("pj-atlas"),
            ["Move to annex", "Move to Bench"],
            "the workspace it is in, and those without an id, aren't offered"
        );
        assert_eq!(
            words("pj-notes"),
            ["Move to annex", "Move to Bench", "Move to Studio"]
        );
        let nameless = &list.projects.as_ref().unwrap()[2];
        assert!(move_choices(&list, nameless).is_empty());
        assert_eq!(
            move_choices(&list, list.project("pj-atlas").unwrap())[0].workspace,
            "wk-annex"
        );
    }

    #[test]
    fn projects_rename_sends_a_new_trimmed_name_only() {
        assert_eq!(new_name("Atlas", "  Annex "), Some("Annex"));
        assert_eq!(new_name("Atlas", " Atlas "), None, "the name it has");
        assert_eq!(new_name("Atlas", "   "), None, "nothing typed");
        assert_eq!(new_name("Atlas", "atlas"), Some("atlas"));
    }

    #[test]
    fn projects_move_refused_by_a_name_clash_names_the_alfonso_and_workspace() {
        let clash = Failure::NameConflict(NameClash::default());
        assert_eq!(
            move_refused(&clash, Some("Mira"), Some("Annex")),
            "Mira can’t move with it: Annex already has a Fonso with that name. Rename one of them first."
        );
        assert_eq!(move_refused(&clash, None, Some("Annex")), clash.words());
        assert_eq!(move_refused(&clash, Some("Mira"), None), clash.words());
        let declined = Failure::Refusal("operator_approval_stale".into());
        assert_eq!(
            move_refused(&declined, Some("Mira"), Some("Annex")),
            declined.words()
        );
    }
}
