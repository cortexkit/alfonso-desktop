//! Arrange calls from their transcript and any record the reader already holds.

mod board;
mod correspondence;
mod questions;
mod work;

pub(super) use board::board;
pub(super) use correspondence::{inbox, notify, peer_inbox, peer_list, peer_send, room, room_wait};
pub(super) use questions::{ask, athena, athena_view, knowhow, review};
pub(super) use work::{sidekick, work};

use serde_json::{Map, Value};

use super::{
    Action, Call, CompletionMark, Fact, Fold, Format, Head, Icon, Outcome, Part, Row, StateKind,
    TableRow, Tone, View, field, fields, output, table,
};
use crate::{panes::call_dialog::outcome, wire::transcript};

struct Held<'a> {
    input: Map<String, Value>,
    stored: [Option<&'a Value>; 3],
    reply: Option<&'a str>,
    shortened: bool,
    status: Option<Outcome>,
    start: Option<u64>,
    now: u64,
    zone: crate::clock::Zone,
}

impl<'a> Held<'a> {
    fn new(call: &Call<'a>) -> Option<Self> {
        let transcript::Part::Tool { started_at_ms, .. } = call.part else {
            return None;
        };
        // Even valid JSON can be a preview missing a discriminator or a field.
        if call.raw.input.shortened {
            return None;
        }
        let input = serde_json::from_str(call.raw.input.value.as_deref()?).ok()?;
        let reply = call.raw.output.value.as_deref();
        let status = outcome(call.part, call.runs);
        if reply.is_none()
            && status
                .as_ref()
                .is_some_and(|s| !s.running && s.tone != Tone::Danger)
        {
            return None;
        }
        Some(Self {
            input,
            stored: [
                call.record.and_then(|r| r.completion.as_ref()),
                call.detail,
                call.record.and_then(|r| r.record.as_ref()),
            ],
            reply,
            shortened: call.raw.output.shortened
                || reply.is_some_and(|text| {
                    call.raw.output.bytes.is_some_and(|n| n > text.len() as u64)
                }),
            status,
            start: *started_at_ms,
            now: call.now,
            zone: call.zone,
        })
    }

    fn word(&self, key: &str) -> Option<&str> {
        word(self.input.get(key)?)
    }

    fn record(&self, key: &str) -> Option<&'a str> {
        self.stored.iter().flatten().find_map(|v| word(v.get(key)?))
    }

    fn number(&self, key: &str) -> Option<u64> {
        self.stored
            .iter()
            .flatten()
            .find_map(|v| v.get(key)?.as_u64())
    }

    fn row_id(&self, key: &str, prefix: &str) -> Option<&'a str> {
        self.record(key).filter(|value| id(value, prefix))
    }

    fn title<'b>(&'b self, fallback: &'b str) -> &'b str {
        self.word("description")
            .or_else(|| self.word("title"))
            .unwrap_or(fallback)
    }

    fn failed(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.tone == Tone::Danger)
    }

    fn running(&self) -> bool {
        !self.failed() && (self.reply.is_none() || self.status.as_ref().is_some_and(|s| s.running))
    }

    fn known_reply(&self) -> Option<&'a str> {
        self.reply
            .filter(|_| !self.failed() && !self.running() && !self.shortened)
    }

    fn begin(
        &self,
        icon: Icon,
        title: &str,
        beside: Option<String>,
        success: Option<String>,
    ) -> View {
        let mut parts = Vec::new();
        let outcome = if self.failed() {
            let words = self.reply.filter(|text| !text.trim().is_empty());
            parts.push(state(
                StateKind::Failed,
                words.unwrap_or("The call did not finish successfully."),
            ));
            self.status.clone()
        } else if self.running() {
            let words = super::running_since(self.start, self.now, self.zone);
            parts.push(state(StateKind::Running, words));
            Some(Outcome {
                label: "Running".into(),
                tone: Tone::Muted,
                running: true,
            })
        } else {
            success
                .map(|label| Outcome {
                    label: label.into(),
                    tone: Tone::Muted,
                    running: false,
                })
                .or_else(|| self.status.clone())
        };
        View {
            head: Some(Head {
                icon,
                title: title.into(),
                beside,
                outcome,
            }),
            action: None,
            parts,
        }
    }

    fn extra(&self, parts: &mut Vec<Part>, shown: &[&str], labels: &[(&str, &str)]) {
        parts.extend(table(fields(&self.input, labels, shown), None));
    }

    fn unparsed(&self, parts: &mut Vec<Part>) {
        self.unparsed_as(parts, "Answer");
    }

    fn unparsed_as(&self, parts: &mut Vec<Part>, label: &str) {
        if let Some(text) = self.reply.filter(|_| !self.failed() && !self.running()) {
            output(
                parts,
                label.into(),
                text.into(),
                Format::Literal,
                Fold::OUTPUT,
                Vec::new(),
            );
        }
    }
}

fn word(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

fn id(value: &str, prefix: &str) -> bool {
    value
        .strip_prefix(prefix)
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn state(kind: StateKind, words: impl Into<String>) -> Part {
    Part::state(kind, words, None)
}

fn fact(icon: Option<Icon>, label: Option<&str>, text: impl Into<String>) -> Fact {
    Fact {
        icon,
        label: label.map(str::to_owned),
        text: text.into(),
        copies: None,
    }
}

fn row(label: impl Into<String>, detail: Option<String>, state: Option<(Tone, String)>) -> Row {
    Row {
        label: label.into(),
        detail,
        state,
    }
}

fn caption(label: &str, facts: Vec<String>, copies: Option<String>) -> Part {
    Part::Caption {
        label: label.into(),
        facts,
        copies,
    }
}

fn words(parts: &mut Vec<Part>, label: &str, facts: Vec<String>, text: &str) {
    parts.push(caption(label, facts, Some(text.into())));
    parts.push(Part::words(text));
}

fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
pub(super) mod tests;
