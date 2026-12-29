//! Shared lines and run-level evidence, independent of the child's mode.

use serde::Deserialize;
use serde_json::{Map, Value};

use super::agent::AgentEvent;
use super::check::{CheckEnd, CheckStart, FromModule, GroupLine};
use super::fix::{ConfirmationEvent, FixEvent};
use super::issue::IssueResult;

mod decode;
pub use decode::decode_line;
pub(crate) use decode::{Fields, envelope};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Check,
    Fix,
    Agent,
    Issue,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    Check(CheckStart),
    Fix,
    Agent {
        from: Option<FromModule>,
    },
    Issue,
    Refusal {
        mode: Option<Mode>,
        from: Option<FromModule>,
    },
    Other(String),
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ErrorEvent {
    pub code: Option<String>,
    pub sentence: String,
    pub retry: Option<bool>,
    /// Whether an update finished or undid what the one before had left,
    /// before it ended with this error. Only an update's lines say so.
    #[serde(skip)]
    pub recovered: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndEvent {
    pub exit_code: i32,
    pub check: Option<CheckEnd>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Start(Start),
    Group(Box<GroupLine>),
    Fix {
        command_id: Option<String>,
        event: FixEvent,
    },
    Agent(AgentEvent),
    IssueConfirmation(ConfirmationEvent),
    IssueResult(IssueResult),
    Error(ErrorEvent),
    End(EndEvent),
    Unknown {
        kind: String,
        fields: Map<String, Value>,
    },
}

/// One decoded line of a `ck` stream. The doctor's events are the default;
/// the setup stream shares the envelope with events of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventLine<E = Event> {
    pub seq: u64,
    pub event: E,
    pub unreadable_fields: Vec<&'static str>,
    /// An upgrade can announce a change in stop permission on any event.
    pub(crate) can_stop: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnreadableLine {
    pub seq: Option<u64>,
    pub reason: String,
}

pub type Line<E = Event> = Result<EventLine<E>, UnreadableLine>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartialLine {
    pub seq: u64,
    pub unreadable_fields: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SequenceMismatch {
    /// Physical stdout line, starting at 1, even if its event was unreadable.
    pub line: u64,
    pub expected: u64,
    pub observed: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamHealth {
    pub lines: u64,
    pub unreadable: Vec<UnreadableLine>,
    pub partial: Vec<PartialLine>,
    pub sequence_mismatches: u64,
    pub first_sequence_mismatch: Option<SequenceMismatch>,
    last_seq: u64,
}

impl StreamHealth {
    /// The highest `seq` seen.
    pub(crate) fn last_seq(&self) -> u64 {
        self.last_seq
    }

    fn observe<E>(&mut self, line: Line<E>) -> Option<E> {
        self.lines += 1;
        let (seq, event) = match line {
            Ok(line) => {
                if !line.unreadable_fields.is_empty() {
                    self.partial.push(PartialLine {
                        seq: line.seq,
                        unreadable_fields: line.unreadable_fields,
                    });
                }
                (Some(line.seq), Some(line.event))
            }
            Err(line) => {
                let seq = line.seq;
                self.unreadable.push(line);
                (seq, None)
            }
        };
        let expected = self.last_seq.saturating_add(1);
        if let Some(observed) = seq {
            if observed != expected || observed <= self.last_seq {
                self.sequence_mismatches += 1;
                self.first_sequence_mismatch
                    .get_or_insert(SequenceMismatch {
                        line: self.lines,
                        expected,
                        observed,
                    });
            }
            // Do not count a duplicate again when the next new line arrives.
            self.last_seq = self.last_seq.max(observed);
        } else {
            self.last_seq = expected;
        }
        event
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Completion<T> {
    #[default]
    Running,
    Ended {
        exit_code: i32,
        outcome: T,
    },
    /// Without `end`, a process status is not a doctor verdict.
    Unknown {
        process_exit_code: Option<i32>,
    },
    TooOld,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run<T> {
    pub health: StreamHealth,
    pub completion: Completion<T>,
    pub last_error: Option<ErrorEvent>,
}

impl<T> Default for Run<T> {
    fn default() -> Self {
        Self {
            health: StreamHealth::default(),
            completion: Completion::Running,
            last_error: None,
        }
    }
}

impl<T> Run<T> {
    pub(super) fn observe(&mut self, line: Line) -> Option<Event> {
        self.observe_with(line, |event| match event {
            Event::Error(error) => Some(error),
            _ => None,
        })
    }

    /// Counts a line of any `ck` stream and hands back its event while the
    /// run has not ended. `error` names the event's error, if it is one,
    /// which the run keeps as its last.
    pub(crate) fn observe_with<E>(
        &mut self,
        line: Line<E>,
        error: impl FnOnce(&E) -> Option<&ErrorEvent>,
    ) -> Option<E> {
        let event = self.health.observe(line)?;
        if !matches!(self.completion, Completion::Running) {
            return None;
        }
        if let Some(error) = error(&event) {
            self.last_error = Some(error.clone());
        }
        Some(event)
    }

    pub(crate) fn end(&mut self, exit_code: i32, outcome: T) {
        self.completion = Completion::Ended { exit_code, outcome };
    }

    /// Call after the final stdout line has been applied.
    pub fn process_ended(&mut self, exit_code: Option<i32>) {
        if matches!(self.completion, Completion::Running) {
            self.completion = if self.health.lines == 0 && exit_code == Some(2) {
                Completion::TooOld
            } else {
                Completion::Unknown {
                    process_exit_code: exit_code,
                }
            };
        }
    }
}
