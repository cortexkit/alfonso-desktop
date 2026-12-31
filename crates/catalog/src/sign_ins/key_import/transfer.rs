//! The receiving side of taking a recovery key from another computer.

use std::borrow::Cow;

use super::Target;
use crate::gate::Operation;
use crate::sign_ins::recovery::words as key_words;
use crate::wire::Op;
use crate::wire::recovery::Status as KeyStatus;
use crate::wire::recovery::transfer::{
    AnswerAt, Attempt, Class, Code, Offer, Origin, ProgressState, Refusal, StartRequest, State,
    Status,
};

pub const ASK_COMPUTER: &str = "Ask one of your computers";
pub const DETAIL: &str = "It keeps the key. You allow it there or on your phone.";
pub const CHECKING: &str = "This computer checks it’s you.";
pub const SAVING: &str = "Allowed. Saving the key…";
pub const CANCEL: &str = "Cancel request";
pub const CLOSE: &str = "Close";
pub const SHOW: &str = "Show…";
pub const ASK_AGAIN: &str = "Ask again";
pub const DECLINED: &str = "The request was declined. Nothing changed.";
pub const EXPIRED: &str = "Nobody answered in time. Nothing changed.";
pub const INTERRUPTED: &str = "CortexKit was restarted while it waited. Nothing changed.";
pub const TEMPORARY: &str = "That didn’t work. Try again in a moment.";
pub const PERMANENT: &str = "That didn’t work. Use one of the other ways.";
pub const KEY_CHANGED: &str = "This computer’s key has changed. Look again before you go on.";

pub fn offers<'a>(status: Option<&'a Status>, target: &Target) -> Vec<&'a Offer> {
    status
        .filter(|status| !status.conflict)
        .into_iter()
        .flat_map(|status| &status.offers)
        .filter(|offer| offer.recovery_key_id == target.expect_id)
        .collect()
}

pub fn offer_name(offer: &Offer, offers: &[&Offer]) -> String {
    let name = &offer.sender.name;
    if offers
        .iter()
        .filter(|other| other.sender.name == *name)
        .count()
        > 1
    {
        let id = &offer.sender.computer;
        let suffix: String = id
            .chars()
            .rev()
            .take(8)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        format!("{name} (…{suffix})")
    } else {
        name.clone()
    }
}

pub fn asking(name: &str) -> String {
    format!("Ask {name}")
}

pub fn waiting(name: &str) -> String {
    format!("{name} asks whether it may give you the key.")
}

pub fn cancelled_unconfirmed(name: &str) -> String {
    format!("Cancelled. {name} may still ask, but a yes there does nothing any more.")
}

/// Everything that made the Continue button mean this particular transfer.
/// Comparing the snapshot on press also covers a renamed or replaced offer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Intent {
    pub boot_id: String,
    pub offer: Offer,
    pub local_key: Option<String>,
    pub prior_attempt: Option<String>,
}

impl Intent {
    pub fn new(status: &Status, key: &KeyStatus, target: &Target, sender: &str) -> Option<Self> {
        if super::offered(key).as_ref() != Some(target) || live(status).is_some() {
            return None;
        }
        let offer = offers(Some(status), target)
            .into_iter()
            .find(|offer| offer.sender.computer == sender)?;
        Some(Self {
            boot_id: status.boot_id.clone(),
            offer: offer.clone(),
            local_key: key.recovery_key_id.clone(),
            prior_attempt: status
                .transfer
                .as_ref()
                .map(|attempt| attempt.request_id.clone()),
        })
    }

    pub fn start<'a>(&'a self, start_id: &'a str) -> StartRequest<'a> {
        StartRequest {
            from: &self.offer.sender.computer,
            expect_id: &self.offer.recovery_key_id,
            replace: self.local_key.is_some(),
            start_id,
        }
    }

    pub fn operation(&self, start_id: &str) -> Operation {
        Operation {
            kind: Op::VaultRecoveryTransferStart.name(),
            target: self.offer.sender.computer.clone(),
            choice: serde_json::json!([self.boot_id, self.start(start_id), self.local_key])
                .to_string(),
        }
    }

    pub fn matches(&self, attempt: &Attempt) -> bool {
        attempt.sender.computer == self.offer.sender.computer
            && attempt.sender.machine_id == self.offer.sender.machine_id
            && attempt.receiver.computer == self.offer.receiver.computer
            && attempt.receiver.machine_id == self.offer.receiver.machine_id
            && attempt.recovery_key_id == self.offer.recovery_key_id
    }
}

pub fn cancel_operation(boot_id: &str, attempt: &Attempt) -> Operation {
    Operation {
        kind: Op::VaultRecoveryTransferCancel.name(),
        target: attempt.request_id.clone(),
        choice: boot_id.to_owned(),
    }
}

pub fn active(attempt: &Attempt) -> bool {
    matches!(
        attempt.state,
        State::Requesting | State::Waiting | State::Approved | State::Committing
    ) && attempt.reason != Some(Code::CancelUnconfirmed)
}

pub fn cancellable(attempt: &Attempt) -> bool {
    active(attempt) && attempt.state != State::Committing
}

pub fn live(status: &Status) -> Option<&Attempt> {
    status.transfer.as_ref().filter(|attempt| active(attempt))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Face {
    InProgress {
        line: Cow<'static, str>,
        where_to_answer: Option<String>,
        deadline: Option<i64>,
    },
    Done,
    Again(&'static str),
    Choose(Option<String>),
    Unfinished,
}

pub fn attempt_face(attempt: &Attempt, repeated: bool) -> Face {
    let name = &attempt.sender.name;
    let in_progress = |line, where_to_answer, deadline| Face::InProgress {
        line,
        where_to_answer,
        deadline,
    };
    if attempt.reason == Some(Code::CancelUnconfirmed) && attempt.state != State::Committing {
        return Face::Choose(Some(cancelled_unconfirmed(name)));
    }
    match attempt.state {
        State::Requesting => in_progress(format!("Asking {name}…").into(), None, None),
        State::Waiting => in_progress(
            waiting(name).into(),
            match attempt.answer_at {
                Some(AnswerAt {
                    phone: true,
                    local_desktop: true,
                }) => Some(format!("Answer on {name} or on your phone.")),
                Some(AnswerAt {
                    phone: false,
                    local_desktop: true,
                }) => Some(format!("Answer on {name}.")),
                Some(AnswerAt {
                    phone: true,
                    local_desktop: false,
                }) => Some("Answer on your phone.".into()),
                _ => None,
            },
            Some(attempt.expires_at_ms),
        ),
        State::Approved | State::Committing => in_progress(SAVING.into(), None, None),
        State::Imported => Face::Done,
        State::Declined => Face::Again(DECLINED),
        State::Expired => Face::Again(EXPIRED),
        State::Cancelled => Face::Choose(None),
        State::Unfinished => Face::Unfinished,
        State::Failed => attempt.reason.as_ref().map_or_else(
            || Face::Choose(Some(TEMPORARY.into())),
            |code| problem(code, None, &Class::Transient, name, repeated),
        ),
        State::Unknown(_) => Face::Choose(Some(TEMPORARY.into())),
    }
}

/// After the vault restarts there may be progress recorded without the
/// attempt's in-memory report. A history entry is never a live request.
pub fn restarted_face(status: &Status) -> Option<Face> {
    if status.transfer.is_some() {
        return None;
    }
    match status.progress.as_ref()?.state {
        ProgressState::Interrupted => Some(Face::Again(INTERRUPTED)),
        ProgressState::Unfinished => Some(Face::Unfinished),
        _ => None,
    }
}

pub fn connection_changed(code: &Code) -> bool {
    matches!(
        code,
        Code::TransferSenderChanged
            | Code::TransferBindingChanged
            | Code::TransferProcessChanged
            | Code::TransferReplyInvalid
            | Code::TransferApprovalInvalid
            | Code::TransferRequestConflict
    )
}

pub fn refresh_key(code: &Code) -> bool {
    matches!(
        code,
        Code::RecoveryKeyChanged | Code::RecoveryKeyExists | Code::RecoveryKeyUnreadable
    )
}

pub fn refusal_face(refusal: &Refusal, name: &str, repeated: bool) -> Face {
    // The check before may have ended by a no or by nobody answering, so the
    // sentence claims neither.
    if refusal.code == Code::ApprovalDeclined && refusal.reason.as_deref() == Some("backoff") {
        let when = match refusal.retry_after_ms {
            Some(..=30_000) => "in half a minute",
            _ => "in a few minutes",
        };
        return Face::Choose(Some(format!(
            "This computer asked you a moment ago, so it doesn’t ask again yet. Try again {when}."
        )));
    }
    problem(
        &refusal.code,
        refusal.origin.as_ref(),
        &refusal.class,
        name,
        repeated,
    )
}

fn problem(
    code: &Code,
    origin: Option<&Origin>,
    class: &Class,
    name: &str,
    repeated: bool,
) -> Face {
    let unreachable = || format!("{name} can’t be reached right now. Try again in a moment.");
    let line = match code {
        Code::TransferSenderUnavailable
        | Code::TransferApprovalsUnavailable
        | Code::TransferCapacity
        | Code::TransferRequestUnknown => unreachable(),
        Code::StoreError if origin == Some(&Origin::Sender) => unreachable(),
        Code::StoreError => key_words::STORE_ERROR.into(),
        Code::TransferKeyUnavailable => format!("{name} no longer keeps this key."),
        Code::RecoveryNoApprover | Code::TransferNoReader => {
            format!(
                "Nobody can answer on {name} right now. Open Alfonso there, or pair a phone with it, then ask again."
            )
        }
        code if connection_changed(code) => {
            if repeated {
                format!("Look at {name} under Computers first.")
            } else {
                format!("The connection to {name} has changed. Try again.")
            }
        }
        Code::TransferClock => format!(
            "The clock on this computer or on {name} is wrong. Set it right, then try again."
        ),
        Code::TransferVersion | Code::VaultUpdateNeeded | Code::NotFound => {
            format!("Update CortexKit on {name} first.")
        }
        Code::TransferReceiverBusy => {
            format!("{name} still has an earlier request from this computer. Try again later.")
        }
        Code::TransferNameUnusable => format!("Give {name} another name under Computers first."),
        Code::TransferComputerRemoved => "This computer is no longer in your account.".into(),
        Code::TransferExpired | Code::RecoveryTransferExpired => return Face::Again(EXPIRED),
        Code::RecoveryTransferDeclined => return Face::Again(DECLINED),
        Code::RecoveryTransferInterrupted => return Face::Again(INTERRUPTED),
        Code::RecoveryBusy => {
            "The recovery key is being changed right now. Try again in a moment.".into()
        }
        code if refresh_key(code) => KEY_CHANGED.into(),
        Code::ApprovalDeclined => key_words::DECLINED.into(),
        Code::ApprovalUnavailable => key_words::UNAVAILABLE.into(),
        Code::RecoveryChangeUnfinished => key_words::UNFINISHED_FIRST.into(),
        Code::AccountPasswordMissing => key_words::COULDNT.into(),
        Code::VaultLocked => crate::wire::BUSY_WRITE.into(),
        _ if *class == Class::Permanent => PERMANENT.into(),
        _ => TEMPORARY.into(),
    };
    Face::Choose(Some(line))
}

#[cfg(test)]
mod tests;
