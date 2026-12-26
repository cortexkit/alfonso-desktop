//! Registering several projects, and the new workspaces they go into, after
//! one "Verify it's you" (`project.register_many`). An older Entorhinal
//! doesn't list the operation; there each project is registered by itself.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::{CheckedCall, CheckedStop, Failure, Op, Registered, Request, StepError, decode};
use crate::gate::Operation;

/// The most projects, and the most new workspaces, one call takes.
pub const MOST: usize = 200;

pub struct Workspace<'a> {
    pub id: &'a str,
    pub name: &'a str,
}

pub struct Project<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// Its one folder; `None` makes a project that never takes one.
    pub folder: Option<&'a str>,
    /// A workspace of this batch or one that is there already.
    pub workspace: Option<&'a str>,
}

/// One batch as it was confirmed. Sent again it is the very same request, and
/// Entorhinal then gives its first answer again without asking the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    request: Request,
    key: String,
    workspaces: Vec<String>,
    /// Each project's id and name.
    projects: Vec<(String, String)>,
}

/// What came of each entry, in the order they were asked for. A refused entry
/// stops no other, except the projects that were to go into a new workspace
/// that couldn't be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    pub workspaces: Vec<Result<(), Failure>>,
    pub projects: Vec<Result<Registered, Failure>>,
}

impl Batch {
    /// None when there is nothing to register, or more than one call takes.
    pub fn new(workspaces: &[Workspace<'_>], projects: &[Project<'_>], key: &str) -> Option<Self> {
        if projects.is_empty() || projects.len() > MOST || workspaces.len() > MOST {
            return None;
        }
        let new: Vec<Value> = workspaces
            .iter()
            .map(|one| json!({"workspaceId": one.id, "name": one.name}))
            .collect();
        let register: Vec<Value> = projects
            .iter()
            .map(|one| {
                let roots: Vec<&str> = one.folder.into_iter().collect();
                let mut entry = json!({"projectId": one.id, "name": one.name, "roots": roots});
                if let Some(workspace) = one.workspace {
                    entry["workspaceId"] = workspace.into();
                }
                entry
            })
            .collect();
        Some(Self {
            request: Request::new(
                Op::ProjectRegisterMany,
                json!({"newWorkspaces": new, "projects": register, "requestKey": key}),
            ),
            key: key.into(),
            workspaces: workspaces.iter().map(|one| one.id.into()).collect(),
            projects: projects
                .iter()
                .map(|one| (one.id.into(), one.name.into()))
                .collect(),
        })
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    /// Whether `other` asks for exactly the same entries, whatever its key.
    pub fn same_entries(&self, other: &Self) -> bool {
        let entries = |batch: &Self, name: &str| batch.request.params()[name].clone();
        ["newWorkspaces", "projects"]
            .into_iter()
            .all(|name| entries(self, name) == entries(other, name))
    }

    /// What the press that starts the batch allows: every entry of it.
    pub fn operation(&self) -> Operation {
        Operation {
            kind: self.request.op().name(),
            target: self.key.clone(),
            choice: String::from_utf8(self.request.body()).expect("JSON is UTF-8"),
        }
    }

    /// Reads the answer. A reply that doesn't speak of exactly these entries
    /// may not be this batch's, so what was made isn't known then.
    pub fn accept(&self, result: Result<Vec<u8>, CallError>) -> Result<Made, Failure> {
        self.take(result)
    }

    /// As [`Self::accept`], for a place that says what became of this
    /// computer's check: a refusal keeps the reason the check gave.
    pub fn accept_checked(
        &self,
        result: Result<Vec<u8>, CheckedCall>,
    ) -> Result<Made, CheckedStop> {
        self.take(result)
    }

    fn take<E: StepError>(&self, result: Result<Vec<u8>, E>) -> Result<Made, E::Stop> {
        let op = self.request.op();
        let bytes = result.map_err(|error| error.stop(op, None))?;
        let reply: Reply = decode(&bytes).map_err(|error| {
            log_line!("projects: {} reply: {error}", op.name());
            Failure::Unanswered
        })?;
        if !self.speaks_of(&reply) {
            log_line!("projects: {} reply spoke of other entries", op.name());
            return Err(Failure::Unanswered.into());
        }
        let refused = |error: ErrorBody| CallError::Module(error).stop(op, None);
        let workspaces = reply.workspaces.into_iter().map(|entry| match entry {
            WorkspaceEntry::Created { .. } => Ok(()),
            WorkspaceEntry::Refused { error, .. } => Err(refused(error)),
        });
        let projects = reply.projects.into_iter().map(|entry| match entry {
            ProjectEntry::Registered { project } => Ok(project),
            ProjectEntry::Refused { error, .. } => Err(refused(error)),
        });
        Ok(Made {
            workspaces: workspaces.collect(),
            projects: projects.collect(),
        })
    }

    /// Whether `reply` has one outcome for each entry, in their order.
    fn speaks_of(&self, reply: &Reply) -> bool {
        let workspaces = reply.workspaces.iter().map(WorkspaceEntry::id);
        self.workspaces.iter().map(String::as_str).eq(workspaces)
            && self.projects.len() == reply.projects.len()
            && self
                .projects
                .iter()
                .zip(&reply.projects)
                .all(|((id, name), entry)| match entry {
                    ProjectEntry::Registered { project } => project.project_id == *id,
                    // A refusal names the project only by its name.
                    ProjectEntry::Refused { name: refused, .. } => refused == name,
                })
    }
}

#[derive(Deserialize)]
struct Reply {
    workspaces: Vec<WorkspaceEntry>,
    projects: Vec<ProjectEntry>,
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum WorkspaceEntry {
    Created {
        #[serde(rename = "workspaceId")]
        id: String,
    },
    Refused {
        #[serde(rename = "workspaceId")]
        id: String,
        error: ErrorBody,
    },
}

impl WorkspaceEntry {
    fn id(&self) -> &str {
        match self {
            Self::Created { id } | Self::Refused { id, .. } => id,
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum ProjectEntry {
    Registered { project: Registered },
    Refused { name: String, error: ErrorBody },
}

#[cfg(test)]
mod tests;
