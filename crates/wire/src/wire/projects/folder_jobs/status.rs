//! A folder job's status, as `project.folder_job` and `project.folder_cancel`
//! reply with it: `{job_id, state, received_bytes?, objects?, total_objects?,
//! project_id?, path?, has_submodules?, has_lfs?, reason?, message?,
//! retry_after_ms?}`.
//! A member it doesn't report is left out, never null, and the three counts
//! are unsigned integers. Git doesn't always report progress counts.

use serde::Deserialize;

use super::super::omitted_or;
use crate::wire::decode;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobStatus {
    pub job_id: String,
    pub state: JobState,
    pub counts: Counts,
    /// What the checked-out folder holds. Present on every `registering`
    /// and `done` status, and on a `failed` or `cancelled` one that ended
    /// after the checkout; left out before it.
    pub contents: Option<Contents>,
}

/// Whether the folder holds links to submodules and pointers to large
/// files (Git LFS), whose contents the person downloads with Git. The two
/// are reported together or not at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contents {
    pub has_submodules: bool,
    pub has_lfs: bool,
}

/// How far a job has come, each count present only when the job reported
/// it. Nothing is inferred from the bytes received or from time passing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub received_bytes: Option<u64>,
    pub objects: Option<u64>,
    pub total_objects: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobState {
    Preparing,
    Cloning,
    CheckingOut,
    /// Adding the folder as a project. Still in progress, and no longer
    /// cancellable. `unsettled` when the folder was made but the change
    /// to the project list hasn't settled yet (`hub_write_unsettled`).
    Registering {
        unsettled: bool,
    },
    /// The folder was made and added as a project.
    Done(Added),
    Failed(FailReason),
    Cancelled,
}

impl JobState {
    /// Whether the job has ended: after this nothing about it changes.
    pub fn ended(&self) -> bool {
        matches!(self, Self::Done(_) | Self::Failed(_) | Self::Cancelled)
    }
}

/// The project a job that reached `done` added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub project_id: String,
    /// The folder, as the computer that made it spells its path.
    pub path: String,
}

/// Why a job failed. A reason this app doesn't know makes the status
/// unreadable instead, as it has no words for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailReason {
    /// `clone_failed`: Git couldn't copy the repository.
    CloneFailed,
    /// `interrupted`: the job stopped before it finished; a new job is
    /// needed to try again.
    Interrupted,
    /// `url_not_public`: the address asked for credentials.
    UrlNotPublic,
    /// `installation_not_bound`: the GitHub account isn't connected on
    /// the computer that ran the job.
    InstallationNotBound,
    /// GitHub limited requests for this installation. The vault can report
    /// a wait but does not always have one to pass on.
    RateLimited {
        retry_after: Option<std::time::Duration>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    job_id: String,
    state: RawState,
    #[serde(default, deserialize_with = "omitted_or")]
    received_bytes: Option<u64>,
    #[serde(default, deserialize_with = "omitted_or")]
    objects: Option<u64>,
    #[serde(default, deserialize_with = "omitted_or")]
    total_objects: Option<u64>,
    #[serde(default, deserialize_with = "omitted_or")]
    project_id: Option<String>,
    #[serde(default, deserialize_with = "omitted_or")]
    path: Option<String>,
    #[serde(default, deserialize_with = "omitted_or")]
    has_submodules: Option<bool>,
    #[serde(default, deserialize_with = "omitted_or")]
    has_lfs: Option<bool>,
    #[serde(default, deserialize_with = "omitted_or")]
    reason: Option<String>,
    // Only a rate-limited GitHub clone can include the vault's delay.
    #[serde(default, deserialize_with = "omitted_or")]
    retry_after_ms: Option<u64>,
    // The service's own words, which the app never shows, matches or logs.
    #[serde(rename = "message", default, deserialize_with = "omitted_or")]
    _message: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RawState {
    Preparing,
    Cloning,
    CheckingOut,
    Registering,
    Done,
    Failed,
    Cancelled,
}

/// The status of job `job_id` in a success body, `{"result": …}`; `None`
/// when the body isn't one whole status of that job. Besides the shape:
/// the project added (`project_id` and `path`) appears only on `done`,
/// where it is required; the two content flags appear together or not at
/// all, and are required on `registering` and `done`; a reason appears
/// only on `failed`, where it is required, and on `registering`.
pub fn job_status(body: &[u8], job_id: &str) -> Option<JobStatus> {
    let raw: Raw = decode(body).ok()?;
    if raw.job_id.is_empty() || raw.job_id != job_id {
        return None;
    }
    let contents = match (raw.has_submodules, raw.has_lfs) {
        (None, None) => None,
        (Some(has_submodules), Some(has_lfs)) => Some(Contents {
            has_submodules,
            has_lfs,
        }),
        _ => return None,
    };
    let added = match (raw.project_id, raw.path) {
        (None, None) => None,
        (Some(project_id), Some(path)) if !project_id.is_empty() && !path.is_empty() => {
            Some(Added { project_id, path })
        }
        _ => return None,
    };
    let checked_out = contents.is_some();
    if raw.retry_after_ms.is_some() && raw.reason.as_deref() != Some("rate_limited") {
        return None;
    }
    let state = match (raw.state, added, raw.reason.as_deref()) {
        (RawState::Done, Some(added), None) if checked_out => JobState::Done(added),
        (_, Some(_), _) | (RawState::Done, None, _) => return None,
        (RawState::Failed, None, Some(reason)) => JobState::Failed(match reason {
            "clone_failed" => FailReason::CloneFailed,
            "interrupted" => FailReason::Interrupted,
            "url_not_public" => FailReason::UrlNotPublic,
            "installation_not_bound" => FailReason::InstallationNotBound,
            "rate_limited" => FailReason::RateLimited {
                retry_after: raw.retry_after_ms.map(std::time::Duration::from_millis),
            },
            _ => return None,
        }),
        (RawState::Registering, None, None) if checked_out => {
            JobState::Registering { unsettled: false }
        }
        (RawState::Registering, None, Some("hub_write_unsettled")) if checked_out => {
            JobState::Registering { unsettled: true }
        }
        (RawState::Registering, None, _) => return None,
        (_, None, Some(_)) | (RawState::Failed, None, None) => return None,
        (RawState::Preparing, None, None) => JobState::Preparing,
        (RawState::Cloning, None, None) => JobState::Cloning,
        (RawState::CheckingOut, None, None) => JobState::CheckingOut,
        (RawState::Cancelled, None, None) => JobState::Cancelled,
    };
    Some(JobStatus {
        job_id: raw.job_id,
        state,
        counts: Counts {
            received_bytes: raw.received_bytes,
            objects: raw.objects,
            total_objects: raw.total_objects,
        },
        contents,
    })
}
