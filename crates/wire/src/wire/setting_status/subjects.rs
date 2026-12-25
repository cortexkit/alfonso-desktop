//! Find the records to ask Connected Devices about after reopening Settings.

use cortexkit_fleet_records::{SettingSubject, setting_subject_key};
use subc_control::config::ConfigFleetSubject;
use subc_protocol::fleet_settings::FleetRecordState;

use super::{Error, RecordKey, RecordSet};

/// A computer can have accepted one change while a newer one is waiting or
/// was refused. An answer for either record says nothing about the other.
#[derive(Debug, PartialEq, Eq)]
pub struct SettingRecords {
    /// Includes an accepted change overridden by this computer's own file.
    /// The effective value still comes from `config.show`.
    pub accepted: Option<RecordKey>,
    pub pending: Option<RecordKey>,
}

impl SettingRecords {
    /// `pointer` names the marked setting itself, not a member of its value.
    /// No row means no record; an ambiguous or unverifiable row is an error.
    pub fn from_status(
        rows: &[ConfigFleetSubject],
        module: &str,
        pointer: &str,
    ) -> Result<Option<Self>, Error> {
        use FleetRecordState::{Applied, AppliedOverridden, Refused, Waiting};

        let mut matching = rows
            .iter()
            .filter(|row| row.module_id == module && row.pointer == pointer);
        let Some(row) = matching.next() else {
            return Ok(None);
        };
        if matching.next().is_some()
            || module.is_empty()
            || !pointer.starts_with('/')
            || row.reason.as_deref() == Some("schema_damaged")
            || row.subject_key != subject_key(module, pointer)
            || row.generation == 0
        {
            return Err(Error::Subject);
        }
        let first = record(&row.record_id, row.record_digest.as_deref())?;
        let result = match row.state {
            Applied | AppliedOverridden => {
                let pending = match &row.pending {
                    None => None,
                    // Two computers can plan from the same base. Like the
                    // daemon, break that tie by the lowercase record id.
                    Some(next)
                        if (next.generation, &next.record_id)
                            > (row.generation, &row.record_id)
                            && next.reason.as_deref() != Some("schema_damaged")
                            && matches!(next.state, Waiting | Refused) =>
                    {
                        Some(record(&next.record_id, next.record_digest.as_deref())?)
                    }
                    Some(_) => return Err(Error::Subject),
                };
                Self {
                    accepted: Some(first),
                    pending,
                }
            }
            // Until the first change takes effect there is no separate
            // pending member: the top-level record is itself pending.
            Waiting | Refused if row.pending.is_none() && row.overridden.is_empty() => Self {
                accepted: None,
                pending: Some(first),
            },
            _ => return Err(Error::Subject),
        };
        for key in result.accepted.iter().chain(&result.pending) {
            let ids = rows.iter().flat_map(|row| {
                std::iter::once(&row.record_id).chain(row.pending.iter().map(|p| &p.record_id))
            });
            if ids.filter(|id| id.as_str() == key.id()).count() != 1 {
                return Err(Error::RepeatedId);
            }
        }
        Ok(Some(result))
    }

    pub fn request_keys(&self) -> Result<RecordSet, Error> {
        RecordSet::new(self.accepted.iter().chain(&self.pending).cloned().collect())
    }
}

fn record(id: &str, digest: Option<&str>) -> Result<RecordKey, Error> {
    RecordKey::new(id, digest.ok_or(Error::Digest)?)
}

pub(super) fn subject_key(module: &str, pointer: &str) -> String {
    setting_subject_key(&SettingSubject {
        guard: module.into(),
        key: pointer.into(),
    })
}
