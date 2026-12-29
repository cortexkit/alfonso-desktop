//! The reads and changes made from one Alfonso's details dialog.

use std::sync::Arc;

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use super::{Op, decode, maybe_sent};
use crate::gate::Operation;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    op: Op,
    agent: String,
    params: Value,
}

impl Request {
    pub(super) fn new(op: Op, agent: &str, mut params: Value) -> Self {
        params.sort_all_objects();
        Self {
            op,
            agent: agent.into(),
            params,
        }
    }

    pub fn op(&self) -> Op {
        self.op
    }

    /// The Alfonso the request is about.
    pub fn agent(&self) -> &str {
        &self.agent
    }

    /// The request's params, as its body carries them.
    pub fn params(&self) -> &Value {
        &self.params
    }

    pub fn body(&self) -> Vec<u8> {
        super::request(self.op, &self.params).2
    }

    /// Names the exact request whose press or completed hold may send it.
    pub fn operation(&self) -> Operation {
        Operation {
            kind: self.op.name(),
            target: self.agent.clone(),
            choice: String::from_utf8(self.body()).expect("JSON is UTF-8"),
        }
    }

    /// How long the request may take: longer for one that waits on the
    /// person passing a computer's check.
    pub fn options(&self) -> CallOptions {
        if matches!(
            self.op,
            Op::AgentRename
                | Op::AgentSetAvatar
                | Op::AgentDispose
                | Op::PluginAccessGrant
                | Op::PluginAccessRevoke
                | Op::CoreAgentSetSupervisor
                | Op::AgentMove
                | Op::AgentMoveAbort
                | Op::AbilityAccessChoices
                | Op::AbilityAccessGrant
        ) {
            // Reading an ability's choices can take as long as a check
            // while this computer sets up the ability.
            return super::confirmation_options();
        }
        super::call_options()
    }

    pub async fn call(&self, consumer: &SubcConsumer) -> Result<Vec<u8>, CallError> {
        let (target, identity, body) = super::request(self.op, &self.params);
        let options = self.options();
        if matches!(self.op, Op::CoreAgentConfigure | Op::CoreAgentSwitchHarness) {
            return super::change_move::retry(options.timeout, None, |timeout| {
                consumer.call(
                    target.clone(),
                    identity.clone(),
                    body.clone(),
                    CallOptions {
                        timeout,
                        ..options.clone()
                    },
                )
            })
            .await;
        }
        consumer.call(target, identity, body, options).await
    }
}

pub fn rename(agent: &str, name: &str, key: &str) -> Request {
    Request::new(
        Op::AgentRename,
        agent,
        json!({"agent_id": agent, "name": name, "request_key": key}),
    )
}

pub fn set_avatar(agent: &str, kind: &str, version: u32, genome: &[u8], key: &str) -> Request {
    set_avatar_hex(agent, kind, version, &hex::encode(genome), key)
}

fn set_avatar_hex(agent: &str, kind: &str, version: u32, genome: &str, key: &str) -> Request {
    Request::new(
        Op::AgentSetAvatar,
        agent,
        json!({"agentId": agent, "type": kind, "version": version, "genome": genome, "request_key": key}),
    )
}

pub fn dispose(agent: &str, key: &str) -> Request {
    Request::new(
        Op::AgentDispose,
        agent,
        json!({"agent_id": agent, "request_key": key}),
    )
}

pub fn persona_choices(agent: &str) -> Request {
    Request::new(
        Op::CoreAgentPersonaChoices,
        agent,
        json!({"agentId": agent}),
    )
}

pub fn open_work(agent: &str) -> Request {
    Request::new(Op::CoreAgentOpenWork, agent, json!({"agentId": agent}))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Apply {
    Now,
    NextRefresh,
}

impl Apply {
    pub fn wire(self) -> &'static str {
        match self {
            Self::Now => "now",
            Self::NextRefresh => "next_refresh",
        }
    }
}

/// Gives `agent` the persona `persona`: an id, or for a private one its
/// selector, as [`PersonaChoice::sent`] says.
pub fn set_persona(agent: &str, persona: impl Into<Value>, apply: Apply) -> Request {
    persona_request(agent, persona, Some(apply.wire()))
}

fn persona_request(agent: &str, persona: impl Into<Value>, apply: Option<&str>) -> Request {
    let persona: Value = persona.into();
    let mut params = json!({"agent_id": agent, "persona": persona});
    if let Some(apply) = apply {
        params["apply"] = json!(apply);
    }
    Request::new(Op::CoreAgentSetPersona, agent, params)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Renamed {
    pub agent: RenamedAgent,
    pub generation: u64,
    pub incarnation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct RenamedAgent {
    pub agent_id: String,
    pub name: String,
    pub name_version: u64,
    pub agent_generation: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Avatar {
    #[serde(rename = "type")]
    pub wire: String,
    pub version: u32,
    #[serde(deserialize_with = "avatar_genome")]
    pub genome: Arc<[u8]>,
}

fn avatar_genome<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Arc<[u8]>, D::Error> {
    let hex = String::deserialize(input)?;
    hex::decode(hex)
        .map(Arc::from)
        .map_err(serde::de::Error::custom)
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AvatarChanged {
    pub avatar: Avatar,
    pub generation: u64,
    pub incarnation: String,
    applied: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Disposed {
    pub gone: Gone,
    pub generation: u64,
    pub incarnation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Gone {
    pub at: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PersonaSource {
    Builtin,
    Catalog {
        package: String,
        version: String,
    },
    /// A private persona, made and kept on the computer that lists it.
    Local {
        /// The version's digest. Older replies leave it out.
        #[serde(default, deserialize_with = "text_or_none")]
        digest: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

/// A text, or none for anything else in its place: a digest that can't be
/// read must not take the whole list with it.
fn text_or_none<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(input)? {
        Value::String(text) => Some(text),
        _ => None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Persona {
    pub id: String,
    pub title: String,
    pub source: PersonaSource,
}

/// The name every private persona's id starts with.
const PRIVATE: &str = "local:";

impl Persona {
    /// Whether this is a private persona. An Alfonso's details name the one
    /// it runs without calling its source local, so the name decides too: no
    /// other persona's id starts so.
    pub fn is_private(&self) -> bool {
        matches!(self.source, PersonaSource::Local { .. }) || self.id.starts_with(PRIVATE)
    }

    /// The digest of a private persona's version, where the reply names it.
    pub fn digest(&self) -> Option<&str> {
        match &self.source {
            PersonaSource::Local { digest } => digest.as_deref(),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(from = "ServedChoice")]
pub struct PersonaChoice {
    pub persona: Persona,
    pub description: String,
    /// Before a hire there is no Alfonso whose persona this could be, and
    /// Prefrontal's list then leaves the mark out: absent means not current.
    pub current: bool,
    /// Older replies omit the default mark; an explicit false is distinct.
    pub is_default: Option<bool>,
    /// Whether it may be picked. A private persona whose exact version the
    /// list doesn't name never is, whatever the list says.
    pub selectable: bool,
    /// Whether this is the private persona's newest version, as the list
    /// says. None where it doesn't say, as in every older service's list, and
    /// for every persona that isn't private.
    pub latest: Option<bool>,
    /// The `{package, version}` that names a private persona's exact
    /// version, kept as it came to be sent back unchanged. None for every
    /// other persona, which its id names.
    pub selector: Option<Value>,
}

/// A choice as the list carries it.
#[derive(Deserialize)]
struct ServedChoice {
    #[serde(flatten)]
    persona: Persona,
    description: String,
    #[serde(default)]
    current: bool,
    #[serde(default, rename = "default")]
    is_default: Option<bool>,
    selectable: bool,
    // Read as whatever stands there, so that a mark or a selector this app
    // can't read costs its own choice something and never the list.
    #[serde(default)]
    latest: Value,
    #[serde(default)]
    selector: Option<Value>,
}

impl From<ServedChoice> for PersonaChoice {
    fn from(served: ServedChoice) -> Self {
        let ServedChoice {
            mut persona,
            description,
            current,
            is_default,
            mut selectable,
            latest,
            selector,
        } = served;
        let mut exact = None;
        let mut newest = None;
        if let PersonaSource::Local { digest } = &mut persona.source {
            newest = latest.as_bool();
            match selector.filter(|sent| names_version(sent, &persona.id, digest.as_deref())) {
                Some(sent) => {
                    *digest = sent["version"].as_str().map(str::to_owned);
                    exact = Some(sent);
                }
                None => {
                    log_line!(
                        "agent.persona_choices: {} can't be picked: no selector names its version",
                        persona.id
                    );
                    selectable = false;
                }
            }
        }
        Self {
            persona,
            description,
            current,
            is_default,
            selectable,
            latest: newest,
            selector: exact,
        }
    }
}

/// Whether `sent` names one version of the private persona `id`: that very
/// name, and a digest, which is `digest` where the choice gives one.
fn names_version(sent: &Value, id: &str, digest: Option<&str>) -> bool {
    let text = |key: &str| sent.get(key).and_then(Value::as_str);
    id.starts_with(PRIVATE)
        && text("package") == Some(id)
        && text("version").is_some_and(|version| {
            super::persona_authoring::Digest::parse(version).is_some()
                && digest.is_none_or(|digest| digest == version)
        })
}

impl PersonaChoice {
    /// What a request names this persona by: a private one by its selector,
    /// every other by its id. None for a private one with no selector.
    pub fn sent(&self) -> Option<Value> {
        match &self.persona.source {
            PersonaSource::Local { .. } => self.selector.clone(),
            _ => Some(json!(self.persona.id)),
        }
    }

    /// The one version of a private persona, `<name>@<digest>`, as a read of
    /// what it is made of names it.
    pub fn slot(&self) -> Option<String> {
        self.selector.as_ref()?;
        Some(format!("{}@{}", self.persona.id, self.persona.digest()?))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PersonaChoices {
    pub choices: Vec<PersonaChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PersonaChanged {
    pub agent_id: String,
    /// `None` means the Alfonso runs its default persona again.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub persona: Option<PersonaTaken>,
    pub plan_sent: bool,
}

/// The persona a change took, named as the request named it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum PersonaTaken {
    Named(String),
    /// A private persona's exact version.
    Private {
        package: String,
        version: String,
    },
}

impl PersonaTaken {
    /// Whether this is `asked`, and of a private persona that very version.
    pub fn is(&self, asked: &Persona) -> bool {
        match (self, &asked.source) {
            (Self::Named(id), source) => {
                *id == asked.id && !matches!(source, PersonaSource::Local { .. })
            }
            (Self::Private { package, version }, PersonaSource::Local { digest }) => {
                *package == asked.id && digest.as_ref() == Some(version)
            }
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    ModuleWork,
    Campaign,
    Consult,
    Sidekick,
    DeliveryReview,
    WorkerQuestion,
    Worker,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WorkItem {
    pub id: String,
    pub kind: WorkKind,
    pub state: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct OpenWork {
    pub open_work: Vec<WorkItem>,
    pub total: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused(String),
    /// The service refused because this computer couldn't ask the person
    /// (`operator_presence_unavailable` with a reason that couldn't ask,
    /// not a timeout, a queue or a decline).
    CannotAsk,
    /// No answer came, or one this app can't read: the change may have been
    /// made.
    Unanswered,
    /// The request certainly never left this app.
    Unsent,
}

impl Failure {
    pub fn cannot_ask(&self) -> bool {
        matches!(self, Self::CannotAsk)
    }

    /// The code this failure carries for a presence refusal, with
    /// [`Failure::CannotAsk`] named by `operator_presence_unavailable` so
    /// wording callers give it the service's setup advice as before.
    pub fn presence_code(&self) -> Option<&str> {
        match self {
            Self::CannotAsk => Some(super::projects::PRESENCE_UNAVAILABLE),
            Self::Refused(code) => Some(code.as_str()),
            _ => None,
        }
    }

    /// Whether no service answered, so Try again sends the same request.
    pub fn retries(&self) -> bool {
        matches!(self, Self::Unanswered | Self::Unsent)
    }

    /// This failure of a press that repeats an earlier request. Where that
    /// earlier press may have arrived (`uncertain`), a repeat that never left
    /// proves nothing about it, so the change may still have been made.
    pub fn after(self, uncertain: bool) -> Self {
        match self {
            Self::Unsent if uncertain => Self::Unanswered,
            failure => failure,
        }
    }
}

pub fn rename_reply(result: Result<Vec<u8>, CallError>) -> Result<Renamed, Failure> {
    reply(Op::AgentRename, result)
}

pub fn set_avatar_reply(result: Result<Vec<u8>, CallError>) -> Result<AvatarChanged, Failure> {
    let changed: AvatarChanged = reply(Op::AgentSetAvatar, result)?;
    if !changed.applied {
        log_line!("agent.set_avatar reply did not confirm an applied avatar");
        return Err(Failure::Unanswered);
    }
    Ok(changed)
}

pub fn dispose_reply(result: Result<Vec<u8>, CallError>) -> Result<Disposed, Failure> {
    reply(Op::AgentDispose, result)
}

pub fn persona_choices_reply(
    result: Result<Vec<u8>, CallError>,
) -> Result<PersonaChoices, Failure> {
    reply(Op::CoreAgentPersonaChoices, result)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PersonaFailure {
    /// The service saved the persona, but did not finish sending the plan.
    Stored,
    Other(Failure),
}

pub fn set_persona_reply(
    result: Result<Vec<u8>, CallError>,
) -> Result<PersonaChanged, PersonaFailure> {
    let op = Op::CoreAgentSetPersona;
    if let Err(CallError::Module(refusal)) = &result
        && refusal
            .detail
            .as_ref()
            .and_then(|detail| detail.get("stored"))
            .and_then(Value::as_bool)
            == Some(true)
    {
        log_line!("{}: {}: {}", op.name(), refusal.code, refusal.message);
        return Err(PersonaFailure::Stored);
    }
    reply(op, result).map_err(PersonaFailure::Other)
}

pub fn open_work_reply(result: Result<Vec<u8>, CallError>) -> Result<OpenWork, Failure> {
    reply(Op::CoreAgentOpenWork, result)
}

pub fn reply<T: DeserializeOwned>(
    op: Op,
    result: Result<Vec<u8>, CallError>,
) -> Result<T, Failure> {
    let bytes = match result {
        Ok(bytes) => bytes,
        Err(CallError::Module(refusal)) => {
            log_line!("{}: {}: {}", op.name(), refusal.code, refusal.message);
            if super::projects::cannot_ask(&refusal.code, refusal.detail.as_ref()) {
                return Err(Failure::CannotAsk);
            }
            return Err(Failure::Refused(refusal.code));
        }
        Err(error) => {
            log_line!("{}: {error}", op.name());
            return Err(if maybe_sent(&error) {
                Failure::Unanswered
            } else {
                Failure::Unsent
            });
        }
    };
    decode(&bytes).map_err(|error| {
        log_line!("{} reply: {error}", op.name());
        Failure::Unanswered
    })
}

#[cfg(test)]
mod tests;
