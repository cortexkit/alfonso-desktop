//! Prefrontal's read-only conversation between two Alfonsos.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use subc_client_rs::CallError;

use super::{Op, call_options, conn::Conn, out_of_reach};

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Request<'a> {
    pub agent_a: &'a str,
    pub agent_b: &'a str,
    /// With no position the server starts at the newest message.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub position: Option<Position<'a>>,
    /// Omit to use the server's default page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// A page is positioned either by a message ID or by one directional cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Position<'a> {
    Around(&'a str),
    Before(&'a str),
    After(&'a str),
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Urgency {
    High,
    #[default]
    Medium,
    Low,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub from_agent_id: String,
    pub to_agent_id: String,
    pub body: String,
    /// Older replies can omit urgency; the server treats those messages as medium.
    #[serde(default)]
    pub urgency: Urgency,
    pub sent_at: i64,
    pub read: bool,
    /// Absent when the recipient has not read the message.
    pub read_at: Option<i64>,
    /// Absent when the sender did not reply to a particular message.
    pub reply_to_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Page {
    #[serde(deserialize_with = "messages")]
    pub messages: Vec<Message>,
    /// Absent when there are no older messages to request.
    pub next: Option<String>,
    /// Absent when the newest message has been reached.
    pub newer: Option<String>,
}

fn messages<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Message>, D::Error> {
    Ok(Vec::<Value>::deserialize(d)?
        .into_iter()
        .enumerate()
        .filter_map(|(i, value)| match serde_json::from_value(value) {
            Ok(message) => Some(message),
            Err(error) => {
                crate::log_line!("peer.thread: skipped unreadable message at index {i}: {error}");
                None
            }
        })
        .collect())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Refused(Refusal),
    Unreadable(String),
    Transport(String),
}

impl Failure {
    pub fn words(&self) -> &str {
        match self {
            Self::Refused(_) => concat!(
                crate::module_name!(PREFRONTAL),
                " refused to open their conversation."
            ),
            Self::Unreadable(_) => concat!(
                crate::module_name!(PREFRONTAL),
                " sent an answer this app can’t read."
            ),
            Self::Transport(words) => words,
        }
    }

    fn from_call(error: &CallError) -> Self {
        match error {
            CallError::Module(refusal) => Self::Refused(Refusal {
                code: refusal.code.clone(),
                message: refusal.message.clone(),
            }),
            other => Self::Transport(out_of_reach("prefrontal", other)),
        }
    }
}

pub fn decode(bytes: &[u8]) -> Result<Page, Failure> {
    fn unreadable(error: serde_json::Error) -> Failure {
        Failure::Unreadable(error.to_string())
    }
    let mut value: Value = serde_json::from_slice(bytes).map_err(unreadable)?;
    if value.get("code").is_some() {
        return Err(Failure::Refused(
            serde_json::from_value(value).map_err(unreadable)?,
        ));
    }
    // Prefrontal wraps a page in `result` and sends a refusal bare, as its
    // pinned samples do. A body with neither is not taken for a page: a
    // module that changed its wrapping should be noticed, not read by luck.
    let Some(result) = value.get_mut("result").map(Value::take) else {
        return Err(Failure::Unreadable(
            "the reply has neither a result nor a refusal".into(),
        ));
    };
    serde_json::from_value(result).map_err(unreadable)
}

pub async fn fetch(conn: &Conn, request: &Request<'_>) -> Result<Page, Failure> {
    let answer = match conn.call(Op::CorePeerThread, request, call_options()).await {
        Ok(bytes) => decode(&bytes),
        Err(error) => Err(Failure::from_call(&error)),
    };
    match &answer {
        Err(Failure::Refused(refusal)) => {
            crate::log_line!("peer.thread: {}: {}", refusal.code, refusal.message);
        }
        Err(Failure::Unreadable(error)) => crate::log_line!("peer.thread: {error}"),
        _ => {}
    }
    answer
}

#[cfg(test)]
mod tests;
