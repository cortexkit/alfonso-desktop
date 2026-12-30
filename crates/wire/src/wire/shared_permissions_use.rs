//! Ask Connected Devices to let this computer use its saved work again.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use super::{
    Op, call_options, maybe_sent, operation_options, operator_confirmation, result_or_bare,
    start_anew::call_on_epoch,
};

pub const KIND: &str = "callosum.shared_permissions_use";
pub const CAUSE: &str = "work_not_confirmed";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub work_not_confirmed: bool,
    pub probed: Option<u64>,
    pub exited: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Allowed(Vec<String>),
    NothingToConfirm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Declined,
    Unavailable,
    Refused,
    Lost,
}

pub fn decode(bytes: &[u8]) -> Result<Answer, Failure> {
    #[derive(Deserialize)]
    struct Reply {
        changed: bool,
        pair_again: Option<Vec<String>>,
    }
    let value = result_or_bare(bytes).map_err(|_| Failure::Lost)?;
    let reply: Reply = serde_json::from_value(value).map_err(|_| Failure::Lost)?;
    if reply.changed {
        reply.pair_again.map(Answer::Allowed).ok_or(Failure::Lost)
    } else {
        Ok(Answer::NothingToConfirm)
    }
}

pub async fn send(consumer: &SubcConsumer, epoch: u64) -> Result<Answer, Failure> {
    send_using(|op, params, options| call_on_epoch(consumer, epoch, op, params, options)).await
}

pub async fn send_using<F: Future<Output = Result<Vec<u8>, CallError>>>(
    call: impl FnOnce(Op, Value, CallOptions) -> F,
) -> Result<Answer, Failure> {
    let op = Op::CallosumSharedPermissionsUse;
    match call(
        op,
        json!({"use": true}),
        operation_options(op, call_options(), None),
    )
    .await
    {
        Ok(bytes) => decode(&bytes),
        Err(CallError::Module(refusal)) => {
            super::log_write_refusal(op.module(), KIND, &refusal);
            let detail = refusal.detail.as_ref();
            Err(if operator_confirmation::declined(&refusal.code, detail) {
                Failure::Declined
            } else if refusal.code == operator_confirmation::REFUSED
                && detail
                    .and_then(|detail| detail.get("reason"))
                    .and_then(Value::as_str)
                    == Some("unavailable")
            {
                Failure::Unavailable
            } else {
                Failure::Refused
            })
        }
        Err(error) if maybe_sent(&error) => Err(Failure::Lost),
        Err(_) => Err(Failure::Refused),
    }
}

#[cfg(test)]
mod tests;
