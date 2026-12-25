//! Stats for nerds: how fast the models of every computer together write,
//! averaged over the last minute, five minutes and hour, and what one of
//! those three windows is made of.
//!
//! [`reads`] decides which computer is asked when, and keeps what each
//! answered. This file turns the answers into the words the pane shows. A
//! front end keeps those words and compares them with the next ones, so an
//! answer that changes none of them draws nothing.

use std::collections::HashMap;

use crate::model::{percent, tokens};
use crate::panes::details_dialog::harness;
use crate::panes::import049::thousands;
use crate::wire::harness_switch::ModelRef;
use crate::wire::model_names::Names;
use crate::wire::usage_speed::{Model, Span, Window, no_connection};

pub mod reads;

use reads::{Answer, Computer, Reads};

pub const TITLE: &str = "Stats for nerds";
/// Said until the first computer answers.
pub const READING: &str = "Reading\u{2026}";
/// What the choice of a window is called to a screen reader.
pub const SPAN_CHOICE: &str = "Details over";
/// The quiet line at the pane's end.
pub const COUNTED_WHEN: &str = "An answer counts when it\u{2019}s finished.";
pub const COMPUTERS: &str = "Computers";
pub const ANSWERS: &str = "Answers";
pub const INPUT: &str = "Input";

/// The most models listed by name.
pub const MOST_MODELS: usize = 8;

/// The narrowest pane that shows more than the three averages: under it a
/// model's name and its speed leave each other no room.
pub const DETAILS_FROM: f32 = 300.;

/// The words for each window in the choice in the pane's header.
pub fn span_choice(span: Span) -> &'static str {
    match span {
        Span::Minute => "1 min",
        Span::FiveMinutes => "5 min",
        Span::Hour => "1 h",
    }
}

fn span_label(span: Span) -> &'static str {
    match span {
        Span::Minute => "Last minute",
        Span::FiveMinutes => "Last 5 minutes",
        Span::Hour => "Last hour",
    }
}

/// The window `by` steps after `span`, staying at either end.
pub fn step(span: Span, by: isize) -> Span {
    let at = Span::ALL.iter().position(|it| *it == span).unwrap_or(0);
    let last = Span::ALL.len() - 1;
    Span::ALL[at.saturating_add_signed(by).min(last)]
}

/// A speed's number: whole with a comma between thousands, and one decimal
/// under ten. One too slow for its first decimal reads "0".
pub fn number(per_second: f64) -> String {
    if per_second < 0.05 {
        "0".into()
    } else if per_second < 9.95 {
        format!("{per_second:.1}")
    } else {
        thousands(per_second.round() as u64)
    }
}

fn speed(per_second: f64) -> String {
    format!("{} tok/s", number(per_second))
}

fn spoken_speed(per_second: f64) -> String {
    format!("{} tokens per second", number(per_second))
}

/// One label with its value, and the two as a screen reader says them.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub label: String,
    pub value: String,
    pub spoken: String,
}

impl Line {
    fn new(label: &str, value: String) -> Self {
        Self {
            label: label.into(),
            spoken: format!("{label}: {value}"),
            value,
        }
    }
}

/// One of the three averages.
#[derive(Clone, Debug, PartialEq)]
pub struct Average {
    pub line: Line,
    /// How much of the window was seen, while that is less than all of it.
    pub so_far: Option<String>,
}

/// The computers left out of the averages.
#[derive(Clone, Debug, PartialEq)]
pub struct Without {
    pub words: String,
    /// Their names, where the words only count them.
    pub names: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Averages {
    pub averages: [Average; 3],
    pub without: Option<Without>,
}

/// What the pane shows of its always shown part.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum View {
    /// Nothing answered yet, and something still may.
    #[default]
    Reading,
    /// No computer answers, and why.
    Notice(String),
    Averages(Box<Averages>),
}

/// What one of the three windows is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    /// The fastest models, fastest first.
    pub models: Vec<ModelRow>,
    /// How many models wrote, listed or not.
    pub count: usize,
    /// The speed of every model after the first so many: what the line
    /// under a cut list says, by where it is cut.
    rests: Vec<[String; 2]>,
    pub rows: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelRow {
    pub line: Line,
    /// The model's share of the speed of all, in whole hundredths, as a bar
    /// shows no finer step.
    pub hundredths: u8,
}

fn reference(model: &Model) -> Option<ModelRef> {
    Some(ModelRef {
        provider: model.provider.clone().unwrap_or_default(),
        model: model.model.clone()?,
    })
}

/// The ids the catalog of model names knows the window's models by.
pub fn catalog_ids(reads: &Reads, span: Span) -> Vec<String> {
    let mut ids: Vec<String> = counted(reads)
        .iter()
        .flat_map(|(_, windows)| &windows[&span].models)
        .filter_map(|model| harness::catalog_id(&reference(model)?))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

impl Details {
    /// The line under a list cut after its first `shown` models.
    pub fn more(&self, shown: usize) -> Option<Line> {
        let left = self.count.checked_sub(shown).filter(|left| *left > 0)?;
        let [value, spoken] = self.rests.get(shown)?.clone();
        let label = match left {
            1 => "1 more model".to_owned(),
            n => format!("{n} more models"),
        };
        Some(Line {
            spoken: format!("{label}: {spoken}"),
            label,
            value,
        })
    }
}

/// How many of `count` models get a row of their own where `lines` lines are
/// free for them and for the line that sums up the rest. None where not even
/// one fits, though some wrote: the part is then not drawn at all.
pub fn models_that_fit(count: usize, lines: usize) -> Option<usize> {
    if count <= MOST_MODELS.min(lines) {
        return Some(count);
    }
    let shown = MOST_MODELS.min(lines.saturating_sub(1));
    (shown > 0).then_some(shown)
}

/// The three averages over every computer that answers.
pub fn view(reads: &Reads) -> View {
    let counted = counted(reads);
    if counted.is_empty() {
        if reads.waiting() {
            return View::Reading;
        }
        return View::Notice(reads.failed_here().unwrap_or_else(no_connection));
    }
    let averages = Span::ALL.map(|span| {
        let seen: Vec<_> = counted
            .iter()
            .filter_map(|(_, windows)| {
                let window = windows[&span];
                Some((window.tokens_per_second?, window.covered_ms))
            })
            .collect();
        let label = span_label(span);
        let Some(covered) = seen.iter().map(|(_, covered)| *covered).min() else {
            return Average {
                line: Line::new(label, "not yet".into()),
                so_far: None,
            };
        };
        let sum = seen.iter().map(|(speed, _)| speed).sum();
        let so_far = (covered < span.window_ms()).then(|| so_far(covered));
        let mut spoken = format!("{label}: {}", spoken_speed(sum));
        if let Some(so_far) = &so_far {
            spoken = format!("{spoken}, {so_far}");
        }
        Average {
            line: Line {
                label: label.into(),
                value: speed(sum),
                spoken,
            },
            so_far,
        }
    });
    let missing: Vec<String> = reads
        .computers()
        .filter(|(_, answer)| match answer {
            Answer::Waiting => false,
            Answer::Failed(_) | Answer::Away => true,
            Answer::Read(reply) => !reply.live,
        })
        .map(|(computer, _)| computer.name_inside())
        .collect();
    View::Averages(Box::new(Averages {
        averages,
        without: match missing.as_slice() {
            [] => None,
            [one] => Some(Without {
                words: format!("Without {one}, which doesn\u{2019}t answer right now."),
                names: None,
            }),
            many => Some(Without {
                words: format!(
                    "Without {} computers that don\u{2019}t answer right now.",
                    many.len()
                ),
                names: Some(many.join(", ")),
            }),
        },
    }))
}

/// How much of a window was seen: whole minutes, or seconds within the first.
fn so_far(covered_ms: u64) -> String {
    match covered_ms / 60_000 {
        0 => format!("{} s so far", (covered_ms / 1000).max(1)),
        minutes => format!("{minutes} min so far"),
    }
}

/// What the window `span` is made of, over every computer that answers.
/// Models with one shown name are one row: the same model on two computers,
/// on two service levels, or paid for in two ways.
pub fn details(reads: &Reads, span: Span, names: &Names) -> Details {
    let counted = counted(reads);
    let windows: Vec<(&Computer, &Window)> = counted
        .iter()
        .map(|(computer, windows)| (*computer, windows[&span]))
        .collect();
    if windows.is_empty() {
        return Details::default();
    }
    // A model whose speed isn't given is still named, after the others.
    let mut models: HashMap<String, Option<f64>> = HashMap::new();
    for model in windows.iter().flat_map(|(_, window)| &window.models) {
        // A model that ran and wrote nothing is no part of the speed.
        if model.tokens_per_second != Some(0.) {
            let name = reference(model).map_or_else(
                || crate::analytics::spend::Key::Unknown.label().into(),
                |model| harness::model_words(&model, names),
            );
            let held = models.entry(name).or_default();
            if let Some(speed) = model.tokens_per_second {
                *held = Some(held.unwrap_or(0.) + speed);
            }
        }
    }
    let mut models: Vec<_> = models.into_iter().collect();
    let known = |speed: &Option<f64>| speed.unwrap_or(-1.);
    models.sort_by(|(a, fast), (b, faster)| {
        known(faster).total_cmp(&known(fast)).then_with(|| a.cmp(b))
    });
    let total: f64 = models.iter().filter_map(|(_, speed)| *speed).sum();
    let mut rows = Vec::new();
    if windows.len() > 1 {
        let each: Vec<String> = windows
            .iter()
            .filter_map(|(computer, window)| {
                let speed = number(window.tokens_per_second?);
                // Kept on one line, so no number stands apart from its name.
                Some(format!("{} {speed}", computer.name_first()).replace(' ', "\u{a0}"))
            })
            .collect();
        if each.len() > 1 {
            let mut line = Line::new(COMPUTERS, each.join(" \u{b7} "));
            line.spoken = line.spoken.replace('\u{a0}', " ");
            rows.push(line);
        }
    }
    // A count one computer doesn't give is unknown for all of them.
    let sum = |count: fn(&Window) -> Option<u64>| -> Option<u64> {
        windows.iter().map(|(_, window)| count(window)).sum()
    };
    if let Some(steps) = sum(|window| window.steps) {
        let without: u64 = windows
            .iter()
            .filter_map(|(_, window)| window.steps_without_output)
            .sum();
        let mut words = thousands(steps);
        if without > 0 {
            words = format!("{words}, {} without a count", thousands(without));
        }
        rows.push(Line::new(ANSWERS, words));
    }
    if let Some(input) = sum(|window| window.input_tokens) {
        // Millions are M here, as the pane writes its units.
        let mut words = tokens(input as f64).replace('m', "M").replace('b', "B") + " tokens";
        if let Some(cached) = sum(|window| window.cached_input_tokens).filter(|_| input > 0) {
            let share = percent(cached as f64 / input as f64);
            words = format!("{words}, {share} from the cache");
        }
        rows.push(Line::new(INPUT, words));
    }
    Details {
        count: models.len(),
        rests: (0..=MOST_MODELS.min(models.len().saturating_sub(1)))
            .map(|from| {
                let rest = models
                    .iter()
                    .skip(from)
                    .filter_map(|(_, speed)| *speed)
                    .sum();
                [speed(rest), spoken_speed(rest)]
            })
            .collect(),
        models: models
            .iter()
            .take(MOST_MODELS)
            .map(|(name, fast)| ModelRow {
                line: Line {
                    label: name.clone(),
                    value: fast.map(speed).unwrap_or_default(),
                    spoken: match fast {
                        Some(fast) => format!("{name}: {}", spoken_speed(*fast)),
                        None => name.clone(),
                    },
                },
                hundredths: fast.map_or(0, |fast| (fast / total * 100.).round() as u8),
            })
            .collect(),
        rows,
    }
}

/// The computers in the sum, each with its three windows.
fn counted(reads: &Reads) -> Vec<(&Computer, HashMap<Span, &Window>)> {
    reads
        .computers()
        .filter_map(|(computer, answer)| {
            let Answer::Read(reply) = answer else {
                return None;
            };
            let windows = Span::ALL
                .into_iter()
                .map(|span| Some((span, reply.window(span)?)))
                .collect::<Option<_>>()?;
            reply.live.then_some((computer, windows))
        })
        .collect()
}

#[cfg(test)]
mod tests;
