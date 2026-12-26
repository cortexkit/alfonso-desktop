use serde::Deserialize;
use serde_json::{Error, Value};

use super::{from_object, required, result_object};
use crate::wire::quick_sessions::{RefusalCode, classify_selector};

/// The service's state for one configured persona slot.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SlotState {
    /// The choice is installed and ready, subject to identity and eligibility checks.
    Ready,
    /// The configured persona is absent and can be replaced.
    NotInstalled,
    /// The installed persona cannot run in a quick session here.
    Unsupported,
}

/// One configured picker choice, kept even when the persona is unusable.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Slot {
    /// The exact selector returned for this slot, even if stale or malformed.
    pub persona: String,
    /// The computer's availability state for this slot.
    pub state: SlotState,
    /// The display title supplied by the computer.
    pub title: String,
    /// The display description supplied by the computer.
    pub description: String,
    /// The installed version; it may be absent only for a not-installed slot.
    pub version: Option<String>,
}

impl Slot {
    /// Whether this slot carries a nonempty version valid for its selector.
    /// This does not check the slot state, duplicates or candidate eligibility.
    pub fn has_matching_version(&self) -> bool {
        self.version
            .as_deref()
            .is_some_and(|version| classify_selector(&self.persona).matches_version(version))
    }
}

/// Why the computer reported a candidate as ineligible.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PersonaReason {
    /// The service's reason code, including unknown codes as `Other`.
    pub code: RefusalCode,
    /// The unsupported capability, if named.
    pub capability: Option<String>,
    /// The missing dependency package, if named.
    pub package: Option<String>,
    /// The missing dependency version, if named.
    pub version: Option<String>,
}

/// One installed candidate offered by a persona read.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Candidate {
    /// The exact selector returned by the computer.
    pub persona: String,
    /// The display title supplied by the computer.
    pub title: String,
    /// The display description supplied by the computer.
    pub description: String,
    /// The candidate's installed version.
    pub version: String,
    /// The service's eligibility decision, independent of local identity checks.
    pub eligible: bool,
    /// The service's reason for ineligibility, when supplied.
    pub reason: Option<PersonaReason>,
}

impl Candidate {
    /// Whether the candidate's version is valid for its selector. This does not
    /// check for duplicates or recompute the provider's eligibility decision.
    pub fn has_matching_version(&self) -> bool {
        classify_selector(&self.persona).matches_version(&self.version)
    }
}

/// The ordered slots and replacement candidates from a `session.personas` read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonaChoices {
    /// The three configured choices in picker order.
    pub slots: [Slot; 3],
    /// The offered candidates in provider order, including ineligible items.
    pub candidates: Vec<Candidate>,
    /// Whether the computer opens a session without a project. Agent
    /// Coordination says so here because this is the read every computer
    /// answers before a session is started, and a paired computer's catalog
    /// names no capabilities. A version that can't leaves the member out.
    pub without_project: bool,
    /// Whether the computer changes the model of a session that runs there.
    /// It says so here for the same reason, and a version that can't leaves
    /// the member out.
    pub set_model: bool,
}

/// The member of a `session.personas` result by which a computer says that
/// `session.open` may leave the project out there.
pub const WITHOUT_PROJECT: &str = "without_project";

/// The member of a `session.personas` result by which a computer says that
/// it answers `session.set_model`.
pub const SET_MODEL: &str = "set_model";

/// Decode a persona read. Preserve items with invalid selectors or disagreeing
/// digests so the caller can show them without making them usable.
pub fn decode_personas(body: &[u8]) -> Result<PersonaChoices, Error> {
    let mut result = result_object(body)?;
    let candidates: Vec<Value> = required(&mut result, "candidates")?;
    // Only `true` offers it: anything else says nothing the app can rely on,
    // and is no reason to refuse the personas beside it.
    let says = |member: &str| result.get(member) == Some(&Value::Bool(true));
    let (without_project, set_model) = (says(WITHOUT_PROJECT), says(SET_MODEL));
    Ok(PersonaChoices {
        slots: decode_slots(required(&mut result, "slots")?)?,
        candidates: candidates
            .into_iter()
            .map(from_object)
            .collect::<Result<_, _>>()?,
        without_project,
        set_model,
    })
}

/// Decode the three ordered slots returned by a save. Only a read returns candidates.
pub fn decode_set_personas(body: &[u8]) -> Result<[Slot; 3], Error> {
    decode_slots(required(&mut result_object(body)?, "slots")?)
}

fn decode_slots(values: [Value; 3]) -> Result<[Slot; 3], Error> {
    let [first, second, third] = values;
    Ok([
        decode_slot(first)?,
        decode_slot(second)?,
        decode_slot(third)?,
    ])
}

fn decode_slot(value: Value) -> Result<Slot, Error> {
    let slot: Slot = from_object(value)?;
    if slot.version.is_none() && slot.state != SlotState::NotInstalled {
        return Err(serde::de::Error::missing_field("version"));
    }
    Ok(slot)
}
