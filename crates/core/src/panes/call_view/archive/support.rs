use serde_json::{Map, Value};

use super::super::{
    Call, Fact, Fold, Format, Head, Icon, Outcome, Part, StateKind, Tone, View, line_count, output,
};
pub(in super::super) use super::super::{field as row, table};
use crate::{panes::call_dialog, wire::transcript};

pub(in super::super) struct Input(Map<String, Value>);

impl Input {
    pub(in super::super) fn read(call: &Call<'_>) -> Option<Self> {
        if call.raw.input.shortened {
            return None;
        }
        Self::preview(call)
    }

    /// Read fields even when their values may be shortened by the transcript page.
    pub(in super::super) fn preview(call: &Call<'_>) -> Option<Self> {
        serde_json::from_str(call.raw.input.value.as_deref()?)
            .ok()
            .map(Self)
    }

    pub(in super::super) fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    pub(in super::super) fn word(&self, key: &str) -> Option<&str> {
        word(self.get(key)?)
    }

    pub(in super::super) fn facts(&self, parts: &mut Vec<Part>, labels: &[(&str, &str)]) {
        parts.extend(table(super::super::fields(&self.0, labels, &[]), None));
    }
}

pub(in super::super) fn word(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

fn has_media(call: &Call<'_>) -> bool {
    matches!(call.part, transcript::Part::Tool { media, .. } if !media.is_empty())
}

pub(in super::super) fn result<'a>(call: &'a Call<'_>) -> Option<&'a str> {
    call.raw
        .output
        .value
        .as_deref()
        .filter(|text| !text.is_empty() || !has_media(call))
}

pub(in super::super) fn complete<'a>(call: &'a Call<'_>) -> Option<&'a str> {
    let text = result(call)?;
    (!call.raw.output.shortened
        && call
            .raw
            .output
            .bytes
            .is_none_or(|bytes| bytes <= text.len() as u64))
    .then_some(text)
}

pub(in super::super) fn label(text: impl Into<String>, tone: Tone, running: bool) -> Outcome {
    Outcome {
        label: text.into().into(),
        tone,
        running,
    }
}

pub(in super::super) struct Status {
    pub(in super::super) outcome: Option<Outcome>,
    pub(in super::super) first: Option<Part>,
    pub(in super::super) last: Option<Part>,
}

impl Status {
    pub(in super::super) fn of(call: &Call<'_>) -> Self {
        let mut outcome = call_dialog::outcome(call.part);
        // A returned file is an answer even when it has no text beside it.
        let no_result = result(call).is_none() && !has_media(call);
        if outcome.is_none()
            && no_result
            && matches!(
                call.part,
                transcript::Part::Tool {
                    started_at_ms: Some(_),
                    finished_at_ms: None,
                    ..
                }
            )
        {
            outcome = Some(label("Running", Tone::Muted, true));
        }
        let mut status = Self {
            outcome,
            first: None,
            last: None,
        };
        if let Some(outcome) = &status.outcome {
            if outcome.tone == Tone::Danger {
                status.first = Some(Part::state(
                    StateKind::Failed,
                    result(call).unwrap_or(&outcome.label),
                    None,
                ));
            } else if outcome.running {
                let start = match call.part {
                    transcript::Part::Tool { started_at_ms, .. } => *started_at_ms,
                    _ => None,
                };
                let words = crate::panes::call_view::running_since(start, call.now, call.zone);
                status.last = Some(Part::state(StateKind::Running, words, None));
            } else if no_result {
                status.last = Some(Part::state(
                    StateKind::Info,
                    "No output is held for this call.",
                    None,
                ));
            }
        }
        status
    }

    pub(in super::super) fn fail(&mut self, words: &str) {
        self.outcome = Some(label("Failed", Tone::Danger, false));
        self.first = Some(Part::state(StateKind::Failed, words, None));
        self.last = None;
    }

    pub(in super::super) fn success(&self) -> bool {
        self.first.is_none() && !self.outcome.as_ref().is_some_and(|s| s.running)
    }

    pub(in super::super) fn text<'a>(&self, call: &'a Call<'_>) -> Option<&'a str> {
        self.success().then(|| complete(call)).flatten()
    }

    pub(in super::super) fn finish(
        self,
        icon: Icon,
        title: impl Into<String>,
        beside: Option<String>,
        mut parts: Vec<Part>,
    ) -> View {
        parts.splice(..0, self.first);
        parts.extend(self.last);
        View {
            head: Some(Head {
                icon,
                title: title.into(),
                beside,
                outcome: self.outcome,
            }),
            parts,
            action: None,
        }
    }
}

pub(in super::super) fn caption(label: &str, facts: Vec<String>, copies: Option<&str>) -> Part {
    Part::Caption {
        label: label.into(),
        facts,
        copies: copies.map(str::to_owned),
    }
}

pub(in super::super) fn literal(parts: &mut Vec<Part>, label: &str, text: &str) {
    output(
        parts,
        label.into(),
        text.into(),
        Format::Literal,
        Fold::OUTPUT,
        vec![line_count(text)],
    );
}

pub(in super::super) fn as_written(parts: &mut Vec<Part>, status: &Status, call: &Call<'_>) {
    if status.success()
        && let Some(text) = result(call)
    {
        literal(parts, "Output", text);
    }
}

pub(in super::super) fn fact(icon: Option<Icon>, text: impl Into<String>) -> Fact {
    Fact {
        icon,
        label: None,
        text: text.into(),
        copies: None,
    }
}

pub(in super::super) fn count(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(in super::super) fn number(text: &str) -> Option<u64> {
    (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}
