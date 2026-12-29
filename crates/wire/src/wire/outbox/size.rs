//! The request-body budget for `session.send`, before and after uploads.

use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use crate::wire::conn::{Write, management_body};
use crate::wire::{Op, call_options};

// The Chat Views service allows a 1 MiB body for session.enqueue_user_message.
// Older computers tell us their smaller budget only when they refuse a request.
pub const DEFAULT_LIMIT: u64 = 1_048_576;
const OLD_LIMIT: u64 = 65_536;
const SMALL_LIMIT_MS: i64 = 30 * 60 * 1_000;

/// A connection's most recently reported budget. A replacement connection
/// gets a new budget, so a late answer updates only the one it came from.
#[derive(Default)]
pub struct Limit(Mutex<Option<Learned>>);

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Learned {
    max: u64,
    at: i64,
}

impl Learned {
    /// An older service can be upgraded without replacing its paired link.
    /// Give larger drafts another chance after a while, without a timer.
    pub fn current(report: Option<Self>, now: i64) -> u64 {
        report.map_or(DEFAULT_LIMIT, |report| {
            if report.max < DEFAULT_LIMIT && now.saturating_sub(report.at) >= SMALL_LIMIT_MS {
                DEFAULT_LIMIT
            } else {
                report.max
            }
        })
    }
}

impl Limit {
    pub fn reported(&self) -> Option<Learned> {
        *self.0.lock().expect("reading the chat limit")
    }

    pub fn bytes(&self, now: i64) -> u64 {
        Learned::current(self.reported(), now)
    }

    pub fn learn(&self, max: u64, now: i64) {
        *self.0.lock().expect("updating the chat limit") = Some(Learned { max, at: now });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TooLong {
    pub bytes: u64,
    pub max: u64,
}

impl TooLong {
    pub fn check(bytes: u64, max: u64) -> Option<Self> {
        (bytes > max).then_some(Self { bytes, max })
    }

    /// Old Chat Views gives no byte count; use the size of the body we sent.
    pub fn refused(error: &subc_protocol::ErrorBody, sent_bytes: u64) -> Option<Self> {
        if error.code != "invalid_request" {
            return None;
        }
        match error.detail.as_ref() {
            Some(body) => {
                if body.get("reason")?.as_str()? != "request_too_large" {
                    return None;
                }
                let max = body.get("maxBytes")?.as_u64()?;
                let bytes = body.get("bytes")?.as_u64()?;
                if max == 0 {
                    return None;
                }
                Self::check(bytes, max)
            }
            None if error.message == "request exceeds 64 KiB" => Some(Self {
                bytes: sent_bytes,
                max: OLD_LIMIT,
            }),
            None => None,
        }
    }

    pub fn in_box(self) -> String {
        format!(
            "Too long by {} KB. Put the text into a file and attach it.",
            kb(self.bytes.saturating_sub(self.max)),
        )
    }

    pub fn not_sent(self) -> String {
        format!(
            "Too long: {} KB, and this computer takes up to {} KB. Put the text into a file and attach it.",
            kb(self.bytes),
            kb(self.max),
        )
    }
}

fn kb(bytes: u64) -> u64 {
    bytes.div_ceil(1024).max(1)
}

/// The fields a send already knows before uploads assign attachment IDs or
/// paths. Both the composer and the send use the same shape.
pub fn params(harness: &str, session: &str, id: &str, text: &str, steer: bool) -> Value {
    let mut params = json!({
        "clientMessageId": id,
        "harness": harness,
        "session": session,
        "text": text,
    });
    if steer {
        params["mode"] = "steer".into();
    }
    params
}

pub fn body(params: &Value) -> Vec<u8> {
    management_body(Op::OccipitalSendMessage, params)
}

/// Bytes added to a JSON string's two enclosing quotes. Count UTF-8 bytes,
/// not characters: serde_json leaves non-ASCII text in UTF-8.
pub fn escaped_bytes(text: &str) -> u64 {
    (serde_json::to_vec(text).expect("a string encodes").len() - 2) as u64
}

/// Checks the body known to the composer, before uploads assign IDs or paths.
/// The caller supplies the text's exact count only if the cheap bound can't
/// prove it fits; a byte can grow to at most six bytes when escaped.
pub fn preview(
    (harness, session): (&str, &str),
    id: &str,
    steer: bool,
    text_bound: u64,
    max: u64,
    text_bytes: impl FnOnce() -> u64,
) -> Option<TooLong> {
    let fixed =
        (br#"{"method":"","params":{"clientMessageId":"","harness":"","session":"","text":""}}"#
            .len()
            + Op::OccipitalSendMessage.name().len()
            + if steer {
                br#","mode":"steer""#.len()
            } else {
                0
            }) as u64;
    let upper = text_bound
        .saturating_add(harness.len() as u64)
        .saturating_add(session.len() as u64)
        .saturating_add(id.len() as u64)
        .saturating_mul(6);
    if fixed.saturating_add(upper) <= max {
        return None;
    }
    let overhead = body(&params(harness, session, id, "", steer)).len() as u64;
    TooLong::check(overhead.saturating_add(text_bytes()), max)
}

/// Checks and sends the very same bytes. Only an actual service refusal
/// can change the connection's budget.
pub async fn send(
    write: &Write,
    params: &Value,
    limit: &Limit,
    now: impl Fn() -> i64,
) -> Result<Result<Vec<u8>, CallError>, TooLong> {
    send_op(write, Op::OccipitalSendMessage, params, limit, now).await
}

pub(super) async fn send_op(
    write: &Write,
    op: Op,
    params: &Value,
    limit: &Limit,
    now: impl Fn() -> i64,
) -> Result<Result<Vec<u8>, CallError>, TooLong> {
    let body = management_body(op, params);
    let bytes = body.len() as u64;
    if let Some(over) = TooLong::check(bytes, limit.bytes(now())) {
        return Err(over);
    }
    let result = write.send(op, body, call_options()).await;
    if let Err(CallError::Module(error)) = &result
        && let Some(over) = TooLong::refused(error, bytes)
    {
        limit.learn(over.max, now());
        return Err(over);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::outbox::{ID_FOR_SIZE, Outbox, SendState, Sent, new_id, standing};

    #[test]
    fn a_smaller_budget_expires_thirty_minutes_after_the_last_refusal() {
        let limit = Limit::default();
        let start = 1_789_000_000_000;
        assert_eq!(limit.bytes(start), DEFAULT_LIMIT);
        limit.learn(OLD_LIMIT, start);
        assert_eq!(limit.bytes(start + 1_800_000 - 1), OLD_LIMIT);
        assert_eq!(limit.bytes(start + 1_800_000), DEFAULT_LIMIT);
        limit.learn(OLD_LIMIT, start + 1_800_000);
        assert_eq!(limit.bytes(start + 1_800_001), OLD_LIMIT);
        limit.learn(2_000_000, start + 1_800_001);
        assert_eq!(limit.bytes(start + 3_600_001), 2_000_000);
    }

    #[test]
    fn preview_counts_the_exact_request_at_the_limit_and_one_byte_over() {
        // A literal envelope, with a harness that itself needs escaping. The
        // empty text's two quotes are already present in these bytes.
        const EMPTY: &str = r#"{"method":"session.enqueue_user_message","params":{"clientMessageId":"desktop-00000000-0000000000000000-0000000000000000","harness":"br\"oca","mode":"steer","session":"dämmerung","text":""}}"#;
        assert_eq!(new_id().len(), ID_FOR_SIZE.len());
        assert_eq!(
            body(&params("br\"oca", "dämmerung", ID_FOR_SIZE, "", true)).len(),
            EMPTY.len()
        );
        for max in [OLD_LIMIT, DEFAULT_LIMIT] {
            // Umlauts take two UTF-8 bytes; the quote and line break take
            // two bytes each in the body, even though each is one input byte.
            let mut text = "\"\nä".repeat(900);
            text.push_str(&"x".repeat(max as usize - EMPTY.len() - 6 * 900));
            for bytes in [max, max + 1] {
                assert_eq!(
                    body(&params("br\"oca", "dämmerung", ID_FOR_SIZE, &text, true)).len() as u64,
                    bytes
                );
                let over = preview(
                    ("br\"oca", "dämmerung"),
                    ID_FOR_SIZE,
                    true,
                    text.len() as u64,
                    max,
                    || escaped_bytes(&text),
                );
                assert_eq!(over, (bytes > max).then_some(TooLong { bytes, max }));
                text.push('x');
            }
        }
        assert_eq!(
            preview(
                ("broca", "test"),
                ID_FOR_SIZE,
                false,
                4,
                OLD_LIMIT,
                || panic!("a short draft must not be encoded")
            ),
            None
        );
    }

    #[test]
    fn old_and_new_length_refusals_report_the_budget_but_other_reasons_do_not() {
        fn refusal(message: &str, detail: Option<Value>) -> subc_protocol::ErrorBody {
            let mut error = json!({"code": "invalid_request", "message": message});
            if let Some(detail) = detail {
                error["detail"] = detail;
            }
            serde_json::from_value(error).unwrap()
        }

        let bytes = 77 * 1024;
        let old = refusal("request exceeds 64 KiB", None);
        let new = refusal(
            "too big",
            Some(json!({"reason": "request_too_large", "bytes": bytes, "maxBytes": 65_536})),
        );
        let unknown = refusal(
            "request exceeds 64 KiB",
            Some(json!({"reason": "new_reason"})),
        );
        let almost = refusal("request exceeds 64 KiB.", None);
        let over = TooLong {
            bytes,
            max: OLD_LIMIT,
        };
        assert_eq!(TooLong::refused(&old, bytes), Some(over));
        assert_eq!(TooLong::refused(&new, 17), Some(over));
        assert_eq!(TooLong::refused(&unknown, bytes), None);
        assert_eq!(TooLong::refused(&almost, bytes), None);
        assert_eq!(
            over.in_box(),
            "Too long by 13 KB. Put the text into a file and attach it."
        );
        assert_eq!(
            TooLong {
                bytes: OLD_LIMIT + 1,
                max: OLD_LIMIT
            }
            .in_box(),
            "Too long by 1 KB. Put the text into a file and attach it."
        );
        assert_eq!(
            over.not_sent(),
            "Too long: 77 KB, and this computer takes up to 64 KB. Put the text into a file and attach it."
        );
        assert_eq!(
            super::super::outcome(Err(CallError::Module(unknown))),
            SendState::HostRefused(Some(
                "This computer couldn’t accept this message’s words or attachments.".into()
            ))
        );
    }

    #[test]
    fn a_length_refusal_survives_a_restart_and_is_never_retried() {
        let over = TooLong {
            bytes: 77_000,
            max: OLD_LIMIT,
        };
        let sent = Sent::for_test("keep my build log", SendState::TooLong(over));
        let id = sent.id.clone();
        let agent = sent.agent.clone();
        let mut outbox = Outbox::default();
        outbox.sent.push(sent);
        let mut kept = outbox.kept();
        let kept = serde_json::to_string(&kept.remove(&agent).unwrap()).unwrap();
        let mut restored = Outbox::default();
        let kept: Vec<super::super::SavedMessage> = serde_json::from_str(&kept).unwrap();
        restored.restore_kept(&agent, &kept, "closed");
        restored.retry_waiting_now();
        assert!(restored.due_retries(1_000.).due.is_empty());
        assert!(restored.retry(&id).is_none());
        let restored = restored.get(&id).unwrap();
        assert_eq!(restored.state, SendState::TooLong(over));
        assert_eq!(restored.text, "keep my build log");
        assert!(!standing::offers_doctor(&restored.state));
    }
}
