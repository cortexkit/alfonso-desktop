use std::{borrow::Cow, future::Future};

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Approval, ApprovalState, Op, Pack, PackState, Request, WRITE_WAIT, decode};
use crate::gate::Operation;
use crate::wire::bindings::Binding;
use crate::wire::conn::{CancelWrite, DetailsCatalog, PairedError, PairedFailure};
use crate::wire::settings::lifecycle::{OperatorPrompt, OperatorPromptState};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Write {
    request: Request,
    target: String,
}

impl Write {
    /// Two presses can share a request key only if every other argument
    /// matches. The request constructor sorts the members of each object.
    fn same_change(&self, other: &Self) -> bool {
        fn arguments(write: &Write) -> impl Iterator<Item = (&String, &Value)> {
            write
                .request
                .params()
                .as_object()
                .expect("project write parameters")
                .iter()
                .filter(|(name, _)| *name != "requestKey")
        }
        self.request.op() == other.request.op()
            && self.target == other.target
            && arguments(self).eq(arguments(other))
    }

    fn new(op: Op, target: &str, params: Value) -> Self {
        Self {
            request: Request::new(op, params),
            target: target.into(),
        }
    }

    /// Registers project `project` with its one folder, or with none when
    /// `folder` is `None`: Entorhinal then makes a project that never takes
    /// a folder (`roots: []`, read back as the list row's `rootless`). The
    /// app names that project's id itself, as it does any project's, so New
    /// Alfonso's one press can name the project its hire goes into.
    pub fn register(
        project: &str,
        name: &str,
        folder: Option<&str>,
        workspace: Option<&str>,
        key: &str,
    ) -> Self {
        let roots: Vec<&str> = folder.into_iter().collect();
        Self::new(
            Op::ProjectRegister,
            project,
            json!({"projectId": project, "name": name, "roots": roots, "workspaceId": workspace, "requestKey": key}),
        )
    }

    pub(super) fn rename(project: &str, name: &str, key: &str) -> Self {
        Self::new(
            Op::ProjectRegister,
            project,
            json!({"projectId": project, "name": name, "requestKey": key}),
        )
    }

    pub fn approve(folder: &str) -> Self {
        Self::new(Op::ProjectApproveRoot, folder, json!({"root": folder}))
    }

    pub fn rebind(project: &str, folder: &str) -> Self {
        Self::new(Op::ProjectRebindRoot, project, json!({"root": folder}))
    }

    /// Approves one existing project folder on a paired computer, as named
    /// by its canonical path and exact registration in the reviewed listing.
    pub fn approve_paired_root(folder: &str, registration_epoch: &str) -> Self {
        Self::new(
            Op::ProjectApproveRootConfirmed,
            folder,
            json!({"root":folder, "expected_registration_epoch":registration_epoch}),
        )
    }

    /// Approves the existing folder of one workspace on a paired computer.
    /// The service checks the folder's file id before asking the person.
    /// We also require the reply to name the workspace and path they saw.
    pub fn approve_workspace_root(workspace: &str, folder: &str, file_id: &str) -> Self {
        Self::new(
            Op::ProjectApproveWorkspaceRootConfirmed,
            folder,
            json!({"workspaceId":workspace, "expected_file_id":file_id}),
        )
    }

    pub fn add_root(project: &str, folder: &str) -> Self {
        Self::new(
            Op::ProjectAddRoot,
            project,
            json!({"projectId": project, "root": folder}),
        )
    }

    pub fn remove_root(project: &str, folder: &str) -> Self {
        Self::new(
            Op::ProjectRemoveRoot,
            project,
            json!({"projectId": project, "root": folder}),
        )
    }

    pub fn assign(project: &str, workspace: &str, key: Option<&str>) -> Option<Self> {
        (!workspace.is_empty()).then(|| Self::assignment(project, Some(workspace), None, key))
    }

    pub(super) fn assignment(
        project: &str,
        workspace: Option<&str>,
        new_name: Option<&str>,
        key: Option<&str>,
    ) -> Self {
        let mut params = json!({"projectId": project, "workspaceId": workspace});
        if let Some(name) = new_name {
            params["workspaceName"] = json!(name);
        }
        if let Some(key) = key {
            params["requestKey"] = json!(key);
        }
        Self::new(Op::ProjectAssignWorkspace, project, params)
    }

    pub fn workspace_root(workspace: &str, folder: Option<&str>, key: Option<&str>) -> Self {
        let mut params = json!({"workspaceId": workspace, "root": folder});
        if let Some(key) = key {
            params["requestKey"] = json!(key);
        }
        Self::new(Op::ProjectSetWorkspaceRoot, workspace, params)
    }

    pub fn domain(project: &str, domain: Option<&str>, key: &str) -> Self {
        Self::new(
            Op::ProjectSetDomain,
            project,
            json!({"project_id": project, "domain": domain, "request_key": key}),
        )
    }

    /// Sets the project's own pack to one exact version.
    pub fn set_pack(project: &str, name: &str, version: &str, key: &str) -> Self {
        Self::new(
            Op::ProjectSetPack,
            project,
            json!({"project_id": project, "name": name, "version": version, "request_key": key}),
        )
    }

    /// Removes the project's own pack, so it uses its domain's default.
    pub fn clear_pack(project: &str, key: &str) -> Self {
        Self::new(
            Op::ProjectClearPack,
            project,
            json!({"project_id": project, "request_key": key}),
        )
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    pub fn operation(&self) -> Operation {
        Operation {
            kind: self.request.op().name(),
            target: self.target.clone(),
            choice: String::from_utf8(self.request.body()).expect("JSON is UTF-8"),
        }
    }

    pub fn accept(&self, result: Result<Vec<u8>, CallError>) -> Result<Written, Failure> {
        self.take(result)
    }

    /// Reads the answer to this step, however it was sent. A reply that
    /// names another change may not be this one's.
    fn take<E: StepError>(&self, result: Result<Vec<u8>, E>) -> Result<Written, E::Stop> {
        let op = self.request.op();
        let reply = reply(op, Some(&self.target), result)?;
        if !self.matches(&reply) {
            log_line!(
                "projects: {} reply did not identify the requested change",
                op.name()
            );
            return Err(Failure::Unanswered.into());
        }
        Ok(reply)
    }

    /// Whether a paired computer's reply confirms the very change this step
    /// asked for, beyond naming its project or workspace. A register must
    /// keep the name it was given: the same id under another name is some
    /// other registration, and the steps after it mustn't build on it. A
    /// workspace folder is set only by a reply that names a folder, and
    /// cleared only by one that names none; the folder named may be spelled
    /// differently from the one asked for, as that computer resolves it. A
    /// reply without the folder member says neither.
    fn confirmed_on_paired(&self, bytes: &[u8]) -> bool {
        let Ok(reply) = decode::<Value>(bytes) else {
            return false;
        };
        let params = self.request.params();
        match self.request.op() {
            Op::ProjectRegister => reply.get("name") == params.get("name"),
            Op::ProjectSetWorkspaceRoot => match (reply.get("root"), &params["root"]) {
                (Some(Value::Null), Value::Null) => true,
                (Some(Value::String(root)), Value::String(_)) => !root.trim().is_empty(),
                _ => false,
            },
            _ => true,
        }
    }

    fn matches(&self, reply: &Written) -> bool {
        let params = &self.request.params;
        match reply {
            Written::Registered(value) => value.project_id == self.target,
            Written::Approved(value) if self.request.op() == Op::ProjectApproveRootConfirmed => {
                value.canonical_root == self.target
                    && !value.registration_epoch.trim().is_empty()
                    && params["expected_registration_epoch"] == value.registration_epoch
            }
            Written::Approved(value) => !value.canonical_root.is_empty(),
            Written::Rebound(value) => {
                value.project_id == self.target
                    && params["root"] == value.canonical_root
                    && value.identity == super::RootIdentity::Bound
                    && !value.registration_epoch.is_empty()
            }
            Written::Assigned(value) => {
                value.project_id == self.target
                    && params["workspaceId"] == json!(value.workspace_id)
            }
            Written::WorkspaceRoot(value)
                if self.request.op() == Op::ProjectApproveWorkspaceRootConfirmed =>
            {
                params["workspaceId"] == value.workspace_id
                    && value.root.as_ref() == Some(&self.target)
                    && value
                        .approval
                        .as_ref()
                        .is_some_and(|approval| approval.state == ApprovalState::Approved)
            }
            Written::WorkspaceRoot(value) => value.workspace_id == self.target,
            Written::Domain(value) => value.project_id == self.target,
            // A picked folder can resolve to a different canonical path.
            Written::FolderAdded(value) => {
                value.change.project_id == self.target && !value.change.root.is_empty()
            }
            Written::FolderRemoved(value) => {
                value.project_id == self.target && params["root"] == value.root
            }
            Written::Pack(value) => {
                value.project_id == self.target
                    && match self.request.op() {
                        Op::ProjectClearPack => value.state == PackState::Unset,
                        _ => {
                            value.state == PackState::Set
                                && value.pack.as_ref().is_some_and(|pack| {
                                    params["name"] == pack.name && params["version"] == pack.version
                                })
                        }
                    }
            }
        }
    }
}

/// A control fixes the whole change when the person presses it, before the
/// first request leaves. Retrying needs another press and keeps the original
/// bytes for the remaining calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    steps: Vec<Write>,
    next: usize,
    registered: Option<Registered>,
    /// The reply that confirmed a workspace folder step, which says whether
    /// the folder still waits for approval there.
    workspace_root: Option<WorkspaceRoot>,
}

impl Pending {
    /// A corrected import may reorder projects and change their workspaces.
    /// Reuse only matching steps for this project, never a step by position
    /// in the previous review.
    pub fn resume_import(&mut self, previous: &[Self]) {
        let first = &self.steps[0];
        let Some(old) = previous
            .iter()
            .find(|old| old.steps[0].target == first.target)
        else {
            return;
        };
        // The registry list may not have caught up with a successful register.
        // A second register can't move the project. Keep the receipt and send
        // only the assignment if the person chose a different workspace.
        if first.request.op() == Op::ProjectRegister && old.registered.is_some() {
            let before = old.steps[0].request.params();
            let after = first.request.params();
            if before["roots"] != after["roots"] || before["name"] != after["name"] {
                return;
            }
            if let Some(workspace) = after["workspaceId"].as_str()
                && (before["workspaceId"] != workspace || old.steps.len() > 1)
            {
                let assign = Write::assignment(
                    &first.target,
                    Some(workspace),
                    None,
                    after["requestKey"].as_str(),
                );
                self.steps.push(assign);
            }
            self.steps[0] = old.steps[0].clone();
            self.registered.clone_from(&old.registered);
        }
        for (index, (step, earlier)) in self.steps.iter_mut().zip(&old.steps).enumerate() {
            if !step.same_change(earlier) {
                break;
            }
            step.clone_from(earlier);
            if index < old.next {
                self.next = index + 1;
            }
        }
    }

    pub fn one(write: Write) -> Self {
        Self::new(vec![write])
    }

    pub fn add_workspace(project: NewProject<'_>, workspace: NewWorkspace<'_>) -> Self {
        let mut steps = vec![
            Write::register(project.id, project.name, project.folder, None, project.key),
            Write::assignment(
                project.id,
                Some(workspace.id),
                Some(workspace.name),
                Some(workspace.key),
            ),
        ];
        if let Some((folder, key)) = workspace.folder {
            steps.push(Write::workspace_root(workspace.id, Some(folder), Some(key)));
        }
        Self::new(steps)
    }

    /// Moves an existing project into a new workspace, which the move
    /// makes, as making a workspace with a new project does.
    pub fn new_workspace_for(project: &str, workspace: NewWorkspace<'_>) -> Self {
        Self::one(Write::assignment(
            project,
            Some(workspace.id),
            Some(workspace.name),
            Some(workspace.key),
        ))
    }

    /// A new project in `workspace`, then its kind when one is picked: one
    /// press adds both. `domain` is the kind and the request key of its
    /// write; a project with no kind picked is only added.
    pub fn add_project(
        project: NewProject<'_>,
        workspace: &str,
        domain: Option<(&str, &str)>,
    ) -> Self {
        let mut steps = vec![Write::register(
            project.id,
            project.name,
            project.folder,
            Some(workspace),
            project.key,
        )];
        if let Some((domain, key)) = domain {
            steps.push(Write::domain(project.id, Some(domain), key));
        }
        Self::new(steps)
    }

    /// A new project that a batch registered (see [`super::register_many`]), as
    /// if its own registration had gone through: nothing is left to send, and
    /// [`Self::resume_import`] can build on it.
    pub fn registered_in_batch(
        project: NewProject<'_>,
        workspace: &str,
        reply: Registered,
    ) -> Self {
        Self {
            next: 1,
            registered: Some(reply),
            ..Self::add_project(project, workspace, None)
        }
    }

    fn new(steps: Vec<Write>) -> Self {
        Self {
            steps,
            next: 0,
            registered: None,
            workspace_root: None,
        }
    }

    pub fn next_op(&self) -> Option<Op> {
        Some(self.steps.get(self.next)?.request.op())
    }

    /// What the change is about, by id: the project its first step names.
    pub fn target(&self) -> &str {
        &self.steps[0].target
    }

    pub fn registered(&self) -> Option<&Registered> {
        self.registered.as_ref()
    }

    /// The reply that confirmed the workspace folder step, once one did.
    pub fn workspace_root(&self) -> Option<&WorkspaceRoot> {
        self.workspace_root.as_ref()
    }

    /// How many of the steps, from the first, were confirmed.
    pub fn confirmed(&self) -> usize {
        self.next
    }

    /// Each step's operation, in the order they are sent.
    pub fn ops(&self) -> Vec<Op> {
        self.steps.iter().map(|step| step.request.op()).collect()
    }

    /// The arguments of the first step that is `op`, as they are sent.
    pub fn params_of(&self, op: Op) -> Option<&Value> {
        self.steps
            .iter()
            .find(|step| step.request.op() == op)
            .map(|step| step.request.params())
    }

    /// Only a completed assignment can turn a typed name into a workspace
    /// the person can refer to by id on a later press.
    pub fn created_workspace(&self) -> Option<(&str, &str)> {
        self.steps[..self.next].iter().find_map(|step| {
            let params = step.request.params();
            Some((
                params["workspaceId"].as_str()?,
                params["workspaceName"].as_str()?,
            ))
        })
    }

    pub fn operation(&self) -> Option<Operation> {
        let remaining = &self.steps[self.next..];
        let first = remaining.first()?;
        if remaining.len() == 1 {
            return Some(first.operation());
        }
        let kind = if remaining
            .iter()
            .any(|write| write.request.op() == Op::ProjectAssignWorkspace)
        {
            "workspace.add"
        } else {
            "project.add"
        };
        // Include each method and every argument, including request keys. A
        // different target, folder, name, or retry step is a different press.
        let choice = remaining
            .iter()
            .map(|w| String::from_utf8(w.request.body()).expect("JSON is UTF-8"))
            .collect::<Vec<_>>()
            .join("\n");
        Some(Operation {
            kind,
            target: first.target.clone(),
            choice,
        })
    }

    pub async fn send(&mut self, consumer: &SubcConsumer) -> Result<(), Failure> {
        self.send_with(|request| async move { request.call_write(consumer).await })
            .await
    }

    pub async fn send_with<F, Fut, E>(&mut self, call: F) -> Result<(), E::Stop>
    where
        F: Fn(Request) -> Fut,
        Fut: Future<Output = Result<Vec<u8>, E>>,
        E: StepError,
    {
        self.send_steps(|steps| call(steps[0].request.clone()), |_, _| true)
            .await
    }

    /// Sends the remaining steps to the paired computer `binding` reaches,
    /// through the offers `catalog` saw there. Each step goes only while
    /// that computer still offers its operation, the operation of every
    /// step after it, and the listing that shows what the change made.
    /// Once `cancel` is set no further step leaves: a step already on its
    /// way runs to its answer, which may not come. A step is confirmed only
    /// by a reply that says the change it asked for was made, which a
    /// paired computer's reply is read more strictly for than this
    /// computer's.
    pub async fn send_paired(
        &mut self,
        catalog: &DetailsCatalog,
        binding: &Binding,
        cancel: &CancelWrite,
    ) -> Result<(), PairedStop> {
        self.send_paired_checked(catalog, binding, cancel, |_| std::future::ready(true))
            .await
    }

    /// As [`Self::send_paired`], and before each step leaves, `may_send`
    /// is asked with the step's place in the change, counted from the
    /// first. The app answers from what it holds then: the form or review
    /// the change was pressed in, the link it was pressed on and the
    /// listing it was reviewed against. A step it holds back is not sent,
    /// as one whose operation is no longer shared isn't, and nothing after
    /// it is either; where the app also cancelled the change, nothing is
    /// said of it.
    pub async fn send_paired_checked<C, Checked>(
        &mut self,
        catalog: &DetailsCatalog,
        binding: &Binding,
        cancel: &CancelWrite,
        may_send: C,
    ) -> Result<(), PairedStop>
    where
        C: Fn(usize) -> Checked,
        Checked: Future<Output = bool>,
    {
        let total = self.steps.len();
        let sent = self
            .send_steps(
                |steps| {
                    let write = &steps[0];
                    let op = write.request.op();
                    let later: Vec<Op> = steps[1..].iter().map(|step| step.request.op()).collect();
                    let body = write.request.body();
                    // The checked methods are distinct: older computers
                    // would silently ignore new arguments on the old ones.
                    let approval = matches!(
                        op,
                        Op::ProjectApproveRootConfirmed | Op::ProjectApproveWorkspaceRootConfirmed
                    );
                    let ready = approval
                        && total == 1
                        && !write.target.trim().is_empty()
                        && write.request.params().as_object().is_some_and(|args| {
                            args.values()
                                .all(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
                        });
                    let checked = may_send(total - steps.len());
                    async move {
                        if cancel.cancelled() || !checked.await || cancel.cancelled() {
                            return Err(PairedError::NotSent(PairedFailure::CannotBeReached));
                        }
                        if ready {
                            catalog.approve_folder(binding, op, body, cancel).await
                        } else if approval {
                            Err(PairedError::OperationNotShared)
                        } else {
                            catalog
                                .place(binding, op, &later, body, WRITE_WAIT, cancel)
                                .await
                        }
                    }
                },
                Write::confirmed_on_paired,
            )
            .await;
        match sent {
            // Whatever kept the step from leaving, the person had already
            // stopped the change, so nothing is said about it.
            Err(PairedStop::Unsent) if cancel.cancelled() => Err(PairedStop::Cancelled),
            sent => sent,
        }
    }

    /// The one loop every way of sending uses. `call` sends the first of
    /// the steps it is given, which are all those still to send. A reply
    /// `confirms` turns down is not this step's, as one naming another
    /// change isn't.
    async fn send_steps<F, Fut, E>(
        &mut self,
        call: F,
        confirms: impl Fn(&Write, &[u8]) -> bool,
    ) -> Result<(), E::Stop>
    where
        F: Fn(&[Write]) -> Fut,
        Fut: Future<Output = Result<Vec<u8>, E>>,
        E: StepError,
    {
        while let Some(write) = self.steps.get(self.next) {
            let result = call(&self.steps[self.next..]).await;
            if let Ok(bytes) = &result
                && !confirms(write, bytes)
            {
                log_line!(
                    "projects: {} reply did not confirm the requested change",
                    write.request.op().name()
                );
                return Err(Failure::Unanswered.into());
            }
            match write.take(result)? {
                Written::Registered(reply) => self.registered = Some(reply),
                Written::WorkspaceRoot(reply) => self.workspace_root = Some(reply),
                _ => {}
            }
            self.next += 1;
        }
        Ok(())
    }
}

pub struct NewProject<'a> {
    pub id: &'a str,
    pub name: &'a str,
    /// Its one folder; `None` makes a project with no folder.
    pub folder: Option<&'a str>,
    pub key: &'a str,
}

pub struct NewWorkspace<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub key: &'a str,
    pub folder: Option<(&'a str, &'a str)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registered {
    pub project_id: String,
    pub name: String,
    pub roots: Option<Vec<String>>,
    pub folder_approvals: Option<Vec<FolderApproval>>,
    pub generation: u64,
    pub noop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FolderApproval {
    pub root: String,
    pub state: ApprovalState,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approved {
    pub canonical_root: String,
    pub registration_epoch: String,
    pub generation: u64,
    pub noop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rebound {
    pub project_id: String,
    pub canonical_root: String,
    pub registration_epoch: String,
    pub identity: super::RootIdentity,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Assigned {
    pub project_id: String,
    /// Null where the project was taken out of every workspace, which the
    /// app reads but doesn't offer.
    pub workspace_id: Option<String>,
    pub generation: u64,
    pub noop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRoot {
    pub workspace_id: String,
    pub root: Option<String>,
    pub approval: Option<Approval>,
    pub generation: u64,
    pub noop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DomainChanged {
    pub project_id: String,
    pub domain: Option<String>,
    pub generation: u64,
    pub noop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RootChanged {
    pub project_id: String,
    pub root: String,
    pub generation: u64,
    pub noop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RootAdded {
    #[serde(flatten)]
    pub change: RootChanged,
    pub folder_approvals: Vec<FolderApproval>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PackChanged {
    pub project_id: String,
    pub state: PackState,
    // A cleared pack has no member; a set one names the pack now in use.
    #[serde(default)]
    pub pack: Option<Pack>,
    pub generation: u64,
    pub noop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    Registered(Registered),
    Approved(Approved),
    Rebound(Rebound),
    Assigned(Assigned),
    WorkspaceRoot(WorkspaceRoot),
    Domain(DomainChanged),
    FolderAdded(RootAdded),
    FolderRemoved(RootChanged),
    Pack(PackChanged),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Refusal(String),
    /// "Verify it's you" was asked for and didn't come to an answer, for
    /// example because its time ran out. Nothing was changed.
    NotVerified,
    FolderNotApproved(FolderProblem),
    RootConflict(Option<String>),
    /// An Alfonso of the project has a name another Alfonso already holds
    /// in the workspace it was to move to.
    NameConflict(NameClash),
    /// Ordered ids of the project heads whose reporting links block its move.
    SupervisorLinks(Vec<String>),
    /// Another computer runs an Entorhinal too old for the change
    /// (`peer_build_too_old`), by the computers' ids the refusal lists.
    PeerTooOld(Vec<String>),
    Unanswered,
}

/// A former checkout that lost its Git metadata is distinct from a project
/// that was registered as a plain folder from the start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderProblem {
    FolderMissing,
    FolderUnreadable,
    FolderPathChanged,
    NotAGitRepository,
    NotRepositoryRoot,
    GitIdentityUnavailable,
}

impl FolderProblem {
    fn from_detail(target: &str, detail: &Value) -> Option<Self> {
        if target.is_empty() || detail.get("root")?.as_str()? != target {
            return None;
        }
        Self::deserialize(detail.get("reason")?).ok()
    }

    fn words(self) -> &'static str {
        match self {
            Self::FolderMissing => "The folder is missing. Nothing was approved.",
            Self::FolderUnreadable => {
                "This computer couldn’t read the folder. Nothing was approved."
            }
            Self::FolderPathChanged => "The folder’s path changed. Nothing was approved.",
            Self::NotAGitRepository => {
                "This folder is no longer a Git checkout. Nothing was approved."
            }
            Self::NotRepositoryRoot => {
                "This folder is not the top folder of the Git repository. Nothing was approved."
            }
            Self::GitIdentityUnavailable => {
                "This computer couldn’t identify the Git repository. Nothing was approved."
            }
        }
    }
}

/// Who a `name_conflict` refusal names, by id. Each member is read on its
/// own and may be missing: a refusal that names fewer of them is still a
/// name clash, worded with what it does name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct NameClash {
    /// The project's Alfonso whose name is taken.
    pub agent_id: Option<String>,
    /// The Alfonso in the other workspace that holds the name.
    pub holder_agent_id: Option<String>,
    /// The workspace the project was to move to.
    pub workspace_id: Option<String>,
}

impl Failure {
    pub fn words(&self) -> &'static str {
        self.paired_words()
    }

    /// The local computer's refusal, with its own setup advice if it has any.
    pub fn words_with_prompt(&self, prompt: Option<&OperatorPrompt>) -> Cow<'static, str> {
        if self.cannot_ask() {
            cannot_ask_words(self.words(), prompt)
        } else {
            self.words().into()
        }
    }

    pub fn cannot_ask(&self) -> bool {
        matches!(self, Self::Refusal(code) if code == PRESENCE_UNAVAILABLE)
    }

    pub fn paired_words(&self) -> &'static str {
        let code = match self {
            Self::Refusal(code) => code,
            Self::FolderNotApproved(problem) => return problem.words(),
            Self::RootConflict(_) => return "This folder already belongs to another project.",
            Self::NameConflict(_) => return NAME_TAKEN,
            Self::SupervisorLinks(_) => return INVALID_SUPERVISOR,
            Self::PeerTooOld(_) => return PEER_TOO_OLD,
            Self::NotVerified => {
                return "Not changed. Verifying it\u{2019}s you didn\u{2019}t complete.";
            }
            Self::Unanswered => return "The change may not have been made. Check the list.",
        };
        if let Some(words) = presence_words(code) {
            return words;
        }
        match code.as_str() {
            "operator_approval_stale" => {
                "Something changed in the meantime. Check it and try again."
            }
            "root_conflict" => "This folder already belongs to another project.",
            "workspace_conflict" => "This project already belongs to another workspace.",
            "repository_owned" => "Another project already uses this repository.",
            "root_not_found" => "This folder couldn't be found.",
            "write_not_permitted" => "This change isn't allowed from here.",
            "root_not_bound" => "This folder isn't linked to the project and wasn't approved.",
            "root_replaced" => {
                "This folder was replaced or turned into a Git repository. It has to be approved again."
            }
            "root_identity_unverifiable" => {
                "The folder couldn’t be identified. Check that you can open it and that its Git files are intact."
            }
            "name_conflict" => NAME_TAKEN,
            "not_found" => "The project or workspace couldn't be found.",
            "invalid_params" => "The details of this change weren't accepted.",
            "not_absolute" => "Choose a folder starting from the top of a drive.",
            "not_a_directory" => "Choose a folder, not a file.",
            "project_unknown" => "This project couldn't be found.",
            "invalid_domain" => "This kind isn't a valid choice.",
            "project_rootless" => ROOTLESS,
            "project_id_occupied" => {
                "Another project already has this name. Use it, or choose another name."
            }
            "peer_build_too_old" => PEER_TOO_OLD,
            // Some computers haven't said they can make a shared change yet,
            // as for `peer_build_too_old`.
            "fleet_not_ready" => PEER_TOO_OLD,
            // Taking a project out of its workspace while Alfonsos work in
            // it, which the app doesn't offer.
            "workspace_required" => {
                "Move or retire the project's Fonsos first, so nothing was changed."
            }
            // Whom a head reports to works in the same workspace.
            "invalid_supervisor" => INVALID_SUPERVISOR,
            "workspace_exists" => "This workspace already exists.",
            "workspace_not_created" => {
                "Its new workspace couldn't be made, so the project wasn't added."
            }
            "request_key_conflict" | "request_key_reused" => {
                "The earlier attempt had different details. Check the list."
            }
            "request_key_reused_across_ops" => {
                "This attempt was already used for a different change."
            }
            _ => concat!(
                crate::module_name!(ENTORHINAL),
                " refused the change, so nothing was changed."
            ),
        }
    }
}

const INVALID_SUPERVISOR: &str = "The project's head reports to a workspace head here, so nothing was changed. \
    Change that first, at Place in the head's details.";

fn supervisor_links(op: Op, code: &str, detail: Option<&Value>) -> Option<Failure> {
    if op != Op::ProjectAssignWorkspace || code != "invalid_supervisor" {
        return None;
    }
    let detail = detail?;
    if detail.get("reason")?.as_str()? != "supervisor_link_crosses_workspace" {
        return None;
    }
    let heads = detail
        .get("links")?
        .as_array()?
        .iter()
        .map(|id| id.as_str().filter(|id| !id.is_empty()).map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    (!heads.is_empty()).then_some(Failure::SupervisorLinks(heads))
}

/// The words for a name clash when there are no names to put in them.
const NAME_TAKEN: &str = "A Fonso's name is already in use in that workspace.";

/// The words for `peer_build_too_old` when the computers' names aren't
/// known.
const PEER_TOO_OLD: &str = "One of your computers runs an older CortexKit that can\u{2019}t do this yet, so nothing was changed. Update CortexKit there, then try again.";

/// The words for `project_rootless`: a project made without a folder
/// refuses every way of giving it one.
pub const ROOTLESS: &str = "This project was made without a folder, so it can\u{2019}t get one. Make a separate project for the folder.";

pub const PRESENCE_UNAVAILABLE: &str = "operator_presence_unavailable";

/// A refusal of the computer's ability to ask, not of an individual check.
pub fn cannot_ask(code: &str, detail: Option<&Value>) -> bool {
    code == PRESENCE_UNAVAILABLE
        && !matches!(
            detail
                .and_then(|detail| detail.get("reason"))
                .and_then(Value::as_str),
            Some("timeout" | "queue_wait" | "queue_full" | "no_key" | "declined" | "person")
        )
}

/// Entorhinal uses the same system confirmation for different changes.
pub fn presence_refusal(code: &str, prompt: Option<&OperatorPrompt>) -> Option<Cow<'static, str>> {
    let first = presence_words(code)?;
    Some(if code == PRESENCE_UNAVAILABLE {
        cannot_ask_words(first, prompt)
    } else {
        first.into()
    })
}

/// Append the service's finished advice only to a refusal to ask on this computer.
pub fn cannot_ask_words<'a>(first: &'a str, prompt: Option<&OperatorPrompt>) -> Cow<'a, str> {
    match prompt {
        Some(prompt)
            if prompt.state != OperatorPromptState::Ready && !prompt.message.trim().is_empty() =>
        {
            format!("{first} {}", prompt.message).into()
        }
        _ => first.into(),
    }
}

pub fn presence_words(code: &str) -> Option<&'static str> {
    Some(match code {
        "operator_declined" => {
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed."
        }
        PRESENCE_UNAVAILABLE => {
            "This computer can’t ask you to verify it’s you, so nothing was changed."
        }
        "operator_confirmation_busy" => {
            "Verify it\u{2019}s you is already open for something else. Answer it, then try again."
        }
        _ => return None,
    })
}

pub fn write_reply(op: Op, result: Result<Vec<u8>, CallError>) -> Result<Written, Failure> {
    reply(op, None, result)
}

fn reply<E: StepError>(
    op: Op,
    target: Option<&str>,
    result: Result<Vec<u8>, E>,
) -> Result<Written, E::Stop> {
    let bytes = result.map_err(|error| error.stop(op, target))?;
    match op {
        Op::ProjectRegister => decode(&bytes).map(Written::Registered),
        Op::ProjectApproveRoot | Op::ProjectApproveRootConfirmed => {
            decode(&bytes).map(Written::Approved)
        }
        Op::ProjectRebindRoot => decode(&bytes).map(Written::Rebound),
        Op::ProjectAssignWorkspace => decode(&bytes).map(Written::Assigned),
        Op::ProjectSetWorkspaceRoot | Op::ProjectApproveWorkspaceRootConfirmed => {
            decode(&bytes).map(Written::WorkspaceRoot)
        }
        Op::ProjectSetDomain => decode(&bytes).map(Written::Domain),
        Op::ProjectAddRoot => decode(&bytes).map(Written::FolderAdded),
        Op::ProjectRemoveRoot => decode(&bytes).map(Written::FolderRemoved),
        Op::ProjectSetPack | Op::ProjectClearPack => decode(&bytes).map(Written::Pack),
        _ => return Err(Failure::Unanswered.into()),
    }
    .map_err(|error| {
        log_line!("projects: {} reply: {error}", op.name());
        Failure::Unanswered.into()
    })
}

/// What a call that didn't bring back a reply means for a step of a
/// change, for each way a step is sent. No later step is sent after it.
pub trait StepError {
    /// What the sender's caller is told. A reply that came but couldn't be
    /// read, or that named another change, is [`Failure::Unanswered`]: the
    /// change may or may not have been made.
    type Stop: From<Failure>;

    fn stop(self, op: Op, target: Option<&str>) -> Self::Stop;
}

/// A step sent to this computer's Entorhinal.
impl StepError for CallError {
    type Stop = Failure;

    fn stop(self, op: Op, target: Option<&str>) -> Failure {
        match self {
            CallError::Module(refusal) => {
                log_line!(
                    "projects: {}: {}: {}",
                    op.name(),
                    refusal.code,
                    refusal.message
                );
                if op == Op::ProjectApproveRoot
                    && refusal.code == "root_not_bound"
                    && let (Some(folder), Some(detail)) = (target, refusal.detail.as_ref())
                    && let Some(problem) = FolderProblem::from_detail(folder, detail)
                {
                    return Failure::FolderNotApproved(problem);
                }
                if refusal.code == PRESENCE_UNAVAILABLE
                    && !cannot_ask(&refusal.code, refusal.detail.as_ref())
                {
                    return Failure::NotVerified;
                }
                if refusal.code == "root_conflict" {
                    let owner = refusal
                        .detail
                        .as_ref()
                        .and_then(|detail| detail.get("project_id"))
                        .and_then(Value::as_str)
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned);
                    return Failure::RootConflict(owner);
                }
                if refusal.code == "name_conflict" {
                    let clash = refusal
                        .detail
                        .as_ref()
                        .and_then(|detail| {
                            NameClash::deserialize(detail)
                                .inspect_err(|error| {
                                    log_line!(
                                        "projects: {}: name_conflict detail: {error}",
                                        op.name()
                                    )
                                })
                                .ok()
                        })
                        .unwrap_or_default();
                    return Failure::NameConflict(clash);
                }
                if let Some(failure) = supervisor_links(op, &refusal.code, refusal.detail.as_ref())
                {
                    return failure;
                }
                if refusal.code == "peer_build_too_old" {
                    let computers = refusal
                        .detail
                        .as_ref()
                        .and_then(|detail| detail.get("computers"))
                        .and_then(Value::as_array)
                        .map(|ids| {
                            ids.iter()
                                .filter_map(Value::as_str)
                                .filter(|id| !id.is_empty())
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    return Failure::PeerTooOld(computers);
                }
                Failure::Refusal(refusal.code)
            }
            error @ CallError::RouteDead(_) => {
                super::super::log_link_detail("entorhinal", error.to_string());
                Failure::Unanswered
            }
            error => {
                log_line!("projects: {}: {error}", op.name());
                Failure::Unanswered
            }
        }
    }
}

/// Why a step sent to this computer's Entorhinal failed, with the reason its
/// check of the person gave. [`Failure`] keeps only the refusal's code, and
/// one code stands for a check nobody answered and for one that can't be
/// shown at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedStop {
    pub failure: Failure,
    /// `detail.reason` of `operator_presence_unavailable`, such as
    /// `timeout`; none for any other failure.
    pub reason: Option<String>,
}

impl From<Failure> for CheckedStop {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            reason: None,
        }
    }
}

/// A call to this computer's Entorhinal whose failure becomes a
/// [`CheckedStop`].
pub struct CheckedCall(pub CallError);

impl StepError for CheckedCall {
    type Stop = CheckedStop;

    fn stop(self, op: Op, target: Option<&str>) -> CheckedStop {
        let reason = match &self.0 {
            CallError::Module(refusal) if refusal.code == PRESENCE_UNAVAILABLE => refusal
                .detail
                .as_ref()
                .and_then(|detail| detail.get("reason"))
                .and_then(Value::as_str)
                .map(str::to_owned),
            _ => None,
        };
        CheckedStop {
            failure: self.0.stop(op, target),
            reason,
        }
    }
}

/// How a change sent to a paired computer stopped before its last step
/// was confirmed. The steps confirmed before it stay done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairedStop {
    /// The change was cancelled before this step left: nothing more was
    /// sent, and the person is told nothing about it.
    Cancelled,
    /// The step never left, because the link or an operation the change
    /// needs was gone. The computer refused nothing.
    Unsent,
    /// The computer refused the step.
    Refused(PairedRefusal),
    /// The step left and no reply confirmed it ([`Failure::Unanswered`]).
    Failed(Failure),
}

/// A paired computer's refusal of one step of a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedRefusal {
    /// [`Failure::Refusal`] with the computer's own code.
    pub failure: Failure,
    /// The computer couldn't ask for the person's confirmation because no
    /// approval key is set up there: `operator_presence_unavailable` with
    /// the reason `no_key`. Another reason, or none, is not this fact.
    pub missing_key: bool,
}

impl From<Failure> for PairedStop {
    fn from(failure: Failure) -> Self {
        Self::Failed(failure)
    }
}

/// A step sent over the link to a paired computer.
impl StepError for PairedError {
    type Stop = PairedStop;

    fn stop(self, op: Op, _target: Option<&str>) -> PairedStop {
        match self {
            Self::Refused {
                code,
                message,
                detail,
            } => {
                log_line!("projects: paired {}: {code}: {message}", op.name());
                let reason = detail.as_ref().and_then(|detail| detail.get("reason"));
                PairedStop::Refused(PairedRefusal {
                    missing_key: code == "operator_presence_unavailable"
                        && reason.and_then(Value::as_str) == Some("no_key"),
                    failure: supervisor_links(op, &code, detail.as_ref())
                        .unwrap_or(Failure::Refusal(code)),
                })
            }
            Self::Failed(reason) => {
                log_line!("projects: paired {}: {reason}", op.name());
                PairedStop::Failed(Failure::Unanswered)
            }
            Self::NotSent(reason) => {
                log_line!("projects: paired {} not sent: {reason}", op.name());
                PairedStop::Unsent
            }
            Self::OperationNotShared => {
                log_line!("projects: paired {} isn't shared", op.name());
                PairedStop::Unsent
            }
        }
    }
}
