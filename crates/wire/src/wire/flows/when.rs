//! When a flow runs and when it stops, as facts Basal sends beside a flow's
//! `trigger` words. The words stay as Basal wrote them; these facts are read
//! only for what they declare, and nothing here is guessed from the words.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// When a flow's serving version runs, as its manifest declares it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct When {
    /// The clock it runs on. Basal leaves it out when the version declares
    /// no schedule, as for a flow that runs only on events.
    #[serde(default)]
    pub schedule: Option<Schedule>,
    /// The events it runs on. Basal leaves it out when the version declares
    /// no events, as for a flow that runs only on a schedule.
    #[serde(default)]
    pub events: Option<Vec<Event>>,
    /// Whether it runs more than once: Basal says false only for an `at`
    /// schedule without events. Basal sends it with every `when`; a `when`
    /// without it says nothing either way, which is not the same as once.
    #[serde(default)]
    pub repeats: Option<bool>,
}

/// A declared schedule. Basal sends only the members the version declares,
/// so each one is left out when the schedule doesn't use it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Schedule {
    /// A cron expression as the author wrote it, such as "30 9 * * 1-5".
    /// Left out when the schedule isn't a cron.
    #[serde(default)]
    pub cron: Option<String>,
    /// A repeating interval as the author wrote it, such as "1m". Left out
    /// when the schedule isn't an interval.
    #[serde(default)]
    pub interval: Option<String>,
    /// One instant as an RFC 3339 time, such as "2026-05-01T00:30:00Z"; a
    /// copy of a template carries the instant it was made for. Left out
    /// when the schedule isn't a single instant.
    #[serde(default)]
    pub at: Option<String>,
    /// The zone a cron's wall time is read in, by its IANA name, such as
    /// "Europe/Madrid". Left out when the schedule names no zone.
    #[serde(default)]
    pub tz: Option<String>,
}

impl Schedule {
    /// The `at` instant in milliseconds since the Unix epoch, when the
    /// schedule has one this app can read.
    pub fn at_ms(&self) -> Option<i64> {
        chrono::DateTime::parse_from_rfc3339(self.at.as_deref()?)
            .ok()
            .map(|at| at.timestamp_millis())
    }
}

/// One event that starts a flow: the module that sends it and the event's
/// name, such as plexus's "pull_request_review".
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Event {
    pub module: String,
    pub name: String,
}

/// How the author declared a flow stops. It is the author's declaration,
/// not a change to the trigger or a promise about what runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ends {
    /// After the first match: one event or tick that the flow acts on.
    FirstMatch,
    /// An ending this app doesn't know, kept as it came. The author still
    /// declared one, so the flow isn't read as running on without end.
    Other(String),
}

impl<'de> Deserialize<'de> for Ends {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(match Value::deserialize(d)? {
            Value::String(word) if word == "first_match" => Self::FirstMatch,
            Value::String(word) => Self::Other(word),
            // A shape this app can't read is still a declared ending; it
            // doesn't cost the row.
            other => Self::Other(other.to_string()),
        })
    }
}

/// Reads `when`. Facts this app can't read leave the trigger words alone to
/// say when the flow runs, so they read as none, and are logged, rather
/// than costing the whole row.
pub(super) fn read_when<'de, D: Deserializer<'de>>(from: D) -> Result<Option<When>, D::Error> {
    Ok(Option::<Value>::deserialize(from)?
        .filter(|value| !value.is_null())
        .and_then(|value| match serde_json::from_value(value) {
            Ok(when) => Some(when),
            Err(error) => {
                crate::log_line!("flows: left out run facts this app cannot read: {error}");
                None
            }
        }))
}
