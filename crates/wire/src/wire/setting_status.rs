//! Delivery snapshots from this computer's Connected Devices. Delivery of a
//! shared setting is tied to its exact record, not to the newest setting seen.

pub mod fleet_computers;
mod plan;
pub use plan::expected_payload;
mod publish_reply;
pub mod renewal;
mod reply;
pub(crate) use reply::Object;
mod signing;
mod status_evidence;
mod subjects;
mod together;
mod unique_json;

pub use plan::{PlanBinding, PlanError, ValidatedPlan};
pub use publish_reply::{
    PublishCause, PublishDisposition, PublishReply, decode_publish_reply, publication_not_sent,
};
pub use signing::{Signer, SigningInput};
pub use status_evidence::{
    PlanChainError, StatusError, StatusEvidence, SubjectEvidence, SubjectRecord,
};
pub use subjects::SettingRecords;
pub use together::{SettingTexts, Signatures};

use std::{collections::BTreeMap, fmt};

use serde::Serialize;

use super::{Op, Request, request};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct RecordKey {
    id: String,
    digest: String,
}

impl RecordKey {
    pub fn new(id: impl Into<String>, digest: impl Into<String>) -> Result<Self, Error> {
        let id = id.into();
        let digest = digest.into();
        if !lower_hex(&id, 32) {
            return Err(Error::RecordId);
        }
        if !lower_hex(&digest, 64) {
            return Err(Error::Digest);
        }
        Ok(Self { id, digest })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }
}

pub(crate) fn lower_hex(value: &str, len: usize) -> bool {
    value.len() == len
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A checked request for one to 64 exact records. An id may occur only once.
#[derive(Clone, Debug)]
pub struct RecordSet(Vec<RecordKey>);

impl RecordSet {
    pub fn new(mut records: Vec<RecordKey>) -> Result<Self, Error> {
        if !(1..=64).contains(&records.len()) {
            return Err(Error::RequestCount);
        }
        records.sort_unstable();
        if records.windows(2).any(|pair| pair[0].id == pair[1].id) {
            return Err(Error::RepeatedId);
        }
        Ok(Self(records))
    }

    pub fn read_request(&self) -> Request {
        self.request(Op::CallosumFleetRecordStatus)
    }

    pub fn watch_request(&self) -> Request {
        self.request(Op::CallosumFleetRecordStatusWatch)
    }

    fn request(&self, op: Op) -> Request {
        #[derive(Serialize)]
        struct Params<'a> {
            records: &'a [RecordKey],
        }
        request(op, &Params { records: &self.0 })
    }

    /// Decode one bare, complete snapshot, either a read reply or a watch frame.
    /// Each frame stands alone: targets absent after a pairing change, or for
    /// any other reason, do not carry over from earlier frames.
    pub fn decode(&self, body: &[u8]) -> Result<Snapshot, Error> {
        let records = reply::decode(body)?;
        if records.len() != self.0.len() {
            return Err(Error::ReplyCount);
        }
        let mut snapshot = BTreeMap::new();
        for reply in records {
            let (key, answer) = reply.checked()?;
            if self.0.binary_search(&key).is_err() {
                return Err(Error::UnexpectedRecord);
            }
            if snapshot.insert(key, answer).is_some() {
                return Err(Error::RepeatedId);
            }
        }
        Ok(Snapshot(snapshot))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Snapshot(BTreeMap<RecordKey, Option<RecordStatus>>);

impl Snapshot {
    /// A known record of any kind. An unknown record supplies no answer.
    pub fn record(&self, key: &RecordKey) -> Option<&RecordStatus> {
        self.0.get(key)?.as_ref()
    }

    /// Delivery of the setting identified by this id and digest. A newer
    /// setting waiting to be applied does not answer for the one already held.
    pub fn setting(&self, key: &RecordKey) -> Option<&RecordStatus> {
        self.record(key)
            .filter(|answer| answer.kind == "fleet-setting/v1")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordStatus {
    pub kind: String,
    pub targets_complete: bool,
    pub targets: BTreeMap<String, TargetStatus>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TargetStatus {
    pub state: TargetState,
    pub reason: Option<String>,
    /// Time reported by the target, not a way to order results across computers.
    pub result_at_ms: Option<i64>,
    pub revision: Option<u64>,
    pub superseded_by: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TargetState {
    Pending,
    Queued,
    Unconfirmed,
    Unverifiable,
    Waiting,
    Applied,
    AppliedOverridden,
    Refused,
    Expired,
    Superseded,
    Removed,
    /// Unconfirmed because the reported state or its reason is unfamiliar.
    /// The string is the original state; the reason is kept on the target.
    UnconfirmedReported(String),
}

impl TargetState {
    fn parse(state: String) -> Self {
        match state.as_str() {
            "pending" => Self::Pending,
            "queued" => Self::Queued,
            "unconfirmed" => Self::Unconfirmed,
            "unverifiable" => Self::Unverifiable,
            "waiting" => Self::Waiting,
            "applied" => Self::Applied,
            "applied_overridden" => Self::AppliedOverridden,
            "refused" => Self::Refused,
            "expired" => Self::Expired,
            "superseded" => Self::Superseded,
            "removed" => Self::Removed,
            _ => Self::UnconfirmedReported(state),
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Subject,
    RecordId,
    Digest,
    RequestCount,
    ReplyCount,
    RepeatedId,
    UnexpectedRecord,
    RecordShape,
    RepeatedTarget,
    Json(serde_json::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Subject => "cannot identify the records for this shared setting",
            Self::RecordId => "expected a 32-digit lowercase hexadecimal record id",
            Self::Digest => "expected a 64-digit lowercase hexadecimal record digest",
            Self::RequestCount => "expected one to 64 records in the request",
            Self::ReplyCount => "snapshot does not contain the requested number of records",
            Self::RepeatedId => "record id occurs more than once",
            Self::UnexpectedRecord => "snapshot contains an id and digest not requested together",
            Self::RecordShape => "record fields do not match its known flag",
            Self::RepeatedTarget => "computer occurs more than once for the same record",
            Self::Json(error) => return error.fmt(f),
        };
        f.write_str(message)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            _ => None,
        }
    }
}
