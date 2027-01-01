//! Commit a tab's answers together, independently of the controls that ask for them.

mod neighbours;
#[cfg(test)]
mod tests;

use super::*;
use crate::wire::analytics::report::Grouping;

const FADE: Duration = Duration::from_millis(120);
const READING: Duration = Duration::from_secs(1);

/// The choices that identify the figures on a tab, not the state of its controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub tab: Tab,
    pub span: Span,
    pub computers: Computers,
    pub metric: spend::Metric,
    pub split: Grouping,
    pub compare: bool,
    pub explore: (Grouping, Grouping),
    pub origin: Origin,
    pub drills: Vec<Drill>,
    pub split_score_effort: bool,
    pub score_difficulty: scores::Difficulty,
    pub newest_plans: bool,
    separates_usage: bool,
    worker_folders: bool,
}

impl Selection {
    pub(super) fn page(&self) -> Page {
        page_of(&self.drills)
    }

    pub(super) fn key(
        &self,
        groups: Vec<Grouping>,
        previous: bool,
        row_use: spend::RowUse,
    ) -> spend::ReportKey {
        spend::ReportKey {
            computers: self.computers,
            span: self.span,
            origin: self.separates_usage.then_some(self.origin),
            worker_folders: fold_worker_folders(
                self.tab,
                self.worker_folders,
                &groups,
                &self.drills,
            ),
            groups,
            previous,
            filters: self
                .drills
                .iter()
                .map(|drill| (drill.grouping, drill.value.clone()))
                .collect(),
            row_use,
        }
    }

    pub(super) fn lists(&self) -> Vec<Grouping> {
        lists_of(&self.drills)
    }

    pub(super) fn explore_metric(&self) -> spend::Metric {
        explore_metric(self.metric, self.origin == Origin::Unmanaged)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Waiting {
    #[default]
    Ready,
    Pending,
    Faded,
    Reading,
}

impl Waiting {
    pub fn pending(self) -> bool {
        self != Self::Ready
    }

    pub fn opacity(self) -> f32 {
        match self {
            Self::Ready | Self::Pending => 1.,
            Self::Faded | Self::Reading => 0.55,
        }
    }
}

/// A pending replacement has two wakeups and none once the label is visible.
#[derive(Clone, Debug, Default)]
pub(super) struct Wait {
    since: Option<Instant>,
    pub(super) phase: Waiting,
}

impl Wait {
    pub(super) fn update(&mut self, waiting: bool, clock: Instant) -> bool {
        let next = if waiting {
            let elapsed = clock.saturating_duration_since(*self.since.get_or_insert(clock));
            if elapsed >= READING {
                Waiting::Reading
            } else if elapsed >= FADE {
                Waiting::Faded
            } else {
                Waiting::Pending
            }
        } else {
            self.since = None;
            Waiting::Ready
        };
        std::mem::replace(&mut self.phase, next) != next
    }

    pub(super) fn wake(&self, clock: Instant) -> Option<Duration> {
        let since = self.since?;
        let deadline = match self.phase {
            Waiting::Pending => FADE,
            Waiting::Faded => READING,
            _ => return None,
        };
        Some(deadline.saturating_sub(clock.saturating_duration_since(since)))
    }
}

#[derive(Default)]
pub(super) struct Display {
    tab: Option<Tab>,
    spend: [Option<SpendBody>; 2],
    scores: Option<(Selection, scores::Drawn)>,
    plans: Option<(Selection, PlansBody)>,
    wait: Wait,
    version: u64,
    neighbours: neighbours::State,
}

struct SpendBody {
    selection: Selection,
    reports: spend::Reports,
    picked: Option<Target>,
    at_ms: i64,
}

pub(super) struct PlansBody {
    pub(super) plans: SpanRead<PlansRead>,
    pub(super) quota: SpanRead<QuotaRead>,
    pub(super) quota_error: Option<Failure>,
    pub(super) refused: bool,
}

impl PlansBody {
    fn same(&self, held: &Analytics) -> bool {
        let plans = held.plan_read();
        self.plans.result == plans.result
            && self.plans.failed == plans.failed
            && self.plans.damage == plans.damage
            && self.quota.result == held.quota.result
            && self.quota.failed == held.quota.failed
            && self.quota_error.as_ref() == held.quota_latest_error()
            && self.refused == held.plan_refused()
    }
}

fn spend_index(tab: Tab) -> Option<usize> {
    match tab {
        Tab::Overview => Some(0),
        Tab::Explore => Some(1),
        _ => None,
    }
}

pub(super) struct SpendView<'a> {
    pub(super) selection: std::borrow::Cow<'a, Selection>,
    pub(super) reports: &'a spend::Reports,
    pub(super) picked: &'a Option<Target>,
}

impl std::ops::Deref for SpendView<'_> {
    type Target = Selection;

    fn deref(&self) -> &Selection {
        &self.selection
    }
}

impl<'a> SpendView<'a> {
    pub(super) fn split(&self) -> Grouping {
        self.split
    }

    pub(super) fn explore(&self) -> (Grouping, Grouping) {
        self.explore
    }

    pub(super) fn explore_key(&self) -> spend::ReportKey {
        self.reports.pair_key(self.key(
            vec![self.explore.0, self.explore.1],
            false,
            spend::RowUse::Totals,
        ))
    }

    pub(super) fn list_key(&self, grouping: Grouping) -> spend::ReportKey {
        let rows = if grouping == self.split {
            spend::RowUse::Buckets
        } else {
            spend::RowUse::Totals
        };
        self.key(vec![grouping], false, rows)
    }

    pub(super) fn list_report(
        &self,
        grouping: Grouping,
    ) -> Option<&'a Result<crate::wire::analytics::report::Report, String>> {
        self.reports.get(&self.list_key(grouping))
    }

    pub(super) fn changes<Tz: TimeZone>(&self, at: DateTime<Tz>) -> Option<spend::Moves> {
        let split = self.split;
        let current_key = self.key(vec![split], false, spend::RowUse::Buckets);
        let past_key = self.key(vec![split], true, spend::RowUse::Buckets);
        let now = self.reports.get(&current_key)?.as_ref().ok()?;
        let before = self.reports.get(&past_key)?.as_ref().ok()?;
        if !self
            .reports
            .comparable(self.computers, &current_key, &past_key)
        {
            return None;
        }
        Some(spend::changes_with_grain(
            self.span,
            now,
            before,
            split,
            self.metric,
            &spend::currency(now),
            at,
            self.reports.by_day(&current_key).is_some() || self.reports.by_day(&past_key).is_some(),
        ))
    }
}

impl Analytics {
    pub fn selection(&self) -> Selection {
        Selection {
            tab: self.tab,
            span: self.span,
            computers: self.computers,
            metric: self.metric,
            split: self.split(),
            compare: self.compare,
            explore: self.explore(),
            origin: self.origin(),
            drills: self.drills.clone(),
            split_score_effort: self.split_score_effort,
            score_difficulty: self.score_difficulty,
            newest_plans: self.plan_range.newest,
            separates_usage: self.separates_usage,
            worker_folders: self.worker_folders,
        }
    }

    pub fn waiting(&self) -> Waiting {
        if self.display.tab == Some(self.tab) {
            self.display.wait.phase
        } else {
            Waiting::Ready
        }
    }

    pub fn display_version(&self) -> u64 {
        self.display.version
    }

    pub fn drawn_selection(&self) -> std::borrow::Cow<'_, Selection> {
        if self.tab == Tab::Scores
            && let Some((selection, _)) = &self.display.scores
        {
            return std::borrow::Cow::Borrowed(selection);
        }
        if self.tab == Tab::Plans
            && let Some((selection, _)) = &self.display.plans
        {
            return std::borrow::Cow::Borrowed(selection);
        }
        self.spend_view().selection
    }

    pub(super) fn spend_time(&self, now: DateTime<Zone>) -> DateTime<Zone> {
        spend_index(self.tab)
            .and_then(|i| self.display.spend[i].as_ref())
            .and_then(|body| now.timezone().at(body.at_ms))
            .unwrap_or(now)
    }

    pub fn can_act_on_content(&self) -> bool {
        !self.waiting().pending() && *self.drawn_selection() == self.selection()
    }

    pub(super) fn spend_view(&self) -> SpendView<'_> {
        let body = spend_index(self.tab).and_then(|i| self.display.spend[i].as_ref());
        SpendView {
            selection: body.map_or_else(
                || std::borrow::Cow::Owned(self.selection()),
                |body| std::borrow::Cow::Borrowed(&body.selection),
            ),
            reports: body.map_or(&self.reports, |body| &body.reports),
            picked: body.map_or(&self.picked, |body| &body.picked),
        }
    }

    /// Called after planning, which may have retired reports on an earlier calendar.
    pub fn advance_display<Tz: TimeZone>(&mut self, now: DateTime<Tz>, clock: Instant) -> bool {
        if self.display.tab.replace(self.tab) != Some(self.tab) {
            self.display.wait = Wait::default();
        }
        if self.tab == Tab::Scores {
            let selection = self.selection();
            let drawn = self.scores.drawn(&selection, now);
            let pending = drawn.is_none() && self.display.scores.is_some();
            let mut changed = false;
            if let Some(drawn) = drawn
                && !self
                    .display
                    .scores
                    .as_ref()
                    .is_some_and(|(previous, body)| *previous == selection && body.same(&drawn))
            {
                self.display.scores = Some((selection, drawn));
                self.display.version += 1;
                changed = true;
            }
            return self.display.wait.update(pending, clock) || changed;
        }
        if self.tab == Tab::Plans {
            let plans = self.plan_read();
            let refused = self.plan_refused();
            let ready = (refused
                || (!plans.reading
                    && plans.result.is_some()
                    && plans.asked.is_some_and(|(span, _)| span == self.span)))
                && !self.quota.reading
                && self.quota.result.is_some();
            let mut changed = false;
            if ready {
                let selection = self.selection();
                if !self
                    .display
                    .plans
                    .as_ref()
                    .is_some_and(|(previous, body)| *previous == selection && body.same(self))
                {
                    self.display.plans = Some((
                        selection,
                        PlansBody {
                            plans: plans.clone(),
                            quota: self.quota.clone(),
                            quota_error: self.quota_latest_error().cloned(),
                            refused,
                        },
                    ));
                    self.display.version += 1;
                    changed = true;
                }
            }
            return self
                .display
                .wait
                .update(!ready && self.display.plans.is_some(), clock)
                || changed;
        }
        let Some(index) = spend_index(self.tab) else {
            self.reports.pin(&[]);
            return self.display.wait.update(false, clock);
        };
        let wanted = self.wanted();
        let ready = self.opening_reports_answered() && !self.reports.replacing(&wanted);
        let changed = if ready {
            let wanted = self.report_reads(wanted);
            let selection = self.selection();
            let previous = &mut self.display.spend[index];
            if previous.as_ref().is_some_and(|body| {
                body.selection == selection
                    && body.picked == self.picked
                    && self.reports.same_answers(&wanted, &body.reports)
            }) {
                false
            } else {
                *previous = Some(SpendBody {
                    selection,
                    reports: self.reports.drawn(&wanted),
                    picked: self.picked.clone(),
                    at_ms: now.timestamp_millis(),
                });
                if self
                    .picked
                    .as_ref()
                    .is_some_and(|pick| !self.targets(now).contains(pick))
                {
                    self.picked = None;
                    self.reveal = false;
                    if let Some(body) = &mut self.display.spend[index] {
                        body.picked = None;
                    }
                }
                self.reports.pin(&wanted);
                self.display.version += 1;
                true
            }
        } else {
            false
        };
        self.display
            .wait
            .update(!ready && self.display.spend[index].is_some(), clock)
            || changed
    }

    pub fn display_wake(&self, clock: Instant) -> Option<Duration> {
        self.display.wait.wake(clock)
    }

    pub(super) fn pause_neighbours(&mut self) {
        self.display.neighbours.pause();
    }

    pub(super) fn drawn_scores(&self) -> Option<scores::View<'_>> {
        Some(self.display.scores.as_ref()?.1.view())
    }

    pub(super) fn drawn_plans(&self) -> Option<&PlansBody> {
        Some(&self.display.plans.as_ref()?.1)
    }
}
