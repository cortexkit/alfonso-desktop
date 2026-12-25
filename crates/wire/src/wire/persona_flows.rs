//! Prefrontal's per-agent switches, separate from Basal's installed flows.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubcConsumer};

use super::{Op, call_options, decode, request};
use crate::gate::Operation;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Persona {
    pub id: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Instance,
    Template,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    On,
    Off,
    Pending,
    Error,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Declaration {
    pub package: String,
    pub kind: Kind,
    pub state: State,
    pub off: bool,
    /// Before directional switches the service omitted both the requirement
    /// and `can_turn_on`, using `can_turn_off` for either direction.
    pub need: Option<super::agent_configuration::Need>,
    pub can_turn_on: Option<bool>,
    /// Older Prefrontal replies did not distinguish bound instances from switches.
    pub can_turn_off: Option<bool>,
    pub declared_version: u64,
    /// Catalog packages use a text version instead of the numeric declaration
    /// version. It is absent for an uninstalled package and for non-Catalog flows.
    pub package_version: Option<String>,
    pub pinned_version: Option<u64>,
    pub reason: Option<String>,
    /// The confirmed copies Prefrontal keeps for this Alfonso from the
    /// declaration, by flow id; an empty list says there is none. A
    /// template-only row, which makes no copies, leaves the member out, and
    /// so did Prefrontal before it listed copies: absent says nothing about
    /// copies, unlike an empty list. It never names a copy the Alfonso made
    /// separately.
    #[serde(default)]
    pub flow_ids: Option<Vec<String>>,
    /// The Catalog template id the package maps to. A plain-package row
    /// leaves it out because its package is already its template id, and so
    /// did Prefrontal before it mapped them.
    #[serde(default)]
    pub template_id: Option<String>,
}

impl Declaration {
    /// Catalog rows reserve numeric version zero, even when the package is
    /// absent and so has no text version to read.
    pub fn is_catalog(&self) -> bool {
        self.declared_version == 0 && self.template_id.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub agent_id: String,
    pub persona: Option<Persona>,
    pub flows: Vec<Declaration>,
}

#[derive(Deserialize)]
struct ListBody {
    agent_id: String,
    persona: Option<Persona>,
    flows: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Queued {
    pub package: String,
    pub action: String,
    pub state: String,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub agent: String,
    pub package: String,
    pub flow_id: String,
    pub flows: Vec<Queued>,
}

#[derive(Deserialize)]
struct ReceiptBody {
    agent: String,
    package: String,
    flow_id: String,
    flows: Vec<Value>,
}

fn rows<T: serde::de::DeserializeOwned>(rows: Vec<Value>) -> Vec<T> {
    rows.into_iter()
        .filter_map(|row| match serde_json::from_value(row.clone()) {
            Ok(decoded) => Some(decoded),
            Err(error) => {
                let id = row.get("package").and_then(Value::as_str).unwrap_or("?");
                crate::log_line!("persona flows: skipped {id}: {error}");
                None
            }
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    UnknownAgent,
    UnknownInstance,
    Mandatory,
    Unauthorized,
    InvalidRequest,
    Unanswered,
    Unreadable,
}

impl Failure {
    pub(super) fn from_call(op: Op, error: CallError) -> Self {
        if let CallError::Module(refusal) = error {
            crate::log_line!("prefrontal {}: {}", op.name(), refusal.code);
            return match refusal.code.as_str() {
                "agent_unknown" => Self::UnknownAgent,
                "flow_instance_unknown" => Self::UnknownInstance,
                "flow_mandatory" => Self::Mandatory,
                "unauthorized" | "plain_connection_refused" => Self::Unauthorized,
                "invalid_request" => Self::InvalidRequest,
                _ => Self::Unanswered,
            };
        }
        crate::log_line!("prefrontal {}: no reply", op.name());
        Self::Unanswered
    }
}

pub fn list_reply(bytes: &[u8]) -> Result<List, Failure> {
    let result: ListBody = decode(bytes).map_err(|error| {
        crate::log_line!("persona flows: unreadable list: {error}");
        Failure::Unreadable
    })?;
    Ok(List {
        agent_id: result.agent_id,
        persona: result.persona,
        flows: rows(result.flows),
    })
}

pub fn override_reply(bytes: &[u8]) -> Result<Receipt, Failure> {
    let result: ReceiptBody = decode(bytes).map_err(|error| {
        crate::log_line!("persona flows: unreadable override reply: {error}");
        Failure::Unreadable
    })?;
    Ok(Receipt {
        agent: result.agent,
        package: result.package,
        flow_id: result.flow_id,
        flows: rows(result.flows),
    })
}

pub fn list_params(agent: &str) -> Value {
    json!({"agent": agent})
}

/// What one Alfonso's persona flow list is read for, as the app last saw
/// it: the binding the Alfonso is read through, and the persona its
/// configuration was last read at. A list read for one of these is no
/// evidence about another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListScope {
    /// The number of the binding the Alfonso is read through now; none
    /// while it has none, such as while it waits for a paired computer.
    pub binding: Option<u64>,
    /// The persona and revision of the Alfonso's configuration as last
    /// read; none while no read of it is held, which says nothing about
    /// either.
    pub configuration: Option<ConfiguredAt>,
}

/// The persona an `agent.configuration` read names and the revision it
/// was at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfiguredAt {
    pub persona: String,
    pub version: Option<String>,
    pub revision: Option<u64>,
}

/// What the app holds of one Alfonso's persona flow list for its current
/// binding and persona.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListHeld<'a> {
    /// The newest list read. While the newest read failed it is the last
    /// good one, whose facts show only beside the failure and give no
    /// count, split or switch.
    pub list: Option<&'a List>,
    /// Why the newest read failed, while it did.
    pub failed: Option<Failure>,
    /// Whether `list` may give counts, splits and switches: the newest
    /// read gave it, and that read began after the persona's version and
    /// the configuration's revision last changed.
    pub current: bool,
}

pub async fn fetch_list(consumer: &SubcConsumer, agent: &str) -> Result<List, Failure> {
    let op = Op::CorePersonaFlowsList;
    let (target, identity, body) = request(op, &list_params(agent));
    let bytes = super::call(consumer, target, identity, body, call_options())
        .await
        .map_err(|error| Failure::from_call(op, error))?;
    list_reply(&bytes).and_then(|list| {
        if list.agent_id == agent {
            Ok(list)
        } else {
            crate::log_line!(
                "persona flows: list for {agent} answered for {}",
                list.agent_id
            );
            Err(Failure::Unreadable)
        }
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Override {
    pub agent: String,
    pub package: String,
    pub clear: bool,
}

impl Override {
    pub fn operation(&self) -> Operation {
        Operation::persona_flow(&self.agent, &self.package, self.clear)
    }

    pub fn params(&self) -> Value {
        if self.clear {
            json!({"agent": self.agent, "package": self.package, "clear": true})
        } else {
            json!({"agent": self.agent, "package": self.package, "disabled": true})
        }
    }

    pub async fn send(&self, consumer: &SubcConsumer) -> Result<Receipt, Failure> {
        self.send_using(async |op, params| {
            let (target, identity, body) = request(op, &params);
            // A second send, even after a busy refusal, needs another press.
            consumer.call(target, identity, body, call_options()).await
        })
        .await
    }

    pub async fn send_using(
        &self,
        call: impl AsyncFnOnce(Op, Value) -> Result<Vec<u8>, CallError>,
    ) -> Result<Receipt, Failure> {
        let op = Op::CorePersonaFlowsOverride;
        let bytes = call(op, self.params())
            .await
            .map_err(|error| Failure::from_call(op, error))?;
        let receipt = override_reply(&bytes)?;
        if receipt.agent == self.agent && receipt.package == self.package {
            Ok(receipt)
        } else {
            crate::log_line!("persona flows: override reply named another instance");
            Err(Failure::Unreadable)
        }
    }
}
