use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Error, Map, Value};

use super::{Selector, classify_selector};
use crate::wire::{
    decode,
    head_model::Selection,
    residence::{LastTurnFailed, readable_last_turn_failed},
};

mod hosts;
mod personas;

pub use hosts::{Host, HostState, decode_hosts};
pub use personas::{
    Candidate, PersonaChoices, PersonaReason, SET_MODEL, Slot, SlotState, WITHOUT_PROJECT,
    decode_personas, decode_set_personas,
};

/// The computer that owns a session, as identified by the service.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Computer {
    /// The exact key used to compare against the expected owner.
    pub id: String,
    /// The computer's display name, not an identity.
    pub name: String,
}

/// Whether the runner has a run in progress, including while it is paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    Working,
    Idle,
}

/// A session returned by an open receipt or a list page. The wire decoder
/// checks the shape and persona fields; the caller checks owner and history.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Row {
    /// The owner named by the service.
    #[serde(deserialize_with = "deserialize_object")]
    pub computer: Computer,
    /// The stable row ID on this owner, used for navigation and deletion.
    pub id: String,
    /// The exact chat ID on the runner and harness.
    pub session: String,
    /// The project to which the session belongs; `None` when it was opened
    /// without one. The service then leaves the member out, so a `null` in its
    /// place is a wrong type like any other.
    #[serde(default, deserialize_with = "deserialize_present")]
    pub project_id: Option<String>,
    /// The folder the session opened in, as the computer resolved it.
    pub folder: String,
    /// Whether that folder was made for this session alone, and goes when the
    /// session is deleted. The service names it only then.
    #[serde(default)]
    pub own_folder: bool,
    /// The runner that hosts the session.
    pub runner: String,
    /// The chat harness within the runner.
    pub harness: String,
    /// The model selection, including any variant and service tier.
    #[serde(deserialize_with = "deserialize_object")]
    pub model: Selection,
    /// The exact selector used when the session opened.
    pub persona: String,
    /// The persona version frozen when the session opened.
    pub persona_version: String,
    /// The persona incarnation frozen when the session opened.
    pub persona_incarnation: String,
    /// The creation timestamp in Unix milliseconds.
    pub created_at_ms: u64,
    /// What the service knows about the session's current run.
    #[serde(default, deserialize_with = "deserialize_activity")]
    pub activity: Option<Activity>,
    /// The last run start or end, in Unix milliseconds, when known.
    #[serde(default, deserialize_with = "deserialize_present")]
    pub last_activity_at_ms: Option<u64>,
    /// Omitted after a successful turn and by older services. An unreadable
    /// failure is left out so the rest of the row still reads.
    #[serde(default, deserialize_with = "readable_last_turn_failed")]
    pub last_turn_failed: Option<LastTurnFailed>,
    /// The attempt key that opened this session.
    pub open_request_key: String,
    /// The latest display title supplied by the service, if any.
    pub title: Option<String>,
    /// Present as `person` when the name was chosen by a person.
    pub title_by: Option<String>,
    /// The automatic name, supplied alongside a person's title.
    pub auto_title: Option<String>,
}

/// Why an open row or an individual list row could not be decoded.
#[derive(Debug)]
pub enum RowError {
    /// An invalid wrapper, missing required member, or wrong JSON type.
    Shape(Error),
    /// The row ID was empty or whitespace-only.
    BlankId,
    /// The chat ID was empty or whitespace-only.
    BlankSession,
    /// The row named no project, and no folder either.
    NoPlace,
    /// The private selector did not match the grammar.
    PersonaSelector,
    /// The version was empty or did not match the private digest.
    PersonaVersion,
    /// The incarnation was empty or did not match the private digest.
    PersonaIncarnation,
}

fn decode_row(value: Value) -> Result<Row, RowError> {
    let row: Row = from_object(value).map_err(RowError::Shape)?;
    if row.id.trim().is_empty() {
        return Err(RowError::BlankId);
    }
    if row.session.trim().is_empty() {
        return Err(RowError::BlankSession);
    }
    if row.project_id.is_none() && row.folder.trim().is_empty() {
        return Err(RowError::NoPlace);
    }
    let selector = classify_selector(&row.persona);
    if selector == Selector::MalformedPrivate {
        return Err(RowError::PersonaSelector);
    }
    if !selector.matches_version(&row.persona_version) {
        return Err(RowError::PersonaVersion);
    }
    if !selector.matches_version(&row.persona_incarnation) {
        return Err(RowError::PersonaIncarnation);
    }
    Ok(row)
}

/// Decode the row from a `session.open` success. Attempt attribution and
/// comparison with the frozen request are separate from decoding.
pub fn decode_open(body: &[u8]) -> Result<Row, RowError> {
    decode_session_receipt(body)
}

pub(super) fn decode_session_receipt(body: &[u8]) -> Result<Row, RowError> {
    let session = result_object(body)
        .and_then(|mut result| required(&mut result, "session"))
        .map_err(RowError::Shape)?;
    decode_row(session)
}

/// Decode the row and whether anything changed from a `session.set_model`
/// success.
pub fn decode_set_model(body: &[u8]) -> Result<(Row, bool), RowError> {
    let (session, changed) = result_object(body)
        .and_then(|mut result| {
            Ok((
                required(&mut result, "session")?,
                required(&mut result, "changed")?,
            ))
        })
        .map_err(RowError::Shape)?;
    Ok((decode_row(session)?, changed))
}

/// The continuation state of a list page, before checking for repeated cursors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cursor {
    /// No `next_cursor` was provided; this is the last page.
    End,
    /// The exact nonblank cursor to pass to the next request.
    Next(String),
    /// A cursor was supplied but was not a nonblank string. The sequence is
    /// incomplete, not terminal evidence of absence.
    Malformed,
}

/// An invalid row, located by its zero-based position in the page.
#[derive(Debug)]
pub struct DroppedRow {
    /// The row's position in the original `sessions` array.
    pub index: usize,
    /// The reason this row could not be applied.
    pub error: RowError,
}

/// Decoded rows and any faults in a single list page. Invalid rows or cursors
/// do not prevent the caller from applying valid siblings.
#[derive(Debug)]
pub struct Page {
    /// Rows that decoded, in provider order.
    pub sessions: Vec<Row>,
    /// Rows that could not be decoded. A nonempty list means the sequence is incomplete.
    pub dropped: Vec<DroppedRow>,
    /// Whether the provider supplied a usable continuation.
    pub next_cursor: Cursor,
}

/// Decode a `session.list` success. The result must contain a `sessions` array,
/// even for an empty page. The caller checks owner, filter and sequence history.
pub fn decode_list(body: &[u8]) -> Result<Page, Error> {
    let mut result = result_object(body)?;
    let sessions: Vec<Value> = required(&mut result, "sessions")?;
    let next_cursor = match result.remove("next_cursor") {
        None => Cursor::End,
        Some(Value::String(cursor)) if !cursor.trim().is_empty() => Cursor::Next(cursor),
        Some(_) => Cursor::Malformed,
    };
    let mut page = Page {
        sessions: Vec::new(),
        dropped: Vec::new(),
        next_cursor,
    };
    for (index, value) in sessions.into_iter().enumerate() {
        match decode_row(value) {
            Ok(row) => page.sessions.push(row),
            Err(error) => page.dropped.push(DroppedRow { index, error }),
        }
    }
    Ok(page)
}

/// Decode the required `deleted` boolean in a `session.delete` success. Only
/// `true` is a positive receipt for the caller's attempt.
pub fn decode_delete(body: &[u8]) -> Result<bool, Error> {
    required(&mut result_object(body)?, "deleted")
}

/// A bare watch notice. Only a notice with `changed` present can establish a
/// baseline; a `deleted`-only notice is valid after a baseline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// The service's version counter.
    pub version: u64,
    /// IDs marked changed. `Some(vec![])` records a present, empty array.
    pub changed: Option<Vec<String>>,
    /// IDs marked deleted, if that member is present.
    pub deleted: Option<Vec<String>>,
}

/// A malformed watch notice can advance the last seen version, but cannot delete rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MalformedNotice {
    /// The version carried by the notice, if it decoded independently of its changes.
    pub version: Option<u64>,
}

/// Decode a bare `session.watch` notice with a version and at least one of the
/// named ID arrays. Preserve a valid version on malformed notices.
pub fn decode_notice(body: &[u8]) -> Result<Notice, MalformedNotice> {
    let mut object: Map<String, Value> =
        serde_json::from_slice(body).map_err(|_| MalformedNotice { version: None })?;
    let version = object.get("version").and_then(Value::as_u64);
    let malformed = MalformedNotice { version };
    let version = version.ok_or(malformed)?;
    let mut ids = |field| {
        object
            .remove(field)
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| malformed)
    };
    let changed = ids("changed")?;
    let deleted = ids("deleted")?;
    if changed.is_none() && deleted.is_none() {
        return Err(malformed);
    }
    Ok(Notice {
        version,
        changed,
        deleted,
    })
}

fn result_object(body: &[u8]) -> Result<Map<String, Value>, Error> {
    // The shared success wrapper accepts positional fields as well as named
    // ones. Require an object envelope here and decode its result as an object.
    if body
        .iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace())
        != Some(b'{')
    {
        return Err(serde::de::Error::custom("expected a success object"));
    }
    decode(body)
}

fn required<T: DeserializeOwned>(
    object: &mut Map<String, Value>,
    field: &'static str,
) -> Result<T, Error> {
    let value = object
        .remove(field)
        .ok_or_else(|| <Error as serde::de::Error>::missing_field(field))?;
    serde_json::from_value(value)
}

fn from_object<T: DeserializeOwned>(value: Value) -> Result<T, Error> {
    if !value.is_object() {
        return Err(serde::de::Error::custom("expected a JSON object"));
    }
    serde_json::from_value(value)
}

/// The value of a member that is there. A missing one takes its default.
fn deserialize_present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

fn deserialize_activity<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Activity>, D::Error> {
    let word = String::deserialize(input)?;
    // A newer service can name a state we don't know without losing the row.
    Ok(match word.as_str() {
        "working" => Some(Activity::Working),
        "idle" => Some(Activity::Idle),
        _ => None,
    })
}

fn deserialize_object<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    input: D,
) -> Result<T, D::Error> {
    from_object(Value::deserialize(input)?).map_err(serde::de::Error::custom)
}
