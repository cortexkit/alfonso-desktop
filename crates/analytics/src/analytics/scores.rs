//! Score reads follow the frame's dates, effort and difficulty, not its spend drill trail.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use chrono::{DateTime, TimeZone};

use super::{Notice, REREAD, range::Dates, range::Span};
use crate::wire::{
    model_names::{self, Names},
    score_report::{Failure, Model, Report, Request, Row, TOO_LONG},
};

const MAX_MS: i64 = 366 * 24 * 60 * 60 * 1000;
const EMPTY: &str = "No delivered work was scored in these dates.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Difficulty([u8; 2]);

impl Difficulty {
    pub const ANY: Self = Self([0, 100]);

    pub fn new(low: u8, high: u8) -> Option<Self> {
        (low <= high && high <= 100).then_some(Self([low, high]))
    }

    pub fn bounds(self) -> [u8; 2] {
        self.0
    }

    pub fn narrowed(self) -> bool {
        self != Self::ANY
    }
}

impl Default for Difficulty {
    fn default() -> Self {
        Self::ANY
    }
}

pub fn difficulty_note(excluded: u64) -> Option<String> {
    let subject = match excluded {
        0 => return None,
        1 => "1 scored task has".to_owned(),
        n => format!("{n} scored tasks have"),
    };
    let left_out = if excluded == 1 { "is" } else { "are" };
    Some(format!(
        "Showing tasks launched at difficulty in this range. {subject} no recorded difficulty and {left_out} left out."
    ))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key {
    dates: Dates,
    from_ms: i64,
    split_effort: bool,
    difficulty: Difficulty,
}

impl Key {
    fn at<Tz: TimeZone>(
        span: Span,
        split_effort: bool,
        difficulty: Difficulty,
        now: DateTime<Tz>,
    ) -> (Self, i64) {
        let dates = span.dates(now.date_naive());
        let (from_ms, to_ms) = span.bounds(now);
        (
            Self {
                dates,
                from_ms,
                split_effort,
                difficulty,
            },
            to_ms,
        )
    }

    fn too_long(self, to_ms: i64) -> bool {
        to_ms.saturating_sub(self.from_ms) > MAX_MS
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    key: Key,
    pub request: Request<'static>,
    started: Instant,
}

impl Ask {
    fn new<Tz: TimeZone>(
        span: Span,
        split_effort: bool,
        difficulty: Difficulty,
        now: DateTime<Tz>,
        clock: Instant,
    ) -> Self {
        let (key, to_ms) = Key::at(span, split_effort, difficulty, now);
        let [low, high] = difficulty.bounds();
        let narrowed = difficulty.narrowed();
        Self {
            key,
            request: Request {
                from_ms: key.from_ms,
                to_ms,
                split_effort,
                project_id: None,
                iq_min: narrowed.then_some(low),
                iq_max: narrowed.then_some(high),
            },
            started: clock,
        }
    }
}

#[derive(Default)]
pub struct Read {
    epoch: Option<u64>,
    attempt: Option<(Ask, bool)>,
    good: Option<(Key, Arc<Report>)>,
    failed: Option<(Key, Failure)>,
    revision: u64,
}

#[derive(PartialEq)]
pub struct View<'a> {
    pub table: Result<&'a Report, Notice<'a>>,
    pub excluded_for_difficulty: u64,
    pub stale: Option<&'a str>,
}

pub(super) struct Drawn {
    key: Key,
    good: Option<(Key, Arc<Report>)>,
    failed: Option<(Key, Failure)>,
    too_long: bool,
    revision: u64,
}

impl Drawn {
    pub(super) fn same(&self, other: &Self) -> bool {
        (self.key, self.too_long, self.revision) == (other.key, other.too_long, other.revision)
    }

    pub(super) fn view(&self) -> View<'_> {
        if self.too_long {
            View {
                table: Err(Notice::Failed(TOO_LONG)),
                excluded_for_difficulty: 0,
                stale: None,
            }
        } else {
            Read::view_for(self.key, self.good.as_ref(), self.failed.as_ref())
        }
    }
}

impl Read {
    pub(super) fn on_epoch(&mut self, epoch: Option<u64>) {
        if self.epoch != epoch {
            self.hide();
            self.epoch = epoch;
        }
    }
    /// Leaving the tab stops its timer; coming back asks for a fresh read.
    pub fn hide(&mut self) {
        if self.attempt.is_some() {
            self.attempt = None;
        }
    }

    pub(super) fn begin<Tz: TimeZone>(
        &mut self,
        span: Span,
        split_effort: bool,
        difficulty: Difficulty,
        now: DateTime<Tz>,
        clock: Instant,
    ) -> Option<Ask> {
        let ask = Ask::new(span, split_effort, difficulty, now, clock);
        if ask.key.too_long(ask.request.to_ms) {
            self.hide();
            return None;
        }
        if self
            .attempt
            .is_some_and(|(previous, _)| previous.key == ask.key)
            && self.wait(clock) != Some(Duration::ZERO)
        {
            return None;
        }
        self.attempt = Some((ask, true));
        Some(ask)
    }

    pub(super) fn wait(&self, clock: Instant) -> Option<Duration> {
        let (ask, reading) = self.attempt?;
        if reading || self.failed.as_ref() == Some(&(ask.key, Failure::TooLong)) {
            return None;
        }
        Some(REREAD.saturating_sub(clock.saturating_duration_since(ask.started)))
    }

    /// Takes the current reply and reports whether it changes the table or notice.
    pub fn apply(&mut self, ask: Ask, result: Result<Report, Failure>) -> bool {
        if self.attempt != Some((ask, true)) {
            return false;
        }
        self.attempt = Some((ask, false));
        self.record(ask.key, result)
    }

    /// Records a reply for the given span and time without starting the reread timer.
    pub fn replay<Tz: TimeZone>(
        &mut self,
        span: Span,
        split_effort: bool,
        difficulty: Difficulty,
        at: DateTime<Tz>,
        result: Result<Report, Failure>,
    ) {
        let (key, to_ms) = Key::at(span, split_effort, difficulty, at);
        if !key.too_long(to_ms) {
            self.record(key, result);
        }
    }

    fn record(&mut self, key: Key, result: Result<Report, Failure>) -> bool {
        let before = Self::view_for(key, self.good.as_ref(), self.failed.as_ref());
        let changed = match result {
            Ok(report) => {
                let good = (key, Arc::new(report));
                let changed = before != Self::view_for(key, Some(&good), None);
                self.good = Some(good);
                self.failed = None;
                changed
            }
            Err(error) => {
                let failed = (key, error);
                let changed = before != Self::view_for(key, self.good.as_ref(), Some(&failed));
                self.failed = Some(failed);
                changed
            }
        };
        self.revision += u64::from(changed);
        changed
    }

    fn view_for<'a>(
        key: Key,
        good: Option<&'a (Key, Arc<Report>)>,
        failed: Option<&'a (Key, Failure)>,
    ) -> View<'a> {
        let failed = failed.filter(|(held, _)| *held == key);
        let good = good.filter(|(held, _)| *held == key);
        let (table, excluded_for_difficulty) = match (good, failed) {
            (Some((_, report)), _) => {
                let table = if report.scored_total == 0 {
                    Err(Notice::Empty(EMPTY))
                } else {
                    Ok(report.as_ref())
                };
                let excluded = if key.difficulty.narrowed() {
                    report.unknown_iq_count
                } else {
                    0
                };
                (table, excluded)
            }
            (_, Some((_, failure))) => (Err(Notice::Failed(failure.words())), 0),
            _ => (Err(Notice::Unread("Reading…")), 0),
        };
        View {
            table,
            excluded_for_difficulty,
            stale: good.and(failed).map(|(_, failure)| failure.words()),
        }
    }

    pub(super) fn drawn<Tz: TimeZone>(
        &self,
        selection: &super::Selection,
        now: DateTime<Tz>,
    ) -> Option<Drawn> {
        let (key, to_ms) = Key::at(
            selection.span,
            selection.split_score_effort,
            selection.score_difficulty,
            now,
        );
        let too_long = key.too_long(to_ms);
        if !too_long
            && (self
                .attempt
                .is_some_and(|(ask, reading)| ask.key == key && reading)
                || matches!(
                    Self::view_for(key, self.good.as_ref(), self.failed.as_ref()).table,
                    Err(Notice::Unread(_))
                ))
        {
            return None;
        }
        Some(Drawn {
            key,
            too_long,
            good: self.good.clone(),
            failed: self.failed.clone(),
            revision: self.revision,
        })
    }

    pub fn view<Tz: TimeZone>(
        &self,
        span: Span,
        split_effort: bool,
        difficulty: Difficulty,
        now: DateTime<Tz>,
    ) -> View<'_> {
        let (key, to_ms) = Key::at(span, split_effort, difficulty, now);
        if key.too_long(to_ms) {
            return View {
                table: Err(Notice::Failed(TOO_LONG)),
                excluded_for_difficulty: 0,
                stale: None,
            };
        }
        Self::view_for(key, self.good.as_ref(), self.failed.as_ref())
    }
}

pub struct Group<'a> {
    pub scorer: &'a Model,
    pub count: u64,
    pub rows: Vec<&'a Row>,
}

/// Preserve each model's first occurrence and the server's row order within it.
pub fn groups(report: &Report) -> Vec<Group<'_>> {
    let mut groups = Vec::<Group<'_>>::new();
    let mut positions = HashMap::new();
    for row in &report.rows {
        let at = *positions.entry(&row.scorer).or_insert_with(|| {
            groups.push(Group {
                scorer: &row.scorer,
                count: 0,
                rows: Vec::new(),
            });
            groups.len() - 1
        });
        let group = &mut groups[at];
        group.count = group.count.saturating_add(row.count);
        group.rows.push(row);
    }
    groups.sort_by_key(|group| group.scorer.unknown());
    groups
}

fn catalog_id(model: &Model) -> Option<String> {
    (!model.unknown()).then(|| model_names::id(&model.model, model.provider.as_deref()))
}

pub fn models(report: &Report) -> Vec<String> {
    let mut seen = HashSet::new();
    report
        .rows
        .iter()
        .flat_map(|row| [&row.scorer, &row.worker])
        .filter_map(catalog_id)
        .filter(|id| seen.insert(id.clone()))
        .collect()
}

pub fn model_name(model: &Model, split: bool, names: &Names) -> String {
    let Some(id) = catalog_id(model) else {
        return "Unknown".into();
    };
    let name = names.get(&id).and_then(Option::as_ref).map_or_else(
        || model.model.rsplit('/').next().unwrap_or(&model.model),
        |held| &held.name,
    );
    match model
        .variant
        .as_deref()
        .filter(|variant| split && !variant.is_empty())
    {
        Some(variant) => format!("{name} · {variant}"),
        None => name.into(),
    }
}

#[cfg(test)]
mod tests;
