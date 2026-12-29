//! Keeping a question for later: Prefrontal's `ask.keep_for_later`, as its
//! sample set `ask-keep-for-later-v1` records it.
//!
//! The person can keep an open question to them for later, with a note of
//! at most [`NOTE_LIMIT`] characters or none, and stop keeping it. Either
//! way the question stays open and they can still answer it. The request
//! names the question by `id`; a note goes as `note`, keeping without one
//! leaves `note` out, and stopping sends `note: null`. Prefrontal answers
//! with the mark as it now stands, `kept_for_later`, which is null once the
//! person stopped keeping it.
//!
//! The request carries no request id of its own: sending it again sets the
//! same mark again. Nothing here sends it again; only the person's next
//! press does.

use serde_json::Value;
use subc_client_rs::CallError;

use super::asks::Refused;
use super::conn::Write;
use super::{Op, call_options};
use crate::model::KeptForLater;

/// The longest note Prefrontal keeps with a question, in characters.
pub const NOTE_LIMIT: usize = 200;

/// What the person asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Keep {
    /// Keep the question for later, with their note when they wrote one.
    Keep { note: Option<String> },
    /// Unpark it.
    Stop,
}

impl Keep {
    /// Keeping, with `note` as written: a note of nothing but spaces is no
    /// note, and Prefrontal keeps its words as sent.
    pub fn with_note(note: &str) -> Self {
        Self::Keep {
            note: (!note.trim().is_empty()).then(|| note.to_owned()),
        }
    }
}

/// The params of keeping question `id` for later, or stopping.
pub fn params(id: &str, keep: &Keep) -> Value {
    match keep {
        Keep::Keep { note: Some(note) } => serde_json::json!({ "id": id, "note": note }),
        Keep::Keep { note: None } => serde_json::json!({ "id": id }),
        Keep::Stop => serde_json::json!({ "id": id, "note": null }),
    }
}

pub fn params_at(id: &str, keep: &Keep, revision: Option<u64>) -> Value {
    let mut params = params(id, keep);
    if let Some(revision) = revision {
        params["revision"] = revision.into();
    }
    params
}

/// Sends `keep` about question `id` and reads the reply: the mark as
/// Prefrontal now holds it, or why it didn't take it. Never sent again here.
/// `write` goes to the computer that listed the question.
pub async fn send(
    write: &Write,
    id: &str,
    keep: &Keep,
    revision: Option<u64>,
) -> Result<Option<KeptForLater>, Refused> {
    let result = outcome(
        keep,
        write
            .call(
                Op::CoreAskKeepForLater,
                &params_at(id, keep, revision),
                call_options(),
            )
            .await,
    );
    if let Err(refused) = &result {
        log_line!("asks: {id}: keep for later: {}", refused.reason);
    }
    result
}

/// What came back from `keep`: the mark as Prefrontal now holds it, or why
/// it didn't take it, in words for the person.
pub fn outcome(
    keep: &Keep,
    result: Result<Vec<u8>, CallError>,
) -> Result<Option<KeptForLater>, Refused> {
    match result {
        Ok(bytes) => reply(&bytes).map_err(|error| {
            log_line!(
                "prefrontal {}: unreadable reply: {error}",
                Op::CoreAskKeepForLater.name()
            );
            let mut refused = Refused::new("A reply this app cannot read.");
            refused.answered = true;
            refused
        }),
        Err(CallError::Module(error)) => {
            super::log_write_refusal("prefrontal", Op::CoreAskKeepForLater.name(), &error);
            let mut refused = refusal(keep, &error.code, error.detail.as_ref());
            refused.answered = true;
            Err(refused)
        }
        Err(error) if super::maybe_sent(&error) => {
            let mut refused = Refused::new(super::out_of_reach("prefrontal", &error));
            refused.maybe_sent = true;
            Err(refused)
        }
        Err(error) => Err(Refused::new(super::out_of_reach("prefrontal", &error))),
    }
}

/// The mark in a `ask.keep_for_later` success body. The reply always names
/// it, null once the question is no longer kept, so a reply without it is
/// one this app cannot read.
fn reply(body: &[u8]) -> Result<Option<KeptForLater>, String> {
    let value: Value = super::decode(body).map_err(|error| error.to_string())?;
    let mark = value
        .get("kept_for_later")
        .ok_or("the reply doesn't say whether the question is kept")?;
    Ok(kept_for_later(mark))
}

/// A question's `kept_for_later` mark: an object while the person keeps it,
/// null or absent while they don't. A mark of another shape is logged and
/// read as not kept, so the rest of the question still reads.
pub(crate) fn kept_for_later(mark: &Value) -> Option<KeptForLater> {
    match mark {
        Value::Null => None,
        Value::Object(fields) => Some(KeptForLater {
            // A note of nothing but spaces says nothing to show.
            note: fields
                .get("note")
                .and_then(Value::as_str)
                .filter(|note| !note.trim().is_empty())
                .map(str::to_owned),
            // Prefrontal's own time. Its samples put a placeholder word in
            // its place, which reads as a time not given.
            at: fields.get("at_ms").and_then(Value::as_i64),
        }),
        other => {
            log_line!("asks: passed over a kept_for_later mark this app cannot read: {other}");
            None
        }
    }
}

/// Why Prefrontal didn't do `keep`, refusing it with `code`, in words for
/// the person.
pub fn refusal(keep: &Keep, code: &str, detail: Option<&Value>) -> Refused {
    match code {
        code if super::change_move::record_missing(code) => Refused {
            missing: true,
            ..Refused::new(super::refusal_words(detail, "This computer refused it."))
        },
        // The question was answered or ended: the dialog says so and offers
        // nothing more.
        "ask_not_open" => Refused {
            closed: true,
            ..Refused::new(match keep {
                Keep::Keep { .. } => NOT_OPEN,
                Keep::Stop => NOT_OPEN_TO_STOP,
            })
        },
        "ask_not_user_ask" => Refused::new(NOT_USER),
        "ask_revised" => Refused {
            revised: true,
            ..Refused::new("This question has changed. Look at it again.")
        },
        _ => Refused {
            move_refusal: super::change_move::Refusal::from_code(code, detail).map(Box::new),
            ..Refused::new(super::refusal_words(detail, "This computer refused it."))
        },
    }
}

/// What the dialog says when the question was answered or ended before it
/// could be kept.
pub const NOT_OPEN: &str =
    "This question is already answered or closed, so it can\u{2019}t be parked for later.";

/// What the dialog says when the question was answered or ended before
/// keeping it could stop.
pub const NOT_OPEN_TO_STOP: &str = "This question is already answered or closed.";

/// What the dialog says when the question isn't one to the person, such as
/// a worker's question to its Alfonso.
pub const NOT_USER: &str = "Only a question to you can be parked for later.";

#[cfg(test)]
mod tests {
    use super::*;
    use subc_protocol::ErrorBody;

    fn sample(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    fn success(reply: &Value) -> Vec<u8> {
        serde_json::to_vec(reply).unwrap()
    }

    /// Each request goes as Prefrontal recorded it, and each reply reads as
    /// the mark it carries: with a note, without one, and cleared.
    #[test]
    fn keeping_and_stopping_go_and_read_as_prefrontal_records_them() {
        for (file, keep, mark) in [
            (
                fixture!("ask-keep-for-later-v1/keep-with-note.json"),
                Keep::with_note("Waits on the pricing decision."),
                Some(KeptForLater {
                    note: Some("Waits on the pricing decision.".into()),
                    at: None,
                }),
            ),
            (
                fixture!("ask-keep-for-later-v1/keep-without-note.json"),
                Keep::with_note("  "),
                Some(KeptForLater {
                    note: None,
                    at: None,
                }),
            ),
            (
                fixture!("ask-keep-for-later-v1/clear.json"),
                Keep::Stop,
                None,
            ),
        ] {
            let exchange = sample(file);
            let id = exchange["request"]["params"]["id"].as_str().unwrap();
            assert_eq!(
                exchange["request"]["method"],
                Op::CoreAskKeepForLater.name()
            );
            assert_eq!(params(id, &keep), exchange["request"]["params"], "{keep:?}");
            // The reply as served, in its result envelope.
            assert_eq!(
                outcome(&keep, Ok(success(&exchange["reply"]))),
                Ok(mark),
                "{keep:?}"
            );
        }
    }

    /// A time Prefrontal gives reads as when the question was kept.
    #[test]
    fn a_mark_reads_its_time_when_prefrontal_gives_a_number() {
        let mark = serde_json::json!({ "at_ms": 1_700_000_000_000_i64, "note": "Later" });
        assert_eq!(
            kept_for_later(&mark),
            Some(KeptForLater {
                note: Some("Later".into()),
                at: Some(1_700_000_000_000),
            })
        );
        assert_eq!(kept_for_later(&Value::Bool(true)), None);
    }

    /// Prefrontal's two refusals read in plain words: a question no longer
    /// open is over, and one not put to the person can't be kept.
    #[test]
    fn the_refusals_say_why_in_plain_words() {
        let keep = Keep::with_note("");
        for (file, keep, words, closed) in [
            (
                fixture!("ask-keep-for-later-v1/refused-not-open.json"),
                &keep,
                NOT_OPEN,
                true,
            ),
            (
                fixture!("ask-keep-for-later-v1/refused-not-open.json"),
                &Keep::Stop,
                NOT_OPEN_TO_STOP,
                true,
            ),
            (
                fixture!("ask-keep-for-later-v1/refused-not-user.json"),
                &keep,
                NOT_USER,
                false,
            ),
        ] {
            let exchange = sample(file);
            assert_eq!(exchange["frame"], "error");
            let error: ErrorBody = serde_json::from_value(exchange["reply"].clone()).unwrap();
            let refused = outcome(keep, Err(CallError::Module(error))).unwrap_err();
            assert_eq!(refused.reason, words);
            assert_eq!(refused.closed, closed, "{words}");
            assert!(refused.answered && !refused.maybe_sent);
        }
    }

    /// A reply that doesn't say where the mark stands is not taken as kept
    /// or as not kept.
    #[test]
    fn a_reply_without_the_mark_is_unreadable() {
        let reply = serde_json::json!({ "result": { "id": "ask-keep-example" } });
        let refused = outcome(&Keep::Stop, Ok(success(&reply))).unwrap_err();
        assert_eq!(refused.reason, "A reply this app cannot read.");
    }
}
