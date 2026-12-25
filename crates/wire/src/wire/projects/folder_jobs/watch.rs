//! `project.folder_jobs_watch`: notices that the statuses of the computer's
//! folder jobs may have changed. A notice names only a cursor, never a job
//! or a status, so each job being followed is read again by its id.

use serde::Deserialize;
use subc_client_rs::CallError;

use crate::wire::conn::{PairedError, Watch};

/// Where one notice stands in the service's stream of notices.
/// `incarnation` names one run of that stream and `seq` counts the notices
/// within it, so two cursors compare only when their `incarnation` is the
/// same.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cursor {
    pub incarnation: String,
    pub seq: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Notice {
    #[serde(rename = "kind")]
    _kind: Kind,
    cursor: Cursor,
}

/// The one kind of notice there is.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Resync,
}

/// The cursor of a notice frame, which arrives bare; `None` when the frame
/// isn't exactly a resync notice.
pub fn resync(frame: &[u8]) -> Option<Cursor> {
    serde_json::from_slice::<Notice>(frame)
        .ok()
        .map(|notice| notice.cursor)
}

/// How the notices stopped coming, other than a clean end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEnd {
    /// The computer refused the watch, with its code.
    Refused(String),
    /// The watch couldn't be opened, or its route or connection failed.
    Failed,
    /// A frame wasn't a resync notice. The watch is dropped with it.
    Unreadable,
}

impl WatchEnd {
    pub(super) fn here(error: CallError) -> Self {
        match error {
            CallError::Module(refusal) => Self::Refused(refusal.code),
            error => {
                log_line!("project.folder_jobs_watch: {error}");
                Self::Failed
            }
        }
    }

    pub(super) fn paired(error: PairedError) -> Self {
        match error {
            PairedError::Refused { code, .. } => Self::Refused(code),
            error => {
                log_line!("project.folder_jobs_watch: paired: {error:?}");
                Self::Failed
            }
        }
    }
}

/// An open `project.folder_jobs_watch`. Dropping it closes the watch.
pub struct JobsWatch(pub(super) Watch);

impl JobsWatch {
    /// The next notice's cursor. `Ok(None)` once the computer ended the
    /// watch cleanly, as its stream end says after the last notice; an
    /// error when it ended any other way or sent a frame that isn't a
    /// notice.
    pub async fn next(&mut self) -> Result<Option<Cursor>, WatchEnd> {
        match self.0.next().await {
            Some(frame) => resync(&frame).map(Some).ok_or_else(|| {
                log_line!("project.folder_jobs_watch: a frame that isn't a notice");
                WatchEnd::Unreadable
            }),
            None => self.0.ended().await.map(|()| None).map_err(WatchEnd::here),
        }
    }
}
