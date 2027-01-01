//! A move changes one registration. Adding a folder and removing the old one
//! separately would lose the link between them. Open chats need that link
//! to find their working folders under the new path.

use super::{ApprovalState, Listing, Op, Project, Request, RootIdentity, RootRecord, decode};
use crate::gate::Operation;
use crate::wire::bindings::Binding;
use crate::wire::conn::{CancelWrite, DetailsCatalog, PairedError};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subc_client_rs::{CallError, SubcConsumer};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Source {
    pub project: String,
    pub name: String,
    pub from: String,
    revision: String,
}

fn one<T>(mut rows: impl Iterator<Item = T>) -> Option<T> {
    let first = rows.next()?;
    rows.next().is_none().then_some(first)
}

fn declared<'a>(project: &'a Project, path: &str) -> Option<&'a RootRecord> {
    one(project.roots.as_ref()?.iter().filter(|root| *root == path))?;
    one(project
        .root_records
        .as_ref()?
        .iter()
        .filter(|record| record.root == path))
}

fn mentions(project: &Project, path: &str) -> bool {
    project.roots.iter().flatten().any(|root| root == path)
        || project
            .root_records
            .iter()
            .flatten()
            .any(|record| record.root == path)
}

impl Source {
    pub fn missing(list: &Listing, project: &str, from: &str) -> Option<Self> {
        let rows = list.projects.as_ref()?;
        let row = one(rows.iter().filter(|p| p.id() == Some(project)))?;
        let record = declared(row, from)?;
        if project.trim().is_empty()
            || row.name.trim().is_empty()
            || row.without_folder()
            || from.is_empty()
            || !record.missing()
            || record.registration_revision.as_deref()?.trim().is_empty()
            || rows
                .iter()
                .any(|p| p.id() != Some(project) && mentions(p, from))
        {
            return None;
        }
        Some(Self {
            project: project.into(),
            name: row.name.clone(),
            from: from.into(),
            revision: record.registration_revision.clone()?,
        })
    }

    /// Only the computer that owns the folder can resolve case, drive letters
    /// or aliases. Do not normalize its path with this computer's rules.
    pub fn choose(&self, to: String) -> Option<Change> {
        if to.is_empty() || to == self.from || to.contains('\0') {
            return None;
        }
        Some(Change {
            source: self.clone(),
            to,
            key: crate::wire::outbox::new_id(),
            token: None,
        })
    }
}

// Neither the request nor a refusal carrying a confirmation token is logged.
#[derive(Clone, PartialEq, Eq)]
pub struct Change {
    source: Source,
    to: String,
    key: String,
    token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    project: Project,
    from_root: String,
    to_root: String,
    replaced_roots: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    SourceUnverified,
    GitToPlain,
    PlainToGit,
    DifferentCheckout,
    DifferentFolder,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    Active,
    Moving,
    Archiving,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Busy {
    pub name: String,
    pub state: Activity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    DifferentRepository {
        old: Option<String>,
        new: Option<String>,
    },
    Owned(Option<String>),
    Busy(Vec<Busy>),
    Chats(ChatBlock),
    Declined,
    CannotVerify,
    Missing,
    Permission,
    Nested,
    WorkerFolder,
    NotDirectory,
    NotCanonical,
    CannotReadRepository,
    Stale,
    NotSent,
    Refused,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatBlock {
    UpdateCoordination,
    WaitingForCoordination,
    UpdateProgram(Option<String>),
    Work,
    Turn,
    Other,
}

impl ChatBlock {
    /// The service checks the chats before confirmation and again after
    /// it. Only a single known cause gives one specific remedy.
    fn read(detail: &Value) -> Self {
        let Some([cause]) = detail["causes"].as_array().map(Vec::as_slice) else {
            return Self::Other;
        };
        match (cause["code"].as_str(), cause["group"].as_str()) {
            (Some("agent_coordination_too_old"), Some("update")) => Self::UpdateCoordination,
            (Some("agent_coordination_not_running"), Some("wait")) => Self::WaitingForCoordination,
            (Some("chat_program_too_old"), Some("update")) => Self::UpdateProgram(
                cause["values"]["program"]["id"]
                    .as_str()
                    .filter(|id| !id.is_empty())
                    .map(str::to_owned),
            ),
            (Some("work_running"), Some("wait")) => Self::Work,
            (Some("turn_running"), Some("wait")) => Self::Turn,
            _ => Self::Other,
        }
    }
}

pub enum Answer {
    Updated,
    Confirm(Reason, Change),
    Blocked(Block),
    /// No receipt, or no proof that the receipt belongs to this change.
    Unknown,
}

impl Change {
    /// An exact entry in the target computer's list can rule a folder out
    /// before the password prompt. Aliases and paths with different case
    /// are still for that computer to resolve. Two registrations for the
    /// same project can be consolidated by the service.
    pub fn conflict(&self, list: &Listing) -> Option<Block> {
        let mut others = list.projects.as_ref()?.iter().filter(|row| {
            row.id() != Some(self.source.project.as_str()) && mentions(row, &self.to)
        });
        let first = others.next()?;
        let name =
            (others.next().is_none() && !first.name.trim().is_empty()).then(|| first.name.clone());
        Some(Block::Owned(name))
    }

    pub fn to(&self) -> &str {
        &self.to
    }

    pub fn request(&self) -> Request {
        let mut params = json!({
            "projectId": self.source.project,
            "fromRoot": self.source.from,
            "toRoot": self.to,
            "requestKey": self.key,
            "expectedRegistrationRevision": self.source.revision,
        });
        if let Some(token) = &self.token {
            params["confirmToken"] = json!(token);
        }
        Request::new(Op::ProjectRelocateRoot, params)
    }

    pub fn operation(&self, review: u64) -> Operation {
        // The gate needs to distinguish even a change of confirmation token,
        // but the token itself must not appear in a confirmation or a log.
        let digest = Sha256::digest(self.request().body());
        Operation {
            kind: Op::ProjectRelocateRoot.name(),
            target: self.source.project.clone(),
            choice: format!("{review}:{digest:x}"),
        }
    }

    fn destination<'a>(&self, project: &'a Project) -> Option<&'a [String]> {
        if project.id() != Some(&self.source.project)
            || project.without_folder()
            || mentions(project, &self.source.from)
        {
            return None;
        }
        let record = declared(project, &self.to)?;
        let history = record.replaced_roots.as_deref()?;
        if record.identity != Some(RootIdentity::Bound)
            || record.approval.as_ref()?.state != ApprovalState::Approved
            || record.registration_epoch.as_deref()?.trim().is_empty()
            || history.last()? != &self.source.from
            || history.len() > 16
            || history
                .iter()
                .enumerate()
                .any(|(i, path)| path.is_empty() || path == &self.to || history[..i].contains(path))
        {
            return None;
        }
        Some(history)
    }

    /// A destination that was already registered before the press is not
    /// evidence of a move. Require the previous registration to be gone and
    /// its path to be the newest entry in that destination's history.
    pub fn confirmed_by(&self, list: &Listing) -> bool {
        let Some(projects) = &list.projects else {
            return false;
        };
        let is_ours = |p: &Project| p.id() == Some(&self.source.project);
        one(projects.iter().filter(|p| is_ours(p)))
            .and_then(|p| self.destination(p))
            .is_some()
            && !projects
                .iter()
                .any(|p| !is_ours(p) && (mentions(p, &self.to) || mentions(p, &self.source.from)))
    }

    fn receipt(&self, bytes: &[u8]) -> Answer {
        if let Ok(reply) = decode::<Receipt>(bytes)
            && reply.from_root == self.source.from
            && reply.to_root == self.to
            && self.destination(&reply.project) == Some(&reply.replaced_roots)
        {
            Answer::Updated
        } else {
            Answer::Unknown
        }
    }

    fn refused(&self, code: &str, detail: Option<&Value>) -> Answer {
        let d = detail.unwrap_or(&Value::Null);
        let to = d["which"] == "toRoot" && d["root"] == self.to;
        let from = d["which"] == "fromRoot" && d["root"] == self.source.from;
        let text = |name: &str| {
            d[name]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(String::from)
        };
        let block = match code {
            "different_target" if to && self.token.is_none() => {
                if let Some(token) = text("confirmToken")
                    && let Ok(reason) = Reason::deserialize(&d["reason"])
                {
                    let mut change = self.clone();
                    change.key = crate::wire::outbox::new_id();
                    change.token = Some(token);
                    return Answer::Confirm(reason, change);
                }
                Block::Refused
            }
            "different_repository" if to => Block::DifferentRepository {
                old: text("oldRepository"),
                new: text("newRepository"),
            },
            "repository_owned" | "root_conflict" if to => Block::Owned(text("projectName")),
            "root_busy" if from => Block::Busy(Vec::deserialize(&d["agents"]).unwrap_or_default()),
            "chats_cannot_follow" => Block::Chats(ChatBlock::read(d)),
            "different_target_stale"
            | "binding_stale"
            | "operator_approval_stale"
            | "not_found"
            | "project_rootless" => Block::Stale,
            "root_conflict" if from => Block::Stale,
            "operator_declined" => Block::Declined,
            "operator_presence_unavailable"
            | "confirmation_in_progress"
            | "operator_summary_too_long" => Block::CannotVerify,
            "root_nested" if to => Block::Nested,
            "root_overlaps_container" if to => Block::WorkerFolder,
            "root_not_found" if to => Block::Missing,
            "root_not_a_directory" if to => Block::NotDirectory,
            "folder_access_required" if to => Block::Permission,
            "not_canonical" if to => Block::NotCanonical,
            "remotes_unreadable" if to => Block::CannotReadRepository,
            "store_unavailable"
            | "root_not_registered"
            | "request_key_conflict"
            | "request_key_reused_across_ops" => return Answer::Unknown,
            _ => Block::Refused,
        };
        Answer::Blocked(block)
    }

    pub fn answer(&self, result: Result<Vec<u8>, CallError>) -> Answer {
        match result {
            Ok(bytes) => self.receipt(&bytes),
            Err(CallError::Module(error)) => self.refused(&error.code, error.detail.as_ref()),
            Err(CallError::NotSent(_)) => Answer::Blocked(Block::NotSent),
            Err(_) => Answer::Unknown,
        }
    }

    pub async fn send(
        &self,
        consumer: &SubcConsumer,
        epoch: u64,
        may_send: impl AsyncFnOnce() -> bool,
    ) -> Answer {
        let (route, options) = self.request().route_parts();
        let (target, identity, body) = route;
        if consumer.current_epoch() != epoch {
            return Answer::Blocked(Block::NotSent);
        }
        let Ok(route) = consumer.open_route(target, identity, options.clone()).await else {
            return Answer::Blocked(Block::NotSent);
        };
        if !may_send().await || consumer.current_epoch() != epoch {
            return Answer::Blocked(Block::NotSent);
        }
        self.answer(consumer.request(&route, body, options).await)
    }

    pub async fn send_paired(
        &self,
        catalog: &DetailsCatalog,
        binding: &Binding,
        cancel: &CancelWrite,
    ) -> Answer {
        match catalog
            .approve_folder(
                binding,
                Op::ProjectRelocateRoot,
                self.request().body(),
                cancel,
            )
            .await
        {
            Ok(bytes) => self.receipt(&bytes),
            Err(PairedError::Refused { code, detail, .. }) => self.refused(&code, detail.as_ref()),
            Err(PairedError::Failed(_)) => Answer::Unknown,
            Err(PairedError::NotSent(_) | PairedError::OperationNotShared) => {
                Answer::Blocked(Block::NotSent)
            }
        }
    }
}

#[cfg(test)]
mod tests;
