//! Start Connected Devices on this computer with a new identity.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions, SubcConsumer};

use super::{
    Op, call_options, copy_refused, maybe_sent, operation_options, request, result_or_bare,
    withheld,
};

pub const KIND: &str = "callosum.start_anew";

/// Only these two health reports offer starting again. Other values, including
/// one from a newer module, don't imply the computer can be started afresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdentityError {
    Missing,
    AnotherComputer,
}

impl IdentityError {
    pub fn from_metrics(metrics: &Value) -> Option<Self> {
        match metrics.get("identity_error")?.as_str()? {
            "identity_missing" => Some(Self::Missing),
            "identity_of_another_computer" => Some(Self::AnotherComputer),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    pub issue: Option<IdentityError>,
    pub starting_anew: bool,
    /// Daemon clocks for the cached probe and the previous process's exit.
    pub probed: Option<u64>,
    pub exited: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Started {
    state: ReplyState,
    pub kept_in: String,
    /// Omitted when Connected Devices scheduled its own restart.
    #[serde(default)]
    pub restart_needed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ReplyState {
    StartingAnew,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Declined,
    ApprovalUnavailable,
    NotNeeded,
    Busy,
    VaultUpgradeRequired,
    VaultUnavailable,
    VaultFull,
    SaveFailed,
    Refused,
    Lost,
}

impl Failure {
    pub fn refusal(code: &str) -> Self {
        match code {
            "approval_declined" => Self::Declined,
            "approval_unavailable" => Self::ApprovalUnavailable,
            "fed_start_anew_not_needed" => Self::NotNeeded,
            "fed_start_anew_busy" => Self::Busy,
            "fed_start_anew_vault_upgrade_required" => Self::VaultUpgradeRequired,
            "fed_start_anew_vault_unavailable" => Self::VaultUnavailable,
            "module_secret_limit" => Self::VaultFull,
            "fed_start_anew_save_failed" => Self::SaveFailed,
            _ => Self::Refused,
        }
    }
}

pub fn decode(bytes: &[u8]) -> Result<Started, Failure> {
    let value = result_or_bare(bytes).map_err(|_| Failure::Lost)?;
    let started: Started = serde_json::from_value(value).map_err(|_| Failure::Lost)?;
    if started.kept_in.trim().is_empty() {
        return Err(Failure::Lost);
    }
    Ok(started)
}

pub async fn send(consumer: &SubcConsumer, epoch: u64) -> Result<Started, Failure> {
    send_using(|op, params, options| call_on_epoch(consumer, epoch, op, params, options)).await
}

/// Bind a local computer change to the connection that offered it, without
/// letting the client open another route and resend it after a reconnect.
pub(super) async fn call_on_epoch(
    consumer: &SubcConsumer,
    epoch: u64,
    op: Op,
    params: Value,
    options: CallOptions,
) -> Result<Vec<u8>, CallError> {
    let replaced = || withheld("the connection that offered the computer change was replaced");
    if consumer.current_epoch() != epoch {
        return Err(replaced());
    }
    let (target, identity, body) = request(op, &params);
    let opening = consumer.open_route(target.clone(), identity, call_options());
    let route = copy_refused::seen(consumer, target, opening).await?;
    if consumer.current_epoch() != epoch {
        return Err(replaced());
    }
    consumer.request(&route, body, options).await
}

/// The request waits for the vault's question, and is never sent again.
pub async fn send_using<F: Future<Output = Result<Vec<u8>, CallError>>>(
    call: impl FnOnce(Op, Value, CallOptions) -> F,
) -> Result<Started, Failure> {
    let op = Op::CallosumStartAnew;
    match call(op, json!({}), operation_options(op, call_options(), None)).await {
        Ok(bytes) => decode(&bytes),
        Err(CallError::Module(refusal)) => {
            super::log_write_refusal(Op::CallosumStartAnew.module(), KIND, &refusal);
            Err(Failure::refusal(&refusal.code))
        }
        Err(error) if maybe_sent(&error) => Err(Failure::Lost),
        Err(_) => Err(Failure::Refused),
    }
}

#[cfg(test)]
mod tests;
