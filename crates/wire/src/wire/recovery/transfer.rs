//! On the trusted local desktop route, the vault can ask another computer
//! for its recovery key. Only the vault sees the key and carries it over.

use serde::{Deserialize, Serialize};
use serde_json::json;
use subc_client_rs::CallError;

use super::{Envelope, Failure as CallFailure, nullable};
use crate::wire::{Op, Request, request};

pub const CAPABILITY: &str = "recovery-key-transfer/v1";

/// A status read names either one attempt or one local question, never both.
#[derive(Clone, Copy, Debug, Default)]
pub enum StatusRequest<'a> {
    #[default]
    Latest,
    Attempt(&'a str),
    Question(&'a str),
}

impl StatusRequest<'_> {
    pub fn request(self) -> Request {
        let params = match self {
            Self::Latest => json!({}),
            Self::Attempt(request_id) => json!({ "request_id": request_id }),
            Self::Question(start_id) => json!({ "start_id": start_id }),
        };
        request(Op::VaultRecoveryTransferStatus, &params)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StartRequest<'a> {
    pub from: &'a str,
    pub expect_id: &'a str,
    pub replace: bool,
    pub start_id: &'a str,
}

impl StartRequest<'_> {
    pub fn request(&self) -> Request {
        request(Op::VaultRecoveryTransferStart, self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CancelRequest<'a> {
    pub request_id: &'a str,
}

impl CancelRequest<'_> {
    pub fn request(&self) -> Request {
        request(Op::VaultRecoveryTransferCancel, self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Status {
    pub boot_id: String,
    pub offers: Vec<Offer>,
    #[serde(deserialize_with = "nullable")]
    pub offers_reason: Option<OffersReason>,
    pub known: bool,
    pub conflict: bool,
    #[serde(deserialize_with = "nullable")]
    pub transfer: Option<Attempt>,
    pub giving: Vec<Giving>,
    #[serde(deserialize_with = "nullable")]
    pub progress: Option<Progress>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Offer {
    pub sender: Endpoint,
    pub receiver: Endpoint,
    pub recovery_key_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Endpoint {
    pub computer: String,
    pub machine_id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AttemptStatus {
    pub boot_id: String,
    pub transfer: Attempt,
}

/// This read never identifies an attempt; it only describes the local check.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct QuestionStatus {
    pub boot_id: String,
    pub question: bool,
    #[serde(deserialize_with = "nullable")]
    pub handoff_age_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Attempt {
    pub request_id: String,
    pub recovery_key_id: String,
    pub sender: Endpoint,
    pub receiver: Endpoint,
    pub expires_at_ms: i64,
    pub state: State,
    #[serde(deserialize_with = "nullable")]
    pub reason: Option<Code>,
    #[serde(deserialize_with = "nullable")]
    pub answer_at: Option<AnswerAt>,
    #[serde(deserialize_with = "nullable")]
    pub retry_at_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct AnswerAt {
    pub phone: bool,
    pub local_desktop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Giving {
    pub request_id: String,
    pub recovery_key_id: String,
    pub receiver: Endpoint,
    pub expires_at_ms: i64,
    pub state: GivingState,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Progress {
    pub request_id: String,
    pub state: ProgressState,
    pub expires_at_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<Code>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum StartReply {
    Started { transfer: Box<Attempt> },
    AlreadyKept { recovery_key_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct CancelReply {
    pub result: CancelResult,
    pub transfer: Attempt,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Refusal {
    pub code: Code,
    pub class: Class,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompt_shown: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_at_ms: Option<i64>,
    /// Why this computer's check ended without a yes, from Credential Vault
    /// 0.13.0 on: `backoff` when it asked a moment ago and so didn't ask again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// With `backoff`: how long until it asks again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused(Box<Refusal>),
    Call(CallFailure),
}

pub fn decode_status(reply: Result<&[u8], &CallError>) -> Result<Status, Failure> {
    decode(reply)
}

pub fn decode_attempt(reply: Result<&[u8], &CallError>) -> Result<AttemptStatus, Failure> {
    decode(reply)
}

pub fn decode_question(reply: Result<&[u8], &CallError>) -> Result<QuestionStatus, Failure> {
    decode(reply)
}

pub fn decode_start(reply: Result<&[u8], &CallError>) -> Result<StartReply, Failure> {
    decode(reply)
}

pub fn decode_cancel(reply: Result<&[u8], &CallError>) -> Result<CancelReply, Failure> {
    decode(reply)
}

fn decode<T: serde::de::DeserializeOwned>(reply: Result<&[u8], &CallError>) -> Result<T, Failure> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Body<T> {
        Refused { error: Refusal },
        Answer(T),
    }

    let bytes = reply.map_err(|error| Failure::Call(CallFailure::from_call(error)))?;
    match serde_json::from_slice::<Envelope<Body<T>>>(bytes) {
        Ok(Envelope {
            result: Body::Answer(value),
        }) => Ok(value),
        Ok(Envelope {
            result: Body::Refused { error },
        }) => Err(Failure::Refused(Box::new(error))),
        Err(_) => Err(Failure::Call(CallFailure::Unreadable)),
    }
}

// Keeping the unrecognised spelling prevents a new vault's reply from being
// mistaken for an action the current app already knows how to take.
macro_rules! names {
    ($name:ident { $($variant:ident => $value:literal),+ $(,)? }) => {
        #[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
        #[serde(from = "String")]
        pub enum $name {
            $($variant,)+
            Unknown(String),
        }

        impl From<String> for $name {
            fn from(s: String) -> Self {
                match s.as_str() {
                    $($value => Self::$variant,)+
                    _ => Self::Unknown(s),
                }
            }
        }

        impl Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(match self {
                    $(Self::$variant => $value,)+
                    Self::Unknown(s) => s,
                })
            }
        }
    };
}

names!(OffersReason {
    ComputerRemoved => "computer_removed",
    NoComputer => "no_computer",
    Unusable => "unusable",
    NoKey => "no_key",
    NotKnown => "unknown",
});

names!(State {
    Requesting => "requesting",
    Waiting => "waiting",
    Approved => "approved",
    Committing => "committing",
    Imported => "imported",
    Declined => "declined",
    Expired => "expired",
    Cancelled => "cancelled",
    Failed => "failed",
    Unfinished => "unfinished",
});

names!(GivingState {
    Requesting => "requesting",
    Waiting => "waiting",
    Approved => "approved",
    Delivered => "delivered",
    Declined => "declined",
    Expired => "expired",
    Cancelled => "cancelled",
    Failed => "failed",
});

names!(ProgressState {
    Requesting => "requesting",
    Waiting => "waiting",
    Approved => "approved",
    Committing => "committing",
    Stored => "stored",
    Declined => "declined",
    Expired => "expired",
    Failed => "failed",
    Cancelled => "cancelled",
    Interrupted => "interrupted",
    Unfinished => "unfinished",
});

names!(CancelResult {
    Cancelled => "cancelled",
    Cancelling => "cancelling",
    Committing => "committing",
    AlreadyFinal => "already_final",
});

names!(Class { Transient => "transient", Permanent => "permanent" });
names!(Origin { Local => "local", Sender => "sender" });

names!(Code {
    AccountPasswordMissing => "account_password_missing",
    ApprovalDeclined => "approval_declined",
    ApprovalUnavailable => "approval_unavailable",
    InvalidParams => "invalid_params",
    NotFound => "not_found",
    RecoveryBusy => "recovery_busy",
    RecoveryChangeUnfinished => "recovery_change_unfinished",
    RecoveryKeyChanged => "recovery_key_changed",
    RecoveryKeyExists => "recovery_key_exists",
    RecoveryKeyUnreadable => "recovery_key_unreadable",
    RecoveryNoApprover => "recovery_no_approver",
    RequestUnknown => "request_unknown",
    StoreError => "store_error",
    TransferApprovalInvalid => "transfer_approval_invalid",
    TransferApprovalsUnavailable => "transfer_approvals_unavailable",
    TransferBindingChanged => "transfer_binding_changed",
    TransferCapacity => "transfer_capacity",
    TransferClock => "transfer_clock",
    TransferComputerRemoved => "transfer_computer_removed",
    TransferExpired => "transfer_expired",
    TransferKeyUnavailable => "transfer_key_unavailable",
    TransferNameUnusable => "transfer_name_unusable",
    TransferNoReader => "transfer_no_reader",
    TransferProcessChanged => "transfer_process_changed",
    TransferReceiverBusy => "transfer_receiver_busy",
    TransferReplyInvalid => "transfer_reply_invalid",
    TransferRequestConflict => "transfer_request_conflict",
    TransferRequestUnknown => "transfer_request_unknown",
    TransferSenderChanged => "transfer_sender_changed",
    TransferSenderUnavailable => "transfer_sender_unavailable",
    TransferVersion => "transfer_version",
    VaultLocked => "vault_locked",
    VaultUpdateNeeded => "vault_update_needed",
    CancelUnconfirmed => "cancel_unconfirmed",
    RecoveryTransferDeclined => "recovery_transfer_declined",
    RecoveryTransferExpired => "recovery_transfer_expired",
    RecoveryTransferInterrupted => "recovery_transfer_interrupted",
});

#[cfg(test)]
mod tests;
