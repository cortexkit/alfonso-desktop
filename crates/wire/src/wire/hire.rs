//! Hiring an Alfonso through Prefrontal.
//!
//! `agent.hire` makes an Alfonso in one of three places: the head of a project
//! that has none, an Alfonso hired into a project under its head, or a
//! workspace head, who reports to the person or to another workspace head.
//! Prefrontal makes it in steps and
//! answers once, at the end: started, failed at a step (the steps before it
//! stay done), refused before anything was made, or abandoned. Its
//! `request_key` names the hire: the same request again carries on from the
//! failed step under the same hire, never making a second Alfonso, and the same
//! key with other words is refused. So a press that got no answer, or a step
//! that failed, is tried again with the request it sent, byte for byte.
//!
//! A head can't hire on its own; it files a proposal, an ask whose
//! `hireDecision` member names whom to hire (or retire). The person answers it
//! "Approve" or "Decline" (`ask.persist_answer`), and Prefrontal then runs the
//! approved hire itself. A decline may carry a reply, which the head reads in
//! its chat. "Change first" instead sends `agent.hire` with the
//! person's changes and `proposal` naming the ask, which Prefrontal closes.
//! The persona a proposal names, the lists a Catalog persona offers to pick
//! from and the changes it makes to the persona's own choices are read in
//! [`persona`].
//!
//! Prefrontal's unary replies come wrapped in `{"result": …}`; its refusals of
//! a hire come inside that body with `state: "refused"`, not as a module
//! error, and either is read here.
//!
//! A hire may name the new Alfonso's `avatar` in the shape `import.start`
//! takes it: a type, its genome and its generator version. Prefrontal refuses
//! one whose genome is not exactly the type's length with `invalid_params`.
//!
//! A hire into a project names the folder its first chat starts in,
//! `start_folder`, as the project lists it; a proposal's `hireDecision` may
//! freeze one the same way. A changed proposal's hire that leaves it out
//! keeps the proposal's.

use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use std::num::NonZeroU64;
use std::sync::Arc;

use super::Op;
use super::agent_details::{Failure, Request};
use super::asks::Pending;
use super::harness_switch::{CLAUDE_CODE, MODEL_RUNNER, OPENCODE};
use super::head_model::Selection;
use super::import_run::NewAvatar;

/// The harnesses a hire can run on, in the order the form offers them.
pub const HARNESSES: [&str; 3] = [OPENCODE, CLAUDE_CODE, MODEL_RUNNER];

pub mod persona;

pub use persona::{Persona, Section, Selections};

/// The longest purpose Prefrontal takes, in characters (`purpose_too_long`).
pub const PURPOSE_MAX: usize = 500;

/// The longest reply to a declined proposal Prefrontal takes, in characters
/// once trimmed; a longer one is refused with `invalid_request`.
pub const REPLY_MAX: usize = 2_000;

/// Where a hire works and whom it reports to.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Placement {
    /// The head of a project that has none; it reports to the person.
    Head { project: String },
    /// An Alfonso hired into a project, reporting to the project's head.
    Hire { project: String },
    /// A workspace head, reporting to the person, or to another workspace
    /// head of the same workspace (`reports_to`, by agent id).
    Cto {
        workspace: String,
        reports_to: Option<String>,
    },
}

impl Placement {
    /// The `placement` member as `agent.hire` takes it.
    pub fn wire(&self) -> Value {
        match self {
            Self::Head { project } => json!({"project_id": project}),
            Self::Hire { project } => json!({"hire": true, "project_id": project}),
            Self::Cto {
                workspace,
                reports_to: None,
            } => json!({"role": "workspace_head", "workspace_id": workspace}),
            Self::Cto {
                workspace,
                reports_to: Some(head),
            } => json!({"role": "workspace_head", "workspace_id": workspace, "reports_to": head}),
        }
    }

    /// A placement as a proposal names it, which keeps `agent.hire`'s own
    /// field names. None for a shape this app doesn't know, which then can't
    /// be copied into a changed hire. A workspace head with `reports_to`
    /// can't be copied either: it would lose the proposed reporting line.
    pub fn read(value: &Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let object = value.as_object()?;
        match (text("project_id"), text("workspace_id"), text("role")) {
            (Some(project), None, None) => Some(
                if object.get("hire").and_then(Value::as_bool) == Some(true) {
                    Self::Hire { project }
                } else {
                    Self::Head { project }
                },
            ),
            (None, Some(workspace), Some(role))
                if role == "workspace_head" && !object.contains_key("reports_to") =>
            {
                Some(Self::Cto {
                    workspace,
                    reports_to: None,
                })
            }
            _ => None,
        }
    }

    pub fn project(&self) -> Option<&str> {
        match self {
            Self::Head { project } | Self::Hire { project } => Some(project),
            Self::Cto { .. } => None,
        }
    }
}

/// Everything one hire asks for, as the form or a proposal fills it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hire {
    pub name: String,
    /// Prefrontal's free-text description of the Alfonso, at most 256 bytes.
    pub tag: String,
    pub persona: HirePersona,
    /// Changes to the persona's own choices of what the Alfonso may use, as
    /// a proposal named them; none sends no `configuration` member.
    pub configuration: Vec<Value>,
    /// What it is in charge of; none leaves it to the workspace head's persona.
    pub purpose: Option<String>,
    /// Prefrontal's name for the harness its chat runs in.
    pub harness: String,
    pub model: Selection,
    pub placement: Placement,
    /// The head's proposal this hire answers with changes, by ask id.
    pub proposal: Option<String>,
    /// The avatar the new Alfonso is made with, picked as the import sheet
    /// picks one; none sends no `avatar` member, and Prefrontal draws one.
    pub avatar: Option<NewAvatar>,
    /// The project folder its first chat starts in, exactly as the project
    /// lists it; none sends no `start_folder` member, as for a workspace
    /// head or a project with no folder.
    pub start_folder: Option<String>,
}

/// The persona a hire is made with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HirePersona {
    /// A built-in persona or an installed persona kept by its proposed ID.
    ById(String),
    /// An installed Catalog persona, by package name, not version.
    Catalog { package: String },
    /// One version of a private persona, by the `{package, version}` its
    /// computer's list named it with, sent back unchanged.
    Private { selector: Value },
    /// A proposal's written persona, sent back as the head wrote it, with
    /// the digest Prefrontal filed it under so it saves that very text.
    Composed {
        compose: Value,
        digest: Option<String>,
    },
}

/// The `agent.hire` request for `hire` under `key`, which one press
/// authorises. The press's target is the key, the one name the hire has
/// before Prefrontal gives it an id.
pub fn hire(hire: &Hire, key: &str) -> Request {
    let persona = match &hire.persona {
        HirePersona::ById(id) => json!(id),
        HirePersona::Catalog { package } => json!({ "package": package }),
        HirePersona::Private { selector } => selector.clone(),
        HirePersona::Composed { compose, .. } => json!({ "compose": compose }),
    };
    let mut params = json!({
        "harness": hire.harness,
        "model": hire.model,
        "name": hire.name,
        "persona": persona,
        "placement": hire.placement.wire(),
        "purpose": hire.purpose,
        "request_key": key,
        "tag": hire.tag,
    });
    if let HirePersona::Composed {
        digest: Some(digest),
        ..
    } = &hire.persona
    {
        params["persona_digest"] = json!(digest);
    }
    if !hire.configuration.is_empty() {
        params["configuration"] = json!(hire.configuration);
    }
    if let Some(proposal) = &hire.proposal {
        params["proposal"] = json!(proposal);
    }
    if let Some(avatar) = &hire.avatar {
        params["avatar"] = avatar.wire();
    }
    if let Some(folder) = &hire.start_folder {
        params["start_folder"] = json!(folder);
    }
    Request::new(Op::CoreAgentHire, key, params)
}

/// The pauses before a hire into a project that was only just made goes again.
/// Prefrontal's own copy of the projects follows a new one within about a
/// second, and until then it refuses the hire as if the folder were missing.
pub const AFTER_A_NEW_PROJECT: [std::time::Duration; 4] = [
    std::time::Duration::from_millis(500),
    std::time::Duration::from_secs(1),
    std::time::Duration::from_secs(2),
    std::time::Duration::from_secs(4),
];

/// Whether Prefrontal may not know the hire's project yet. `folder_missing` is
/// what it says today; `project_unknown` is a code of its own for it. Both come
/// before anything is made.
pub fn project_not_seen_yet(answer: &Result<Hired, Failure>) -> bool {
    matches!(answer, Ok(Hired::Refused { code, .. })
        if matches!(code.as_str(), "folder_missing" | "project_unknown"))
}

/// The same hire under another key: Prefrontal keeps a refusal under the key
/// it came with and would only repeat it.
pub fn under_another_key(request: &Request, key: &str) -> Request {
    let mut params = request.params().clone();
    params["request_key"] = json!(key);
    Request::new(request.op(), key, params)
}

/// Making an Alfonso takes a chat's start, which can wait on a runner far
/// longer than an ordinary call.
pub fn hire_options() -> CallOptions {
    CallOptions {
        timeout: std::time::Duration::from_secs(180),
        ..super::call_options()
    }
}

pub async fn send_hire(request: &Request, consumer: &SubcConsumer) -> Result<Vec<u8>, CallError> {
    debug_assert_eq!(request.op(), Op::CoreAgentHire);
    let (target, identity, body) = super::request(request.op(), request.params());
    // One press sends once. Only the person's Try again sends it again, with
    // the same key. A busy store that proves it wrote nothing is the one
    // answer sent again by itself, as for every call to Prefrontal.
    super::call(consumer, target, identity, body, hire_options()).await
}

/// A step of making a hire, as Prefrontal names it in a failure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// `a`: checking the hire and recording it. A failure here comes as a
    /// refusal, so a reply rarely names it.
    Check,
    /// `b`: making the Alfonso's identity.
    Identity,
    /// `c`: giving it its persona and purpose.
    Persona,
    /// `d`: starting its first chat.
    Chat,
    /// `e`: the first note in that chat, telling it who hired it.
    Note,
    /// `f`: telling the head it reports to; only a hire into a project has
    /// one.
    Supervisor,
    /// A step this app doesn't know, kept as it came.
    Other(String),
}

impl Step {
    fn read(word: &str) -> Self {
        match word {
            "a" => Self::Check,
            "b" => Self::Identity,
            "c" => Self::Persona,
            "d" => Self::Chat,
            "e" => Self::Note,
            "f" => Self::Supervisor,
            other => Self::Other(other.into()),
        }
    }
}

/// How a hire stands after Prefrontal answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hired {
    /// Every step is done and its chat has started.
    Started { agent: String },
    /// `step` failed with `code`; the steps before it stay done. `agent` is
    /// set once its identity exists. `detail` is Prefrontal's own sentence
    /// for what went wrong, where it gives one.
    Failed {
        step: Step,
        code: String,
        agent: Option<String>,
        detail: Option<String>,
    },
    /// Nothing was made. `detail` can distinguish causes of one refusal,
    /// such as a taken name. It can also contain free text, so only the
    /// code goes to the log.
    Refused {
        code: String,
        detail: Option<String>,
    },
    /// Prefrontal gave up on this hire; it won't carry on.
    Abandoned {
        code: Option<String>,
        agent: Option<String>,
    },
}

/// Prefrontal's answer to a hire, or why there was none.
pub fn hire_reply(result: Result<Vec<u8>, CallError>) -> Result<Hired, Failure> {
    let reply: Value = super::agent_details::reply(Op::CoreAgentHire, result)?;
    let text = |key: &str| reply.get(key).and_then(Value::as_str).map(str::to_owned);
    let hired = match (text("state").as_deref(), text("code")) {
        (Some("started"), _) => text("agent_id").map(|agent| Hired::Started { agent }),
        (Some("failed"), Some(code)) => Some(Hired::Failed {
            step: Step::read(text("step").as_deref().unwrap_or("")),
            code,
            agent: text("agent_id"),
            detail: text("detail"),
        }),
        (Some("refused"), Some(code)) => {
            // A refusal inside a successful reply never reaches the module
            // error logger. The form keeps only the sentence it can show.
            log_line!("prefrontal agent.hire refused: code={code:?}");
            let detail = reply.get("detail");
            let reason = detail
                .and_then(Value::as_str)
                .map(|reason| json!({"reason": reason}));
            if super::projects::cannot_ask(&code, reason.as_ref().or(detail)) {
                return Err(Failure::CannotAsk);
            }
            Some(Hired::Refused {
                code,
                detail: text("detail"),
            })
        }
        (Some("abandoned"), code) => Some(Hired::Abandoned {
            code,
            agent: text("agent_id"),
        }),
        _ => None,
    };
    hired.ok_or_else(|| {
        log_line!("agent.hire reply this app cannot read: {reply}");
        Failure::Unanswered
    })
}

/// The persona choices before a hire: Prefrontal's list with no Alfonso
/// named, so none of them is marked current.
pub fn persona_choices() -> Request {
    Request::new(Op::CoreAgentPersonaChoices, "", json!({}))
}

/// Changing what `agent` is in charge of. None clears it, which Prefrontal
/// allows only for an Alfonso that isn't a hire; a hire's is required.
/// Prefrontal trims the words, so they go as typed.
pub fn set_purpose(agent: &str, purpose: Option<&str>) -> Request {
    Request::new(
        Op::CoreAgentSetPurpose,
        agent,
        json!({"agent_id": agent, "purpose": purpose}),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurposeSet {
    pub agent: String,
    /// As Prefrontal stored it: trimmed, or none once cleared.
    pub purpose: Option<String>,
}

/// Prefrontal's answer to a purpose change. A refusal may come as a module
/// error or inside the body as `code`; both read as the code.
pub fn set_purpose_reply(result: Result<Vec<u8>, CallError>) -> Result<PurposeSet, Failure> {
    let reply: Value = super::agent_details::reply(Op::CoreAgentSetPurpose, result)?;
    if let Some(code) = reply.get("code").and_then(Value::as_str) {
        log_line!("agent.set_purpose: refused: {code}");
        return Err(Failure::Refused(code.into()));
    }
    let agent = reply.get("agent_id").and_then(Value::as_str);
    let purpose = reply.get("purpose");
    match (agent, purpose) {
        (Some(agent), Some(Value::String(purpose))) => Ok(PurposeSet {
            agent: agent.into(),
            purpose: Some(purpose.clone()),
        }),
        (Some(agent), Some(Value::Null)) => Ok(PurposeSet {
            agent: agent.into(),
            purpose: None,
        }),
        _ => {
            log_line!("agent.set_purpose reply this app cannot read: {reply}");
            Err(Failure::Unanswered)
        }
    }
}

/* ----------------------------------------------------------- proposals */

/// What a head's proposal asks the person to decide, from its ask's
/// `hireDecision` member.
// An ask holds at most one decision, read once per refresh, so the size a
// hire's persona and picks add costs nothing worth a box.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Hire(Proposed),
    /// Retiring `agent`, an Alfonso the head supervises, named `name`.
    Retire {
        agent: String,
        name: String,
    },
}

/// The immutable part of the pending row the person reviewed. The caller
/// also binds it to the issuing computer, its connection and this opening.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalIdentity {
    request_id: String,
    asker_agent: String,
    revision: NonZeroU64,
    hire_decision: Arc<Value>,
}

impl ProposalIdentity {
    pub fn of(row: &Pending) -> Option<Self> {
        if row.settled || row.ask.hire.is_none() {
            return None;
        }
        let asker_agent = row.asker_agent.as_ref()?;
        if row.ask.id.trim().is_empty() || asker_agent.trim().is_empty() {
            return None;
        }
        Some(Self {
            request_id: row.ask.id.clone(),
            asker_agent: asker_agent.clone(),
            revision: NonZeroU64::new(row.revision)?,
            hire_decision: row.hire_decision.clone()?,
        })
    }

    pub fn hire_decision(&self) -> &Value {
        &self.hire_decision
    }

    pub fn bind_answer(&self, request: Request) -> Option<Request> {
        if request.op() != Op::CoreAskAnswer || request.agent() != self.request_id {
            return None;
        }
        let mut params = request.params().clone();
        params["expectedRevision"] = json!(self.revision.get());
        Some(Request::new(request.op(), request.agent(), params))
    }
}

/// A proposed hire, in `agent.hire`'s own terms so it can be copied into a
/// changed hire.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposed {
    pub name: String,
    pub tag: String,
    /// None for a placement this app can't read: the proposal can still be
    /// approved or declined, but not changed first.
    pub placement: Option<Placement>,
    pub persona: Persona,
    /// The digest Prefrontal filed a written persona's text under; the
    /// other personas have none.
    pub persona_digest: Option<String>,
    /// What the head changed from the persona's own choices of what the
    /// Alfonso may use.
    pub configuration: Vec<persona::Change>,
    /// The lists a Catalog persona offers to pick from; none for a persona
    /// that offers none.
    pub picks: Vec<Section>,
    pub purpose: Option<String>,
    pub harness: String,
    /// None for a model this app can't read, as with the placement.
    pub model: Option<Selection>,
    /// The Alfonso the approved hire made, once Prefrontal knows it.
    pub made: Option<String>,
    /// The project folder the proposal froze for its first chat, as the
    /// project listed it; none when the proposal names none.
    pub start_folder: Option<String>,
}

impl Proposed {
    /// Whether the hire form can start from it: it can't when its placement
    /// or model can't be read.
    pub fn changeable(&self) -> bool {
        self.placement.is_some() && self.model.is_some()
    }

    /// The paired form cannot edit a proposal if it would replace the
    /// harness or silently drop a served placement field.
    pub fn paired_changeable(&self, served: &Value) -> bool {
        if !self.changeable() || !HARNESSES.contains(&self.harness.as_str()) {
            return false;
        }
        let Some(placement) = served.get("placement").and_then(Value::as_object) else {
            return false;
        };
        placement.get("hire").is_none_or(Value::is_boolean)
            && placement.get("workspace_id").is_none_or(Value::is_string)
            && !placement.contains_key("reports_to")
            && served.get("start_folder").is_none_or(Value::is_string)
    }
}

/// The decision a `hireDecision` member carries, or none for one this app
/// can't read; its ask then reads as an ordinary ask.
pub fn decision(value: &Value) -> Option<Decision> {
    let text = |key: &str| value.get(key).and_then(Value::as_str).map(str::to_owned);
    let decided = match text("action").as_deref() {
        Some("hire") => Some(Decision::Hire(Proposed {
            name: text("name")?,
            // Older proposals may lack a tag; the name stands for it, as it
            // does in a hire the form makes.
            tag: text("tag").or_else(|| text("name"))?,
            placement: value.get("placement").and_then(Placement::read),
            persona: Persona::read(value.get("persona")?)?,
            persona_digest: text("persona_digest"),
            // Left out of a proposal that keeps the persona's own choices.
            configuration: match value.get("configuration") {
                Some(changes) => persona::changes(changes)?,
                None => Vec::new(),
            },
            // Left out for a persona that offers nothing to pick from.
            picks: match value.get("picks") {
                Some(picks) => persona::picks(picks)?,
                None => Vec::new(),
            },
            purpose: text("purpose"),
            harness: text("harness")?,
            model: value
                .get("model")
                .and_then(|model| serde_json::from_value(model.clone()).ok()),
            made: text("resultAgentId"),
            start_folder: text("start_folder"),
        })),
        Some("retire") => Some(Decision::Retire {
            agent: text("agentId")?,
            name: text("name")?,
        }),
        _ => None,
    };
    if decided.is_none() {
        log_line!("asks: a hire decision this app cannot read: {value}");
    }
    decided
}

/// The person's answer to a proposal. Prefrontal takes exactly these two
/// option labels for a hire decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Approve,
    Decline,
}

impl Answer {
    pub fn label(self) -> &'static str {
        match self {
            Self::Approve => "Approve",
            Self::Decline => "Decline",
        }
    }
}

/// Answering proposal `ask` at `at`, which one press, or a finished hold for
/// a retire, authorises. Its target is the ask, as every answer's is.
///
/// `reply` is what the person wrote to the head. It joins only a decline,
/// since Prefrontal refuses a reply beside "Approve", and only when it has
/// words: an empty or blank field sends no `reply` at all. Prefrontal trims
/// it, so it goes as typed.
pub fn answer(ask: &str, answer: Answer, reply: Option<&str>, at: i64) -> Request {
    let mut params = super::asks::answer_params(ask, answer.label(), at);
    if answer == Answer::Decline
        && let Some(reply) = reply.filter(|reply| !reply.trim().is_empty())
    {
        params["reply"] = json!(reply);
    }
    Request::new(Op::CoreAskAnswer, ask, params)
}

/// Approving the Catalog persona's proposal `ask` at `at` with the
/// person's picks, which one press authorises. Prefrontal takes picks only
/// beside "Approve", and only on a proposal that offers lists.
pub fn approve_picked(ask: &str, selections: &Selections, at: i64) -> Request {
    let mut params = super::asks::answer_params(ask, Answer::Approve.label(), at);
    params["selections"] = persona::selections_param(selections);
    Request::new(Op::CoreAskAnswer, ask, params)
}

/// Whether Prefrontal took the answer, or why not, in the words the ask
/// dialog uses for any answer.
pub fn answer_reply(result: Result<Vec<u8>, CallError>) -> Result<(), super::asks::Refused> {
    super::asks::proposal_answer_outcome(result).map(|_| ())
}

/// Reading proposal `ask` again once answered, for how it ended.
pub fn read_proposal(ask: &str) -> Request {
    Request::new(Op::CoreAskGet, ask, json!({"requestID": ask}))
}

/// How an answered proposal ended, as far as Prefrontal has got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// `started`, `retired`, a failure's code, or none while Prefrontal is
    /// still carrying the decision out.
    pub resolution: Option<String>,
    /// The Alfonso a hire made, once known.
    pub made: Option<String>,
}

/// Reads the outcome of an approval only if it answers the reviewed proposal.
/// `observed_agent` is the result agent from an earlier matching outcome, if any.
pub fn reviewed_outcome_reply(
    reviewed: &ProposalIdentity,
    observed_agent: Option<&str>,
    result: Result<Vec<u8>, CallError>,
) -> Result<Option<Outcome>, Failure> {
    let reply: Value = super::agent_details::reply(Op::CoreAskGet, result)?;
    if reply.is_null() {
        return Ok(None);
    }
    let text = |key| reply.get(key).and_then(Value::as_str);
    if text("requestID") != Some(reviewed.request_id.as_str())
        || text("askerAgentID") != Some(reviewed.asker_agent.as_str())
        || reply.get("revision").map_or(Some(1), Value::as_u64) != Some(reviewed.revision.get())
        || text("answer") != Some(Answer::Approve.label())
    {
        return Err(Failure::Unanswered);
    }
    let echoed = reply
        .get("hireDecision")
        .and_then(Value::as_object)
        .ok_or(Failure::Unanswered)?;
    let original = reviewed
        .hire_decision()
        .as_object()
        .ok_or(Failure::Unanswered)?;
    let hiring = original.get("action").and_then(Value::as_str) == Some("hire");
    let result_agent = "resultAgentId";
    let made = match (hiring, echoed.get(result_agent)) {
        (true, Some(id)) => Some(
            id.as_str()
                .filter(|id| !id.trim().is_empty())
                .ok_or(Failure::Unanswered)?,
        ),
        _ => None,
    };
    // A hire may gain its result agent after approval. The service echoes
    // the original pick lists, not the person's selections.
    let added = made.is_some() && !original.contains_key(result_agent);
    if echoed.len() != original.len() + usize::from(added)
        || original
            .iter()
            .any(|(key, value)| echoed.get(key) != Some(value))
        || observed_agent.is_some_and(|id| made != Some(id))
    {
        return Err(Failure::Unanswered);
    }
    let resolution = match reply.get("resolution") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|code| !code.trim().is_empty())
                .ok_or(Failure::Unanswered)?
                .to_owned(),
        ),
    };
    Ok(Some(Outcome {
        resolution,
        made: made.map(str::to_owned),
    }))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod persona_tests;
