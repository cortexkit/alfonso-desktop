//! Resolved skills supplied by Agent Coordination for an existing Alfonso.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::value::RawValue;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillInventory {
    pub revision: String,
    pub items: Vec<InventorySkill>,
    /// Reasons for sources that could not be listed, in the supplied order.
    pub unavailable_sources: Vec<String>,
    /// A row or source report was omitted because it could not be used.
    pub partial: bool,
}

impl SkillInventory {
    /// A failed source report or an omitted row is not evidence of no skills.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.unavailable_sources.is_empty() && !self.partial
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventorySkill {
    pub id: String,
    pub title: String,
    pub source: SkillSource,
    pub persona_need: Option<SkillPersonaNeed>,
    pub effective: Option<SkillChoice>,
    pub default: SkillChoice,
    pub allowed: BTreeSet<SkillMode>,
    /// `None` is a reported null: no saved override, not an unreadable choice.
    pub saved_override: Option<SkillChoice>,
    pub reason_code: Option<SkillReasonCode>,
    pub reason: Option<String>,
    pub pin_state: SkillPinState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillSource {
    pub kind: SkillSourceKind,
    pub label: String,
    pub reference: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillSourceKind {
    Shared,
    Project,
    Package,
    PluginPackage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillPersonaNeed {
    Mandatory,
    Recommended,
    Optional,
}

/// A choice in the offer, distinct from tool delivery and from a reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillMode {
    Off,
    Search,
    Pinned,
}

impl SkillMode {
    fn parse(word: &str) -> Option<Self> {
        match word {
            "off" => Some(Self::Off),
            "search" => Some(Self::Search),
            "pinned" => Some(Self::Pinned),
            _ => None,
        }
    }
}

/// A reported choice can contain a future word, but the offer cannot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkillChoice {
    Known(SkillMode),
    Unknown(String),
}

impl SkillChoice {
    fn from_word(word: String) -> Self {
        SkillMode::parse(&word).map_or_else(|| Self::Unknown(word), Self::Known)
    }

    pub fn known(&self) -> Option<SkillMode> {
        match self {
            Self::Known(mode) => Some(*mode),
            Self::Unknown(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillReasonCode {
    PersonaRequired,
    PermissionRequired,
    NotInstalled,
    SourceUnavailable,
    ConflictingChoices,
    PinLimit,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkillPinState {
    Absent,
    PendingAdd,
    Present,
    PendingRemove,
    Unknown,
}

type Object<'a> = BTreeMap<String, &'a RawValue>;

fn parse<'a, T: Deserialize<'a>>(value: &'a RawValue) -> Option<T> {
    serde_json::from_str(value.get()).ok()
}

fn field<'a, T: Deserialize<'a>>(object: &Object<'a>, name: &str) -> Option<T> {
    parse(object.get(name)?)
}

fn non_blank(object: &Object<'_>, name: &str) -> Option<String> {
    field::<String>(object, name).filter(|text| !text.trim().is_empty())
}

fn nullable_choice(object: &Object<'_>, name: &str) -> Option<Option<SkillChoice>> {
    let value = object.get(name)?;
    if value.get() == "null" {
        Some(None)
    } else {
        parse(value).map(|word| Some(SkillChoice::from_word(word)))
    }
}

fn source(object: &Object<'_>) -> Option<SkillSource> {
    let raw = field::<Object<'_>>(object, "source")?;
    let kind = match field::<String>(&raw, "kind")?.as_str() {
        "shared" => SkillSourceKind::Shared,
        "project" => SkillSourceKind::Project,
        "package" => SkillSourceKind::Package,
        "plugin_package" => SkillSourceKind::PluginPackage,
        _ => return None,
    };
    Some(SkillSource {
        kind,
        label: non_blank(&raw, "label")?,
        reference: field(&raw, "reference"),
    })
}

/// Why the skill is held back. None when nothing holds it back, which Agent
/// Coordination says with null.
fn reason_code(object: &Object<'_>) -> Option<SkillReasonCode> {
    let raw = object
        .get("reasonCode")
        .filter(|value| value.get() != "null")?;
    Some(match parse::<String>(raw).as_deref() {
        Some("persona_required") => SkillReasonCode::PersonaRequired,
        Some("permission_required") => SkillReasonCode::PermissionRequired,
        Some("not_installed") => SkillReasonCode::NotInstalled,
        Some("source_unavailable") => SkillReasonCode::SourceUnavailable,
        Some("conflicting_choices") => SkillReasonCode::ConflictingChoices,
        Some("pin_limit") => SkillReasonCode::PinLimit,
        _ => SkillReasonCode::Unknown,
    })
}

fn item(id: String, raw: Object<'_>) -> Result<InventorySkill, &'static str> {
    let title = non_blank(&raw, "title").ok_or("invalid title")?;
    let source = source(&raw).ok_or("invalid source")?;
    let effective = nullable_choice(&raw, "effective").ok_or("invalid effective choice")?;
    let saved_override = nullable_choice(&raw, "override").ok_or("invalid override")?;
    let default = SkillChoice::from_word(field(&raw, "default").ok_or("invalid default")?);
    let allowed = field::<Vec<&RawValue>>(&raw, "allowed")
        .unwrap_or_default()
        .into_iter()
        .filter_map(|value| SkillMode::parse(&parse::<String>(value)?))
        .collect();
    let persona_need = match field::<String>(&raw, "personaNeed").as_deref() {
        Some("mandatory") => Some(SkillPersonaNeed::Mandatory),
        Some("recommended") => Some(SkillPersonaNeed::Recommended),
        Some("optional") => Some(SkillPersonaNeed::Optional),
        _ => None,
    };
    let pin_state = match field::<String>(&raw, "pinState").as_deref() {
        Some("absent") => SkillPinState::Absent,
        Some("pending_add") => SkillPinState::PendingAdd,
        Some("present") => SkillPinState::Present,
        Some("pending_remove") => SkillPinState::PendingRemove,
        _ => SkillPinState::Unknown,
    };
    Ok(InventorySkill {
        id,
        title,
        source,
        persona_need,
        effective,
        default,
        allowed,
        saved_override,
        reason_code: reason_code(&raw),
        reason: field(&raw, "reason"),
        pin_state,
    })
}

#[derive(Deserialize)]
struct Member {
    #[serde(rename = "skillInventory")]
    inventory: Option<Box<RawValue>>,
}

/// Read separately so an unreadable inventory cannot fail the configuration.
pub(super) fn observe(body: &[u8]) -> Option<SkillInventory> {
    let member: Member = super::decode(body).ok()?;
    decode(member.inventory.as_deref()?)
}

fn decode(value: &RawValue) -> Option<SkillInventory> {
    let envelope = parse::<Object<'_>>(value)?;
    let revision = non_blank(&envelope, "revision")?;
    let raw_items = field::<Vec<&RawValue>>(&envelope, "items")?;
    let raw_sources = field::<Vec<&RawValue>>(&envelope, "unavailableSources")?;

    // Count ids before checking the other fields: a malformed twin makes
    // the good row unsafe to edit too. Compare ids without normalizing them.
    let mut counts = BTreeMap::new();
    let identified: Vec<_> = raw_items
        .into_iter()
        .map(|value| {
            let raw = parse::<Object<'_>>(value)?;
            let id = non_blank(&raw, "id")?;
            *counts.entry(id.clone()).or_insert(0) += 1;
            Some((id, raw))
        })
        .collect();

    let mut inventory = SkillInventory {
        revision,
        items: Vec::new(),
        unavailable_sources: Vec::new(),
        partial: false,
    };
    for (index, row) in identified.into_iter().enumerate() {
        let decoded = match row {
            None => Err("invalid id"),
            Some((id, _)) if counts[&id] > 1 => Err("duplicate id"),
            Some((id, raw)) => item(id, raw),
        };
        match decoded {
            Ok(row) => inventory.items.push(row),
            Err(class) => {
                inventory.partial = true;
                // Raw ids, other row content and serde errors can all be private.
                log_line!("configuration: skipped skill item at index {index}: {class}");
            }
        }
    }
    for (index, report) in raw_sources.into_iter().enumerate() {
        match parse::<Object<'_>>(report).and_then(|raw| field(&raw, "reason")) {
            Some(reason) => inventory.unavailable_sources.push(reason),
            None => {
                inventory.partial = true;
                log_line!(
                    "configuration: skipped skill source report at index {index}: invalid reason"
                );
            }
        }
    }
    Some(inventory)
}
