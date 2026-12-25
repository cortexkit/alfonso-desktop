use std::collections::BTreeSet;

use subc_control::config::ConfigFleetSubject;
use subc_protocol::fleet_settings::FleetRecordState;

use super::{Error, RecordKey, SettingRecords, subjects::subject_key};

#[derive(Debug)]
pub enum StatusError {
    Ambiguous,
    Damaged(Error),
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlanChainError {
    VisibleId,
    InvalidGeneration,
    Predecessor,
}

/// A checked read of one subject in unfiltered fleet status. Rows for other
/// settings can conflict with this subject, but do not describe its records.
#[derive(Debug)]
pub struct StatusEvidence {
    subject_key: String,
    subject: Option<SubjectEvidence>,
    visible_ids: BTreeSet<String>,
}

impl StatusEvidence {
    /// To check whether a publication attempt reached the fleet, pass its
    /// record id as `held_id`. A row for another setting claiming that id makes
    /// the read ambiguous, even if the selected setting has no row yet.
    pub fn from_status(
        rows: &[ConfigFleetSubject],
        module: &str,
        pointer: &str,
        held_id: Option<&str>,
    ) -> Result<Self, StatusError> {
        let expected_key = subject_key(module, pointer);
        let mut selected = None;
        let mut visible_ids = BTreeSet::new();
        for row in rows {
            let matches = row.module_id == module && row.pointer == pointer;
            if matches {
                selected = Some(row);
            } else if row.subject_key == expected_key {
                return Err(StatusError::Ambiguous);
            }
            // Even a foreign row with missing or damaged content can claim
            // an id. Use the raw ids, not only the ones with checked digests.
            for id in std::iter::once(&row.record_id)
                .chain(row.pending.iter().map(|pending| &pending.record_id))
            {
                if !matches && held_id == Some(id.as_str()) {
                    return Err(StatusError::Ambiguous);
                }
                visible_ids.insert(id.clone());
            }
        }
        let records =
            SettingRecords::from_status(rows, module, pointer).map_err(StatusError::Damaged)?;
        let subject = selected
            .zip(records)
            .map(|(row, keys)| SubjectEvidence::new(row, keys));
        Ok(Self {
            subject_key: expected_key,
            subject,
            visible_ids,
        })
    }

    // An empty read is evidence about the subject it checked, not about any
    // other setting that also has no row.
    pub(super) fn matches_subject_key(&self, expected: &str) -> bool {
        self.subject_key == expected
    }

    /// Compare only the selected evidence when checking for a subject change.
    /// `None` means the checked read found no row for this subject.
    pub fn subject(&self) -> Option<&SubjectEvidence> {
        self.subject.as_ref()
    }

    /// A pending record is the predecessor even when it was refused. An
    /// accepted clear is also a record, not an absent subject.
    pub fn newest(&self) -> Option<&SubjectRecord> {
        let subject = self.subject()?;
        subject.pending.as_ref().or(subject.accepted.as_ref())
    }

    /// Includes raw ids from unrelated rows, which cannot be reused by a plan.
    pub fn contains_id(&self, id: &str) -> bool {
        self.visible_ids.contains(id)
    }

    /// Checks the chain before publication. The plan's identity and canonical
    /// bytes are checked separately. An absent predecessor does not imply
    /// generation 1.
    pub fn check_plan(
        &self,
        id: &str,
        generation: u64,
        supersedes: Option<&str>,
    ) -> Result<(), PlanChainError> {
        if self.contains_id(id) {
            return Err(PlanChainError::VisibleId);
        }
        if generation == 0 || (generation == 1) != supersedes.is_none() {
            return Err(PlanChainError::InvalidGeneration);
        }
        if supersedes == Some(id)
            || self.newest().is_some_and(|newest| {
                supersedes != Some(newest.key().id())
                    || newest.generation().checked_add(1) != Some(generation)
            })
        {
            return Err(PlanChainError::Predecessor);
        }
        Ok(())
    }
}

/// Everything reported about the selected subject, including the accepted
/// record underneath a pending record. Foreign rows never enter this value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubjectEvidence {
    accepted: Option<SubjectRecord>,
    overridden: Vec<String>,
    pending: Option<SubjectRecord>,
}

impl SubjectEvidence {
    fn new(row: &ConfigFleetSubject, keys: SettingRecords) -> Self {
        Self {
            accepted: keys.accepted.map(|key| SubjectRecord {
                key,
                generation: row.generation,
                state: row.state,
                reason: row.reason.clone(),
            }),
            overridden: row.overridden.clone(),
            pending: keys.pending.map(|key| match &row.pending {
                Some(pending) => SubjectRecord {
                    key,
                    generation: pending.generation,
                    state: pending.state,
                    reason: pending.reason.clone(),
                },
                None => SubjectRecord {
                    key,
                    generation: row.generation,
                    state: row.state,
                    reason: row.reason.clone(),
                },
            }),
        }
    }

    /// Finds an id in the accepted or pending record. To confirm publication,
    /// also pass the id to `StatusEvidence::from_status` to check for conflicting
    /// claims and compare the found record's digest to the attempted one.
    pub fn record(&self, id: &str) -> Option<&SubjectRecord> {
        self.accepted
            .iter()
            .chain(&self.pending)
            .find(|record| record.key().id() == id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubjectRecord {
    key: RecordKey,
    generation: u64,
    state: FleetRecordState,
    reason: Option<String>,
}

impl SubjectRecord {
    pub fn key(&self) -> &RecordKey {
        &self.key
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn state(&self) -> FleetRecordState {
        self.state
    }
}
