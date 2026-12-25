use crate::clock::Zone;
use crate::step_speed;

use super::{
    DASH, Ledger, Row, Step, approx_short, approx_words, cache_percent, hit_short, number, plural,
    reduction_at, tip, tokens,
};

struct TurnNumbers {
    at_ms: i64,
    bust: bool,
    prompt: u64,
    cached: Option<u64>,
    new: u64,
    hit: Option<f64>,
    /// Each figure above that is built on an estimated count.
    prompt_estimated: bool,
    cached_estimated: bool,
    new_estimated: bool,
    hit_estimated: bool,
}

/// Context and cached are from the last step, so the two compare as on one
/// request. New and hit cover the steps of the whole visible turn.
fn turn_numbers(steps: &[Step]) -> TurnNumbers {
    let read = steps.iter().try_fold(0u64, |sum, s| Some(sum + s.cached?));
    let new = steps.iter().map(Step::new_tokens).sum();
    let hit = read.and_then(|c| (c + new > 0).then(|| c as f64 / (c + new) as f64));
    // New tokens and the hit rate are both built on every step's prompt
    // and cache read.
    let new_estimated = steps.iter().any(Step::new_estimated);
    TurnNumbers {
        at_ms: steps.first().map_or(0, |s| s.at_ms),
        bust: steps.iter().any(|s| s.bust),
        prompt: steps.last().map_or(0, |s| s.prompt),
        cached: steps.last().and_then(|s| s.cached),
        new,
        hit,
        prompt_estimated: steps.last().is_some_and(|s| s.prompt_estimated),
        cached_estimated: steps.last().is_some_and(|s| s.cached_estimated),
        new_estimated,
        hit_estimated: hit.is_some() && new_estimated,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Time,
    Status,
    Hit,
    Context,
    Cached,
    New,
    Steps,
}

impl Column {
    const ORDER: [Self; 7] = [
        Self::Time,
        Self::Status,
        Self::Hit,
        Self::Context,
        Self::Cached,
        Self::New,
        Self::Steps,
    ];

    pub const fn words(self) -> &'static str {
        match self {
            Self::Time => "Time",
            Self::Status => "Status",
            Self::Hit => "Cache hit",
            Self::Context => "Context",
            Self::Cached => "Cached",
            Self::New => "New",
            Self::Steps => "Steps",
        }
    }

    pub fn numeric(self) -> bool {
        matches!(self, Self::Hit | Self::Context | Self::Cached | Self::New)
    }
}

/// Each column's share of the width, in display order.
const WEIGHTS: [f32; 7] = [1.3, 1.0, 1.2, 1.3, 1.3, 1.1, 1.2];

#[derive(Clone, Copy, Debug)]
pub struct Columns {
    shown: [bool; 7],
    /// When narrow, the steps column shows only the disclosure arrow.
    count: bool,
    /// The largest whole token count that fits; those above it are
    /// abbreviated, and all of them where not even the common ones fit.
    exact: Option<u64>,
    pub widths: [f32; 7],
}

impl Columns {
    /// `time` is the room required for the widest time; `exact` the width of
    /// the whole token count `count` as written. Drop new, cached, and
    /// context in that order as the table narrows.
    pub fn for_width(width: f32, time: f32, (count, exact): (u64, f32), cell_padding: f32) -> Self {
        let shown = [
            true,
            true,
            true,
            width >= 400.,
            width >= 480.,
            width >= 560.,
            true,
        ];
        let total: f32 = (0..7).filter(|&i| shown[i]).map(|i| WEIGHTS[i]).sum();
        let mut widths = [0.; 7];
        for i in (0..7).filter(|&i| shown[i]) {
            widths[i] = width * WEIGHTS[i] / total;
        }
        // The time never truncates; the other columns give way in proportion.
        if widths[0] < time {
            let short = time - widths[0];
            let rest: f32 = widths[1..].iter().sum();
            widths[0] = time;
            if rest > 0. {
                for w in &mut widths[1..] {
                    *w = (*w - short * *w / rest).max(0.);
                }
            }
        }
        Self {
            shown,
            count: width >= 300.,
            exact: (3..6)
                .filter(|&i| shown[i])
                .all(|i| widths[i] >= exact + cell_padding)
                // Any count with as many digits is as wide.
                .then(|| 10u64.saturating_pow(count.max(1).ilog10() + 1) - 1),
            widths,
        }
    }

    pub fn headings(&self) -> impl Iterator<Item = (Column, f32)> + '_ {
        Column::ORDER
            .into_iter()
            .zip(self.widths)
            .zip(self.shown)
            .filter_map(|(heading, shown)| shown.then_some(heading))
    }

    fn tokens(&self, n: u64) -> String {
        if self.exact.is_some_and(|most| n <= most) {
            number(n as f64)
        } else {
            tokens(n as f64)
        }
    }

    /// [`Self::tokens`], marked when the count is built on an estimate.
    fn approx_tokens(&self, n: u64, estimated: bool) -> String {
        approx_short(estimated, self.tokens(n))
    }

    fn count_words(&self, steps: usize, opened: bool) -> String {
        let arrow = if opened { "⌄" } else { "›" };
        match (steps, self.count) {
            (1, true) => "1 step".into(),
            (1, false) => String::new(),
            (n, true) => format!("{arrow} {n} steps"),
            (_, false) => arrow.into(),
        }
    }
}

fn status_words(bust: bool) -> &'static str {
    if bust { "Bust" } else { "Stable" }
}

fn metric_words(values: &TurnNumbers) -> String {
    let count = |n: u64, estimated| approx_words(estimated, number(n as f64));
    format!(
        "{}; hit {}; Context {} tokens; Cached {}; New {} tokens",
        status_words(values.bust),
        values.hit.map_or_else(
            || "unknown".into(),
            |hit| approx_words(values.hit_estimated, cache_percent(hit))
        ),
        count(values.prompt, values.prompt_estimated),
        values.cached.map_or_else(
            || "unknown".into(),
            |n| format!("{} tokens", count(n, values.cached_estimated))
        ),
        count(values.new, values.new_estimated),
    )
}

fn time_words(ms: i64, now: i64, zone: Zone) -> String {
    let (Some(at), Some(today)) = (zone.at(ms), zone.at(now)) else {
        return DASH.into();
    };
    at.format(if at.date_naive() == today.date_naive() {
        "%H:%M"
    } else {
        "%b %-d %H:%M"
    })
    .to_string()
}

fn reason(steps: &[Step], at: usize) -> String {
    let step = &steps[at];
    let mut text = if step.bust {
        step.prefix.clone()
    } else {
        String::new()
    };
    if let Some(fell) = reduction_at(steps, at) {
        if !text.is_empty() {
            text.push_str(" · ");
        }
        text.push_str(&format!(
            "Context reduced by {} tokens",
            number(fell as f64)
        ));
    }
    text
}

pub struct ContextCell {
    pub words: String,
    pub label: String,
}

pub struct RowCells {
    pub time: String,
    pub status: &'static str,
    pub hit: String,
    pub context: Option<ContextCell>,
    pub cached: Option<String>,
    pub new: Option<String>,
    pub steps: String,
}

impl RowCells {
    fn new(values: &TurnNumbers, columns: Columns, time: String, steps: String) -> Self {
        Self {
            time,
            status: status_words(values.bust),
            hit: hit_short(values.hit, values.hit_estimated),
            context: columns.shown[3].then(|| ContextCell {
                words: columns.approx_tokens(values.prompt, values.prompt_estimated),
                label: format!(
                    "Context {} tokens",
                    approx_words(values.prompt_estimated, number(values.prompt as f64))
                ),
            }),
            cached: columns.shown[4].then(|| {
                values.cached.map_or_else(
                    || DASH.into(),
                    |n| columns.approx_tokens(n, values.cached_estimated),
                )
            }),
            new: columns.shown[5].then(|| columns.approx_tokens(values.new, values.new_estimated)),
            steps,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Turn { opened: bool, focused: bool },
    Step { picked: bool },
}

pub struct TableRow {
    pub kind: RowKind,
    pub number: u64,
    pub bust: bool,
    pub last: bool,
    pub cells: RowCells,
    pub label: String,
    pub tip: String,
    pub reason: Option<String>,
    pub speed: Option<String>,
}

/// Times to measure for the time column. Every row's time is as wide as one
/// of them, those of steps not read yet too, so the column stays as wide as
/// it is while they come.
pub fn time_samples(ledger: &Ledger, now: i64, zone: Zone) -> Vec<String> {
    let today =
        |ms| zone.at(ms).map(|at| at.date_naive()) == zone.at(now).map(|today| today.date_naive());
    if ledger.is_empty() || today(ledger.time(0)) {
        return vec!["00:00".into()];
    }
    [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .map(|month| format!("{month} 30 00:00"))
    .to_vec()
}

/// The widest whole count any row of the newest steps draws, folded ones
/// too, and as it is written, with the mark of an estimate when any count has
/// one. Older rows don't count: the columns stay as they are while more come.
pub fn widest_count(ledger: &Ledger) -> (u64, String) {
    let recent = ledger.recent();
    let estimated = recent.iter().any(Step::new_estimated);
    let turns = recent.chunk_by(|a, b| a.run_id.is_some() && a.run_id == b.run_id);
    let most = turns
        .chain(recent.iter().map(std::slice::from_ref))
        .map(turn_numbers)
        .flat_map(|v| [v.prompt, v.cached.unwrap_or(0), v.new])
        .max()
        .unwrap_or(0);
    (most, approx_short(estimated, number(most as f64)))
}

/// What the rows are written with.
#[derive(Clone, Copy)]
pub struct Writing<'a> {
    pub columns: Columns,
    pub now: i64,
    pub zone: Zone,
    pub noun: &'a str,
    pub window: Option<u64>,
}

impl Writing<'_> {
    /// The row `row` of the table, the newest turn first. `explained` says
    /// why a step lost its prefix, where more is known than the step says.
    pub fn row(
        &self,
        ledger: &Ledger,
        row: Row,
        selection: TableSelection,
        explained: impl Fn(usize) -> Option<String>,
    ) -> TableRow {
        // Each step is compared with the one before it, also at the turn's
        // first.
        let read = |steps: std::ops::Range<usize>| {
            let from = steps.start.saturating_sub(1);
            let read: Vec<_> = (from..steps.end)
                .map(|at| ledger.step(at).with_reason(explained(at).as_ref()))
                .collect();
            (read, steps.start - from)
        };
        match row {
            Row::Turn { turn, opened } => {
                let (steps, first) = read(ledger.turn(turn));
                self.turn(
                    &steps,
                    first,
                    RowKind::Turn {
                        opened,
                        focused: selection.cursor == Some(turn),
                    },
                    ledger.turn_number(turn),
                    turn + 1 == ledger.turns() && !opened,
                )
            }
            Row::Step(at) => {
                let (steps, first) = read(at..at + 1);
                let picked = selection.selected == Some(steps[first].number);
                self.step(&steps, first, picked, at == 0)
            }
        }
    }

    fn turn(
        &self,
        steps: &[Step],
        first: usize,
        kind: RowKind,
        number: u64,
        last: bool,
    ) -> TableRow {
        let turn = &steps[first..];
        let mut unique = Vec::new();
        for at in first..steps.len() {
            let reason = reason(steps, at);
            if !reason.is_empty() && !unique.contains(&reason) {
                unique.push(reason);
            }
        }
        let reason = (!unique.is_empty()).then(|| unique.join(" · "));
        let values = turn_numbers(turn);
        let time = time_words(values.at_ms, self.now, self.zone);
        let label = format!(
            "Turn at {time}, {}; {}",
            plural(turn.len(), "step"),
            metric_words(&values)
        );
        let tip = reason
            .as_ref()
            .map_or_else(|| label.clone(), |reason| format!("{label}\n{reason}"));
        let opened = matches!(kind, RowKind::Turn { opened: true, .. });
        let count = self.columns.count_words(turn.len(), opened);
        TableRow {
            kind,
            number,
            bust: values.bust,
            last,
            cells: RowCells::new(&values, self.columns, time, count),
            label,
            tip,
            reason,
            speed: None,
        }
    }

    fn step(&self, steps: &[Step], at: usize, picked: bool, last: bool) -> TableRow {
        let step = &steps[at];
        let reason = reason(steps, at);
        let values = turn_numbers(std::slice::from_ref(step));
        let time = time_words(values.at_ms, self.now, self.zone);
        let place = step
            .place
            .map_or_else(String::new, |place| format!(" {place}"));
        let speed = step_speed::compact(&step.service_tiers);
        let mut label = format!("Step{place} at {time}; {}", metric_words(&values));
        if let Some(speed) = &speed {
            label.push_str(&format!("; {} {speed}", step_speed::LABEL));
        }
        let mut tip = tip(step, self.noun, self.now, self.window, None);
        if let Some(fact) = step_speed::fact(&step.service_tiers) {
            tip.push_str(&format!("\n{}: {}", step_speed::LABEL, fact.words));
            if let Some(note) = fact.note {
                tip.push('\n');
                tip.push_str(note);
            }
        }
        TableRow {
            kind: RowKind::Step { picked },
            number: step.number,
            bust: values.bust,
            last,
            cells: RowCells::new(&values, self.columns, time, String::new()),
            label,
            tip,
            reason: (!reason.is_empty()).then_some(reason),
            speed,
        }
    }
}

/// The turn the keyboard is on and the step picked, by its number.
#[derive(Clone, Copy, Default)]
pub struct TableSelection {
    pub cursor: Option<usize>,
    pub selected: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::cache::tests::{step, tests_rows};

    #[test]
    fn cache_turns_group_only_consecutive_runs_and_sum_the_shown_steps() {
        let steps = vec![
            step(1, Some("a"), 100, 90),
            step(2, Some("a"), 200, 150),
            step(3, Some("b"), 80, 60),
            step(4, Some("a"), 90, 80),
            step(5, None, 50, 40),
            step(6, None, 60, 50),
        ];
        let ledger = Ledger::sample(steps.clone());
        assert_eq!(
            (0..ledger.turns())
                .map(|turn| ledger.turn(turn))
                .collect::<Vec<_>>(),
            [5..6, 4..5, 3..4, 2..3, 0..2]
        );
        let row = turn_numbers(&steps[0..2]);
        assert_eq!((row.at_ms, row.bust), (1000, true));
        assert_eq!(
            (row.prompt, row.cached, row.new, row.hit),
            (200, Some(150), 60, Some(0.8))
        );
        assert_eq!(
            metric_words(&row),
            "Bust; hit 80.0%; Context 200 tokens; Cached 150 tokens; New 60 tokens"
        );
        let tooltip = tip(&steps[1], "Step", 6000, None, None);
        assert!(tooltip.contains("\nContext 200\n"));
        assert!(!tooltip.contains("Prompt"));
        let medium = Columns::for_width(500., 80., (426_284, 40.), 12.);
        assert_eq!(medium.shown[3..6], [true, true, false]);
        let smaller = Columns::for_width(420., 80., (426_284, 40.), 12.);
        assert_eq!(smaller.shown[3..6], [true, false, false]);
        assert!(!Columns::for_width(399., 80., (426_284, 40.), 12.).shown[3]);
        let wide = Columns::for_width(900., 80., (426_284, 50.), 12.);
        assert_eq!(wide.tokens(426_284), "426,284");
        // An older turn's longer count is abbreviated rather than cut.
        assert_eq!(wide.tokens(1_426_284), "1.4m");
        let narrow = Columns::for_width(420., 80., (426_284, 200.), 12.);
        assert_eq!(narrow.tokens(426_284), "426k");
        // A zoom window can start within a run: never count its hidden steps.
        let row = turn_numbers(&steps[1..2]);
        assert_eq!(
            (row.prompt, row.cached, row.new, row.hit),
            (200, Some(150), 50, Some(0.75))
        );
        let mut unknown = steps[0].clone();
        unknown.cached = None;
        assert!(turn_numbers(std::slice::from_ref(&unknown)).hit.is_none());
        assert!(turn_numbers(&[unknown, steps[1].clone()]).hit.is_none());
    }

    #[test]
    fn table_columns_drop_in_order_and_time_keeps_its_width() {
        let wide = Columns::for_width(560., 100., (426_284, 40.), 12.);
        assert_eq!(wide.shown, [true; 7]);
        assert_eq!(wide.widths[0], 100.);
        assert!((wide.widths.iter().sum::<f32>() - 560.).abs() < 0.01);
        assert_eq!(
            Columns::for_width(559., 80., (426_284, 40.), 12.).shown,
            [true, true, true, true, true, false, true]
        );
        assert_eq!(
            Columns::for_width(479., 80., (426_284, 40.), 12.).shown,
            [true, true, true, true, false, false, true]
        );
        let thin = Columns::for_width(299., 80., (426_284, 40.), 12.);
        assert_eq!(thin.shown, [true, true, true, false, false, false, true]);
        assert_eq!(thin.count_words(1, false), "");
        assert_eq!(thin.count_words(2, true), "⌄");
        assert_eq!(wide.count_words(2, false), "› 2 steps");
    }

    #[test]
    fn a_reduction_names_exact_tokens_after_the_bust_cause() {
        let steps = [step(1, None, 40_001, 39_000), step(2, None, 25_001, 200)];
        assert_eq!(reason(&steps, 0), "");
        assert_eq!(
            reason(&steps, 1),
            "Most of the prefix lost · Context reduced by 15,000 tokens"
        );
    }

    #[test]
    fn cache_table_expands_visible_steps_in_order_and_keeps_unique_reasons() {
        let mut steps = [
            step(1, Some("run"), 40_000, 38_000),
            step(2, Some("run"), 25_000, 15_000),
            step(3, Some("run"), 24_000, 15_000),
            step(4, Some("run"), 23_000, 15_000),
            Step {
                cached: None,
                ..step(5, None, 23_000, 0)
            },
        ];
        steps[3].bust = true;
        steps[2].bust = true;
        let selection = TableSelection {
            cursor: Some(1),
            selected: Some(3),
        };
        let rows = tests_rows(&Ledger::sample(steps.to_vec()), &[2], selection);
        assert_eq!(
            rows.iter().map(|r| r.number).collect::<Vec<_>>(),
            [5, 1, 4, 3, 2, 1]
        );
        assert_eq!(
            rows[1].kind,
            RowKind::Turn {
                opened: true,
                focused: true
            }
        );
        assert_eq!(rows[3].kind, RowKind::Step { picked: true });
        assert!(rows[5].last && rows[..5].iter().all(|r| !r.last));
        assert_eq!(rows[0].cells.cached.as_deref(), Some("–"));
        assert!(rows[0].label.contains("1 step; Stable; hit unknown"));
        assert_eq!(rows[1].cells.steps, "⌄ 4 steps");
        assert_eq!(
            rows[1].cells.context.as_ref().unwrap().label,
            "Context 23,000 tokens"
        );
        assert_eq!(
            rows[1].reason.as_deref(),
            Some(
                "Most of the prefix lost · Context reduced by 15,000 tokens · Most of the prefix lost"
            )
        );
        assert!(rows[2].tip.ends_with("Most of the prefix lost"));
        assert!(!rows[2].tip.contains("Context reduced"));
        assert!(
            rows[4]
                .reason
                .as_deref()
                .unwrap()
                .contains("Context reduced by 15,000 tokens")
        );
    }

    /// The columns are measured on the newest steps and on times as wide as
    /// any, so they stay as they are while older steps are read.
    #[test]
    fn cache_table_columns_are_measured_apart_from_older_steps() {
        const DAY: i64 = 86_400_000;
        let now = 20_000 * DAY + DAY / 2;
        let steps = |days: [i64; 3]| {
            let steps = [(1, 300_000), (2, 20_000), (3, 21_000)].map(|(n, prompt)| Step {
                at_ms: now - days[n as usize - 1] * DAY,
                ..step(n, Some("a"), prompt, 0)
            });
            Ledger::sample(steps.to_vec())
        };
        assert_eq!(time_words(i64::MAX, now, Zone::Utc), "–");
        assert_eq!(time_samples(&steps([0; 3]), now, Zone::Utc), ["00:00"]);
        let dated = time_samples(&steps([1, 0, 0]), now, Zone::Utc);
        assert_eq!(dated.len(), 12);
        assert_eq!(dated[0], "Jan 30 00:00");
        assert_eq!(
            widest_count(&steps([1, 0, 0])),
            (341_000, "341,000".into()),
            "the turn's new tokens"
        );
    }
}
