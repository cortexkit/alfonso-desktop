//! The files an update changes in one package, as `catalog.review_compare`
//! answers it from the two archives the review names.
//!
//! The reply is checked against the app's own size limit before it is
//! parsed; this is a limit of this app, not a claim about the service. The
//! reply names no archive, so it says nothing about which archives were
//! compared: the caller ties it to the review row it asked about. Like a
//! review, it is read strictly: a member the service's recorded replies
//! (`fixtures/catalog-review-v2/`) don't show makes it malformed.

use serde::{Deserialize, Deserializer};

use super::super::decode;
use super::body::nullable;
use super::{Failure, ReviewUse};

/// The largest comparison the app reads: 8 MiB.
pub const COMPARE_REPLY_MAX: usize = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub diff: Vec<FileDiff>,
    /// The digest of the whole diff, text diffs included.
    pub diff_sha256: String,
    /// The service cut the list of uses, omitted text diffs, or both.
    pub truncated: bool,
    pub used_by: Vec<ReviewUse>,
    pub used_by_total: u64,
}

/// One file the update changes. A size or digest is null on the side the
/// file is missing from; the members are always present.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileDiff {
    pub path: String,
    pub change: DiffChange,
    #[serde(deserialize_with = "nullable")]
    pub old_size: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub new_size: Option<u64>,
    #[serde(deserialize_with = "nullable")]
    pub old_sha256: Option<String>,
    #[serde(deserialize_with = "nullable")]
    pub new_sha256: Option<String>,
    /// The unified diff of the file's text. A file with a side that isn't
    /// text has none, and neither has any file once the service's limit is
    /// reached; such a row leaves the member out.
    #[serde(default)]
    pub text_diff: Option<String>,
}

/// How one file changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffChange {
    Added,
    Changed,
    Removed,
    /// A word the recordings don't show, kept for the log. A comparison
    /// with one doesn't match its review.
    Unrecognized(String),
}

impl<'de> Deserialize<'de> for DiffChange {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let word = String::deserialize(deserializer)?;
        Ok(match word.as_str() {
            "added" => Self::Added,
            "changed" => Self::Changed,
            "removed" => Self::Removed,
            _ => Self::Unrecognized(word),
        })
    }
}

/// A comparison from its answer's body, within the app's limit.
pub(super) fn comparison(body: &[u8]) -> Result<Comparison, Failure> {
    if body.len() > COMPARE_REPLY_MAX {
        return Err(Failure::TooLarge);
    }
    decode(body).map_err(Failure::malformed)
}
