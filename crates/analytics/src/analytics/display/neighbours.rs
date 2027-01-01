//! Read ahead only while the person has stopped changing views.

use super::*;
use crate::analytics::range::{Limits, Step};

const STILL: Duration = Duration::from_millis(400);
const SLOW: Duration = Duration::from_millis(1500);

#[derive(Default)]
pub(super) struct State {
    settled: Option<(u64, Instant)>,
    tried: HashSet<spend::ReportKey>,
    reading: Option<spend::ReportAsk>,
}

impl State {
    pub(super) fn pause(&mut self) {
        self.settled = None;
        self.tried.clear();
    }
}

impl Analytics {
    /// Ask for one missing neighbouring report. Foreground reads are planned
    /// first and can be dispatched even if a background answer is still coming.
    pub fn read_neighbour<Tz: TimeZone>(
        &mut self,
        now: DateTime<Tz>,
        zone: &str,
        clock: Instant,
        epoch: u64,
    ) -> (Option<spend::ReportAsk>, Option<Duration>) {
        let Some(index) = spend_index(self.tab) else {
            self.pause_neighbours();
            return (None, None);
        };
        let Some(body) = &self.display.spend[index] else {
            return (None, None);
        };
        if self.waiting().pending() || body.selection != self.selection() {
            self.pause_neighbours();
            return (None, None);
        }
        let scope = self.shared_credit_history();
        let limits = Limits {
            today: now.date_naive(),
            earliest: self.first_recorded_day(&now.timezone()),
        };
        let wanted = self.wanted();
        if self
            .reports
            .last_visible_read()
            .is_some_and(|time| time > SLOW)
        {
            return (None, None);
        }
        let state = &mut self.display.neighbours;
        let version = self.display.version;
        if !matches!(state.settled, Some((prior, _)) if prior == version) {
            state.settled = Some((version, clock));
            state.tried.clear();
        }
        let elapsed = clock.saturating_duration_since(state.settled.expect("settled view").1);
        if elapsed < STILL {
            return (None, Some(STILL - elapsed));
        }
        if state
            .reading
            .as_ref()
            .is_some_and(|ask| self.reports.in_flight(ask))
        {
            return (None, None);
        }
        state.reading = None;
        for span in [Step::Earlier, Step::Later]
            .into_iter()
            .filter_map(|step| self.span.stepped(step, limits))
        {
            for mut key in wanted.iter().cloned() {
                key.span = span;
                if self.tab == Tab::Explore {
                    key = self.reports.pair_key(key);
                }
                if self.reports.get(&key).is_some() || !state.tried.insert(key.clone()) {
                    continue;
                }
                let (ask, _) = self
                    .reports
                    .begin_on(&key, now.clone(), zone, clock, Some(epoch));
                if let Some(mut ask) = ask {
                    ask.request = ask.request.with_shared_credit_history(scope);
                    state.reading = Some(ask.clone());
                    return (Some(ask), None);
                }
            }
        }
        (None, None)
    }
}
