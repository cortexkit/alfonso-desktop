//! Bounds on the reports and outstanding reads that can wait for a return.

use std::mem::{size_of, take};
use std::time::Duration;

use super::*;

const MAX_ANSWERS: usize = 12;
const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_HIDDEN_READS: usize = 2;

impl Reports {
    pub(in crate::analytics) fn hide(&mut self) {
        self.visible_tab = None;
        self.pinned.clear();
        self.select(&[]);
    }

    pub(in crate::analytics) fn pin(&mut self, keys: &[ReportKey]) {
        if self.pinned != keys {
            self.pinned = keys.to_vec();
            self.trim();
        }
    }

    pub(in crate::analytics) fn show(&mut self, tab: Tab, wanted: &[ReportKey]) {
        self.visible_tab = Some(tab);
        self.select(wanted);
    }

    /// Choices change before a poll and an outstanding answer can arrive in between.
    pub(in crate::analytics) fn selection_changed(&mut self, tab: Tab, wanted: &[ReportKey]) {
        if self.visible_tab.is_some() {
            self.show(tab, wanted);
        }
    }

    pub(in crate::analytics) fn is_visible(&self, key: &ReportKey) -> bool {
        self.wanted.contains(key)
    }

    fn select(&mut self, wanted: &[ReportKey]) {
        if self.wanted == wanted {
            return;
        }
        self.visit = self.visit.checked_add(1).expect("report visits exhausted");
        for key in wanted {
            if let Some(entry) = self.by.get_mut(key) {
                entry.last_used = self.visit;
                entry.revisited |= !self.wanted.contains(key);
            }
        }
        self.wanted = wanted.to_vec();
        self.trim();
    }

    pub(in crate::analytics) fn discard_other_calendars<Tz: TimeZone>(
        &mut self,
        now: DateTime<Tz>,
        zone: &str,
    ) {
        self.by.retain(|key, entry| {
            self.wanted.contains(key)
                || entry.calendar.as_ref().is_none_or(|calendar| {
                    let period = period(key, now.clone());
                    calendar.matches(period.start_day, period.grain, zone)
                })
        });
    }

    pub(super) fn trim(&mut self) {
        let mut hidden_reads = Vec::new();
        let mut hidden_answers = Vec::new();
        let (mut answers, mut bytes) = (0, 0usize);
        for (key, entry) in &mut self.by {
            // Headless window snapshots and tests load recorded replies without a live read calendar.
            if entry.calendar.is_none() {
                continue;
            }
            let wanted = self.wanted.contains(key);
            if let Some(answer) = &entry.answer {
                answers += 1;
                bytes = bytes.saturating_add(answer.bytes);
                if !wanted && !self.pinned.contains(key) {
                    hidden_answers.push(entry);
                    continue;
                }
            }
            if !wanted && let Some(ticket) = entry.pending.ticket() {
                hidden_reads.push((entry.last_used, ticket.issue, entry));
            }
        }
        hidden_answers.sort_unstable_by_key(|entry| entry.last_used);
        for entry in hidden_answers {
            if answers > MAX_ANSWERS || bytes > MAX_BYTES {
                bytes -= entry.answer.take().expect("retained answer").bytes;
                answers -= 1;
            }
            if let Some(ticket) = entry.pending.ticket() {
                hidden_reads.push((entry.last_used, ticket.issue, entry));
            }
        }
        hidden_reads.sort_unstable_by_key(|&(visit, issue, _)| (visit, issue));
        let excess = hidden_reads.len().saturating_sub(MAX_HIDDEN_READS);
        for (_, _, entry) in hidden_reads.into_iter().take(excess) {
            entry.pending = PendingRead::Idle;
            entry.asked = None;
        }
        self.by.retain(|key, entry| {
            entry.calendar.is_none()
                || self.wanted.contains(key)
                || self.pinned.contains(key)
                || entry.answer.is_some()
                || entry.pending.ticket().is_some()
        });
    }
}

impl Entry {
    pub(super) fn refresh_on_return(&mut self, clock: Instant) {
        // Long reports have no timer while shown. Only a return checks their age.
        if take(&mut self.revisited)
            && self.calendar.as_ref().is_some_and(|calendar| calendar.long)
            && self.error.is_none()
            && !self.too_large
            && matches!(self.pending, PendingRead::Idle)
            && self
                .answered
                .is_some_and(|at| clock.saturating_duration_since(at) >= REREAD)
        {
            self.asked = None;
        }
    }
}

/// Estimate the row storage once per answer, without serializing the report.
pub(super) fn report_bytes(report: &Report) -> usize {
    use crate::wire::analytics::report::{Row, Unit};
    report.rows.capacity() * size_of::<Row>()
        + report.totals.capacity() * size_of::<Amounts>()
        + report
            .rows
            .iter()
            .map(|row| {
                // Allow for the nodes that hold the groups and reason counts, in addition to the names.
                let groups = row.groups.len()
                    + row.unpriced_events_by_reason.len()
                    + row.unpriced_measurements_by_reason.len();
                groups * 64
                    + row
                        .groups
                        .values()
                        .flatten()
                        .map(String::capacity)
                        .sum::<usize>()
                    + row.amounts.units.capacity() * size_of::<Unit>()
            })
            .sum::<usize>()
}

pub(super) fn log_slow(ask: &ReportAsk, elapsed: Duration) {
    if elapsed <= Duration::from_secs(2) {
        return;
    }
    let tab = ask.tab.label().to_lowercase();
    let groups = if ask.key.groups.is_empty() {
        "no grouping".into()
    } else {
        ask.key
            .groups
            .iter()
            .map(|group| split_label(*group).to_lowercase())
            .collect::<Vec<_>>()
            .join(" × ")
    };
    let span = ask
        .key
        .span
        .quick_name()
        .unwrap_or("Custom range")
        .to_lowercase();
    let scope = match ask.request.scope() {
        Computers::This => "this computer",
        Computers::All => "all computers",
    };
    log_line!(
        "analytics: a report took {:.1} s ({tab}, {groups}, {span}, {scope})",
        elapsed.as_secs_f64()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_storage_evicts_the_oldest_answer_but_never_the_wanted_one() {
        use crate::wire::analytics::report::report;
        let at = chrono::Utc
            .with_ymd_and_hms(2026, 11, 20, 12, 0, 0)
            .unwrap();
        let clock = Instant::now();
        let example = report(fixture_bytes!("analytics-reads-v4/two-groupings.json")).unwrap();
        let mut reports = Reports::default();
        let held = Analytics::this_computer();
        let keys = [
            Grouping::Model,
            Grouping::Provider,
            Grouping::Workload,
            Grouping::Project,
        ]
        .map(|group| held.key(vec![group], false, RowUse::Totals));
        for (index, key) in keys.iter().enumerate() {
            reports.show(Tab::Explore, std::slice::from_ref(key));
            let ask = reports.begin_on(key, at, "UTC", clock, None).0.unwrap();
            let mut answer = example.clone();
            let bytes = if index < 3 { 12 } else { 33 } * 1024 * 1024;
            answer.rows[0]
                .groups
                .insert(Grouping::Model, Some("a".repeat(bytes)));
            reports
                .by
                .get_mut(key)
                .unwrap()
                .apply(&ask, Ok((answer, None)), true);
            reports.trim();
            assert!(reports.get(key).is_some());
            if index == 2 {
                assert!(reports.get(&keys[0]).is_none());
                assert!(reports.get(&keys[1]).is_some());
            }
        }
        assert!(keys[..3].iter().all(|key| reports.get(key).is_none()));
    }
}
