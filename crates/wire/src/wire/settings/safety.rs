//! The daemon's safety levels as it reports them: every marked setting with
//! what each level sets it to, in the module's own sentence, and which way
//! that moves the setting from where it is now (`config.safety_levels`);
//! and each level's own words (`config.safety_question`). Each reply is read
//! as the bodies Subconscious's pinned samples hold, so one decoder reads a
//! sample and a live reply alike.

use std::collections::BTreeMap;

use serde_json::Value;
use subc_client_rs::{ConfigSafetyLevelsResponse, ConfigSafetyQuestionResponse};
use subc_control::config::{ConfigControlResponse, ConfigPlanView};

use super::{PlanView, member, optional, plan_of, plan_view, reencoded};

/// A service with this capability plans writes for matching defaults as well.
pub const PLAN_LEVEL_ALL: &str = "config-level-all/v1";

/// A safety level, loosest first. Subconscious names four; a level a newer
/// daemon adds is left out, as the page has no card for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SafetyLevel {
    Open,
    Balanced,
    Careful,
    Locked,
}

impl SafetyLevel {
    /// Every level, loosest first.
    pub const ALL: [Self; 4] = [Self::Open, Self::Balanced, Self::Careful, Self::Locked];

    /// The level's id on the wire.
    pub fn id(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Balanced => "balanced",
            Self::Careful => "careful",
            Self::Locked => "locked",
        }
    }

    /// The level's name as the person reads it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Balanced => "Balanced",
            Self::Careful => "Careful",
            Self::Locked => "Locked",
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.id() == id)
    }

    /// The level as the typed `config.plan_level` call takes it.
    pub fn wire(self) -> subc_control::config::SafetyLevel {
        use subc_control::config::SafetyLevel as Wire;
        match self {
            Self::Open => Wire::Open,
            Self::Balanced => Wire::Balanced,
            Self::Careful => Wire::Careful,
            Self::Locked => Wire::Locked,
        }
    }
}

/// Which way a level, or a change on a settings card, moves one setting from
/// what it is set to now, as Subconscious says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Tightens,
    Loosens,
    Same,
    /// Subconscious can't tell, such as for a setting nobody set. A word a
    /// newer daemon adds reads as this too.
    Unknown,
}

impl Direction {
    pub(crate) fn of(word: &str) -> Self {
        match word {
            "tightens" => Self::Tightens,
            "loosens" => Self::Loosens,
            "same" => Self::Same,
            _ => Self::Unknown,
        }
    }
}

/// What one level sets a marked setting to.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelValue {
    pub value: Value,
    /// The module's sentence for the setting at this value.
    pub line: String,
    /// None from a daemon too old to say.
    pub direction: Option<Direction>,
}

/// One marked setting.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub module_id: String,
    /// The module's name as Subconscious lists it.
    pub display_name: String,
    pub path: String,
    /// What the setting is set to now; null where nothing sets it.
    pub current: Value,
    /// What each level sets, by [`SafetyLevel::ALL`]'s order; none where a
    /// level leaves the setting to the person.
    levels: [Option<LevelValue>; 4],
    /// The levels whose value the setting holds now, loosest first.
    pub matched: Vec<SafetyLevel>,
}

impl Entry {
    /// What `level` sets the setting to, if it sets it.
    pub fn at(&self, level: SafetyLevel) -> Option<&LevelValue> {
        self.levels[level as usize].as_ref()
    }
}

/// `config.safety_levels`: every marked setting, and the level they all
/// match or the one they are closest to.
#[derive(Clone, Debug, PartialEq)]
pub struct Levels {
    pub entries: Vec<Entry>,
    /// The level every marked setting is at, if there is one.
    pub matches: Option<SafetyLevel>,
    /// The level the settings are closest to when they match none.
    pub nearest: Option<SafetyLevel>,
    /// Whether this computer's settings approvals are sealed, so a change
    /// waits for the person's approval.
    pub stamped: bool,
}

/// `config.safety_levels` as the typed call reads it.
pub fn levels_of(reply: ConfigSafetyLevelsResponse) -> Result<Levels, serde_json::Error> {
    decode_levels(&reencoded(&ConfigControlResponse::SafetyLevels {
        entries: reply.entries,
        stamped: reply.stamped,
        matches: reply.matches,
        nearest: reply.nearest,
        differs: reply.differs,
    }))
}

/// A `config.safety_levels` reply body, bare or wrapped in `result`.
pub fn decode_levels(body: &[u8]) -> Result<Levels, serde_json::Error> {
    let reply = unwrapped(serde_json::from_slice(body)?);
    let rows: Vec<Value> = member(&reply, "entries")?;
    let entries = rows
        .iter()
        .map(|row| {
            let by_level: BTreeMap<String, Value> = member(row, "levels")?;
            // A level the reply leaves out, or names as null, leaves the
            // setting to the person.
            let levels = SafetyLevel::ALL
                .map(|level| by_level.get(level.id()).filter(|cell| !cell.is_null()));
            let levels = levels
                .into_iter()
                .map(|cell| cell.map(level_value).transpose())
                .collect::<Result<Vec<_>, serde_json::Error>>()?;
            let matched: Vec<String> = member(row, "matched_levels")?;
            Ok(Entry {
                module_id: member(row, "module_id")?,
                display_name: member(row, "display_name")?,
                path: member(row, "path")?,
                current: row.get("current").cloned().unwrap_or(Value::Null),
                levels: levels.try_into().expect("one cell per level"),
                matched: matched
                    .iter()
                    .filter_map(|id| SafetyLevel::of(id))
                    .collect(),
            })
        })
        .collect::<Result<_, serde_json::Error>>()?;
    Ok(Levels {
        entries,
        matches: level_named(optional(&reply, "matches")?),
        nearest: level_named(optional(&reply, "nearest")?),
        stamped: member(&reply, "stamped")?,
    })
}

fn level_value(cell: &Value) -> Result<LevelValue, serde_json::Error> {
    let direction: Option<String> = optional(cell, "direction")?;
    Ok(LevelValue {
        value: cell.get("value").cloned().unwrap_or(Value::Null),
        line: member(cell, "line")?,
        direction: direction.as_deref().map(Direction::of),
    })
}

fn level_named(id: Option<String>) -> Option<SafetyLevel> {
    id.as_deref().and_then(SafetyLevel::of)
}

/// A level's own words, the ones CortexKit's command-line setup (`ck setup`)
/// shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelText {
    /// One sentence for the level's card.
    pub sentence: String,
    /// The level in short: a few lines.
    pub nutshell: Vec<String>,
}

/// `config.safety_question`: each level's words, the level new installs
/// start at, and what holds at every level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    pub texts: BTreeMap<SafetyLevel, LevelText>,
    /// None from a daemon, or a client, that doesn't say.
    pub default: Option<SafetyLevel>,
    /// What never changes at any level, in order; none from a daemon, or a
    /// client, that doesn't say.
    pub never_changes: Option<Vec<String>>,
}

/// `config.safety_question` as the typed call reads it. The pinned client
/// keeps only each level's words, so `default` and `never_changes` read as
/// not said.
pub fn question_of(reply: ConfigSafetyQuestionResponse) -> Result<Question, serde_json::Error> {
    question_from(reply.asked, reply.texts, reply.default, reply.never_changes)
}

/// The typed reply, encoded again as the wire body `decode_question` reads.
/// The level's default and the lines that never change go with it only
/// when Subconscious sent both, as its reply does.
fn question_from(
    asked: bool,
    texts: BTreeMap<subc_control::config::SafetyLevel, subc_control::config::ConfigSafetyLevelText>,
    default: Option<subc_control::config::SafetyLevel>,
    never_changes: Option<Vec<String>>,
) -> Result<Question, serde_json::Error> {
    let response = match (default, never_changes) {
        (Some(default), Some(never_changes)) => {
            ConfigControlResponse::safety_question_with_defaults(
                asked,
                texts,
                default,
                never_changes,
            )
        }
        _ => ConfigControlResponse::safety_question(asked, texts),
    };
    decode_question(&reencoded(&response))
}

/// A `config.safety_question` reply body, bare or wrapped in `result`.
pub fn decode_question(body: &[u8]) -> Result<Question, serde_json::Error> {
    let reply = unwrapped(serde_json::from_slice(body)?);
    let by_level: BTreeMap<String, Value> = member(&reply, "texts")?;
    let mut texts = BTreeMap::new();
    for (id, text) in &by_level {
        if let Some(level) = SafetyLevel::of(id) {
            texts.insert(
                level,
                LevelText {
                    sentence: member(text, "sentence")?,
                    nutshell: member(text, "nutshell")?,
                },
            );
        }
    }
    Ok(Question {
        texts,
        default: level_named(optional(&reply, "default")?),
        never_changes: optional(&reply, "never_changes")?,
    })
}

/// `config.plan_level_all` sends the ordinary views in the order they apply.
/// Keep the complete views so the review can use both their fields and titles.
pub fn decode_level_plans(body: &[u8]) -> Result<Vec<PlanView>, serde_json::Error> {
    let reply = unwrapped(serde_json::from_slice(body)?);
    let plans: Vec<serde_json::Map<String, Value>> = member(&reply, "plans")?;
    plans.into_iter().map(plan_view).collect()
}

/// The typed client reads the same plan views as the recorded reply bodies.
pub fn level_plans_of(views: Vec<ConfigPlanView>) -> Result<Vec<PlanView>, serde_json::Error> {
    views.into_iter().map(plan_of).collect()
}

/// A reply's body: the `result` member of one that wraps it, else the reply.
fn unwrapped(reply: Value) -> Value {
    match reply {
        Value::Object(mut map) if !map.contains_key("op") && map.contains_key("result") => {
            map.remove("result").unwrap_or(Value::Null)
        }
        other => other,
    }
}

#[cfg(test)]
#[path = "safety_tests.rs"]
mod tests;
