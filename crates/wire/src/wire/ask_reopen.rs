//! Reopening a closed question, and the previous outcome on the new revision.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::{Op, asks, call_options, conn::Write};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub revision: Option<u64>,
    pub reopenable: Option<bool>,
    pub blocked: Option<String>,
    pub previous: Option<Box<Previous>>,
}

impl History {
    /// Older services may already send a revision without checking it for parking.
    pub fn checks_parking(&self) -> bool {
        self.reopenable.is_some() || self.blocked.is_some() || self.previous.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Previous {
    pub outcome: Outcome,
    pub answer: Option<String>,
    pub answers: Option<Value>,
    pub at: Option<i64>,
    pub note: Option<String>,
    pub by_asker: bool,
    pub reopened_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Answered,
    Dismissed,
    Default,
}

impl Previous {
    pub(super) fn read(value: &Value) -> Option<Self> {
        let text = |key| value.get(key).and_then(Value::as_str);
        let words = |key| {
            text(key)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_owned)
        };
        Some(Self {
            outcome: match text("outcome")? {
                "answered" => Outcome::Answered,
                "dismissed" => Outcome::Dismissed,
                "default" => Outcome::Default,
                _ => return None,
            },
            answer: words("answer"),
            answers: value
                .get("answers")
                .filter(|answers| answers.is_object())
                .cloned(),
            at: value.get("at_ms").and_then(Value::as_i64),
            note: words("note"),
            by_asker: text("reopened_by") == Some("asker"),
            reopened_at: value.get("reopened_at_ms").and_then(Value::as_i64),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reopened {
    pub id: String,
    pub revision: u64,
    pub previous: Previous,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    Revised,
    NotClosed,
    Blocked(Option<String>),
    Missing,
    NotUser,
    Unconfirmed,
    Other(String),
}

pub fn params(id: &str, revision: u64) -> Value {
    json!({"id": id, "revision": revision})
}

pub fn refusal(code: &str, detail: Option<&Value>) -> Refused {
    match code {
        "ask_revised" => Refused::Revised,
        "ask_not_closed" => Refused::NotClosed,
        "ask_not_reopenable" => Refused::Blocked(
            detail
                .and_then(|detail| detail.get("reason"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        ),
        "ask_not_found" => Refused::Missing,
        "ask_not_user_ask" => Refused::NotUser,
        _ => Refused::Other(super::refusal_words(detail, "This computer refused it.").into()),
    }
}

pub fn reply(body: &[u8]) -> Option<Reopened> {
    let value: Value = super::decode(body).ok()?;
    Some(Reopened {
        id: value.get("id")?.as_str()?.to_owned(),
        revision: value.get("revision")?.as_u64().filter(|n| *n > 0)?,
        previous: Previous::read(value.get("previous")?)?,
    })
}

pub fn outcome(result: Result<Vec<u8>, CallError>) -> Result<Reopened, Refused> {
    match result {
        Ok(bytes) => reply(&bytes).ok_or(Refused::Unconfirmed),
        Err(CallError::Module(error)) => Err(refusal(&error.code, error.detail.as_ref())),
        Err(error) if super::maybe_sent(&error) => Err(Refused::Unconfirmed),
        Err(error) => Err(Refused::Other(super::out_of_reach("prefrontal", &error))),
    }
}

pub async fn send(write: &Write, id: &str, revision: u64) -> Result<Reopened, Refused> {
    outcome(
        write
            .call(Op::CoreAskReopen, &params(id, revision), call_options())
            .await,
    )
    .and_then(|reopened| {
        if reopened.id == id && reopened.revision > revision {
            Ok(reopened)
        } else {
            Err(Refused::Unconfirmed)
        }
    })
}

/// A fresh read can arrive before the list watch. A read of an older or
/// closed revision is not evidence that the question is open again.
pub fn confirmed_open(row: &asks::Pending, revision: u64) -> bool {
    !row.settled && row.revision > revision
}

#[cfg(test)]
mod tests;
