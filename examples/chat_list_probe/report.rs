//! Diagnostics contain counts, kinds and IDs, never words or daemon errors.

use std::time::Duration;

use alfonso_chat::transcript::Key;
use serde::Serialize;

use super::super::checks::{Checks, Snapshot};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Restart {
    MissingNotice,
    Silent,
    OtherLog,
    Ended,
    RouteDead,
    Refused,
    Failed,
    Return,
    Other,
}

impl Restart {
    pub fn from_log(line: &str) -> Option<Self> {
        match line {
            "chat list: a notice is missing, opening the watch again" => Some(Self::MissingNotice),
            "chat list: the watch is silent, opening the watch again" => Some(Self::Silent),
            "chat list: a read answers for another log, opening the watch again" => {
                Some(Self::OtherLog)
            }
            _ => None,
        }
    }
}

#[derive(Default, Serialize)]
pub struct Metrics {
    pub watches: usize,
    pub restarts: Vec<Restart>,
    pub notices: usize,
    pub bytes: usize,
    longest_working_gap_us: Option<u128>,
    longest_answer_us: Option<u128>,
    longest_apply_us: Option<u128>,
}

impl Metrics {
    pub fn travel(&mut self, time: Duration) {
        self.longest_answer_us = self.longest_answer_us.max(Some(time.as_micros()));
    }

    pub fn took(&mut self, time: Duration) {
        self.longest_apply_us = self.longest_apply_us.max(Some(time.as_micros()));
    }

    pub fn working_gap(&mut self, time: Duration) {
        self.longest_working_gap_us = self.longest_working_gap_us.max(Some(time.as_micros()));
    }
}

#[derive(Default, Serialize)]
pub struct Report {
    pub chat: Key,
    pub metrics: Metrics,
    pub checks: Checks,
    #[serde(skip)]
    pub list: Snapshot,
    pub list_unreadable: Option<&'static str>,
    pub back_entries: usize,
    pub back_incomplete: bool,
}

impl Report {
    pub fn verdict(&self) -> u8 {
        if self.list_unreadable.is_some() || self.back_incomplete {
            return 2;
        }
        u8::from(!self.checks.faults.is_empty())
    }

    pub fn print(&self) {
        fn time(us: Option<u128>) -> String {
            us.map_or_else(
                || "—".into(),
                |us| format!("{}.{:03} ms", us / 1000, us % 1000),
            )
        }
        let metrics = &self.metrics;
        println!("{}/{}:", self.chat.0, self.chat.1);
        println!(
            "  {} notices, {} bytes, {} watch open attempts",
            metrics.notices, metrics.bytes, metrics.watches
        );
        println!(
            "  {} watch reopens: {:?}",
            metrics.restarts.len(),
            metrics.restarts
        );
        println!(
            "  longest working gap: {}; answer: {}; take in: {}",
            time(metrics.longest_working_gap_us),
            time(metrics.longest_answer_us),
            time(metrics.longest_apply_us)
        );
        println!(
            "  {} entries read back{}; {} withdrawn; {} rewritten; {} list faults",
            self.back_entries,
            if self.back_incomplete {
                " (requested depth not reached)"
            } else {
                ""
            },
            self.checks.withdrawn,
            self.checks.rewrites.len(),
            self.checks.faults.len()
        );
        for fault in &self.checks.faults {
            println!(
                "    {:?}{}",
                fault.problem,
                fault
                    .kind
                    .map_or_else(String::new, |kind| format!(" ({kind:?})"))
            );
        }
        for rewrite in &self.checks.rewrites {
            println!(
                "    rewritten {:?}: {} → {} bytes",
                rewrite.kind, rewrite.before_bytes, rewrite.after_bytes
            );
        }
        if let Some(why) = self.list_unreadable {
            println!("  list not read: {why}");
        }
    }
}
