//! The answers of a card as they were last drawn, for the moment after it
//! was withdrawn. The rules that made them read the card on its list and the
//! computer that listed it, and neither can be asked once the card has gone.
//! While the page waits for a card that replaces it, the same answers stay in
//! their places and take no press.

use std::borrow::Cow;

use crate::model::Ask;
use crate::panes::lasting::Under;
use crate::vault_view::duration_label;
use crate::wire::vault_approval::Duration;

use super::{Choice, ChoiceState, Danger, DurationChip, Effect, Foot, Notice};

/// The rows, the durations, the workers' box and the lines of a [`Foot`], on
/// their own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptFoot {
    field: Option<String>,
    durations: Vec<(Duration, bool)>,
    workers: Option<bool>,
    notice: Option<(Tone, String)>,
    ordinary: Vec<Row>,
    answer_note: Option<&'static str>,
    no_answer: Option<String>,
    danger: Option<(bool, Vec<Row>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
    Other,
    Guidance,
    Elsewhere,
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    index: usize,
    grant: bool,
    decline: bool,
    label: String,
    check: Option<&'static str>,
    wait: Option<String>,
    lasting: Option<Under>,
}

fn row(choice: &Choice<'_>) -> Row {
    Row {
        index: choice.index,
        grant: matches!(choice.effect, Effect::Grant),
        decline: matches!(choice.effect, Effect::Decline),
        label: choice.label.to_string(),
        check: choice.check,
        wait: choice.wait.clone(),
        lasting: choice.lasting.clone(),
    }
}

impl KeptFoot {
    pub fn of(foot: &Foot<'_>) -> Self {
        let rows = |choices: &[Choice<'_>]| choices.iter().map(row).collect();
        Self {
            field: foot.field.map(str::to_owned),
            durations: foot
                .durations
                .iter()
                .map(|chip| (chip.duration, chip.picked))
                .collect(),
            workers: foot.workers,
            notice: foot.notice.as_ref().map(|notice| {
                let tone = match notice {
                    Notice::Guidance(_) | Notice::Uncertain => Tone::Guidance,
                    Notice::Elsewhere(_) => Tone::Elsewhere,
                    Notice::NotAnswered | Notice::Other(_) => Tone::Other,
                };
                (tone, notice.words().to_owned())
            }),
            ordinary: rows(&foot.ordinary),
            answer_note: foot.answer_note,
            no_answer: foot.no_answer.as_deref().map(str::to_owned),
            danger: foot
                .danger
                .as_ref()
                .map(|danger| (danger.open, rows(&danger.choices))),
        }
    }

    /// The same foot for `ask`, with every answer off but the one at
    /// `sending`, which is on its way.
    pub fn off<'a>(&'a self, ask: &'a Ask, sending: Option<usize>) -> Foot<'a> {
        let rows = |rows: &'a [Row]| {
            rows.iter()
                .filter_map(|row| {
                    Some(Choice {
                        index: row.index,
                        option: ask.options.get(row.index)?,
                        effect: match (row.grant, row.decline) {
                            (true, _) => Effect::Grant,
                            (_, true) => Effect::Decline,
                            _ => Effect::Other,
                        },
                        state: if sending == Some(row.index) {
                            ChoiceState::Sending
                        } else {
                            ChoiceState::Quiet
                        },
                        label: Cow::Borrowed(row.label.as_str()),
                        check: row.check,
                        wait: row.wait.clone(),
                        unread: false,
                        lasting: row.lasting.clone(),
                    })
                })
                .collect()
        };
        Foot {
            field: self.field.as_deref(),
            durations: self
                .durations
                .iter()
                .map(|&(duration, picked)| DurationChip {
                    duration,
                    label: duration_label(duration),
                    picked,
                })
                .collect(),
            workers: self.workers,
            no_duration: false,
            notice: self.notice.as_ref().map(|(tone, words)| match tone {
                Tone::Other => Notice::Other(words),
                Tone::Guidance => Notice::Guidance(words),
                Tone::Elsewhere => Notice::Elsewhere(words),
            }),
            retry: None,
            ordinary: rows(&self.ordinary),
            answer_note: self.answer_note,
            no_answer: self.no_answer.as_deref().map(Cow::Borrowed),
            danger: self.danger.as_ref().map(|(open, choices)| Danger {
                open: *open,
                choices: rows(choices),
            }),
        }
    }
}
