use std::{collections::BTreeMap, fmt, marker::PhantomData};

use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::unique_json::UniqueJson;
use super::{Error, RecordKey, RecordStatus, TargetState, TargetStatus, lower_hex};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    records: Vec<Object<Record>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    id: String,
    digest: String,
    known: bool,
    #[serde(default, deserialize_with = "present")]
    kind: Option<String>,
    #[serde(default, deserialize_with = "present")]
    targets_complete: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    targets: Option<Vec<UniqueJson>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    state: String,
    #[serde(default, deserialize_with = "present")]
    reason: Option<String>,
    #[serde(default, deserialize_with = "present")]
    result_at_ms: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    revision: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    superseded_by: Option<String>,
}

pub(super) fn decode(body: &[u8]) -> Result<Vec<Record>, Error> {
    let Object(Envelope { records }) = serde_json::from_slice(body).map_err(Error::Json)?;
    Ok(records.into_iter().map(|Object(record)| record).collect())
}

impl Record {
    pub(super) fn checked(self) -> Result<(RecordKey, Option<RecordStatus>), Error> {
        let key = RecordKey::new(self.id, self.digest)?;
        let status = match (self.known, self.kind, self.targets_complete, self.targets) {
            (false, None, None, None) => None,
            (true, Some(kind), Some(targets_complete), Some(targets)) => {
                let expected = targets.len();
                let targets = checked_targets(targets)?;
                Some(RecordStatus {
                    kind,
                    targets_complete: targets_complete && targets.len() == expected,
                    targets,
                })
            }
            _ => return Err(Error::RecordShape),
        };
        Ok((key, status))
    }
}

fn checked_targets(targets: Vec<UniqueJson>) -> Result<BTreeMap<String, TargetStatus>, Error> {
    let mut checked = BTreeMap::new();
    for UniqueJson(value) in targets {
        let Value::Object(mut fields) = value else {
            continue;
        };
        let Some(Value::String(machine_id)) = fields.remove("machine_id") else {
            continue;
        };
        let answer = serde_json::from_value::<Target>(Value::Object(fields))
            .ok()
            .and_then(|target| target.checked(&machine_id));
        // Even a row with an unreadable answer can collide with a readable one.
        if checked.insert(machine_id, answer).is_some() {
            return Err(Error::RepeatedTarget);
        }
    }
    Ok(checked
        .into_iter()
        .filter_map(|(id, answer)| Some((id, answer?)))
        .collect())
}

impl Target {
    fn checked(self, machine_id: &str) -> Option<TargetStatus> {
        use TargetState::*;

        const MAX_RESULT_NUMBER: u64 = 9_007_199_254_740_991;
        let has_result = match (self.result_at_ms, self.revision) {
            (None, None) => false,
            (Some(time), Some(revision))
                if u64::try_from(time).is_ok_and(|time| time <= MAX_RESULT_NUMBER)
                    && revision <= MAX_RESULT_NUMBER =>
            {
                true
            }
            _ => return None,
        };
        let mut state = TargetState::parse(self.state);
        if !lower_hex(machine_id, 32)
            || self
                .superseded_by
                .as_deref()
                .is_some_and(|id| state != Superseded || !lower_hex(id, 32))
        {
            return None;
        }
        match state {
            Applied | AppliedOverridden | Refused | Expired | Removed | Superseded
                if !has_result =>
            {
                return None;
            }
            Queued | Pending | Unconfirmed | Unverifiable if has_result => return None,
            _ => {}
        }

        let reason = self.reason.as_deref();
        let unconfirmed = match state {
            // It always says what it waits for, also in words this app doesn't know.
            Waiting => {
                reason?;
                None
            }
            Unverifiable => {
                (!matches!(reason?, "not_paired" | "key_unknown")).then_some("unverifiable")
            }
            Superseded => {
                (!matches!(reason, None | Some("generation_conflict"))).then_some("superseded")
            }
            Refused | UnconfirmedReported(_) => None,
            _ if reason.is_some() => return None,
            _ => None,
        };
        if let Some(reported) = unconfirmed {
            state = UnconfirmedReported(reported.into());
        }
        Some(TargetStatus {
            state,
            reason: self.reason,
            result_at_ms: self.result_at_ms,
            revision: self.revision,
            superseded_by: self.superseded_by,
        })
    }
}

// An omitted field is optional, but a present field must have its wire type.
fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

// Derived structs also accept positional arrays. Require JSON objects for the
// envelope and record rows, without coalescing any repeated field names.
// The account choices decoder (`wire::account_choices`) uses it for the same
// reason.
pub(crate) struct Object<T>(pub(crate) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ObjectVisitor<T>(PhantomData<fn() -> T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for ObjectVisitor<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(self, map: M) -> Result<Self::Value, M::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }

        deserializer.deserialize_map(ObjectVisitor(PhantomData))
    }
}
