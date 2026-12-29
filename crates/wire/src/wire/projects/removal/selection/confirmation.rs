//! The person confirms a project removal from a preview of the reviewed
//! groups, never from the registration-only preview. The service's reply to
//! that preview is checked against the exact request that asked for it and
//! against the registration the person already saw, before any removal can be
//! built from it. Nothing here sends a request.

use std::{collections::BTreeMap, fmt};

use serde::Deserialize;
use serde_json::json;
use subc_client_rs::CallError;

use super::{Problem, Selection, module, scope_name};
use crate::{
    gate::Operation,
    wire::{
        Op,
        projects::{
            Request,
            removal::{
                self, Computer, Effect, Plan, Project, Registration, Target, Workspace,
                review::Owner,
                status::{Object, Scope},
            },
        },
    },
};

mod attempt;
pub use attempt::{Attempt, Completion, Held, Stage, Ticket};

#[cfg(test)]
mod tests;

/// Why a reviewed preview could not be accepted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    /// A review the selection was made from expired before its preview's
    /// reply was handled. The service did not refuse anything.
    Expired,
    /// The registration-only preview passed in is not this project's.
    WrongRegistration,
    /// The service refused, did not answer, or answered with a reply that
    /// is malformed or does not match what was asked.
    Reply(removal::Failure),
}

impl Selection {
    /// Consuming the selection means nothing can change it between asking
    /// for the preview and reading the reply to that same request.
    pub fn into_preview(self, now_ms: u64) -> Result<Pending, Problem> {
        let request = self.preview(now_ms)?;
        Ok(Pending {
            selection: self,
            request,
        })
    }
}

/// A preview that was asked for and whose reply has not been read.
pub struct Pending {
    selection: Selection,
    request: Request,
}

impl Pending {
    pub fn request(&self) -> &Request {
        &self.request
    }

    /// The choices the preview was asked for, for showing while its reply
    /// is on its way.
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// Gives back the choices so the person can change them, and gives up
    /// the preview: its reply can no longer be accepted, because accepting
    /// needs this value. A changed choice needs a preview of its own.
    pub fn into_selection(self) -> Selection {
        self.selection
    }

    /// `registration` is the registration-only preview of this project, which
    /// the person already saw. The reviewed preview must describe the same
    /// registration, computers and effects; only its digest is new, because
    /// it also covers the reviewed groups.
    pub fn accept(
        self,
        registration: &Plan,
        result: Result<Vec<u8>, CallError>,
        now_ms: u64,
    ) -> Result<Reviewed, Failure> {
        let Self { selection, request } = self;
        let target = Target::Project(selection.project.to_string());
        if registration.target() != target || !registration.valid(&target) {
            return Err(Failure::WrongRegistration);
        }
        selection.check_time(now_ms).map_err(|_| Failure::Expired)?;
        let bytes = result.map_err(|error| Failure::Reply(removal::failure(error)))?;
        let unreadable = Failure::Reply(removal::Failure::Unreadable);
        let Ok(Object(Envelope {
            result: Object(reply),
        })) = serde_json::from_slice::<Object<Envelope<ReviewedPlan>>>(&bytes)
        else {
            return Err(unreadable);
        };
        let workspace = reply.workspace.map(|Object(w)| w);
        let workspace_id = workspace.as_ref().map(|w| w.workspace_id.clone());
        let plan = Plan {
            registration: Registration::Project {
                project: reply.project.0,
                workspace,
            },
            shared: reply.shared,
            computers: reply
                .computers
                .into_iter()
                .map(|Object(c)| Computer {
                    machine_id: c.machine_id,
                    name: c.name,
                    folders: c.folders,
                })
                .collect(),
            effects: reply.effects.into_iter().map(|Object(e)| e).collect(),
            digest: reply.plan_digest,
        };
        // The old digest is not compared: it covers the registration alone.
        if !plan.valid(&target)
            || plan.registration != registration.registration
            || plan.shared != registration.shared
            || plan.computers != registration.computers
            || plan.effects != registration.effects
            || !shown(&reply.operator_summary)
        {
            return Err(unreadable);
        }
        let affected = affected(&selection, reply.affected).ok_or(unreadable)?;
        Ok(Reviewed {
            selection,
            request,
            workspace_id,
            digest: plan.digest,
            affected,
            summary: reply.operator_summary,
        })
    }
}

/// The service's confirmation words are shown as they are: one line of at
/// most 200 characters, with no control characters such as line breaks.
fn shown(summary: &str) -> bool {
    !summary.trim().is_empty()
        && summary.chars().count() <= 200
        && !summary.chars().any(crate::wire::disguises_text)
}

/// Each affected row must describe the request's entry at the same place:
/// the same service and scope, the computers that entry names, and how
/// many groups it selected. A computer has one name in every row; two
/// computers may have the same name.
fn affected(selection: &Selection, rows: Vec<Object<RawAffected>>) -> Option<Vec<Affected>> {
    let entries: Vec<_> = selection.entries().collect();
    if rows.len() != entries.len() {
        return None;
    }
    let mut names = BTreeMap::new();
    let mut out = Vec::with_capacity(rows.len());
    for (Object(row), entry) in rows.into_iter().zip(entries) {
        let scope = entry.scope;
        let ids: Vec<&str> = match scope {
            Scope::Shared => selection.shared_with.iter().map(String::as_str).collect(),
            Scope::Local => vec![entry.computer],
        };
        if row.module != module(entry.owner)
            || row.scope != scope_name(scope)
            || row.selected_groups != entry.selected.len() as u64
            || row.computers.len() != ids.len()
        {
            return None;
        }
        let mut computers = Vec::with_capacity(ids.len());
        for (Object(computer), id) in row.computers.into_iter().zip(ids) {
            if computer.id != id
                || computer.name.trim().is_empty()
                || *names
                    .entry(computer.id.clone())
                    .or_insert(computer.name.clone())
                    != computer.name
            {
                return None;
            }
            computers.push(Named {
                id: computer.id,
                name: computer.name,
            });
        }
        out.push(Affected {
            owner: entry.owner,
            scope,
            computers,
            selected_groups: row.selected_groups,
        });
    }
    Some(out)
}

/// A reviewed preview whose reply matched its request. It keeps the
/// selection it was made from and the new digest, but offers no plan that
/// could be removed without the reviewed groups.
pub struct Reviewed {
    selection: Selection,
    request: Request,
    workspace_id: Option<String>,
    digest: String,
    affected: Vec<Affected>,
    summary: String,
}

impl Reviewed {
    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    /// The service's own confirmation words, exactly as it sent them.
    pub fn summary(&self) -> &str {
        &self.summary
    }

    /// One row for each entry of the preview's request, in the same order.
    pub fn affected(&self) -> &[Affected] {
        &self.affected
    }

    /// Builds, but never sends, the one removal the person confirms: the
    /// previewed request's own parameters with the digest the service
    /// returned for them. The operation names the same body, so the person's
    /// one confirming press, checked by the app's input gate, authorises
    /// exactly these bytes and nothing else.
    pub fn removal(&self, key: &str, now_ms: u64) -> Result<(Request, Operation), Problem> {
        self.selection.check_time(now_ms)?;
        if key.trim().is_empty() {
            return Err(Problem::NoKey);
        }
        let mut params = self.request.params().clone();
        params["plan_digest"] = json!(self.digest);
        params["request_key"] = json!(key);
        let request = Request::new(Op::ProjectRemove, params);
        let action = Operation {
            kind: Op::ProjectRemove.name(),
            target: self.selection.project.to_string(),
            choice: String::from_utf8(request.body()).expect("JSON is UTF-8"),
        };
        Ok((request, action))
    }

    /// The registry confirms the removal of the registration, not deletion
    /// of the selected data. Each service reports its own outcome separately.
    pub fn receipt(&self, result: Result<Vec<u8>, CallError>) -> Result<Receipt, removal::Failure> {
        let bytes = result.map_err(removal::write_failure)?;
        let Ok(Object(Envelope {
            result: Object(answer),
        })) = serde_json::from_slice::<Object<Envelope<Removed>>>(&bytes)
        else {
            return Err(removal::Failure::Unreadable);
        };
        if answer.project_id != *self.selection.project
            || answer.workspace_id != self.workspace_id
            || answer.removal_id.len() != 32
            || !answer
                .removal_id
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
        {
            return Err(removal::Failure::Unreadable);
        }
        Ok(Receipt {
            generation: answer.generation,
            removal_id: answer.removal_id,
        })
    }
}

/// One service's part of the removal as the service described it.
#[derive(Clone, Eq, PartialEq)]
pub struct Affected {
    owner: Owner,
    scope: Scope,
    computers: Vec<Named>,
    selected_groups: u64,
}

impl Affected {
    pub fn owner(&self) -> Owner {
        self.owner
    }

    pub fn scope(&self) -> Scope {
        self.scope
    }

    /// The computers in the request's order, named as the service named them.
    pub fn computers(&self) -> &[Named] {
        &self.computers
    }

    pub fn selected_groups(&self) -> u64 {
        self.selected_groups
    }
}

// Computer ids identify a person's machines, so debug output leaves them out.
impl fmt::Debug for Affected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Affected")
            .field("owner", &self.owner)
            .field("scope", &self.scope)
            .field("computers", &self.computers.len())
            .field("selected_groups", &self.selected_groups)
            .finish()
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct Named {
    id: String,
    name: String,
}

impl Named {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

/// The registry generation and the id used to ask each service for its status.
#[derive(Clone, Eq, PartialEq)]
pub struct Receipt {
    generation: u64,
    removal_id: String,
}

impl Receipt {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn removal_id(&self) -> &str {
        &self.removal_id
    }
}

// Diagnostic output needs the generation, not a person's removal id.
impl fmt::Debug for Receipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Receipt")
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

// Every object below is read through `Object`, which refuses positional
// arrays, and serde refuses repeated and unknown members.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    result: Object<T>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewedPlan {
    project: Object<Project>,
    /// A project in no workspace omits this member; it is never null.
    #[serde(default, deserialize_with = "crate::wire::projects::kinds::supplied")]
    workspace: Option<Object<Workspace>>,
    shared: bool,
    computers: Vec<Object<RawComputer>>,
    effects: Vec<Object<Effect>>,
    plan_digest: String,
    affected: Vec<Object<RawAffected>>,
    operator_summary: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawComputer {
    machine_id: String,
    /// A computer that has not published a name omits this member.
    #[serde(default, deserialize_with = "crate::wire::projects::kinds::supplied")]
    name: Option<String>,
    folders: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAffected {
    computers: Vec<Object<RawNamed>>,
    module: String,
    scope: String,
    selected_groups: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawNamed {
    id: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Removed {
    project_id: String,
    /// Present exactly when the project was in a workspace; never null.
    #[serde(default, deserialize_with = "crate::wire::projects::kinds::supplied")]
    workspace_id: Option<String>,
    generation: u64,
    removal_id: String,
}
