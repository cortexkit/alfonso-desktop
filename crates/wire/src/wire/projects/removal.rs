//! A project or workspace removal affects the registry, not the file system.
//! The service computes the scope. A machine list alone cannot tell whether
//! the registry is shared, nor can a project count establish an empty list.

use std::collections::BTreeSet;

use serde::Deserialize;
use serde_json::json;
use subc_client_rs::CallError;

use super::{Op, Request, decode};
use crate::gate::Operation;

pub mod reads;
pub mod review;
pub mod roster;
pub mod selection;
pub mod status;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Target {
    Project(String),
    Workspace(String),
}

impl Target {
    pub fn id(&self) -> &str {
        match self {
            Self::Project(id) | Self::Workspace(id) => id,
        }
    }

    pub fn preview(&self) -> Request {
        match self {
            Self::Project(id) => Request::new(Op::ProjectRemovePreview, json!({"project_id": id})),
            Self::Workspace(id) => {
                Request::new(Op::WorkspaceRemovePreview, json!({"workspace_id": id}))
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub project_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub workspace_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Computer {
    pub machine_id: String,
    /// Some paired computers have not published a name.
    pub name: Option<String>,
    pub folders: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    RegistrationRemoved,
    FoldersKept,
    WorkspaceKept,
    ProjectKindCleared,
    MemoryPackCleared,
    CatalogUsesRemoved,
    FolderApprovalsRemoved,
    ProjectExpertiseCleared,
    RetiredAlfonsosKept,
    WorkspaceRemoved,
    ProjectsUnplaced,
    WorkspaceFolderKept,
    WorkspaceFolderApprovalRemoved,
    WorkspaceExpertiseCleared,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    pub code: Code,
    /// Only a counted consequence has this member. Null is not a count.
    #[serde(default, deserialize_with = "super::kinds::supplied")]
    pub count: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectPlan {
    project: Project,
    /// A project in No workspace omits this member.
    #[serde(default, deserialize_with = "super::kinds::supplied")]
    workspace: Option<Workspace>,
    shared: bool,
    computers: Vec<Computer>,
    effects: Vec<Effect>,
    plan_digest: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspacePlan {
    workspace: Workspace,
    shared: bool,
    computers: Vec<Computer>,
    projects: Vec<Project>,
    projects_total: u64,
    effects: Vec<Effect>,
    plan_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Registration {
    Project {
        project: Project,
        workspace: Option<Workspace>,
    },
    Workspace {
        workspace: Workspace,
        projects: Vec<Project>,
        total: u64,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub registration: Registration,
    pub shared: bool,
    pub computers: Vec<Computer>,
    pub effects: Vec<Effect>,
    digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    CannotAsk,
    Refused(String),
    InUse(Vec<String>),
    Unreadable,
    NoAnswer,
}

fn write_failure(error: CallError) -> Failure {
    if matches!(&error, CallError::Module(refusal)
        if super::cannot_ask(&refusal.code, refusal.detail.as_ref()))
    {
        Failure::CannotAsk
    } else {
        failure(error)
    }
}

fn failure(error: CallError) -> Failure {
    let CallError::Module(error) = error else {
        return Failure::NoAnswer;
    };
    if error.code == "bound_by_live_agent" {
        let ids = error
            .detail
            .as_ref()
            .and_then(|d| d.get("agent_ids"))
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .take(20)
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        Failure::InUse(ids)
    } else {
        Failure::Refused(error.code)
    }
}

pub fn preview(target: &Target, result: Result<Vec<u8>, CallError>) -> Result<Plan, Failure> {
    let bytes = result.map_err(failure)?;
    let plan = match target {
        Target::Project(_) => {
            let p: ProjectPlan = decode(&bytes).map_err(|_| Failure::Unreadable)?;
            Plan {
                registration: Registration::Project {
                    project: p.project,
                    workspace: p.workspace,
                },
                shared: p.shared,
                computers: p.computers,
                effects: p.effects,
                digest: p.plan_digest,
            }
        }
        Target::Workspace(_) => {
            let p: WorkspacePlan = decode(&bytes).map_err(|_| Failure::Unreadable)?;
            Plan {
                registration: Registration::Workspace {
                    workspace: p.workspace,
                    projects: p.projects,
                    total: p.projects_total,
                },
                shared: p.shared,
                computers: p.computers,
                effects: p.effects,
                digest: p.plan_digest,
            }
        }
    };
    plan.valid(target)
        .then_some(plan)
        .ok_or(Failure::Unreadable)
}

fn named(id: &str, name: &str) -> bool {
    !id.trim().is_empty() && !name.trim().is_empty()
}

impl Plan {
    fn valid(&self, target: &Target) -> bool {
        use Code::*;
        let mut machines = BTreeSet::new();
        let mut codes = BTreeSet::new();
        if self.digest.len() != 64
            || !self
                .digest
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
            || (!self.shared && self.computers.len() > 1)
            || self
                .computers
                .iter()
                .any(|pc| pc.machine_id.trim().is_empty() || !machines.insert(&pc.machine_id))
            || self
                .effects
                .windows(2)
                .any(|pair| pair[0].code >= pair[1].code)
            || self.effects.iter().any(|e| {
                let counted = matches!(
                    e.code,
                    CatalogUsesRemoved
                        | FolderApprovalsRemoved
                        | RetiredAlfonsosKept
                        | ProjectsUnplaced
                );
                !codes.insert(e.code) || e.count == Some(0) || e.count.is_some() != counted
            })
        {
            return false;
        }
        match (&self.registration, target) {
            (Registration::Project { project, workspace }, Target::Project(id)) => {
                &project.project_id == id
                    && named(id, &project.name)
                    && workspace
                        .as_ref()
                        .is_none_or(|w| named(&w.workspace_id, &w.name))
                    && codes.contains(&RegistrationRemoved)
                    && codes.contains(&FoldersKept)
                    && codes.contains(&WorkspaceKept) == workspace.is_some()
                    && codes.iter().all(|c| *c < WorkspaceRemoved)
            }
            (
                Registration::Workspace {
                    workspace,
                    projects,
                    total,
                },
                Target::Workspace(id),
            ) => {
                let mut ids = BTreeSet::new();
                &workspace.workspace_id == id
                    && named(id, &workspace.name)
                    && projects.len() as u64 == (*total).min(200)
                    && projects
                        .iter()
                        .all(|p| named(&p.project_id, &p.name) && ids.insert(&p.project_id))
                    && codes.contains(&WorkspaceRemoved)
                    && codes.iter().all(|c| *c >= WorkspaceRemoved)
                    && self
                        .effects
                        .iter()
                        .find(|e| e.code == ProjectsUnplaced)
                        .and_then(|e| e.count)
                        .unwrap_or(0)
                        == *total
            }
            _ => false,
        }
    }

    pub fn target(&self) -> Target {
        match &self.registration {
            Registration::Project { project, .. } => Target::Project(project.project_id.clone()),
            Registration::Workspace { workspace, .. } => {
                Target::Workspace(workspace.workspace_id.clone())
            }
        }
    }

    /// The press authorizes only the id and digest returned by this preview.
    pub fn removal(&self, key: &str) -> (Request, Operation) {
        let target = self.target();
        let mut params = target.preview().params;
        params["request_key"] = json!(key);
        params["plan_digest"] = json!(self.digest);
        let op = match target {
            Target::Project(_) => Op::ProjectRemove,
            Target::Workspace(_) => Op::WorkspaceRemove,
        };
        let request = Request::new(op, params);
        let action = Operation {
            kind: op.name(),
            target: target.id().to_owned(),
            choice: String::from_utf8(request.body()).expect("JSON is UTF-8"),
        };
        (request, action)
    }

    pub fn receipt(&self, result: Result<Vec<u8>, CallError>) -> Result<u64, Failure> {
        let bytes = result.map_err(write_failure)?;
        match &self.registration {
            Registration::Project { project, workspace } => {
                let answer: RemovedProject = decode(&bytes).map_err(|_| Failure::Unreadable)?;
                if project.project_id == answer.project_id
                    && workspace.as_ref().map(|w| &w.workspace_id) == answer.workspace_id.as_ref()
                {
                    return Ok(answer.generation);
                }
            }
            Registration::Workspace {
                workspace, total, ..
            } => {
                let answer: RemovedWorkspace = decode(&bytes).map_err(|_| Failure::Unreadable)?;
                if workspace.workspace_id == answer.workspace_id
                    && *total == answer.projects_unplaced
                {
                    return Ok(answer.generation);
                }
            }
        }
        Err(Failure::Unreadable)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemovedProject {
    project_id: String,
    /// Only a project that belonged to a workspace reports the old placement.
    #[serde(default, deserialize_with = "super::kinds::supplied")]
    workspace_id: Option<String>,
    generation: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RemovedWorkspace {
    workspace_id: String,
    projects_unplaced: u64,
    generation: u64,
}

#[cfg(test)]
mod tests;
