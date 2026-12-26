//! The number from 0 to 1 that says how soon a Fonso goes ahead with the
//! default when no one answers its question, as Agent Coordination's
//! settings serve it. Only that setting, in the shape this app knows, gets
//! the slider with its stops beside its box; its box takes only a plain
//! decimal, keeps the exact number typed, and never takes an emptied box as
//! taking the value out.

use serde_json::Value;

use super::levels::Reads;
use super::state::SettingsState;
use crate::panes::autonomy_level::Level;
use crate::wire::settings::{self, DraftKey, Field, FieldKind, ShowPair};

/// The module whose settings hold the number.
pub const MODULE: &str = "prefrontal";
/// The number's pointer in that module's settings.
pub const PATH: &str = "/autonomy/level";
/// Why text typed in the box can't be the number.
pub const INVALID: &str = "Use a number from 0 to 1.";
/// An empty box blocks Review and counts as a setting to fix in the footer.
/// The row shows no error while the person is replacing the number.
pub const EMPTIED: &str = "";

/// Whether `field`, in the settings of the module `module`, is the number
/// as this app draws it: a plain number served with the bounds 0 and 1, no
/// unit and no list of choices. A setting by the same name in any other
/// shape, from an older service say, keeps the ordinary number box.
pub fn eligible(module: &str, field: &Field) -> bool {
    module == MODULE
        && field.pointer == PATH
        && field.kind == FieldKind::Number
        && field.ck_kind.is_none()
        && !field.annotations.contains_key("x-ck-unit")
        && field.choices.is_empty()
        && field.minimum == Some(0.)
        && field.maximum == Some(1.)
        && field.exclusive_minimum.is_none()
        && field.exclusive_maximum.is_none()
}

/// The number a value read or drafted holds, when it is one from 0 to 1.
pub fn level_of(value: &Value) -> Option<Level> {
    value.as_f64().and_then(Level::new)
}

/// Where the number that holds for a Fonso stands which follows Settings. A
/// project's own settings can set it, over the person's, so a Fonso in a
/// project is asked about there: that answer already has every level over it.
pub fn followed(project: Option<&str>) -> DraftKey {
    let level = match project.filter(|project| !project.is_empty()) {
        Some(project) => settings::Level::Project(project.to_owned()),
        None => settings::Level::User,
    };
    DraftKey::new(MODULE, level)
}

/// The number that holds at `key`, as last read there. None while nobody can
/// say: nothing was read yet, the last read failed, or the project's settings
/// were refused, in whose place the person's own don't count.
pub fn standing(state: &SettingsState, reads: &Reads, key: &DraftKey) -> Option<Level> {
    if reads.status(key).retry_reason().is_some() {
        return None;
    }
    if let settings::Level::Project(project) = &key.level {
        let modules = state.modules.as_ref().and_then(|list| list.as_ref().ok());
        let refused = modules
            .into_iter()
            .flat_map(|list| list.refused_projects(MODULE))
            .any(|(refused, _)| refused == project);
        if refused {
            return None;
        }
    }
    level_of(reads.shown(state, key)?.value_at(PATH)?)
}

/// What holds back typed `text`: nothing when it is a number from 0 to 1,
/// [`EMPTIED`] when the box is empty, else [`INVALID`].
pub(super) fn typed_issue(text: &str) -> Option<&'static str> {
    if text.is_empty() {
        Some(EMPTIED)
    } else if Level::parse_text(text).is_none() {
        Some(INVALID)
    } else {
        None
    }
}

/// The value that sets the number at `path` to `level`. Where the settings
/// shown already hold that number, it is their own value, whichever way it
/// was written, so choosing the number shown changes nothing, as it doesn't
/// for any setting. Otherwise 0 and 1 are written whole, as the schema
/// writes its bounds, so no row or review reads "0.0".
pub(super) fn value(pair: &ShowPair, path: &str, level: Level) -> Value {
    match pair.shown.value_at(path) {
        Some(shown) if level_of(shown) == Some(level) => shown.clone(),
        _ if level == Level::MIN => Value::from(0),
        _ if level == Level::MAX => Value::from(1),
        _ => Value::from(level.get()),
    }
}

#[cfg(test)]
#[path = "autonomy_tests.rs"]
mod tests;
