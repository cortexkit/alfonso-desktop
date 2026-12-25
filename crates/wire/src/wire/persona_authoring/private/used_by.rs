//! Who uses a private persona: the Fonsos and the quick-session slots that
//! run one of its versions, as `used_by` in a `persona.list` row or a
//! `persona.read` reply gives them, and the one line of plain words the
//! persona card shows for it.
//!
//! The service works `used_by` out from the same check that refuses to
//! delete a version still in use, and lists it per persona: a row of an
//! older version can name the users of a newer one, each with the version
//! it uses.
//!
//! Each member is read with its own rule, never a default for the whole:
//! - `used_by` itself may be absent, which is how a service older than the
//!   member answers. Absent reads as unknown (`None`), and it is never taken
//!   for "nobody uses it". `null` is refused.
//! - `agents` and `slots` must both be there. An empty list means nobody of
//!   that kind uses the persona; a missing one is never read as empty.
//! - An agent's `name` must be there and may be `null`, for a Fonso with no
//!   name of its own. A `null` name stays no name: the agent's id is never
//!   kept in its place.
//! - Every `version` is a positive integer, and every agent id is
//!   non-empty.
//!
//! Members the service adds to `used_by` or to its entries later are not
//! read. A `used_by` that breaks a rule makes its whole row unreadable: a
//! list leaves that row out, and a read is malformed.

use serde::{Deserialize, Deserializer, de};

use super::super::{Object, nullable};

/// Who uses a private persona, in the order the service gave them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsedBy {
    agents: Vec<AgentUse>,
    slots: Vec<SlotUse>,
}

impl UsedBy {
    /// The Fonsos that use the persona.
    pub fn agents(&self) -> &[AgentUse] {
        &self.agents
    }

    /// The quick-session slots that use the persona.
    pub fn slots(&self) -> &[SlotUse] {
        &self.slots
    }

    /// Whether nothing uses the persona.
    pub fn is_empty(&self) -> bool {
        self.agents.is_empty() && self.slots.is_empty()
    }

    /// The words the persona card shows under USED BY for the row of
    /// `own_version`: "Alpha and quick-session slot 2", or "Not used" when
    /// nothing uses the persona.
    ///
    /// The Fonsos come first, then the slots, each in the service's order,
    /// joined with commas and a last "and". A Fonso with no name is named
    /// by its id. The service gives a slot only its number, so a slot is
    /// "quick-session slot N", with the number as the service sent it. A
    /// user of another version than `own_version` has that version added,
    /// as in "Alpha (version 3)". The line starts with a capital letter
    /// only when it starts with these words; a Fonso's name is shown as it
    /// is.
    pub fn line(&self, own_version: u64) -> String {
        let version = |version: u64| {
            if version == own_version {
                String::new()
            } else {
                format!(" (version {version})")
            }
        };
        let agents = self.agents.iter().map(|agent| {
            let called = agent
                .name
                .as_deref()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(&agent.agent_id);
            format!("{called}{}", version(agent.version))
        });
        let slots = self
            .slots
            .iter()
            .map(|slot| format!("quick-session slot {}{}", slot.slot, version(slot.version)));
        let names: Vec<String> = agents.chain(slots).collect();
        let Some((last, others)) = names.split_last() else {
            return "Not used".to_owned();
        };
        let line = if others.is_empty() {
            last.clone()
        } else {
            format!("{} and {last}", others.join(", "))
        };
        if self.agents.is_empty() {
            capitalized(&line)
        } else {
            line
        }
    }
}

/// `words` with its first letter made a capital.
fn capitalized(words: &str) -> String {
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The USED BY words for a row of `own_version` whose `used_by` is
/// `used_by`: nothing when the service didn't say who uses the persona,
/// which is not the same as "Not used".
pub(super) fn line_of(used_by: Option<&UsedBy>, own_version: u64) -> Option<String> {
    used_by.map(|used_by| used_by.line(own_version))
}

/// A Fonso that uses the persona, and the version it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentUse {
    agent_id: String,
    name: Option<String>,
    version: u64,
}

impl AgentUse {
    pub fn agent_id(&self) -> &str {
        &self.agent_id
    }

    /// The Fonso's name, or `None` when it has none. The id never stands
    /// in for it here.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The persona's integer version the Fonso uses.
    pub fn version(&self) -> u64 {
        self.version
    }
}

/// A quick-session slot that uses the persona, and the version it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotUse {
    slot: u64,
    version: u64,
}

impl SlotUse {
    /// The slot's number as the service sent it.
    pub fn slot(&self) -> u64 {
        self.slot
    }

    /// The persona's integer version the slot uses.
    pub fn version(&self) -> u64 {
        self.version
    }
}

/// The members of `used_by`. Neither list has a default.
#[derive(Deserialize)]
struct UsedByFields {
    agents: Vec<Object<AgentFields>>,
    slots: Vec<Object<SlotFields>>,
}

/// The members of one Fonso in `used_by.agents`.
#[derive(Deserialize)]
struct AgentFields {
    agent_id: String,
    /// Must be there; `null` for a Fonso with no name.
    #[serde(deserialize_with = "nullable")]
    name: Option<String>,
    version: u64,
}

/// The members of one slot in `used_by.slots`.
#[derive(Deserialize)]
struct SlotFields {
    slot: u64,
    version: u64,
}

impl<'de> Deserialize<'de> for UsedBy {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let Object(UsedByFields { agents, slots }) = Object::deserialize(deserializer)?;
        let agents: Vec<AgentUse> = agents
            .into_iter()
            .map(
                |Object(AgentFields {
                     agent_id,
                     name,
                     version,
                 })| AgentUse {
                    agent_id,
                    name,
                    version,
                },
            )
            .collect();
        let slots: Vec<SlotUse> = slots
            .into_iter()
            .map(|Object(SlotFields { slot, version })| SlotUse { slot, version })
            .collect();
        let readable = agents
            .iter()
            .all(|agent| !agent.agent_id.is_empty() && agent.version > 0)
            && slots.iter().all(|slot| slot.version > 0);
        if !readable {
            return Err(de::Error::custom("used_by with an empty id or version 0"));
        }
        Ok(Self { agents, slots })
    }
}
