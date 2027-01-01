//! Projects and workspaces as far as the desktop has read them. The shared
//! picker decides what those facts look like; the desktop still owns the
//! decisions made by the final form.

use new_fonso::{Head, Project};

use crate::wire::{fleet::Fleet, projects::Listing};

pub use new_fonso::{
    Abilities, Above, LONGEST_NAME, Lead, List, Lists, Pick, Step, Workspace, above, rows,
};

use super::{Space, takes_head};

pub fn facts(list: Option<&Listing>, failed: bool, fleet: &Fleet, computers: Vec<String>) -> Lists {
    let projects = list.and_then(|list| list.projects.as_ref());
    Lists {
        workspaces: workspaces(list, failed, fleet),
        projects: match projects {
            Some(projects) => List::Read(
                projects
                    .iter()
                    .filter_map(|project| {
                        Some(Project {
                            id: project.id()?.to_owned(),
                            workspace: project.workspace_id.clone(),
                            name: project.name.clone(),
                            head: match super::places::tree(fleet, project) {
                                None => Head::Unknown,
                                Some(tree) => tree.head.map_or(Head::None, |head| {
                                    Head::Named(head.display_name.clone())
                                }),
                            },
                        })
                    })
                    .collect(),
            ),
            None if failed => List::Unread,
            None => List::Reading,
        },
        computers,
    }
}

pub fn workspaces(list: Option<&Listing>, failed: bool, fleet: &Fleet) -> List<Workspace> {
    match list.and_then(|list| list.workspaces.as_ref()) {
        Some(spaces) => List::Read(
            spaces
                .iter()
                .filter_map(|space| {
                    let id = space.workspace_id.as_deref().filter(|id| !id.is_empty())?;
                    Some(workspace(list, fleet, Some(id), &space.name))
                })
                .chain([workspace(list, fleet, None, "")])
                .collect(),
        ),
        None if failed => List::Unread,
        None => List::Reading,
    }
}

fn workspace(list: Option<&Listing>, fleet: &Fleet, id: Option<&str>, name: &str) -> Workspace {
    let projects = list
        .and_then(|list| list.projects.as_ref())
        .map(|projects| {
            projects
                .iter()
                .filter(|project| project.workspace_id.as_deref().filter(|id| !id.is_empty()) == id)
        });
    let fonsos = projects.clone().filter(|_| fleet.read).map(|projects| {
        projects
            .filter_map(|project| super::places::tree(fleet, project))
            .flat_map(|tree| tree.head.into_iter().chain(tree.hired))
            .map(|fonso| fonso.display_name.clone())
            .collect::<Vec<_>>()
    });
    Workspace {
        id: id.map(str::to_owned),
        name: name.into(),
        projects: projects.clone().map(|projects| projects.count() as u64),
        fonsos: fonsos.as_ref().map(|fonsos| fonsos.len() as u64),
        // Before the fleet was read, a workspace would show its projects here
        // and change to its Fonsos a moment later.
        known_by: match fonsos {
            Some(fonsos) if fonsos.is_empty() => projects
                .into_iter()
                .flatten()
                .map(|project| project.name.clone())
                .collect(),
            fonsos => fonsos.unwrap_or_default(),
        },
    }
}

pub fn workspace_head(list: Option<&Listing>, fleet: &Fleet, step: &super::Step) -> bool {
    let super::Step::Project(Space::Listed { id, .. }) = step else {
        return false;
    };
    fleet.read
        && list
            .and_then(|list| list.workspaces.as_ref())
            .into_iter()
            .flatten()
            .find(|workspace| workspace.workspace_id.as_ref() == Some(id))
            .is_some_and(takes_head)
}

pub fn step(step: &super::Step) -> Option<Step> {
    Some(match step {
        super::Step::Workspace => Step::Workspace,
        super::Step::Project(space) => Step::Project(space.clone()),
        super::Step::WorkspaceFor { id, name } => Step::WorkspaceFor {
            id: id.clone(),
            name: name.clone(),
        },
        super::Step::Hire(..) => return None,
    })
}
