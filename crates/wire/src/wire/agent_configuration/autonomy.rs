use serde::{Deserialize, Deserializer};
use serde_json::value::RawValue;

use crate::autonomy_level::Level;

/// Whether the service explicitly supports an Alfonso's level, and what it
/// stores. An unsupported or malformed member never means inheritance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Autonomy {
    #[default]
    Unavailable,
    Inherited,
    Override(Level),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Members {
    supports_autonomy_level: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    autonomy_level: Option<Box<RawValue>>,
}

fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Box<RawValue>>, D::Error> {
    // Keep an explicit null distinct from the missing member.
    Box::<RawValue>::deserialize(d).map(Some)
}

/// Observe only these two members after the typed configuration has decoded.
/// Reading them from bytes detects duplicate keys before a JSON object can
/// discard them. RawValue also lets an oversized number fail here alone.
pub(super) fn observe(body: &[u8]) -> Autonomy {
    let Ok(Members {
        supports_autonomy_level: Some(true),
        autonomy_level,
    }) = super::decode(body)
    else {
        return Autonomy::Unavailable;
    };
    match autonomy_level {
        None => Autonomy::Inherited,
        Some(raw) => {
            Level::from_json_number(raw.get()).map_or(Autonomy::Unavailable, Autonomy::Override)
        }
    }
}
