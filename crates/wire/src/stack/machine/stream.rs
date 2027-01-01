//! The one installed command the app can start to switch computers. Answers
//! to its questions leave as wipe-on-drop buffers, never as command arguments.

use serde::{Deserialize, Serialize};

use crate::doctor::inputs::encode_line;
pub use crate::doctor::inputs::{InputError, StdinLine};
use crate::setup::inputs::RecoveryWords;

pub const STATUS_ARGS: &[&str] = &["--json", "machine"];
pub const REPLACE_ARGS: &[&str] = &[
    "machine",
    "replaces-old",
    "--json",
    "--stream",
    "--from",
    "copied",
];

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    RecoveryKey,
    Password,
    #[serde(other)]
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Again {
    WrongRecoveryKey,
    WrongPassword,
    StillClosed,
    #[serde(other)]
    Other,
}

#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Question {
    pub id: u64,
    kind: String,
    pub ways: Vec<Way>,
    pub again: Option<Again>,
}

impl Question {
    pub fn opens_vault(&self) -> bool {
        self.kind == "open_vault" && self.ways.iter().any(|way| *way != Way::Other)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Counts,
    SignIn,
    TakenBack,
    Waits,
    Refused,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    Start {
        choice: Option<String>,
    },
    Phase {
        phase: String,
        text: String,
    },
    Question(Question),
    Error {
        code: String,
        sentence: String,
        next: Option<String>,
    },
    Ended {
        outcome: Outcome,
        text: Option<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Envelope {
    schema: String,
    seq: u64,
    #[serde(flatten)]
    event: Event,
}

/// A malformed record, an unfamiliar version and a replayed sequence number
/// cannot authorize input. An unknown event does not stop reading the stream.
#[derive(Default)]
pub struct Reader {
    seq: u64,
    ended: bool,
}

impl Reader {
    pub fn read(&mut self, line: &[u8]) -> Option<Event> {
        if self.ended {
            return None;
        }
        let line: Envelope = serde_json::from_slice(line).ok()?;
        if line.schema != "ck.machine.event/v1" || line.seq <= self.seq {
            return None;
        }
        self.seq = line.seq;
        self.ended = matches!(line.event, Event::Ended { .. });
        (!matches!(line.event, Event::Other)).then_some(line.event)
    }

    pub fn ended(&self) -> bool {
        self.ended
    }
}

pub enum Answer<'a> {
    RecoveryKey(&'a RecoveryWords),
    Password(&'a str),
    NoKey,
}

impl std::fmt::Debug for Answer<'_> {
    fn fmt(&self, printer: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        printer.write_str("MachineAnswer(<redacted>)")
    }
}

/// Only the offered ways can reach stdin. The answer for no key omits the
/// `secret` member entirely rather than inventing empty recovery words.
pub fn answer_line(question: &Question, answer: &Answer<'_>) -> Result<StdinLine, InputError> {
    #[derive(Serialize)]
    struct Object<'a> {
        #[serde(rename = "type")]
        kind: &'static str,
        id: u64,
        way: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        secret: Option<&'a str>,
    }

    let (way, secret) = match answer {
        Answer::RecoveryKey(words) if question.ways.contains(&Way::RecoveryKey) => {
            (Some("recovery_key"), Some(words.as_str()))
        }
        Answer::Password(text) if question.ways.contains(&Way::Password) => {
            (Some("password"), Some(*text))
        }
        Answer::NoKey => (None, None),
        _ => return Err(InputError::Encode),
    };
    if !question.opens_vault() {
        return Err(InputError::Encode);
    }
    encode_line(&Object {
        kind: "answer",
        id: question.id,
        way,
        secret,
    })
}

#[cfg(test)]
mod tests;
