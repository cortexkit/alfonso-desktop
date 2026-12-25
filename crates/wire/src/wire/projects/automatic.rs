//! Automatic Catalog updates. The local service owns both the shared switch
//! and the decision about each offered release. Neither is a schedule.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Op, Request, computers::is_machine_id, decode, kinds::supplied};
use crate::wire::maybe_sent;

/// A position is meaningful only in the registry that issued it. Absence of
/// `fleet` means standalone, not permission to write against an unknown fleet.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "Reported")]
pub struct Setting {
    on: bool,
    position: u64,
    fleet: Option<String>,
    changed: Option<Change>,
}

#[derive(Deserialize)]
struct Reported {
    on: bool,
    log_position: u64,
    // A standalone store omits the fleet. An explicit null is not a store id.
    #[serde(default, deserialize_with = "supplied")]
    fleet: Option<String>,
    // A switch never set has neither change field.
    #[serde(default, deserialize_with = "supplied")]
    changed_at_ms: Option<i64>,
    #[serde(default, deserialize_with = "supplied")]
    changed_on: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub at_ms: i64,
    pub computer: String,
}

impl TryFrom<Reported> for Setting {
    type Error = &'static str;

    fn try_from(raw: Reported) -> Result<Self, Self::Error> {
        if raw.fleet.as_deref().is_some_and(|id| !is_machine_id(id)) {
            return Err("invalid automatic update fleet");
        }
        let changed = match (raw.log_position, raw.changed_at_ms, raw.changed_on) {
            (0, None, None) if !raw.on => None,
            (1.., Some(at_ms), Some(computer)) if at_ms >= 0 && is_machine_id(&computer) => {
                Some(Change { at_ms, computer })
            }
            _ => return Err("inconsistent automatic update revision"),
        };
        Ok(Self {
            on: raw.on,
            position: raw.log_position,
            fleet: raw.fleet,
            changed,
        })
    }
}

impl Setting {
    pub fn on(&self) -> bool {
        self.on
    }

    pub fn position(&self) -> u64 {
        self.position
    }

    pub fn fleet(&self) -> Option<&str> {
        self.fleet.as_deref()
    }

    pub fn changed(&self) -> Option<&Change> {
        self.changed.as_ref()
    }

    /// Only the setting shown to the person can supply the expected position
    /// and fleet. Never fill them in from a newer read after a press.
    pub fn toggle(&self, request_key: &str) -> Request {
        let mut params = json!({
            "on": !self.on, "expect_log_position": self.position, "request_key": request_key,
        });
        if let Some(fleet) = &self.fleet {
            params["expect_fleet"] = json!(fleet);
        }
        Request::new(Op::CatalogAutoUpdatesSet, params)
    }

    /// A replay can return the original success after a later change. A
    /// receipt confirms the request, not the current value of the switch.
    pub fn answer(&self, result: Result<Vec<u8>, CallError>) -> Answer {
        match result {
            Ok(body) => match decode::<Setting>(&body) {
                Ok(after)
                    if after.fleet == self.fleet
                        && after.position > self.position
                        && after.on != self.on =>
                {
                    Answer::Recorded(after)
                }
                _ => Answer::Unknown,
            },
            Err(CallError::Module(error)) => match error.code.as_str() {
                "setting_changed" => {
                    Answer::Changed(error.detail.and_then(|v| serde_json::from_value(v).ok()))
                }
                "request_key_conflict" => Answer::KeyConflict,
                "operator_declined" => Answer::Declined,
                "operator_presence_unavailable"
                    if error.detail.as_ref().and_then(|v| v["reason"].as_str())
                        == Some("timeout") =>
                {
                    Answer::TimedOut
                }
                "operator_presence_unavailable"
                    if super::cannot_ask(&error.code, error.detail.as_ref()) =>
                {
                    Answer::Unavailable
                }
                "operator_presence_unavailable" => Answer::Blocked,
                "hub_not_ready" => Answer::NotReady,
                _ => Answer::Unknown,
            },
            Err(error) if !maybe_sent(&error) => Answer::NotSent,
            Err(_) => Answer::Unknown,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Recorded(Setting),
    Changed(Option<Setting>),
    KeyConflict,
    Declined,
    TimedOut,
    Unavailable,
    /// The refusal concerns the particular confirmation, not the setup.
    Blocked,
    NotReady,
    NotSent,
    Unknown,
}

/// Classification belongs to the offer, not the installed version. An
/// unclassified offer is still available for manual review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eligibility {
    Unclassified,
    Eligible,
    After(i64),
    Major,
    Publisher,
    Access,
    Choices,
    Connection,
    Removal,
    Tried,
    Incomplete,
    NeedsPerson,
}

pub(super) fn eligibility(offer: &Value) -> Eligibility {
    use Eligibility::*;
    match (
        offer.get("automatic"),
        offer.get("manual_reason"),
        offer.get("automatic_after_ms"),
    ) {
        (None, None, None) => Unclassified,
        (Some(Value::Bool(true)), None, None) => Eligible,
        (None, Some(Value::String(reason)), Some(time)) if reason == "too_new" => time
            .as_i64()
            .filter(|ms| *ms >= 0)
            .map_or(NeedsPerson, After),
        (None, Some(Value::String(reason)), None) => match reason.as_str() {
            "major" => Major,
            "publisher" => Publisher,
            "asks" => Access,
            "picks" => Choices,
            "needs" => Connection,
            "removes" => Removal,
            "tried" => Tried,
            "review_incomplete" => Incomplete,
            _ => NeedsPerson,
        },
        _ => NeedsPerson,
    }
}

pub(super) fn installed_change(row: &Value, version: &str) -> Option<Change> {
    let update = row.get("updated_automatically")?;
    let computer = update.get("computer")?.as_str()?;
    let at_ms = update.get("at_ms")?.as_i64()?;
    (update.get("version")?.as_str()? == version
        && !version.is_empty()
        && is_machine_id(computer)
        && at_ms >= 0)
        .then(|| Change {
            at_ms,
            computer: computer.into(),
        })
}

#[cfg(test)]
mod tests;
