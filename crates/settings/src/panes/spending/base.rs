//! The saved budget settings an edit starts from, kept apart from the status.
//!
//! The Spending Tracker's status says what is in force now: the limit beside
//! live spend, its bar, whether it is reached, and whether any limit is set
//! at all. An edit starts from this computer's accepted settings instead:
//! the amounts an editor opens with, the default an Alfonso's empty field
//! takes, the rules' current choices, and the Current side of a review. The
//! two can differ while a change is on its way, and an amount from the status
//! is never written back as a setting.

use serde_json::Value;

use super::{Scope, settings};
use crate::panes::settings::editing::known_field;
use crate::wire::settings::{Schema, Show};

/// Shown in place of the editing controls while the settings are read.
pub const READING_BASE: &str = "Reading budget settings\u{2026}";

/// Shown in place of the editing controls when the settings can't be read.
pub const BASE_UNREAD: &str = "Budget settings couldn\u{2019}t be read.";

/// This computer's accepted Spending Tracker settings at the user level.
#[derive(Clone, Copy, Debug)]
pub enum Base<'a> {
    /// The settings read hasn't answered yet.
    Reading,
    /// The read failed, or this window may not read the settings.
    Unread,
    /// The accepted settings, and the module's declared schema when it has
    /// been read, for the default of a value the settings leave unset.
    Read {
        show: &'a Show,
        schema: Option<&'a Schema>,
    },
}

impl<'a> Base<'a> {
    /// Whether editing can start, or why not, in words for the person.
    pub fn editing(self) -> Result<(), &'static str> {
        match self {
            Self::Reading => Err(READING_BASE),
            Self::Unread => Err(BASE_UNREAD),
            Self::Read { .. } => Ok(()),
        }
    }

    /// The value in effect at `path`, none when the settings aren't read.
    /// Inside, none means neither the settings nor the schema's declared
    /// default give one: an unset value counts as the schema's default.
    fn value(self, path: &str) -> Option<Option<&'a Value>> {
        let Self::Read { show, schema } = self else {
            return None;
        };
        Some(show.value_at(path).or_else(|| {
            schema
                .and_then(|schema| known_field(schema, path))
                .and_then(|field| field.default.as_ref())
        }))
    }

    /// One row's saved limits, the day's and the month's in cents, each
    /// none for no limit. None when the settings aren't read.
    pub fn limits(self, scope: &Scope) -> Option<(Option<u64>, Option<u64>)> {
        let value = self.value(&settings::object(scope))?;
        Some(value.map_or((None, None), settings::limits_of))
    }

    /// A rule's saved word, kept as written even when this app doesn't know
    /// it. None outside when the settings aren't read; none inside when no
    /// word is in effect, or what is there isn't a word.
    pub fn word(self, path: &str) -> Option<Option<&'a str>> {
        Some(self.value(path)?.and_then(Value::as_str))
    }
}
