//! What the archive form says about protection for an Alfonso held on a
//! paired computer. That computer's `agent.archive_targets` reply says how
//! it would protect a new archive file, and a start it refused can say the
//! same. This computer's own backup service is never asked: how it protects
//! its own files says nothing about the other computer. Only account backup
//! keys let a paired archive start, because a password never crosses
//! computers.

use super::Reading;
use crate::panes::archive as words;
use crate::wire::archive::{Refusal, TargetProtection, Targets};

/// What a paired computer's refusal of an archive start says about how it
/// would protect the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It needs a password to protect the file, so the archive is made on
    /// that computer.
    Password,
    /// It couldn't check how it would protect the file; asking again may
    /// tell.
    Unavailable,
}

impl Verdict {
    /// The verdict a module's refusal carries, when it is about protection.
    /// Only these typed refusals count: a lost or unreadable answer says
    /// nothing about protection.
    pub fn of(refusal: &Refusal) -> Option<Self> {
        match refusal.code.as_str() {
            "protection_not_remote" | "archive_protection_unavailable" => Some(Self::Password),
            "unavailable" => Some(Self::Unavailable),
            _ => None,
        }
    }
}

/// Name the computer that will keep the file, not the one showing Details.
pub fn row_offer(holder: &str) -> String {
    format!("It stops and is saved to a file on {holder}. You can bring it back.")
}

/// How the paired computer would protect a new archive of `agent`, from
/// its `agent.archive_targets` reply. A reply about another Alfonso says
/// nothing about this one.
pub fn protection(targets: &Targets, agent: &str) -> Option<TargetProtection> {
    (targets.agent_id == agent).then_some(targets.protection)
}

/// The protection a confirmation may start an archive with: only what the
/// holder's read said, and only while no refusal since has overruled it.
pub fn confirmed(
    read: &Reading<TargetProtection>,
    verdict: Option<Verdict>,
) -> Option<TargetProtection> {
    match (read, verdict) {
        (Reading::Read(protection), None) => Some(*protection),
        _ => None,
    }
}

/// What the confirmation says about how the file would be protected.
#[derive(Debug, PartialEq, Eq)]
pub struct Notice {
    pub words: String,
    /// Check again is offered: it reads the holder again and sends nothing
    /// else.
    pub check_again: bool,
    /// The words answer a start the holder refused.
    pub refused: bool,
}

/// The notice for the holder called `holder`, archiving the Alfonso called
/// `name`, from the holder's protection read and any verdict a refused
/// start gave since.
pub fn notice(
    read: &Reading<TargetProtection>,
    verdict: Option<Verdict>,
    holder: &str,
    name: &str,
) -> Notice {
    let notice = |words: String, check_again: bool, refused: bool| Notice {
        words,
        check_again,
        refused,
    };
    match (verdict, read) {
        (Some(Verdict::Password), _) => notice(words::remote_password(holder, name), false, true),
        (Some(Verdict::Unavailable), _) => {
            notice(words::remote_protection_unknown(holder), true, true)
        }
        (None, Reading::Queued | Reading::InFlight) => {
            notice(words::CHECKING_PROTECTION.into(), false, false)
        }
        (None, Reading::Read(TargetProtection::AccountKeys)) => {
            notice(words::remote_account_keys(holder), false, false)
        }
        (None, Reading::Read(TargetProtection::PasswordRequired)) => {
            notice(words::remote_password(holder, name), false, false)
        }
        (
            None,
            Reading::Read(
                TargetProtection::Missing | TargetProtection::Null | TargetProtection::Unknown,
            )
            | Reading::Failed,
        ) => notice(words::remote_protection_unknown(holder), true, false),
    }
}

#[cfg(test)]
mod tests;
