//! The members of the setup stream that came after its first version, each
//! read on its own. An older `ck` leaves them out, and one the app can't read
//! costs only itself: a question the reader refused over it would leave setup
//! waiting on an answer that never comes.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// How a safety level stands to the settings this computer has now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    /// The settings are this level's.
    Current,
    /// The settings match no level, and this one is the closest.
    Closest,
}

/// What a safety level means for one module: its name, and a sentence a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub name: String,
    pub lines: Vec<String>,
}

/// A list of strings, without the entries that aren't one. Empty strings
/// stay: some `ck` versions send one for a choice with nothing to say.
pub(super) fn strings<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Value::deserialize(d).map(string_list)
}

fn string_list(value: Value) -> Vec<String> {
    let Value::Array(entries) = value else {
        return Vec::new();
    };
    entries
        .into_iter()
        .filter_map(|entry| match entry {
            Value::String(line) => Some(line),
            _ => None,
        })
        .collect()
}

/// `true`, and nothing else, is true.
pub(super) fn truth<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Value::deserialize(d).map(|value| value == Value::Bool(true))
}

/// A word the app doesn't know says nothing it can show, so it reads as none.
pub(super) fn now<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Now>, D::Error> {
    Value::deserialize(d).map(|value| match value.as_str() {
        Some("current") => Some(Now::Current),
        Some("closest") => Some(Now::Closest),
        _ => None,
    })
}

/// The modules with a name and at least one line. The others have nothing to
/// show and are left out.
pub(super) fn points<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Point>, D::Error> {
    let Value::Array(entries) = Value::deserialize(d)? else {
        return Ok(Vec::new());
    };
    Ok(entries
        .into_iter()
        .filter_map(|mut entry| {
            let name = entry.get("name")?.as_str()?.trim().to_owned();
            let mut lines = string_list(entry.get_mut("lines")?.take());
            lines.retain(|line| !line.trim().is_empty());
            (!name.is_empty() && !lines.is_empty()).then_some(Point { name, lines })
        })
        .collect())
}
