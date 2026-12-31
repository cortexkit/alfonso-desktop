//! Callosum's local-only access list for one paired phone or app.

use std::sync::{Arc, atomic::AtomicI64};

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};
use tokio::sync::mpsc;

pub use super::remote_pairing::Class;
use super::{Op, SnapshotEvent, call_options, request};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Access {
    pub fingerprint: String,
    pub name: String,
    pub class: Class,
    pub profile: String,
    pub customized: bool,
    pub revision: u64,
    pub modules: Vec<Module>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Module {
    pub module: String,
    pub display_name: String,
    pub state: Aggregate,
    pub view_only: bool,
    pub groups: Vec<Group>,
    pub operations: Vec<Use>,
}

impl Module {
    pub fn uses(&self) -> impl Iterator<Item = &Use> {
        self.operations
            .iter()
            .chain(self.groups.iter().flat_map(|group| &group.operations))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Group {
    pub id: String,
    pub title: String,
    /// A module may give a group a title without further explanation.
    pub description: Option<String>,
    pub state: Aggregate,
    pub operations: Vec<Use>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Use {
    pub name: String,
    pub surface: String,
    /// The catalog need not give an operation a title or a description.
    pub title: Option<String>,
    pub description: Option<String>,
    /// Callosum cannot classify a profile operation when its module is down.
    pub kind: Option<Kind>,
    pub source: Source,
    pub state: UseState,
    /// Only unavailable uses have a reason.
    pub reason: Option<Reason>,
    pub requires: Vec<UseRef>,
}

#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq)]
pub struct UseRef {
    pub module: String,
    /// A requirement Callosum could not resolve has no surface.
    pub surface: Option<String>,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum UseState {
    On,
    Off,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Aggregate {
    On,
    Off,
    Mixed,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Read,
    Change,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Profile,
    Declared,
    Both,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    RequiresUnavailable,
    ReleaseBuildRequired,
    ModuleNotRunning,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Refusal {
    pub target: UseRef,
    pub reason: Reason,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Preview {
    pub also_on: Vec<UseRef>,
    pub also_off: Vec<UseRef>,
    pub refused: Vec<Refusal>,
    /// Whether saving these changes asks the person at this computer first.
    /// Older versions of Connected Devices don't send it and never ask.
    #[serde(default)]
    pub asks: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct Saved {
    pub access: Access,
    pub refused: Vec<Refusal>,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub enum Target {
    Module(String),
    ViewOnly(String),
    Group {
        module: String,
        group: String,
    },
    Use {
        module: String,
        surface: String,
        name: String,
    },
}

impl Target {
    pub fn module(&self) -> &str {
        match self {
            Self::Module(module) | Self::ViewOnly(module) => module,
            Self::Group { module, .. } | Self::Use { module, .. } => module,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Change {
    pub target: Target,
    pub enabled: bool,
}

impl Change {
    fn params(&self) -> Value {
        let enabled = self.enabled;
        match &self.target {
            Target::Module(module) => json!({"module": module, "enabled": enabled}),
            Target::ViewOnly(module) => {
                json!({"module": module, "view_only": true, "enabled": enabled})
            }
            Target::Group { module, group } => {
                json!({"module": module, "group": group, "enabled": enabled})
            }
            Target::Use {
                module,
                surface,
                name,
            } => {
                json!({"module": module, "surface": surface, "name": name, "enabled": enabled})
            }
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewRequest {
    pub fingerprint: String,
    pub revision: u64,
    pub changes: Vec<Change>,
}

impl PreviewRequest {
    fn params(&self) -> Value {
        json!({
            "fingerprint": self.fingerprint,
            "revision": self.revision,
            "changes": self.changes.iter().map(Change::params).collect::<Vec<_>>(),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WriteKind {
    Save(Vec<Change>),
    Reset,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Write {
    pub fingerprint: String,
    pub revision: u64,
    pub request_id: String,
    pub kind: WriteKind,
}

impl Write {
    pub fn op(&self) -> Op {
        match self.kind {
            WriteKind::Save(_) => Op::CallosumDeviceAccessSave,
            WriteKind::Reset => Op::CallosumDeviceAccessReset,
        }
    }

    pub fn params(&self) -> Value {
        let mut params = json!({
            "fingerprint": self.fingerprint,
            "revision": self.revision,
            "request_id": self.request_id,
        });
        if let WriteKind::Save(changes) = &self.kind {
            params["changes"] = Value::Array(changes.iter().map(Change::params).collect());
        }
        params
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Failure {
    Conflict,
    Rejected,
    /// The person said no when this computer asked, or it couldn't ask, in
    /// the service's own words. Nothing changed.
    NotConfirmed {
        words: String,
        /// This computer can't ask until that is set up.
        setup_required: bool,
    },
    NotSent,
    Unknown,
}

const UNREAD: &str = "Couldn’t read what this device may use.";

/// The page says [`UNREAD`] whatever the reason was. Only the log says which.
fn unread(error: &CallError) -> String {
    let op = Op::CallosumDeviceAccessWatch;
    if let CallError::Module(refusal) = error {
        super::log_write_refusal("callosum", op.name(), refusal);
    } else {
        crate::log_line!("callosum {} ended: {error}", op.name());
    }
    UNREAD.into()
}

fn failure(op: Op, error: &CallError) -> Failure {
    if let CallError::Module(refusal) = error {
        super::log_write_refusal("callosum", op.name(), refusal);
        if refusal.code == "fed_conflict" {
            Failure::Conflict
        } else if let Some(words) = super::operator_confirmation::sentence(refusal) {
            Failure::NotConfirmed {
                words,
                setup_required: super::operator_confirmation::setup_required(refusal),
            }
        } else {
            Failure::Rejected
        }
    } else if super::maybe_sent(error) {
        Failure::Unknown
    } else {
        Failure::NotSent
    }
}

fn bare<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(bytes).map_err(|_| Failure::Unknown)
}

fn for_device(fingerprint: &str) -> Value {
    json!({ "fingerprint": fingerprint })
}

async fn call<T: serde::de::DeserializeOwned>(
    consumer: &SubcConsumer,
    op: Op,
    params: Value,
) -> Result<T, Failure> {
    let (target, identity, body) = request(op, &params);
    let bytes = super::call(consumer, target, identity, body, call_options())
        .await
        .map_err(|error| failure(op, &error))?;
    bare(&bytes)
}

pub async fn read(consumer: &SubcConsumer, fingerprint: &str) -> Result<Access, Failure> {
    call(
        consumer,
        Op::CallosumDeviceAccessRead,
        for_device(fingerprint),
    )
    .await
}

pub async fn preview(
    consumer: &SubcConsumer,
    preview: &PreviewRequest,
) -> Result<Preview, Failure> {
    call(consumer, Op::CallosumDeviceAccessPreview, preview.params()).await
}

/// Only the window's authorized press calls this. A failed call is not resent.
/// From Connected Devices 0.1.1 on, a change that switches something on again
/// asks the person at this computer first.
pub async fn send(consumer: &SubcConsumer, write: &Write) -> Result<Saved, Failure> {
    let op = write.op();
    let (target, identity, body) = request(op, &write.params());
    decode_write(
        op,
        super::call(
            consumer,
            target,
            identity,
            body,
            super::operation_options(op, super::call_options(), None),
        )
        .await,
    )
}

pub fn decode_write(op: Op, reply: Result<Vec<u8>, CallError>) -> Result<Saved, Failure> {
    bare(&reply.map_err(|error| failure(op, &error))?)
}

fn watch_body(bytes: &[u8]) -> Result<(Access, Vec<String>), String> {
    bare(bytes).map(|body| (body, Vec::new())).map_err(|_| {
        crate::log_line!(
            "callosum {}: an answer this app can't read",
            Op::CallosumDeviceAccessWatch.name()
        );
        UNREAD.to_owned()
    })
}

pub async fn watch(
    consumer: Arc<SubcConsumer>,
    fingerprint: &str,
    wanted: Arc<AtomicI64>,
    tx: mpsc::UnboundedSender<SnapshotEvent<Access>>,
) {
    super::watch_snapshot_params(
        consumer,
        Op::CallosumDeviceAccessWatch,
        for_device(fingerprint),
        wanted,
        tx,
        watch_body,
        unread,
    )
    .await;
}

#[cfg(test)]
mod tests;
