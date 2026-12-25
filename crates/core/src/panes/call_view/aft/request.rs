use serde_json::{Map, Value};

use super::super::{
    Call, Fact, Fold, Format, Head, HintStyle, Icon, Outcome, Part, StateKind, TableRow, Tone,
    View, fields, line_count, output,
};
use crate::{panes::call_dialog::outcome, wire::transcript};

pub(super) struct Request<'a> {
    pub input: Map<String, Value>,
    pub text: Option<&'a str>,
    pub ended: Option<Outcome>,
    start: Option<u64>,
    now: u64,
    zone: crate::clock::Zone,
}

impl<'a> Request<'a> {
    pub fn of(call: &Call<'a>) -> Option<Self> {
        let transcript::Part::Tool { started_at_ms, .. } = call.part else {
            return None;
        };
        if call.raw.input.shortened {
            return None;
        }
        let input = serde_json::from_str(call.raw.input.value.as_deref()?).ok()?;
        let text = call.raw.output.value.as_deref();
        let ended = outcome(call.part).or_else(|| {
            text.is_none().then_some(Outcome {
                label: "Running".into(),
                tone: Tone::Muted,
                running: true,
            })
        });
        Some(Self {
            input,
            text,
            ended,
            start: *started_at_ms,
            now: call.now,
            zone: call.zone,
        })
    }

    pub fn word(&self, key: &str) -> Option<&str> {
        word(self.input.get(key)?)
    }

    pub fn uint(&self, key: &str) -> Option<u64> {
        self.input.get(key)?.as_u64()
    }

    pub fn answer(&self) -> Option<&'a str> {
        (!self.failed()).then_some(self.text).flatten()
    }

    pub fn failed(&self) -> bool {
        self.ended
            .as_ref()
            .is_some_and(|ended| ended.tone == Tone::Danger)
    }

    pub fn view(&self, icon: Icon, title: impl Into<String>, beside: Option<String>) -> View {
        let mut view = View {
            head: Some(Head {
                icon,
                title: self
                    .word("description")
                    .or_else(|| self.word("title"))
                    .map_or_else(|| title.into(), str::to_owned),
                beside,
                outcome: self.ended.clone(),
            }),
            ..View::default()
        };
        if let Some(ended) = &self.ended {
            if self.failed() {
                view.parts.push(Part::state(
                    StateKind::Failed,
                    self.text.filter(|s| !s.is_empty()).unwrap_or(&ended.label),
                    None,
                ));
            } else if ended.running && self.text.is_none() {
                let words = crate::panes::call_view::running_since(self.start, self.now, self.zone);
                view.parts
                    .push(Part::state(StateKind::Running, words, None));
            }
        }
        view
    }

    pub fn table(&self, labels: &[(&str, &str)], skip: &[&str]) -> Vec<TableRow> {
        fields(&self.input, labels, skip)
    }

    pub fn extra(&self, view: &mut View, labels: &[(&str, &str)], shown: &[&str]) {
        view.table(self.table(labels, shown));
    }

    pub fn written(&self, view: &mut View) {
        if let Some(text) = self.answer() {
            output(
                &mut view.parts,
                "OUTPUT".into(),
                text.into(),
                Format::Literal,
                Fold::OUTPUT,
                vec![line_count(text)],
            );
        }
    }
}

pub(super) fn word(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

pub(super) fn fact(icon: Option<Icon>, label: Option<&str>, text: impl Into<String>) -> Fact {
    Fact {
        icon,
        label: label.map(str::to_owned),
        text: text.into(),
        copies: None,
    }
}

pub(super) fn caption(label: &str, facts: Vec<String>, text: Option<&str>) -> Part {
    Part::Caption {
        label: label.into(),
        facts,
        copies: text.map(str::to_owned),
    }
}

pub(super) fn hint(text: impl Into<String>) -> Part {
    Part::Hint {
        text: text.into(),
        style: HintStyle::Quiet,
    }
}

pub(super) fn title_outcome(view: &mut View, label: impl Into<String>, running: bool) {
    if let Some(head) = &mut view.head {
        head.outcome = Some(Outcome {
            label: label.into().into(),
            tone: Tone::Muted,
            running,
        });
    }
}

pub(super) fn filename(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
}

pub(super) fn folder(path: &str) -> Option<String> {
    let (parent, _) = path.rsplit_once(['/', '\\'])?;
    Some(if parent.is_empty() {
        "/".into()
    } else {
        super::display_folder(parent)
    })
}

pub(super) fn number(text: &str) -> Option<u64> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

pub(super) fn numbered(line: &str) -> Option<(u64, &str)> {
    let (number_text, text) = line.split_once(": ")?;
    let n = number(number_text.trim_start_matches(' '))?;
    (n != 0).then_some((n, text))
}
