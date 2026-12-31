use serde_json::Value;
use subc_client_rs::CallError;

use super::{lower_hex, unique_json::UniqueJson};
use crate::wire::{maybe_sent, withheld};

/// A checked route was lost before the publication could leave the app.
pub fn publication_not_sent() -> CallError {
    withheld("the shared setting’s connection changed before dispatch")
}

/// The checked answer for one publication dispatch, not a review state.
#[derive(Debug)]
pub struct PublishReply<'a>(PublishDisposition<'a>);

impl<'a> PublishReply<'a> {
    pub fn disposition(&self) -> PublishDisposition<'a> {
        self.0
    }
}

/// The effect on a review with no earlier unresolved handoff. A negative
/// answer to a later dispatch cannot settle an earlier unanswered write.
#[derive(Clone, Copy, Debug)]
pub enum PublishDisposition<'a> {
    /// The service reports publication of the expected record, not delivery.
    Published,
    NotApprovable {
        cause: PublishCause<'a>,
    },
    Unknown,
}

#[derive(Clone, Copy, Debug)]
pub enum PublishCause<'a> {
    Stale,
    RecordConflict,
    InvalidRequest,
    OperatorRequired,
    HubUnavailable,
    NotSent(&'a CallError),
}

/// Correlate a reply with the record id of the dispatched plan. Only known
/// replies with the exact service envelope can settle the dispatch.
pub fn decode_publish_reply<'a>(
    expected_id: &str,
    reply: Result<&[u8], &'a CallError>,
) -> PublishReply<'a> {
    use PublishCause as Cause;
    use PublishDisposition as Disposition;

    let disposition = match reply {
        Ok(body) => decode_body(expected_id, body).unwrap_or(Disposition::Unknown),
        Err(CallError::Module(error)) => match error.code.as_str() {
            "elicitation_invalid_request" => Disposition::NotApprovable {
                cause: Cause::InvalidRequest,
            },
            "elicitation_operator_required" => Disposition::NotApprovable {
                cause: Cause::OperatorRequired,
            },
            _ => Disposition::Unknown,
        },
        Err(error) if !maybe_sent(error) => Disposition::NotApprovable {
            cause: Cause::NotSent(error),
        },
        Err(_) => Disposition::Unknown,
    };
    PublishReply(disposition)
}

fn decode_body(expected_id: &str, body: &[u8]) -> Option<PublishDisposition<'static>> {
    use PublishCause as Cause;
    use PublishDisposition as Disposition;

    let UniqueJson(body) = serde_json::from_slice(body).ok()?;
    let outer = body.as_object()?;
    if outer.len() != 1 {
        return None;
    }
    let result = outer.get("result")?.as_object()?;
    let outcome = result.get("outcome")?.as_str()?;
    let cause = match (outcome, result.len()) {
        ("published", 2) => {
            let id = result.get("record_id").and_then(Value::as_str)?;
            return (id == expected_id && lower_hex(id, 32)).then_some(Disposition::Published);
        }
        ("refused", 2) if result.get("code").and_then(Value::as_str) == Some("record_conflict") => {
            Cause::RecordConflict
        }
        ("stale", 1) => Cause::Stale,
        ("hub_unavailable", 1) => Cause::HubUnavailable,
        _ => return None,
    };
    Some(Disposition::NotApprovable { cause })
}
