//! Prefrontal's record of a session it released on this computer, shared by
//! the fleet row and `agent.details`.

use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReleasedHere {
    /// When Prefrontal released the local residence, not when the session ended.
    pub at_ms: i64,
    pub end_confirmed: bool,
    pub reason: ReleaseReason,
    /// Prefrontal only sends the other computer's id for some releases, and
    /// leaves out `detail` when it has no extra information.
    #[serde(default, rename = "detail", deserialize_with = "holder_box")]
    pub holder_box: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseReason {
    HeldElsewhere,
    Moved,
    Deleted,
    Merged,
    RegistrationLost,
    Other(String),
}

impl<'de> Deserialize<'de> for ReleaseReason {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let reason = String::deserialize(d)?;
        Ok(match reason.as_str() {
            "held_elsewhere" => Self::HeldElsewhere,
            "moved" => Self::Moved,
            "deleted" => Self::Deleted,
            "merged" => Self::Merged,
            "registration_lost" => Self::RegistrationLost,
            _ => Self::Other(reason),
        })
    }
}

fn holder_box<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let holder = Option::<Map<String, Value>>::deserialize(d)?
        .and_then(|mut detail| detail.remove("holderBox"));
    match holder {
        Some(holder) => serde_json::from_value(holder).map_err(serde::de::Error::custom),
        None => Ok(None),
    }
}

/// A release is optional context, so an unreadable one must not hide the row
/// or reply. Don't log the decoder's error: it can quote a value it rejected.
pub(super) fn read(value: &Value, from: &str) -> Option<ReleasedHere> {
    if value.is_null() {
        return None;
    }
    if value.is_object()
        && let Ok(release) = ReleasedHere::deserialize(value)
    {
        return Some(release);
    }
    log_line!("{from}: unreadable releasedHere");
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn released_here_requires_the_time_confirmation_and_reason() {
        let release = json!({"atMs": 42, "endConfirmed": true, "reason": "moved"});
        for field in ["atMs", "endConfirmed", "reason"] {
            let mut renamed = release.clone();
            let fields = renamed.as_object_mut().unwrap();
            let value = fields.remove(field).unwrap();
            fields.insert(format!("{field}Renamed"), value);
            let error = ReleasedHere::deserialize(&renamed).unwrap_err();
            assert_eq!(error.to_string(), format!("missing field `{field}`"));
        }
    }

    #[test]
    fn released_here_recognizes_the_known_reasons_without_detail() {
        for (reason, expected) in [
            ("held_elsewhere", ReleaseReason::HeldElsewhere),
            ("moved", ReleaseReason::Moved),
            ("deleted", ReleaseReason::Deleted),
            ("merged", ReleaseReason::Merged),
            ("registration_lost", ReleaseReason::RegistrationLost),
        ] {
            let release = json!({"atMs": 42, "endConfirmed": true, "reason": reason});
            let decoded = read(&release, "test").unwrap();
            assert_eq!(decoded.reason, expected);
            assert!(decoded.end_confirmed);
            assert_eq!(decoded.holder_box, None);
        }
    }

    #[test]
    fn released_here_ignores_extra_members_at_both_levels() {
        let mut release = json!({
            "atMs": 42, "endConfirmed": true, "reason": "moved", "extra": false,
            "detail": {"extra": {"nested": true}},
        });
        assert_eq!(read(&release, "test").unwrap().holder_box, None);
        release["detail"]["holderBox"] = json!("computer-b");
        assert_eq!(
            read(&release, "test").unwrap().holder_box.as_deref(),
            Some("computer-b")
        );
    }

    #[test]
    fn released_here_requires_an_object_for_the_record_and_its_detail() {
        assert_eq!(read(&json!([42, true, "moved"]), "test"), None);
        let release = json!({"atMs": 42, "endConfirmed": true, "reason": "moved", "detail": []});
        assert_eq!(read(&release, "test"), None);
    }
}
