//! What an apply answers, and how an apply ended as its status read says.
//! Both are read strictly: an answer that says a choice was saved and
//! anything else besides is not proof that it was saved.

use serde::Deserialize;

use super::super::decode;
use super::{Code, Failure};

/// The fleet's selection was saved. This is not proof that each computer
/// has the packages ready; each computer's own installed list says that.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Applied {
    /// Always `applied`: an apply's answer in any other state, or with any
    /// other member (a refusal's code, say), is malformed.
    state: AppliedState,
    /// The generation of the fleet's install the apply made.
    pub generation: u64,
    /// The digest of the fleet's install the apply made, for the log.
    pub pin_digest: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AppliedState {
    Applied,
}

pub(super) fn applied(bytes: &[u8]) -> Result<Applied, Failure> {
    decode(bytes).map_err(Failure::malformed)
}

/// How the apply sent under one request key ended, as the service says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// The apply was saved, at this generation of the fleet's install.
    Applied { generation: u64 },
    /// The apply was refused, for this reason; nothing was saved.
    Refused(Code),
    /// The service has no record of the key. Never proof that nothing was
    /// saved, nor that anything was.
    Unknown,
    /// An answer that isn't exactly one of the three recorded statuses (a
    /// state the recordings don't show, such as a pending one, a member
    /// missing, or one too many), with what was wrong, for the log. Never
    /// success, and never the end of the attempt.
    Malformed(String),
}

/// Decode the fields directly. A map would silently keep the last of two
/// contradictory states, which could turn a refusal into a saved choice.
#[derive(Deserialize)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
enum Report {
    Unknown {},
    Applied { generation: u64 },
    Refused { code: String },
}

pub(super) fn status(bytes: &[u8]) -> Status {
    match decode::<Report>(bytes) {
        Ok(Report::Unknown {}) => Status::Unknown,
        Ok(Report::Applied { generation }) => Status::Applied { generation },
        Ok(Report::Refused { code }) if !code.trim().is_empty() => Status::Refused(Code::of(&code)),
        Ok(Report::Refused { .. }) => Status::Malformed("missing refusal code".into()),
        Err(_) => Status::Malformed("invalid review status".into()),
    }
}
