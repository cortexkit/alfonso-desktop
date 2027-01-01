//! What an Alfonso is made of, as its persona lets the person change it:
//! the capabilities (tools grouped by what they do), flows and skills its
//! persona lists, each mandatory, recommended or optional, and those on this
//! computer the persona doesn't list.
//!
//! Prefrontal serves three calls. `agent.configuration` reads it, for one
//! Alfonso or, before a hire, for what a fresh hire on a persona would get.
//! `agent.configuration_watch` sends a hint, at its start and after each
//! change, after which the app reads again. `agent.configure` takes one
//! batch of per-item changes against the revision it was read at, under a
//! request key that lets Prefrontal tell a retry from a new request.
//!
//! Replies to the read and the configure call come wrapped in
//! `{"result": …}`, as Prefrontal's other replies do; the watch's change
//! hints come bare. Every list is read row by row,
//! so one row this app can't read is logged and left out while the rest
//! show, and a word this app doesn't know is kept as it came.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};
use subc_client_rs::{CallError, SubscribeOptions};

use super::agent_details::Request;
use super::conn::{Conn, Watch};
use super::persona_authoring::{Base, SlotReference};
use super::{Op, decode, describe_core, maybe_sent, out_of_reach};
use crate::autonomy_level;

pub mod autonomy;
pub use autonomy::Autonomy;
pub mod inventory;
pub use inventory::{
    InventorySkill, SkillChoice, SkillInventory, SkillMode, SkillPersonaNeed, SkillPinState,
    SkillReasonCode, SkillSource, SkillSourceKind,
};

/// How much an item matters to the persona.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Need {
    /// Always on; the person can't turn it off.
    Mandatory,
    /// On unless the person turns it off.
    Recommended,
    /// Off unless the person (or the persona) turns it on.
    Optional,
    /// A word this app doesn't know, kept as it came.
    Other(String),
}

impl<'de> Deserialize<'de> for Need {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "mandatory" => Self::Mandatory,
            "recommended" => Self::Recommended,
            "optional" => Self::Optional,
            other => Self::Other(other.to_owned()),
        })
    }
}

/// How a checked item reaches the model.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Delivery {
    /// Its tools are in the tool list.
    Direct,
    /// One line in the prompt; the Alfonso calls its tools in a code program.
    Pinned,
    /// Not in the tool list or the prompt: the Alfonso finds it with its
    /// knowhow search when it needs it, and calls it in a code program.
    Search,
    /// A word this app doesn't know, kept as it came.
    Other(String),
}

impl Delivery {
    pub fn wire(&self) -> &str {
        match self {
            Self::Direct => "direct",
            Self::Pinned => "pinned",
            Self::Search => "search",
            Self::Other(word) => word,
        }
    }
}

impl<'de> Deserialize<'de> for Delivery {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "direct" => Self::Direct,
            "pinned" => Self::Pinned,
            "search" => Self::Search,
            other => Self::Other(other.to_owned()),
        })
    }
}

impl Serialize for Delivery {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.wire())
    }
}

/// Whether this computer can serve an item now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Served,
    /// The module that provides its tools isn't running.
    ProviderDown,
    /// A flow that waits for its settings.
    NeedsSetup,
    /// A word this app doesn't know, kept as it came.
    Other(String),
}

impl<'de> Deserialize<'de> for State {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "served" => Self::Served,
            "provider_down" => Self::ProviderDown,
            "needs_setup" => Self::NeedsSetup,
            other => Self::Other(other.to_owned()),
        })
    }
}

/// One single tool of a capability.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    /// Whether this tool is off. Without a saved configuration this reflects
    /// what the current plan serves, not a choice made by the person.
    pub unticked: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct AlwaysOnTool {
    #[serde(deserialize_with = "non_blank")]
    pub name: String,
    pub in_chat: Option<bool>,
}

/// A group of tools every Fonso has, outside the editable configuration.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct AlwaysOn {
    #[serde(deserialize_with = "non_blank")]
    pub tag: String,
    #[serde(deserialize_with = "non_blank")]
    pub title: String,
    #[serde(deserialize_with = "non_blank")]
    pub summary: String,
    pub tools: Vec<AlwaysOnTool>,
}

fn non_blank<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let text = String::deserialize(d)?;
    if text.trim().is_empty() {
        return Err(serde::de::Error::custom("expected non-blank text"));
    }
    Ok(text)
}

/// One capability: tools grouped by what they do, whichever module serves
/// them.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Capability {
    /// The capability's shared name, which a change names it by.
    pub tag: String,
    /// Some capabilities only name the tools they serve. Keep the row so
    /// a view can use those tool names instead of losing the capability.
    #[serde(default)]
    pub title: String,
    /// What it does, in a sentence. Prefrontal leaves it out for a
    /// capability that has no shared summary yet, so the row shows none.
    #[serde(default)]
    pub summary: Option<String>,
    pub need: Need,
    pub checked: bool,
    /// Whether the person can't change it.
    pub locked: bool,
    pub delivery: Delivery,
    /// The deliveries the person may pick from.
    pub deliveries: Vec<Delivery>,
    /// The module that serves it for this Alfonso. Left out when no module
    /// is named for it, which the row then doesn't name either.
    #[serde(default)]
    pub served_by: Option<String>,
    /// The modules on this computer that could serve it.
    pub candidates: Vec<String>,
    pub state: State,
    /// The tools the serving module gives it.
    pub tools: Vec<Tool>,
    /// Each candidate's own tools, by module id, so the page can show a
    /// newly picked module's tools before Save. The serving module's entry
    /// equals `tools`; another module's are all on. A candidate whose tools
    /// can't be read right now has no entry. A Prefrontal from before the
    /// map leaves it out, which reads as no entry for any candidate.
    #[serde(default)]
    pub candidate_tools: BTreeMap<String, Vec<Tool>>,
}

/// The modules a flow needs on this computer.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Requires {
    pub modules: Vec<String>,
}

/// How a flow comes to run, as Prefrontal marks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runs {
    /// Set up for the Alfonso, which it runs without being asked.
    Automatic,
    /// Started by the Alfonso when it needs it, with the details it gives
    /// each time.
    OnDemand,
    /// A word this app doesn't know, kept as it came. It says nothing about
    /// how the flow runs.
    Other(String),
}

impl<'de> Deserialize<'de> for Runs {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match String::deserialize(d)?.as_str() {
            "automatic" => Self::Automatic,
            "on_demand" => Self::OnDemand,
            other => Self::Other(other.to_owned()),
        })
    }
}

/// One flow the persona lists, by its package. The values saved for a
/// flow's template inputs aren't read: the app neither shows nor changes
/// them, so a change to a flow never touches them.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Flow {
    pub package: String,
    pub title: String,
    /// Only packages with their own description have a summary.
    pub summary: Option<String>,
    pub need: Need,
    pub checked: bool,
    pub locked: bool,
    /// Older configurations supplied only `need` and `locked`. Newer ones
    /// can allow restoring a required flow that was off before it was required.
    pub can_turn_on: Option<bool>,
    pub can_turn_off: Option<bool>,
    pub state: State,
    /// What the flow needs to run. Left out when it names nothing.
    #[serde(default)]
    pub requires: Option<Requires>,
    /// How it comes to run. Left out by a Prefrontal from before flows were
    /// marked, which says nothing about how the flow runs: the mark is never
    /// guessed from anything else the row says.
    #[serde(default)]
    pub runs: Option<Runs>,
    /// The confirmed copies Prefrontal keeps for this Alfonso from the
    /// persona's declaration, by flow id; an empty list says there is none.
    /// Only a persona-declared automatic row carries it: template-only rows,
    /// user-added Catalog flows, `other.flows` and older Prefrontal replies
    /// leave it out, which says nothing about copies, unlike an empty list.
    #[serde(default)]
    pub flow_ids: Option<Vec<String>>,
    /// The Catalog template id the package maps to. A plain-package row
    /// leaves it out because its package is already its template id, and so
    /// do older Prefrontal replies.
    #[serde(default)]
    pub template_id: Option<String>,
    /// The ability this flow comes with, by its package: it runs while that
    /// ability is on, and can't be switched by itself. Left out of every
    /// other row.
    #[serde(default)]
    pub from_ability: Option<String>,
}

/// One skill the persona lists.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Skill {
    pub id: String,
    pub title: String,
    /// Older replies and packages without a summary give only the title.
    pub summary: Option<String>,
    pub need: Need,
    pub checked: bool,
    pub locked: bool,
    pub delivery: Delivery,
    pub deliveries: Vec<Delivery>,
    /// Where a persona that adds the skill takes it from. Only the lists of a
    /// new persona carry it.
    #[serde(default)]
    pub pin: Option<SkillPin>,
    /// Only folder skills carry this marker; older replies leave it out.
    #[serde(default)]
    pub local: bool,
}

/// What a persona has to name beside a skill it adds. A GitHub skill has a
/// commit and the digest of its content, a Catalog skill only its version,
/// which a save takes from the Catalog's own list.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct SkillPin {
    /// A folder skill's declared name, distinct from the row ID assigned on
    /// this computer.
    pub skill: Option<String>,
    /// Left out for a Catalog skill.
    #[serde(default)]
    pub commit: Option<String>,
    /// Left out for a Catalog skill.
    #[serde(default)]
    pub content_sha256: Option<String>,
}

/// One list of each kind of item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lists {
    pub capabilities: Vec<Capability>,
    pub flows: Vec<Flow>,
    pub skills: Vec<Skill>,
}

/// Which persona, at which version.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Persona {
    pub id: String,
    /// A Catalog persona that is still being hired has no version yet.
    pub version: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PersonaOptionValue {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PersonaOption {
    pub id: String,
    pub title: String,
    pub default: String,
    pub value: String,
    /// The runner's last accepted value, absent before a hire or when none is reported.
    #[serde(default)]
    pub applied: Option<String>,
    pub values: Vec<PersonaOptionValue>,
}

/// A configuration edits the chosen persona. While it waits, the service
/// names the different one the runner still uses.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct InEffect {
    pub id: String,
    pub title: String,
    pub version: Option<String>,
}

/// An `agent.configuration` answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Configuration {
    pub persona: Persona,
    pub persona_in_effect: Option<InEffect>,
    /// The revision a change is made against. A read for a hire, before the
    /// Alfonso exists, has none.
    pub revision: Option<u64>,
    /// What an Alfonso does when a question goes unanswered, if this read
    /// explicitly supports changing it.
    pub autonomy: Autonomy,
    /// What the persona lists.
    pub listed: Lists,
    /// What every Fonso gets. Older services leave the member out.
    pub always_on: Option<Box<[AlwaysOn]>>,
    /// The persona's options, such as how it replies. `None` when the reply
    /// leaves the member out (an older prefrontal), which isn't the same as
    /// a persona with no options.
    pub options: Option<Box<[PersonaOption]>>,
    /// What this computer has that the persona doesn't list. `None` when the
    /// reply leaves the member out, which isn't the same as none at all.
    /// Keep these optional lists off the inline configuration so holding a
    /// read doesn't enlarge the hire form's read state.
    pub other: Option<Box<Lists>>,
    /// Only read for an existing Alfonso. When absent or unreadable, there
    /// are no positively identified skills to edit on that read.
    pub skill_inventory: Option<Box<SkillInventory>>,
}

impl Configuration {
    /// Every capability, the persona's first.
    pub fn capabilities(&self) -> impl Iterator<Item = &Capability> {
        self.listed
            .capabilities
            .iter()
            .chain(self.other.iter().flat_map(|other| &other.capabilities))
    }

    pub fn flows(&self) -> impl Iterator<Item = &Flow> {
        self.listed
            .flows
            .iter()
            .chain(self.other.iter().flat_map(|other| &other.flows))
    }

    pub fn skills(&self) -> impl Iterator<Item = &Skill> {
        self.listed
            .skills
            .iter()
            .chain(self.other.iter().flat_map(|other| &other.skills))
    }
}

#[derive(Deserialize)]
struct RawLists {
    capabilities: Vec<Value>,
    flows: Vec<Value>,
}

#[derive(Deserialize)]
struct Raw {
    persona: Persona,
    /// Absent when the choice is in effect, before a hire and on older services.
    persona_in_effect: Option<InEffect>,
    /// Left out of a read for a hire, before there is an Alfonso to revise.
    #[serde(default)]
    revision: Option<u64>,
    capabilities: Vec<Value>,
    flows: Vec<Value>,
    #[serde(rename = "alwaysOn")]
    always_on: Option<Value>,
    /// Left out by a prefrontal from before personas had options.
    #[serde(default)]
    options: Option<Vec<Value>>,
    /// Left out by a Prefrontal that doesn't list what its persona doesn't.
    #[serde(default)]
    other: Option<RawLists>,
}

#[derive(Deserialize)]
struct RawPersonaSkills {
    skills: Vec<Value>,
    other: Option<RawOtherSkills>,
}

#[derive(Deserialize)]
struct RawOtherSkills {
    skills: Vec<Value>,
}

/// The rows of one list this app can read; each row it can't is logged
/// under `what` with its name, and left out.
pub fn rows<T: serde::de::DeserializeOwned>(rows: Vec<Value>, what: &str, name: &str) -> Vec<T> {
    rows.into_iter()
        .filter_map(|row| match serde_json::from_value(row.clone()) {
            Ok(decoded) => Some(decoded),
            Err(error) => {
                let id = row.get(name).and_then(Value::as_str).unwrap_or("?");
                log_line!("configuration: skipped {what} {id}: {error}");
                None
            }
        })
        .collect()
}

fn lists(capabilities: Vec<Value>, flows: Vec<Value>, skills: Vec<Value>) -> Lists {
    Lists {
        capabilities: rows(capabilities, "capability", "tag"),
        flows: rows(flows, "flow", "package"),
        skills: rows(skills, "skill", "id"),
    }
}

fn always_on(value: Value) -> Option<Box<[AlwaysOn]>> {
    match value {
        Value::Array(values) => Some(rows(values, "always-on group", "tag").into_boxed_slice()),
        _ => {
            log_line!("configuration: alwaysOn is not a list");
            None
        }
    }
}

/// A wrapped `agent.configuration` success body for a persona (`personaId`).
pub fn configuration(body: &[u8]) -> Result<Configuration, String> {
    decode_configuration(body, ReadFor::Persona)
}

enum ReadFor {
    Persona,
    Agent,
}

fn decode_read<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    decode(body).map_err(|error| {
        log_line!("configuration: an answer this app cannot read: {error}");
        "The answer about what it is made of couldn\u{2019}t be read.".to_owned()
    })
}

fn decode_configuration(body: &[u8], target: ReadFor) -> Result<Configuration, String> {
    let raw: Raw = decode_read(body)?;
    // A persona still uses the two legacy lists. An existing Alfonso only
    // uses the inventory, even when it cannot be read; never fill it in from
    // legacy rows that were not resolved against the current sources.
    let (skills, other_skills, skill_inventory) = match target {
        ReadFor::Persona => {
            let legacy: RawPersonaSkills = decode_read(body)?;
            (
                legacy.skills,
                legacy.other.map_or_else(Vec::new, |other| other.skills),
                None,
            )
        }
        ReadFor::Agent => (
            Vec::new(),
            Vec::new(),
            inventory::observe(body).map(Box::new),
        ),
    };
    Ok(Configuration {
        persona: raw.persona,
        persona_in_effect: raw.persona_in_effect,
        revision: raw.revision,
        autonomy: if raw.revision.is_some() {
            autonomy::observe(body)
        } else {
            Autonomy::Unavailable
        },
        listed: lists(raw.capabilities, raw.flows, skills),
        always_on: raw.always_on.and_then(always_on),
        options: raw
            .options
            .map(|options| rows(options, "option", "id").into_boxed_slice()),
        other: raw
            .other
            .map(|other| Box::new(lists(other.capabilities, other.flows, other_skills))),
        skill_inventory,
    })
}

/// The read of what `agent` is made of. Asking changes nothing, so a window
/// that only looks may read it too.
pub fn read(agent: &str) -> Request {
    Request::new(
        Op::CoreAgentConfiguration,
        agent,
        json!({ "agentId": agent }),
    )
}

/// The read of what a fresh hire on `persona` would be made of, before the
/// Alfonso exists. Its answer has the same shape as an Alfonso's, without
/// what only a real Alfonso has, such as the revision and skill inventory.
pub fn read_for_hire(persona: &str) -> Request {
    Request::new(
        Op::CoreAgentConfiguration,
        "",
        json!({ "personaId": persona }),
    )
}

/// A persona as a read before any Alfonso names it (`personaId`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PersonaRef {
    /// A built-in persona by its id, or an installed Catalog persona by its
    /// package name.
    Named(String),
    /// One kept version of a private persona, by the slot `persona.list`
    /// gives it. Prefrontal takes a private persona only in that exact
    /// `local:persona-<slug>@<digest>` form, never by its name alone.
    Private(SlotReference),
}

impl PersonaRef {
    /// The persona as `personaId` carries it.
    pub fn wire(&self) -> String {
        match self {
            Self::Named(id) => id.clone(),
            Self::Private(slot) => slot.to_string(),
        }
    }
}

/// The read of what a new persona on `base` may list on this computer: what
/// it inherits as its own entries, and everything it may add under `other`.
/// Decode its answer with [`for_new_reply`].
pub fn read_for_new(base: Option<&Base>) -> Request {
    let mut params = json!({ "newPersona": true });
    if let Some(base) = base {
        params["extends"] = json!(base.as_str());
    }
    Request::new(Op::CoreAgentConfiguration, "", params)
}

/// What a persona that doesn't exist yet may list. Unlike a
/// [`Configuration`] it names no persona, since there is none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForNew {
    /// What it inherits from the base it was read for.
    pub inherited: Lists,
    /// Everything else on this computer that it may add.
    pub other: Lists,
    /// The options the base gives it. Empty also when the reply leaves them
    /// out, as an older service's does.
    pub options: Vec<PersonaOption>,
}

/// A wrapped `agent.configuration` success body for a new persona
/// (`newPersona`).
pub fn for_new(body: &[u8]) -> Result<ForNew, String> {
    #[derive(Deserialize)]
    struct Rows {
        capabilities: Vec<Value>,
        flows: Vec<Value>,
        skills: Vec<Value>,
    }
    #[derive(Deserialize)]
    struct Raw {
        #[serde(flatten)]
        inherited: Rows,
        other: Rows,
        #[serde(default)]
        options: Vec<Value>,
    }
    let raw: Raw = decode_read(body)?;
    let of = |rows: Rows| lists(rows.capabilities, rows.flows, rows.skills);
    Ok(ForNew {
        inherited: of(raw.inherited),
        other: of(raw.other),
        options: rows(raw.options, "option", "id"),
    })
}

/// The answer to a read for a new persona, or why there is none, in words
/// for the person.
pub fn for_new_reply(reply: Result<Vec<u8>, CallError>) -> Result<ForNew, String> {
    match reply {
        Ok(bytes) => for_new(&bytes),
        Err(error) => Err(describe_core(&error, "what it is made of", false)),
    }
}

/// What the hire form says in place of a Catalog persona's configuration,
/// which Prefrontal reads only once the persona is installed.
pub const NOT_INSTALLED: &str = "This persona\u{2019}s details show once it\u{2019}s installed.";

/// A read of `persona` for a hire, or why there is nothing to show, in
/// words for the person. Prefrontal reads a Catalog persona only while it
/// is installed on this computer and answers `persona_not_found` otherwise,
/// with the same code and no detail as for an id nobody has. The app knows
/// which of the two it asked about: a Catalog package is named
/// `@publisher/name`, and no built-in persona's id starts with `@`. A
/// package that isn't installed yet is no fault to show.
pub fn preview_reply(
    persona: &str,
    reply: Result<Vec<u8>, CallError>,
) -> Result<Configuration, String> {
    if let Err(CallError::Module(refusal)) = &reply
        && refusal.code == "persona_not_found"
        && persona.starts_with('@')
    {
        return Err(NOT_INSTALLED.into());
    }
    configuration_reply(reply).map(|mut preview| {
        preview.autonomy = Autonomy::Unavailable;
        preview
    })
}

/// The answer to a persona (`personaId`) read, or why there is nothing to show.
pub fn configuration_reply(reply: Result<Vec<u8>, CallError>) -> Result<Configuration, String> {
    decode_reply(reply, ReadFor::Persona)
}

/// The answer to an existing Alfonso (`agentId`) read. Only an authoritative
/// inventory can supply its skills; the rest of the answer is usable without it.
pub fn agent_configuration_reply(
    reply: Result<Vec<u8>, CallError>,
) -> Result<Configuration, String> {
    decode_reply(reply, ReadFor::Agent)
}

fn decode_reply(
    reply: Result<Vec<u8>, CallError>,
    target: ReadFor,
) -> Result<Configuration, String> {
    match reply {
        Ok(bytes) => decode_configuration(&bytes, target),
        Err(error) => Err(describe_core(&error, "what it is made of", false)),
    }
}

/// The kind of item a change is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Capability,
    Flow,
    Skill,
}

/// One item's change in an `agent.configure` batch: only the parts that
/// change are sent. A flow's change only ever checks or unchecks it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub kind: Kind,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<Delivery>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub served_by: Option<String>,
    /// Every tool left out, not just the ones newly unchecked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unticked_tools: Option<Vec<String>>,
}

impl Change {
    pub fn new(kind: Kind, id: &str) -> Self {
        Self {
            kind,
            id: id.to_owned(),
            checked: None,
            delivery: None,
            served_by: None,
            unticked_tools: None,
        }
    }

    /// Whether it changes anything at all.
    pub fn is_empty(&self) -> bool {
        self.checked.is_none()
            && self.delivery.is_none()
            && self.served_by.is_none()
            && self.unticked_tools.is_none()
    }
}

/// A skill takes a mode from its offer, or a reset to its inherited default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillDelivery {
    Default,
    #[serde(untagged)]
    Mode(SkillMode),
}

/// One resolved skill change. It has no check or tool settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SkillChange {
    kind: Kind,
    pub id: String,
    pub delivery: SkillDelivery,
}

impl SkillChange {
    pub fn new(id: &str, delivery: SkillDelivery) -> Self {
        Self {
            kind: Kind::Skill,
            id: id.into(),
            delivery,
        }
    }
}

/// One `agent.configure` batch for `agent`, made against `revision`, under
/// `key`: the same key and batch again is a retry Prefrontal answers once.
/// A legacy skill change makes the entire batch unsendable.
pub fn configure(agent: &str, changes: &[Change], revision: u64, key: &str) -> Option<Request> {
    configure_batch(agent, changes, &[], revision, None, key)
}

/// Configure resolved skills against both revisions, optionally in the same
/// batch as tool or flow changes. Treat the inventory revision as opaque.
pub fn configure_with_skills(
    agent: &str,
    changes: &[Change],
    skills: &[SkillChange],
    revision: u64,
    inventory_revision: &str,
    key: &str,
) -> Option<Request> {
    configure_batch(
        agent,
        changes,
        skills,
        revision,
        Some(inventory_revision),
        key,
    )
}

fn configure_batch(
    agent: &str,
    changes: &[Change],
    skills: &[SkillChange],
    revision: u64,
    inventory_revision: Option<&str>,
    key: &str,
) -> Option<Request> {
    if changes.iter().any(|change| change.kind == Kind::Skill) {
        return None;
    }
    if skills.is_empty() {
        return Some(configure_request(agent, changes, revision, key, None));
    }
    let inventory_revision = inventory_revision.filter(|word| !word.trim().is_empty())?;
    let changes: Vec<_> = changes
        .iter()
        .map(|change| json!(change))
        .chain(skills.iter().map(|change| json!(change)))
        .collect();
    Some(configure_request(
        agent,
        changes,
        revision,
        key,
        Some(inventory_revision),
    ))
}

/// Set or clear only the unanswered-question level, without changing persona
/// capabilities, flows or skills. An explicit clear sends a required null.
pub fn configure_autonomy(
    agent: &str,
    change: autonomy_level::Change,
    revision: u64,
    key: &str,
) -> Request {
    let level = match change {
        autonomy_level::Change::Set(level) => Some(level.get()),
        autonomy_level::Change::Inherit => None,
    };
    configure_request(
        agent,
        [json!({"kind": "autonomy", "level": level})],
        revision,
        key,
        None,
    )
}

fn configure_request(
    agent: &str,
    changes: impl Serialize,
    revision: u64,
    key: &str,
    inventory_revision: Option<&str>,
) -> Request {
    let mut params = json!({
        "agentId": agent,
        "changes": changes,
        "expectedRevision": revision,
        "requestKey": key,
    });
    if let Some(revision) = inventory_revision {
        params["skillInventoryRevision"] = json!(revision);
    }
    Request::new(Op::CoreAgentConfigure, agent, params)
}

/// An accepted batch.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Configured {
    /// The revision the batch made.
    pub revision: u64,
}

/// Why a batch wasn't saved, or may not have been.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Prefrontal takes no configuration changes on this computer yet.
    WritesUnavailable,
    /// The configuration changed since it was read; Prefrontal names the
    /// revision it has now, when it does.
    Changed(Option<u64>),
    /// The batch names a skill inventory revision that is no longer current.
    SkillInventoryStale,
    /// A source needed by a changed skill is no longer available.
    SkillSourceUnavailable,
    /// The Alfonso is moving or has moved. The app names the Alfonso and
    /// the destination when it knows them, not the daemon's holder id.
    Move(super::change_move::Refusal, Option<String>),
    /// A delivery the item doesn't allow.
    DeliveryNotAllowed,
    /// An item the persona doesn't let the person change.
    Locked,
    /// A module that doesn't serve the capability on this computer.
    ServedByUnknown,
    /// Two picked modules would put tools of one name in the tool list.
    ToolNameClash,
    /// Automations has not confirmed this request. A retry uses its original
    /// key and revision, since the configuration does not change until then.
    FlowUnconfirmed,
    /// Another request is already setting up this flow.
    FlowPending,
    /// Adding a flow that isn't on the Alfonso's list requires its own save.
    FlowAlone,
    FlowNotInstalled,
    FlowUnavailable,
    FlowRefused,
    /// Only the person, from the trusted desktop app or a paired phone, may
    /// change it.
    OperatorOnly,
    /// Prefrontal is busy for now and wrote nothing.
    Busy,
    /// Another refusal, with no known reason to show.
    Other,
    /// The batch never left this computer, in words for the person.
    Unreached(String),
    /// No answer came, or one this app can't read, so it may have been
    /// saved. In words for the person.
    Unknown(String),
}

/// Use the detail to classify a refusal, but log only a known reason: the
/// service can echo the contents of the request in any free-form field.
fn refused_by(source: &str, code: &str, detail: Option<&Value>) -> Refused {
    if let Some(refusal) = super::change_move::Refusal::from_code(code, detail) {
        return Refused::Move(refusal, None);
    }
    let (refusal, reason) = match code {
        known @ "configuration_writes_unavailable" => (Refused::WritesUnavailable, known),
        known @ "configuration_changed" => (
            Refused::Changed(
                detail
                    .and_then(|detail| detail.get("currentRevision"))
                    .and_then(Value::as_u64),
            ),
            known,
        ),
        known @ "skill_inventory_stale" => (Refused::SkillInventoryStale, known),
        known @ "skill_source_unavailable" => (Refused::SkillSourceUnavailable, known),
        known @ "delivery_not_allowed" => (Refused::DeliveryNotAllowed, known),
        known @ "item_locked" => (Refused::Locked, known),
        known @ "served_by_unknown" => (Refused::ServedByUnknown, known),
        known @ "tool_name_clash" => (Refused::ToolNameClash, known),
        known @ "flow_change_unconfirmed" => (Refused::FlowUnconfirmed, known),
        known @ "flow_change_pending" => (Refused::FlowPending, known),
        known @ "flow_change_must_be_alone" => (Refused::FlowAlone, known),
        known @ "flow_not_installed" => (Refused::FlowNotInstalled, known),
        known @ "flow_unavailable" => (Refused::FlowUnavailable, known),
        known @ "flow_change_refused" => (Refused::FlowRefused, known),
        known @ "operator_carrier_required" => (Refused::OperatorOnly, known),
        _ if super::transient_refusal(detail) => (Refused::Busy, "busy"),
        _ => (Refused::Other, "unrecognized"),
    };
    log_line!(
        "prefrontal {} refused ({source}): reason={reason}",
        Op::CoreAgentConfigure.name()
    );
    refusal
}

/// Prefrontal's refusal of a batch, or a failure to hear its answer.
pub fn refused(error: &CallError) -> Refused {
    match error {
        CallError::Module(refusal) => {
            refused_by("module error", &refusal.code, refusal.detail.as_ref())
        }
        error if maybe_sent(error) => Refused::Unknown(out_of_reach("prefrontal", error)),
        other => Refused::Unreached(out_of_reach("prefrontal", other)),
    }
}

/// A refusal some Prefrontal releases put in a reply's body rather than an
/// error frame: a bare `code`, with no `result`.
#[derive(Deserialize)]
struct BodyRefusal {
    code: String,
    #[serde(default, rename = "message")]
    _message: Option<String>,
    #[serde(default)]
    detail: Option<Value>,
}

/// An `agent.configure` success body, wrapped as Prefrontal's route sends
/// it, or a refusal some releases put in the body instead.
pub fn configured(body: &[u8]) -> Result<Configured, Refused> {
    if let Ok(configured) = decode::<Configured>(body) {
        return Ok(configured);
    }
    if let Ok(refusal) = serde_json::from_slice::<BodyRefusal>(body) {
        return Err(refused_by(
            "reply body",
            &refusal.code,
            refusal.detail.as_ref(),
        ));
    }
    log_line!("configuration: a configure answer this app cannot read");
    Err(Refused::Unknown(
        "The answer couldn\u{2019}t be read.".to_owned(),
    ))
}

/// What a batch's call came to.
pub fn configure_reply(reply: Result<Vec<u8>, CallError>) -> Result<Configured, Refused> {
    match reply {
        Ok(bytes) => configured(&bytes),
        Err(error) => Err(refused(&error)),
    }
}

/// Why a watch hint came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HintKind {
    /// The watch's first hint: read now.
    Resync,
    /// The configuration changed: read again.
    Changed,
    /// A word this app doesn't know; read again all the same.
    Other(String),
}

/// One `agent.configuration_watch` hint. It carries no configuration: the
/// app reads again after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub agent: String,
    pub kind: HintKind,
    /// The revision the configuration is at now, when the hint says.
    pub revision: Option<u64>,
}

/// A watch hint, which Prefrontal sends bare.
pub fn hint(bytes: &[u8]) -> Result<Hint, String> {
    #[derive(Deserialize)]
    struct Raw {
        #[serde(rename = "agentId")]
        agent: String,
        kind: String,
        /// Each of Prefrontal's hints carries it; a kind this app doesn't
        /// know may leave it out.
        #[serde(default)]
        revision: Option<u64>,
    }
    let raw: Raw = serde_json::from_slice(bytes)
        .map_err(|error| format!("a configuration hint this app cannot read: {error}"))?;
    Ok(Hint {
        agent: raw.agent,
        kind: match raw.kind.as_str() {
            "resync" => HintKind::Resync,
            "changed" => HintKind::Changed,
            _ => HintKind::Other(raw.kind),
        },
        revision: raw.revision,
    })
}

impl Hint {
    /// Whether the app should read again, holding a configuration at
    /// `held` (none read yet when `None`). A change can affect the skill
    /// inventory or prompt status without advancing the configuration revision.
    pub fn reads_again(&self, held: Option<u64>) -> bool {
        self.kind != HintKind::Resync || held.is_none() || self.revision != held
    }
}

pub fn watch_params(agent: &str) -> Value {
    json!({ "agentId": agent })
}

/// A followed configuration watch.
pub struct HintWatch(Watch);

impl HintWatch {
    /// The next hint, `None` once the stream ended cleanly, or how it
    /// failed. A hint this app can't read is logged and passed over.
    pub async fn next(&mut self) -> Result<Option<Hint>, CallError> {
        loop {
            match self.0.next().await {
                Some(bytes) => match hint(&bytes) {
                    Ok(hint) => return Ok(Some(hint)),
                    Err(error) => log_line!("configuration: {error}"),
                },
                None => return self.0.ended().await.map(|()| None),
            }
        }
    }
}

pub async fn watch(conn: &Conn, agent: &str) -> Result<HintWatch, CallError> {
    conn.watch(
        Op::CoreAgentConfigurationWatch,
        &watch_params(agent),
        SubscribeOptions::default(),
    )
    .await
    .map(HintWatch)
}

/// The pending plan change a newer installed persona version brings to an
/// Alfonso, which the configuration page and the Alfonso pane are to show.
/// Every Alfonso on a persona moves together when the version installed on
/// this computer changes, so there is nothing to accept per Alfonso: the
/// change waits as the Alfonso's next plan, and Apply now is the plan-change
/// view's `runner_head.flush` (`plan_change::flush`).
///
/// Nothing fills it yet: Prefrontal hasn't published the wire for it. A
/// decoder added then fills this type, and the page draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonaUpdate {
    /// The persona version the Alfonso runs now.
    pub running: String,
    /// The version installed on this computer, which the waiting plan brings.
    pub installed: String,
    /// Mandatory items the new version turns on.
    pub adds: Vec<String>,
    /// Recommended items it suggests, each turned on only by the person.
    pub suggests: Vec<String>,
    /// Items it no longer lists.
    pub drops: Vec<String>,
}

#[cfg(test)]
mod autonomy_tests;
#[cfg(test)]
mod configure_tests;
#[cfg(test)]
mod inventory_tests;
#[cfg(test)]
mod tests;
