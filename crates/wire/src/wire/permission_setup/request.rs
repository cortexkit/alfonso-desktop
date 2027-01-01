//! The one-pair request that asks macOS on behalf of an installed program.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use subc_client_rs::{
    PermissionSetupFeature as F, PermissionSetupPermission as P, PermissionStatusRow, SubcConsumer,
};

use super::VerifiedRow;
use crate::wire::{Op, Request, call_options, one_open, request, result_or_bare};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pair {
    Screen,
    Calendar,
    Reminders,
    Contacts,
}

impl Pair {
    pub fn of(row: &VerifiedRow) -> Option<Self> {
        if row.module.as_str() != Op::PermissionRequest.module() {
            return None;
        }
        match (row.feature, row.permission) {
            (F::ComputerUse, P::ScreenRecording) => Some(Self::Screen),
            (F::Calendar, P::Calendars) => Some(Self::Calendar),
            (F::Reminders, P::Reminders) => Some(Self::Reminders),
            (F::Contacts, P::Contacts) => Some(Self::Contacts),
            _ => None,
        }
    }

    fn params(self) -> Params {
        let (feature, permission) = match self {
            Self::Screen => (F::ComputerUse, P::ScreenRecording),
            Self::Calendar => (F::Calendar, P::Calendars),
            Self::Reminders => (F::Reminders, P::Reminders),
            Self::Contacts => (F::Contacts, P::Contacts),
        };
        Params {
            feature,
            permission,
        }
    }

    fn request(self) -> Request {
        request(Op::PermissionRequest, &self.params())
    }
}

#[derive(Deserialize, Serialize)]
struct Params {
    feature: F,
    permission: P,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestAnswer {
    State(PermissionStatusRow),
    Unsupported,
    Refused(String),
    Failed,
}

fn refusal(outcome: &str) -> RequestAnswer {
    if outcome == "unknown_method" {
        RequestAnswer::Unsupported
    } else {
        RequestAnswer::Refused(outcome.to_owned())
    }
}

fn read(pair: Pair, bytes: &[u8]) -> RequestAnswer {
    let Ok(value) = result_or_bare(bytes) else {
        return RequestAnswer::Failed;
    };
    if let Some(outcome) = value.get("outcome").and_then(serde_json::Value::as_str) {
        return refusal(outcome);
    }
    #[derive(Deserialize)]
    struct Reply {
        rows: [PermissionStatusRow; 1],
    }
    let Ok(Reply { rows: [row] }) = serde_json::from_value(value) else {
        return RequestAnswer::Failed;
    };
    let params = pair.params();
    if row.feature == params.feature && row.permission == params.permission {
        RequestAnswer::State(row)
    } else {
        RequestAnswer::Failed
    }
}

/// Send once to the process the row named, never to its replacement. A
/// follow-up has an absolute deadline below the service's 120 seconds:
/// after that deadline only another press can ask.
pub async fn ask_permission(
    consumer: &SubcConsumer,
    row: &VerifiedRow,
    epoch: u64,
    until: Instant,
) -> RequestAnswer {
    let Some(pair) = Pair::of(row) else {
        return RequestAnswer::Failed;
    };
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() || consumer.current_epoch() != epoch {
        return RequestAnswer::Failed;
    }
    let (route, identity, body) = pair.request();
    let options = one_open(&call_options(), left.min(Duration::from_secs(5)));
    match consumer
        .call_with_target_pin(route, identity, row.target.clone().into(), body, options)
        .await
    {
        Ok(bytes) => read(pair, &bytes),
        Err(subc_client_rs::CallError::Module(error)) => refusal(&error.code),
        Err(error)
            if error
                .route_open_refusal()
                .is_some_and(|body| body.code == "unknown_method") =>
        {
            RequestAnswer::Unsupported
        }
        Err(error) => {
            crate::log_line!("computer permissions: asking macOS failed: {error}");
            RequestAnswer::Failed
        }
    }
}

#[cfg(test)]
mod tests;
