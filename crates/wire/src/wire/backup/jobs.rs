//! A restore or an export runs as a job: its start answers the job's id, and
//! its status is read, watched (`job.watch`) and cancelled by that id. engram
//! asks for the computer's own check before a job starts, so the app sends
//! nothing for it.

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Failure, Request, detail_message};
use crate::{gate::Operation, wire::Op};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JobKind {
    Restore,
    Export,
}

impl JobKind {
    pub fn status_op(self) -> Op {
        match self {
            Self::Restore => Op::BackupRestoreStatus,
            Self::Export => Op::BackupExportStatus,
        }
    }

    pub fn cancel_op(self) -> Op {
        match self {
            Self::Restore => Op::BackupRestoreCancel,
            Self::Export => Op::BackupExportCancel,
        }
    }

    /// Reads job `job`'s status once.
    pub fn status(self, job: &str) -> Request {
        (self.status_op(), json!({"jobId": job}))
    }

    /// Asks engram to stop job `job`. A job already over answers its status
    /// unchanged.
    pub fn cancel(self, job: &str, request_key: &str) -> Request {
        (
            self.cancel_op(),
            json!({"jobId": job, "requestKey": request_key}),
        )
    }

    /// What a press on the running job's Cancel authorises.
    pub fn cancel_operation(self, job: &str) -> Operation {
        Operation {
            kind: self.cancel_op().name(),
            target: job.into(),
            choice: String::new(),
        }
    }
}

/// Watches job `job`: its status now, then each change, ending after the
/// status that says it is over.
pub fn job_watch(job: &str) -> Request {
    (Op::BackupJobWatch, json!({"jobId": job}))
}

/// `export.start`: this computer's restore point `generation` copied into
/// `dir`, a folder that must not exist yet; engram makes the folders above
/// it. Only this computer's own restore points can be exported.
pub fn export_start(
    request_key: &str,
    generation: u64,
    manifest_id: Option<&str>,
    dir: &str,
) -> Request {
    let mut params = json!({"requestKey": request_key, "generationSeq": generation, "dir": dir});
    if let Some(id) = manifest_id {
        params["manifestId"] = json!(id);
    }
    (Op::BackupExportStart, params)
}

/// What a press on the export box's Export authorises: this restore point
/// of this computer, into this new folder.
pub fn export_operation(
    computer: &str,
    generation: u64,
    manifest_id: Option<&str>,
    dir: &str,
) -> Operation {
    Operation {
        kind: Op::BackupExportStart.name(),
        target: json!([computer, generation, manifest_id]).to_string(),
        choice: dir.into(),
    }
}

/// A start's answer: the id of the job it started.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub job_id: String,
}

/// A job's status, from a status read, a cancel or a watch event.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub phase: Phase,
    pub started_at: Option<i64>,
    pub bytes_done: Option<u64>,
    pub objects_done: Option<u64>,
    /// Totals are known once the job has planned.
    pub bytes_total: Option<u64>,
    pub objects_total: Option<u64>,
    /// A finished job's result: `restore.run`'s or the export's.
    pub result: Option<Value>,
    /// The databases a finished restore put back although they were damaged
    /// when they were backed up. engram leaves the list out when there is
    /// none. It also stands in `result`, which a restore finished after a
    /// restart doesn't have.
    #[serde(default, deserialize_with = "damaged")]
    pub damaged: Vec<Damaged>,
    /// Why a failed job failed.
    pub refusal: Option<JobRefusal>,
    /// A cancelled job's word on what was cleaned up.
    pub detail: Option<Value>,
    // Only a restore finished after a restart says so; any other job has
    // no such member, which is the same as not recovered.
    #[serde(default)]
    pub recovered: bool,
}

/// A database that was already damaged when it was backed up, or that engram
/// couldn't check. It was restored as it was in the backup. Each member is
/// absent where engram didn't give it in a form this app reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Damaged {
    /// The part of the restore point it belongs to.
    pub entry_id: Option<String>,
    /// Its file, inside that part.
    pub path: Option<String>,
    /// engram's own words for the person.
    pub sentence: Option<String>,
    /// What the check of the database said first.
    pub detail: Option<String>,
}

/// The rows of a `damaged` list. A row this app can't read stays, without
/// what is unreadable: the restore still has that file to look at.
fn damaged_rows(value: &Value) -> Vec<Damaged> {
    let Some(rows) = value.as_array() else {
        if !value.is_null() {
            log_line!("backup: a list of damaged databases this app cannot read: {value}");
        }
        return Vec::new();
    };
    rows.iter()
        .map(|row| {
            let text = |member: &str| {
                let read = row.get(member).and_then(Value::as_str);
                if read.is_none() {
                    log_line!("backup: a damaged database without a readable {member}: {row}");
                }
                read.map(str::to_owned)
            };
            Damaged {
                entry_id: text("entryId"),
                path: text("path"),
                sentence: text("sentence"),
                detail: text("detail"),
            }
        })
        .collect()
}

fn damaged<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<Damaged>, D::Error> {
    Ok(damaged_rows(&Value::deserialize(from)?))
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct JobRefusal {
    pub code: String,
    pub detail: Option<Value>,
}

impl JobRefusal {
    pub fn message(&self) -> Option<&str> {
        detail_message(self.detail.as_ref())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Planning,
    Downloading,
    /// A restore putting the files in place, which can't be cancelled.
    Installing,
    Done,
    Failed,
    Cancelled,
    #[serde(other)]
    Unknown,
}

impl Phase {
    /// Whether the job is over: nothing more will change.
    pub fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

impl Status {
    /// engram's sentence about a cancelled job's clean-up.
    pub fn message(&self) -> Option<&str> {
        detail_message(self.detail.as_ref())
    }

    /// How many files a finished restore put in place: its plan's rows, one
    /// per file. None when the result doesn't say.
    pub fn files_restored(&self) -> Option<usize> {
        self.result.as_ref()?.get("plan")?.as_array().map(Vec::len)
    }

    /// The damaged databases a finished restore names, beside its result or,
    /// where only that says so, inside it.
    pub fn damaged_databases(&self) -> Vec<Damaged> {
        if !self.damaged.is_empty() {
            return self.damaged.clone();
        }
        self.result
            .as_ref()
            .and_then(|result| result.get("damaged"))
            .map(damaged_rows)
            .unwrap_or_default()
    }

    /// How many stored pieces a finished export wrote.
    pub fn objects_exported(&self) -> Option<u64> {
        self.result.as_ref()?.get("objects")?.as_u64()
    }
}

/// Reads one event of `job.watch`, which carries the status bare (an
/// envelope is taken too).
pub fn frame(bytes: &[u8]) -> Result<Status, Failure> {
    super::body(bytes, "job status")
}
