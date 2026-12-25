//! What each package's install is like on the computer that answers
//! `catalog.installed`: the readiness a reviewed and applied change is
//! checked against, computer by computer.
//!
//! The installed list stays its own read (and its own watch): a review's
//! apply never answers for readiness. Unlike the Catalog pages' reading of
//! the same list (`kinds::installed_reply`), this one keeps every
//! readiness fact apart: a `here` that is missing is not `unknown`, a word
//! the recordings don't show is kept, and a `waiting_for` that is missing is
//! not an empty one. A row that can't be read fails the whole read.

use serde::{Deserialize, Deserializer};

use super::super::decode;
use super::Failure;

/// One package version on the answering computer.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct InstalledRow {
    pub kind: String,
    pub name: String,
    pub version: String,
    #[serde(flatten)]
    pub selection: super::super::kinds::Selection,
    /// Whether this version is the fleet's selection. An Entorhinal from
    /// before readiness was reported leaves the member out.
    #[serde(default)]
    pub pinned: Option<bool>,
    /// A row without the member reads as [`Here::Missing`], never as
    /// unknown.
    #[serde(default = "missing")]
    pub here: Here,
    /// The modules a waiting version waits for. Only a waiting row names
    /// them, and an empty list gives no reason. Every other row leaves the
    /// member out.
    #[serde(default)]
    pub waiting_for: Option<Vec<String>>,
}

/// Whether one package version is ready on the answering computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Here {
    Active,
    Waiting,
    Skipped,
    /// The computer says it can't tell.
    Unknown,
    /// The row leaves the member out.
    Missing,
    /// A word the recordings don't show, kept for the log.
    Unrecognized(String),
}

fn missing() -> Here {
    Here::Missing
}

impl<'de> Deserialize<'de> for Here {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let word = String::deserialize(deserializer)?;
        Ok(match word.as_str() {
            "active" => Self::Active,
            "waiting" => Self::Waiting,
            "skipped" => Self::Skipped,
            "unknown" => Self::Unknown,
            _ => Self::Unrecognized(word),
        })
    }
}

/// Why the answering computer's last attempt to build its set of packages
/// failed. Nothing waiting there becomes ready until an attempt succeeds;
/// the computer tries again by itself.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct PendingError {
    /// What went wrong, as Entorhinal names it. A code the app has no words
    /// for is still kept, and shown as it is.
    pub code: String,
    /// The module that uses these packages and caused the failure. Entorhinal
    /// leaves it out until an attempt names one, for example just after it
    /// restarts, so an error without it is still an error.
    #[serde(default)]
    pub module_id: Option<String>,
}

/// One computer's installed list as a reviewed change's readiness reads it:
/// every row, and why its last build failed when it did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstalledList {
    pub rows: Vec<InstalledRow>,
    pub pending_error: Option<PendingError>,
}

impl From<Vec<InstalledRow>> for InstalledList {
    fn from(rows: Vec<InstalledRow>) -> Self {
        Self {
            rows,
            pending_error: None,
        }
    }
}

#[derive(Deserialize)]
struct Packages {
    packages: Vec<InstalledRow>,
    // Present only while the computer's last build failed: a good build, and
    // every Entorhinal from before `pending_error` was added (v1.11), leave
    // it out.
    #[serde(default)]
    pending_error: Option<Reported>,
}

// A failure report the app can't read is dropped rather than failing the
// list: the rows still say what is ready, as they did before Entorhinal
// reported failures.
#[derive(Deserialize)]
#[serde(untagged)]
enum Reported {
    Read(PendingError),
    Unreadable(serde::de::IgnoredAny),
}

/// The installed list's rows from a `catalog.installed` answer, each with
/// its readiness, and the computer's last build failure, if any.
pub fn readiness(bytes: &[u8]) -> Result<InstalledList, Failure> {
    decode::<Packages>(bytes)
        .map(|list| InstalledList {
            rows: list.packages,
            pending_error: match list.pending_error {
                Some(Reported::Read(error)) => Some(error),
                Some(Reported::Unreadable(_)) | None => None,
            },
        })
        .map_err(Failure::malformed)
}
