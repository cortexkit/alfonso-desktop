//! Mail Automation is asked from the Mail page, not listed in Computer permissions.

use std::time::{Duration, Instant};

use serde::Deserialize;
use subc_client_rs::{CallError, SubcConsumer};

use crate::wire::{Op, Request, call_options, one_open, request, result_or_bare};

const FEATURE: &str = "mail";
pub const PERMISSION: &str = "automation";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Granted,
    Denied,
    NotRequested,
    MailClosed,
    Unsupported,
    Failed,
}

fn message() -> Request {
    request(
        Op::PermissionRequest,
        &serde_json::json!({"feature": FEATURE, "permission": PERMISSION}),
    )
}

fn status_message() -> Request {
    request(
        Op::PermissionStatus,
        &serde_json::json!({"rows": [{"feature": FEATURE, "permission": PERMISSION}]}),
    )
}

fn refusal(code: &str) -> Answer {
    match code {
        "invalid_request" | "unknown_method" => Answer::Unsupported,
        _ => Answer::Failed,
    }
}

fn read(bytes: &[u8]) -> Answer {
    let Ok(value) = result_or_bare(bytes) else {
        return Answer::Failed;
    };
    if let Some(outcome) = value.get("outcome").and_then(serde_json::Value::as_str) {
        return refusal(outcome);
    }
    #[derive(Deserialize)]
    struct Reply {
        rows: [Row; 1],
    }
    #[derive(Deserialize)]
    struct Row {
        feature: String,
        permission: String,
        state: String,
    }
    let Ok(Reply { rows: [row] }) = serde_json::from_value(value) else {
        return Answer::Failed;
    };
    if row.feature != FEATURE || row.permission != PERMISSION {
        return Answer::Failed;
    }
    match row.state.as_str() {
        "granted" => Answer::Granted,
        "denied" => Answer::Denied,
        "not_requested" => Answer::NotRequested,
        "unknown" => Answer::MailClosed,
        "unavailable" => Answer::Unsupported,
        _ => Answer::Failed,
    }
}

pub async fn ask(consumer: &SubcConsumer, epoch: u64, until: Instant) -> Answer {
    read_once(consumer, epoch, until, message()).await
}

pub async fn status(consumer: &SubcConsumer, epoch: u64) -> Answer {
    read_once(
        consumer,
        epoch,
        Instant::now() + Duration::from_secs(5),
        status_message(),
    )
    .await
}

async fn read_once(
    consumer: &SubcConsumer,
    epoch: u64,
    until: Instant,
    message: Request,
) -> Answer {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() || consumer.current_epoch() != epoch {
        return Answer::Failed;
    }
    let (target, identity, body) = message;
    let options = one_open(&call_options(), left.min(Duration::from_secs(5)));
    // A route that closes after sending might already have asked macOS.
    // Only another press can send the request again.
    let answer = match consumer.open_route(target, identity, options.clone()).await {
        Ok(route) if consumer.current_epoch() == epoch && Instant::now() < until => {
            consumer.request(&route, body, options).await
        }
        Ok(_) => return Answer::Failed,
        Err(error) => Err(error),
    };
    match answer {
        Ok(bytes) => read(&bytes),
        Err(CallError::Module(error)) => refusal(&error.code),
        Err(error) => error
            .route_open_refusal()
            .map_or(Answer::Failed, |body| refusal(&body.code)),
    }
}

#[cfg(test)]
mod tests;
