//! What the page's Advanced line opens: four of the adapter's settings for
//! one server, each typed in the unit a person thinks in while the settings
//! hold milliseconds and bytes.
//!
//! The fields start out showing what the adapter does by itself
//! ([`Defaults`]). A value that still says so is never written, so a default
//! that a later version of the adapter changes reaches the servers whose
//! value the person left alone. Only what differs is written ([`Limits`]).

use serde_json::{Map, Value, json};

use crate::wire::settings::Schema;

/// The heading of the line that opens.
pub const HEADING: &str = "Advanced";
/// The switch, and what turning it off means.
pub const REMEMBER: &str = "Remember its tool list";
pub const REMEMBER_NOTE: &str = "When off, the server is asked for its tools every time.";
/// What a field says of a number too large to be written.
pub const TOO_MUCH: &str = "Enter a smaller number.";

/// The largest number JSON readers agree on.
const MOST: u64 = (1 << 53) - 1;

/// One of the three numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// How long the server has to answer one request.
    Deadline,
    /// How long it may do nothing before it is stopped.
    Idle,
    /// How large one answer of it may be.
    Largest,
}

impl Field {
    /// The three in the order they stand.
    pub const ALL: [Self; 3] = [Self::Deadline, Self::Idle, Self::Largest];

    pub fn label(self) -> &'static str {
        match self {
            Self::Deadline => "Time limit for one request",
            Self::Idle => "Stop when idle for",
            Self::Largest => "Largest reply",
        }
    }

    /// The unit, as it stands after a number.
    pub fn unit(self) -> &'static str {
        match self {
            Self::Deadline => "seconds",
            Self::Idle => "minutes",
            Self::Largest => "MB",
        }
    }

    /// The same after a one.
    fn one(self) -> &'static str {
        match self {
            Self::Deadline => "second",
            Self::Idle => "minute",
            Self::Largest => "MB",
        }
    }

    /// What the field says of anything but a whole number of its unit.
    fn rule(self) -> &'static str {
        match self {
            Self::Deadline => "Enter a whole number of seconds, 1 or more.",
            Self::Idle => "Enter a whole number of minutes, 1 or more.",
            Self::Largest => "Enter a whole number of MB, 1 or more.",
        }
    }

    /// How many of the settings' milliseconds or bytes one unit is.
    fn size(self) -> u64 {
        match self {
            Self::Deadline => 1000,
            Self::Idle => 60 * 1000,
            Self::Largest => 1024 * 1024,
        }
    }

    /// The setting's name in a server's entry.
    fn member(self) -> &'static str {
        match self {
            Self::Deadline => "deadline_ms",
            Self::Idle => "idle_ttl_ms",
            Self::Largest => "frame_ceiling_bytes",
        }
    }

    /// `value` milliseconds or bytes in the unit, without the zeros a
    /// fraction ends with.
    fn shown(self, value: u64) -> String {
        #[allow(clippy::cast_precision_loss, reason = "far below 2^53")]
        let units = value as f64 / self.size() as f64;
        format!("{units}")
    }
}

/// The setting that keeps a server's tool list.
const CACHE: &str = "cache_tools_list";

/// What the adapter does where a server's entry says nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Defaults {
    deadline_ms: u64,
    idle_ttl_ms: u64,
    frame_ceiling_bytes: u64,
    cache_tools_list: bool,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            deadline_ms: 120_000,
            idle_ttl_ms: 300_000,
            frame_ceiling_bytes: 4 * 1024 * 1024,
            cache_tools_list: true,
        }
    }
}

impl Defaults {
    /// The defaults the adapter's settings schema names, and this app's own
    /// for any it doesn't. A zero stands for the adapter's default, which it
    /// doesn't say, so it counts as not named.
    pub fn of(schema: Option<&Schema>) -> Self {
        let own = Self::default();
        let members = schema.and_then(|schema| {
            schema
                .raw
                .pointer("/properties/servers/patternProperties")?
                .as_object()?
                .values()
                .next()?
                .get("properties")
        });
        let default = |member: &str| members?.get(member)?.get("default");
        let number = |field: Field, own: u64| {
            default(field.member())
                .and_then(Value::as_u64)
                .filter(|value| *value > 0)
                .unwrap_or(own)
        };
        Self {
            deadline_ms: number(Field::Deadline, own.deadline_ms),
            idle_ttl_ms: number(Field::Idle, own.idle_ttl_ms),
            frame_ceiling_bytes: number(Field::Largest, own.frame_ceiling_bytes),
            cache_tools_list: default(CACHE)
                .and_then(Value::as_bool)
                .unwrap_or(own.cache_tools_list),
        }
    }

    fn of_field(&self, field: Field) -> u64 {
        match field {
            Field::Deadline => self.deadline_ms,
            Field::Idle => self.idle_ttl_ms,
            Field::Largest => self.frame_ceiling_bytes,
        }
    }
}

/// The values of a server's entry that differ from the adapter's defaults,
/// as the settings take them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub deadline_ms: Option<u64>,
    pub idle_ttl_ms: Option<u64>,
    pub frame_ceiling_bytes: Option<u64>,
    pub cache_tools_list: Option<bool>,
}

impl Limits {
    fn of(&self, field: Field) -> Option<u64> {
        match field {
            Field::Deadline => self.deadline_ms,
            Field::Idle => self.idle_ttl_ms,
            Field::Largest => self.frame_ceiling_bytes,
        }
    }

    /// Adds the values to a server's entry.
    pub(super) fn write(&self, entry: &mut Map<String, Value>) {
        for field in Field::ALL {
            if let Some(value) = self.of(field) {
                entry.insert(field.member().into(), json!(value));
            }
        }
        if let Some(cache) = self.cache_tools_list {
            entry.insert(CACHE.into(), json!(cache));
        }
    }

    /// Each value for the review: its label and what it is set to.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let mut lines: Vec<_> = Field::ALL
            .into_iter()
            .filter_map(|field| {
                let shown = field.shown(self.of(field)?);
                let unit = if shown == "1" {
                    field.one()
                } else {
                    field.unit()
                };
                Some((field.label(), format!("{shown} {unit}")))
            })
            .collect();
        if let Some(cache) = self.cache_tools_list {
            lines.push((REMEMBER, if cache { "On" } else { "Off" }.to_owned()));
        }
        lines
    }
}

/// The four values as the page holds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advanced {
    defaults: Defaults,
    deadline: String,
    idle: String,
    largest: String,
    remember: bool,
}

impl Default for Advanced {
    fn default() -> Self {
        Self::new(Defaults::default())
    }
}

impl Advanced {
    /// The values as they stand before the person changes any.
    pub fn new(defaults: Defaults) -> Self {
        let shown = |field: Field| field.shown(defaults.of_field(field));
        Self {
            deadline: shown(Field::Deadline),
            idle: shown(Field::Idle),
            largest: shown(Field::Largest),
            remember: defaults.cache_tools_list,
            defaults,
        }
    }

    /// The number as typed.
    pub fn text(&self, field: Field) -> &str {
        match field {
            Field::Deadline => &self.deadline,
            Field::Idle => &self.idle,
            Field::Largest => &self.largest,
        }
    }

    /// Whether the adapter remembers the server's tool list.
    pub fn remember(&self) -> bool {
        self.remember
    }

    /// Each edit is true when it changed a value.
    pub fn edit(&mut self, field: Field, text: &str) -> bool {
        let held = match field {
            Field::Deadline => &mut self.deadline,
            Field::Idle => &mut self.idle,
            Field::Largest => &mut self.largest,
        };
        if held == text {
            return false;
        }
        text.clone_into(held);
        true
    }

    pub fn set_remember(&mut self, remember: bool) -> bool {
        std::mem::replace(&mut self.remember, remember) != remember
    }

    /// What is wrong with the number typed.
    pub fn problem(&self, field: Field) -> Option<&'static str> {
        self.read(field).err()
    }

    /// The number as the settings take it, or none when it is what the
    /// adapter does by itself.
    fn read(&self, field: Field) -> Result<Option<u64>, &'static str> {
        let text = self.text(field).trim();
        let default = self.defaults.of_field(field);
        // Also a default that is no whole number of the unit.
        if text == field.shown(default) {
            return Ok(None);
        }
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(field.rule());
        }
        let value = text
            .parse::<u64>()
            .ok()
            .and_then(|units| units.checked_mul(field.size()))
            .filter(|value| *value <= MOST)
            .ok_or(TOO_MUCH)?;
        if value == 0 {
            return Err(field.rule());
        }
        Ok((value != default).then_some(value))
    }

    /// What is written, once nothing is wrong with any number. One that is
    /// wrong counts as left alone: the form is not saved with it.
    pub fn limits(&self) -> Limits {
        let read = |field| self.read(field).ok().flatten();
        Limits {
            deadline_ms: read(Field::Deadline),
            idle_ttl_ms: read(Field::Idle),
            frame_ceiling_bytes: read(Field::Largest),
            cache_tools_list: (self.remember != self.defaults.cache_tools_list)
                .then_some(self.remember),
        }
    }
}

#[cfg(test)]
mod tests;
