//! Entorhinal's management surface for projects and workspaces.

pub mod automatic;
pub mod catalog_remove;
pub mod catalog_uses;
pub mod computers;
pub mod folder_jobs;
pub mod github;
pub mod installed_watch;
mod kind_preview;
pub mod kinds;
pub mod locate;
mod preview;
pub mod publishers;
pub mod register_many;
pub mod release;
pub mod removal;
pub mod removed;
mod resolve;
pub mod review;
pub mod update_check;
mod writes;
pub use kind_preview::*;
pub use preview::*;
pub use resolve::{Resolution, ResolveVia, resolution, resolve};
pub use writes::*;

use std::time::Duration;

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};

pub use super::{Op, decode};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    op: Op,
    params: Value,
}

impl Request {
    fn new(op: Op, mut params: Value) -> Self {
        // Entorhinal's published requests order the object members by name.
        params.sort_all_objects();
        Self { op, params }
    }

    pub fn op(&self) -> Op {
        self.op
    }

    pub fn is_approval_prepare(&self) -> bool {
        self.op == Op::CatalogReviewPrepare && self.params["change"].get("approve_here").is_some()
    }

    /// The request's parameters, as a recorded reply is matched against.
    pub fn params(&self) -> &Value {
        &self.params
    }

    pub fn body(&self) -> Vec<u8> {
        super::request(self.op, &self.params).2
    }

    /// The same target, bind identity, body and deadline as a managed call,
    /// for a caller that must check the connection between open and request.
    pub fn route_parts(&self) -> (super::Request, subc_client_rs::CallOptions) {
        let options = if is_write(self.op) {
            super::operation_options(self.op, write_options(), None)
        } else {
            read_options(self.op)
        };
        (super::request(self.op, &self.params), options)
    }

    pub async fn call(&self, consumer: &SubcConsumer) -> Result<Vec<u8>, CallError> {
        if is_write(self.op) {
            return self.call_write(consumer).await;
        }
        let (target, identity, body) = super::request(self.op, &self.params);
        super::call(consumer, target, identity, body, read_options(self.op)).await
    }

    /// Sends a change to this computer's Entorhinal, for a place that says
    /// what became of its check of the person: a refusal keeps the reason the
    /// check gave.
    pub async fn call_checked(&self, consumer: &SubcConsumer) -> Result<Vec<u8>, CheckedCall> {
        self.call_write(consumer).await.map_err(CheckedCall)
    }

    async fn call_write(&self, consumer: &SubcConsumer) -> Result<Vec<u8>, CallError> {
        let (target, identity, body) = super::request(self.op, &self.params);
        consumer
            .call(
                target,
                identity,
                body,
                super::operation_options(self.op, write_options(), None),
            )
            .await
    }
}

/// The changes among these requests: each is sent once, never again by
/// the app on its own, and waits as long as the computer's check can take.
fn is_write(op: Op) -> bool {
    matches!(
        op,
        Op::ProjectAddRoot
            | Op::ProjectRebindRoot
            | Op::ProjectRelocateRoot
            | Op::ProjectRemoveRoot
            | Op::ProjectRemove
            | Op::WorkspaceRemove
            | Op::ProjectRegisterMany
            | Op::ProjectFolderAdd
            | Op::ProjectFolderCancel
            | Op::CatalogRemoveFromAll
            | Op::CatalogAutoUpdatesSet
            | Op::CatalogReviewApply
            | Op::CatalogPublishRelease
    )
}

fn write_options() -> subc_client_rs::CallOptions {
    subc_client_rs::CallOptions {
        timeout: WRITE_WAIT,
        ..Default::default()
    }
}

/// How long a read waits. An update's preview, and a review's comparison,
/// compare two whole archives first. Preparing a review fetches and checks
/// every package the change brings and asks each module that uses them.
fn read_options(op: Op) -> subc_client_rs::CallOptions {
    if matches!(
        op,
        Op::ProjectsEnumerate | Op::CatalogReviewPrepare | Op::CatalogReviewCompare
    ) {
        super::full_read_options()
    } else {
        super::call_options()
    }
}

/// The computer's confirmation can take 270 seconds, including on a paired
/// computer. Folder changes, Catalog changes and the automatic update
/// switch allow for that wait. Preparing or reading a review asks for no
/// confirmation.
const WRITE_WAIT: Duration = Duration::from_secs(300);

pub fn enumerate() -> Request {
    Request::new(Op::ProjectsEnumerate, json!({}))
}

pub fn computers() -> Request {
    Request::new(Op::ProjectComputers, json!({}))
}

/// Opens the notices that [`computers`] may have changed. Its frames are
/// the same cursor-only resync notices as the installed list's, read by
/// [`installed_watch::follow_computers`].
pub fn computers_watch() -> Request {
    Request::new(Op::ProjectComputersWatch, json!({}))
}

pub fn context(folder: &str) -> Request {
    Request::new(Op::ProjectContext, json!({"folder": folder}))
}

pub fn get_pack(project_id: &str) -> Request {
    Request::new(Op::ProjectGetPack, json!({"project_id": project_id}))
}

pub fn catalog_defaults() -> Request {
    Request::new(Op::ProjectCatalogDefaults, json!({}))
}

// Used with a field default so explicit null and a missing field remain distinct.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(de).map(Some)
}

// Used with a field default for a member that is either left out or holds a
// value. The folder-job and GitHub replies leave out what they don't say,
// so an explicit null there is refused rather than read as left out.
fn omitted_or<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    de: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(de).map(Some)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    pub workspaces: Option<Vec<Workspace>>,
    pub projects: Option<Vec<Project>>,
}

impl Listing {
    pub fn project(&self, id: &str) -> Option<&Project> {
        self.projects
            .as_ref()?
            .iter()
            .find(|row| row.id() == Some(id))
    }

    pub fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces
            .as_ref()?
            .iter()
            .find(|row| row.workspace_id.as_deref() == Some(id))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub workspace_id: Option<String>,
    pub name: String,
    // Older replies may omit the field; only explicit null says there is no folder.
    #[serde(default, deserialize_with = "present")]
    pub root: Option<Option<String>>,
    pub file_id: Option<String>,
    pub approval: Option<Approval>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    project_id: Option<String>,
    pub name: String,
    pub workspace_id: Option<String>,
    pub roots: Option<Vec<String>>,
    pub root_records: Option<Vec<RootRecord>>,
    /// `true` only for a project registered with no folder, which can never
    /// get one. Not the same as a project whose folders this computer
    /// lacks, or one whose `roots` are empty: Entorhinal says which by this
    /// member alone. An Entorhinal from before such projects leaves it out.
    #[serde(default)]
    rootless: Option<bool>,
}

impl Project {
    pub fn id(&self) -> Option<&str> {
        self.project_id.as_deref().filter(|id| !id.is_empty())
    }

    /// Whether the project was made with no folder, as Entorhinal marks it.
    pub fn without_folder(&self) -> bool {
        self.rootless == Some(true)
    }

    /// `register` creates unknown ids, so renaming must use an id from a list row.
    pub fn rename(&self, name: &str, request_key: &str) -> Option<Write> {
        Some(Write::rename(self.id()?, name, request_key))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RootRecord {
    pub root: String,
    /// Omitted for a folder with no recorded moves, and by earlier services.
    #[serde(rename = "replacedRoots")]
    pub replaced_roots: Option<Vec<String>>,
    #[serde(rename = "registrationEpoch")]
    pub registration_epoch: Option<String>,
    /// Only a new enough enumeration identifies the registration even
    /// while the directory is absent and has no observable binding.
    #[serde(rename = "registrationRevision")]
    pub registration_revision: Option<String>,
    #[serde(default, deserialize_with = "root_identity")]
    pub identity: Option<RootIdentity>,
    pub approval: Option<Approval>,
    pub reason: Option<String>,
    pub remotes: Option<Vec<Remote>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootIdentity {
    Bound,
    Unbound,
    Replaced,
    Retired,
    Unverifiable,
}

fn root_identity<'de, D: Deserializer<'de>>(de: D) -> Result<Option<RootIdentity>, D::Error> {
    // A newer service can add an identity without making its root unreadable.
    Ok(serde_json::from_value(Value::deserialize(de)?).ok())
}

impl RootRecord {
    pub fn needs_binding(&self) -> bool {
        matches!(
            self.identity,
            Some(RootIdentity::Replaced | RootIdentity::Unbound)
        )
    }

    pub fn missing(&self) -> bool {
        self.identity == Some(RootIdentity::Unverifiable)
            && !self
                .approval
                .as_ref()
                .is_some_and(|approval| approval.state == ApprovalState::Approved)
    }

    pub fn reason(&self) -> Option<&str> {
        self.reason
            .as_deref()
            .or_else(|| self.approval.as_ref()?.reason.as_deref())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Remote {
    Url(String),
    Named { url: String },
    Other(Value),
}

impl Remote {
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::Url(url) | Self::Named { url } => Some(url),
            Self::Other(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub state: ApprovalState,
    pub journal_seq: Option<u64>,
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalState {
    Approved,
    Unapproved,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Domain {
    pub project_id: String,
    // A reply without this fact is not a reply that explicitly clears it.
    #[serde(default, deserialize_with = "present")]
    pub domain: Option<Option<String>>,
    /// The project's memory pack, which the project's context
    /// (`context.project`) gives beside its domain. None where that pack
    /// can't be read.
    #[serde(default, deserialize_with = "readable")]
    pub project_pack: Option<PackRead>,
}

/// A member read when the app can read it. One it can't is logged and left
/// out, so it doesn't fail the reply around it.
fn readable<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(
    de: D,
) -> Result<Option<T>, D::Error> {
    let value = Value::deserialize(de)?;
    if value.is_null() {
        return Ok(None);
    }
    Ok(serde_json::from_value(value)
        .inspect_err(|error| log_line!("project context pack: {error}"))
        .ok())
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PackRead {
    pub project_id: String,
    pub state: PackState,
    pub pack: Option<Pack>,
    pub local: Option<bool>,
    pub status: Option<Value>,
}

impl PackRead {
    /// A registry status is authoritative only if it says whether this
    /// version is blocked; the absence of a status is not a block.
    pub fn blocked(&self) -> Option<bool> {
        self.status.as_ref()?.get("blocked")?.as_bool()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackState {
    Unset,
    Set,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Pack {
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CatalogDefault {
    pub domain: String,
    pub pack: String,
}

#[derive(Deserialize)]
struct Defaults {
    defaults: Vec<CatalogDefault>,
}

pub fn listing(bytes: &[u8]) -> serde_json::Result<Listing> {
    decode(bytes)
}

/// A paired enumeration keeps rows as served until the proposal names its
/// target. A malformed unrelated row cannot stand in for that target.
#[derive(Debug, Deserialize)]
pub struct PairedListing {
    workspaces: Option<Value>,
    projects: Option<Value>,
}

pub fn paired_listing(bytes: &[u8]) -> serde_json::Result<PairedListing> {
    decode(bytes)
}

impl PairedListing {
    fn exact<'a>(rows: Option<&'a Value>, key: &str, id: &str) -> Option<&'a Value> {
        if id.trim().is_empty() {
            return None;
        }
        let mut matches = rows?
            .as_array()?
            .iter()
            .filter(|row| row.get(key).and_then(Value::as_str) == Some(id));
        let row = matches.next()?;
        matches.next().is_none().then_some(row)
    }

    pub fn project(&self, id: &str) -> Option<Project> {
        let row = Self::exact(self.projects.as_ref(), "projectId", id)?;
        // The local decoder treats null like an omitted list. Only omission
        // or an empty array can confirm an explicitly folderless project.
        if ["roots", "rootRecords"]
            .iter()
            .any(|key| row.get(key).is_some_and(Value::is_null))
        {
            return None;
        }
        serde_json::from_value(row.clone()).ok()
    }

    pub fn workspace(&self, id: &str) -> Option<Workspace> {
        let row = Self::exact(self.workspaces.as_ref(), "workspaceId", id)?;
        serde_json::from_value(row.clone()).ok()
    }
}

pub fn domain(bytes: &[u8]) -> serde_json::Result<Domain> {
    decode(bytes)
}

pub fn pack(bytes: &[u8]) -> serde_json::Result<PackRead> {
    let read: PackRead = decode(bytes)?;
    if let Some(status) = &read.status
        && read.blocked().is_none()
    {
        log_line!("project.get_pack: unrecognized status: {status}");
    }
    Ok(read)
}

pub fn defaults(bytes: &[u8]) -> serde_json::Result<Vec<CatalogDefault>> {
    decode::<Defaults>(bytes).map(|result| result.defaults)
}

#[cfg(test)]
mod tests;
