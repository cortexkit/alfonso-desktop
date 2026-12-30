//! The interruption question follows one wait, not one report of it.

use crate::gate::Operation;
use crate::panes::update::Run;
use crate::setup::state::Part;
use crate::setup::waiting::{Waiting, Work};

#[cfg(test)]
mod tests;

pub const OPEN: &str = "Restart now…";
pub const RESTART: &str = "Restart now";
pub const RESTARTING: &str = "Restarting…";
pub const KEEP_WAITING: &str = "Keep waiting";
pub const FAILED: &str = "That didn’t work. The update goes on waiting.";
pub const COMMANDS: &str = "Commands that are already running go on, and their results come back. If a command waits for your approval, the Fonso has to ask again.";

const FRESH_MS: u64 = 30_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub run: String,
    pub part: String,
    pub module_id: String,
    pub seq: u64,
}

impl Key {
    pub fn operation(&self, attempt: u64) -> Operation {
        Operation::drain_now(&self.run, &self.part, &self.module_id, self.seq, attempt)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pressed {
    #[default]
    No,
    Restarting,
    Failed,
}

#[derive(Debug)]
pub struct Wait {
    seq: u64,
    report: Waiting,
    received_ms: u64,
    pressed: Pressed,
    attempt: u64,
}

impl Wait {
    pub(super) fn new(seq: u64, report: Waiting, received_ms: u64) -> Self {
        Self {
            seq,
            report,
            received_ms,
            pressed: Pressed::No,
            attempt: 0,
        }
    }

    pub(super) fn refresh(&mut self, report: Waiting, received_ms: u64) {
        self.report = report;
        self.received_ms = received_ms;
    }

    pub(super) fn report(&self) -> &Waiting {
        &self.report
    }

    pub fn key(&self, run: &str) -> Key {
        Key {
            run: run.into(),
            part: self.report.part.clone(),
            module_id: self.report.module_id.clone(),
            seq: self.seq,
        }
    }

    fn matches(&self, key: &Key) -> bool {
        self.seq == key.seq
            && self.report.part == key.part
            && self.report.module_id == key.module_id
    }

    pub fn pressed(&self) -> Pressed {
        self.pressed
    }

    pub fn attempt(&self) -> u64 {
        self.attempt
    }

    pub fn fresh(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.received_ms) <= FRESH_MS
    }

    pub fn expires_at(&self, now_ms: u64) -> Option<u64> {
        self.fresh(now_ms)
            .then(|| self.received_ms.saturating_add(FRESH_MS + 1))
    }

    pub fn can_press(&self, now_ms: u64) -> bool {
        self.fresh(now_ms) && self.pressed != Pressed::Restarting
    }

    fn count(&self, now_ms: u64) -> Option<u64> {
        let rows = self
            .report
            .waiting
            .as_ref()
            .filter(|rows| !rows.is_empty())?;
        self.fresh(now_ms)
            .then(|| (rows.len() as u64).saturating_add(self.report.more.unwrap_or(0)))
    }

    fn for_what(&self, now_ms: u64) -> String {
        match self.count(now_ms) {
            Some(1) => "1 run to finish its current step".into(),
            Some(n) => format!("{n} runs to finish their current steps"),
            None => "running work to finish its current step".into(),
        }
    }

    pub fn line(&self, now_ms: u64) -> String {
        format!("Waiting for {}", self.for_what(now_ms))
    }

    pub(super) fn outside_line(&self, name: &str, now_ms: u64) -> String {
        format!("{name} waits for {}", self.for_what(now_ms))
    }

    pub fn words(&self, now_ms: u64) -> Words {
        let lead = match self.count(now_ms) {
            Some(n) if n > 1 => format!(
                "{n} runs are in the middle of a step. What they have written in it gets lost, and they do that step again after the restart. Everything before it stays."
            ),
            one => {
                let subject = if one.is_some() {
                    "1 run"
                } else {
                    "Running work"
                };
                format!(
                    "{subject} is in the middle of a step. What it has written in it gets lost, and it does that step again after the restart. Everything before it stays."
                )
            }
        };
        let elapsed = now_ms.saturating_sub(self.received_ms) / 1000;
        let left = self.report.ends_in_ms.saturating_sub(elapsed * 1000);
        let rows: Vec<_> = self
            .report
            .waiting
            .iter()
            .flatten()
            .map(|row| row_words(row, elapsed))
            .collect();
        let more = self
            .report
            .more
            .filter(|&n| n > 0 && !rows.is_empty())
            .map(|n| format!("and {n} more"));
        let time = if left < 60_000 {
            "less than a minute".into()
        } else {
            unit(left.div_ceil(60_000), "minute")
        };
        let limit = format!("If you wait, the restart begins by itself in {time} at the latest.");
        Words {
            lead,
            rows,
            more,
            limit,
        }
    }

    /// Ask for a frame only at the next visible age or countdown boundary.
    pub fn words_at(&self, now_ms: u64) -> Option<u64> {
        let elapsed = now_ms.saturating_sub(self.received_ms) / 1000;
        let left = self.report.ends_in_ms.saturating_sub(elapsed * 1000);
        let next_limit = if left > 60_000 {
            Some((left - (left.div_ceil(60_000) - 1) * 60_000).div_ceil(1000))
        } else if left == 60_000 {
            Some(1)
        } else {
            None
        };
        let next_age = self.report.waiting.iter().flatten().map(|row| {
            let age = (row.since_ms / 1000).saturating_add(elapsed);
            if age < 60 { 1 } else { 60 - age % 60 }
        });
        next_age.chain(next_limit).min().map(|after| {
            self.received_ms
                .saturating_add(elapsed.saturating_add(after).saturating_mul(1000))
        })
    }
}

impl Run {
    pub fn drain_for(&self, part: &Part) -> Option<&Wait> {
        self.drains.iter().find(|wait| {
            wait.report.part == part.plan.component
                && part
                    .plan
                    .module_id
                    .as_ref()
                    .is_none_or(|id| id == &wait.report.module_id)
        })
    }

    pub fn drain(&self, key: &Key) -> Option<(&Part, &Wait)> {
        if self.over() || self.out_of_sight() || self.id() != Some(&key.run) {
            return None;
        }
        self.state.parts.iter().find_map(|part| {
            let wait = self.drain_for(part)?;
            wait.matches(key).then_some((part, wait))
        })
    }

    pub fn press_drain(&mut self, key: &Key, attempt: u64, now_ms: u64) -> bool {
        if !self
            .drain(key)
            .is_some_and(|(_, wait)| wait.attempt == attempt && wait.can_press(now_ms))
        {
            return false;
        }
        let wait = self
            .drains
            .iter_mut()
            .find(|wait| wait.matches(key))
            .unwrap();
        wait.pressed = Pressed::Restarting;
        wait.attempt += 1;
        true
    }

    pub fn drain_failed(&mut self, key: &Key, attempt: u64) -> bool {
        if self.id() != Some(&key.run) {
            return false;
        }
        let Some(wait) = self.drains.iter_mut().find(|wait| {
            wait.matches(key) && wait.attempt == attempt + 1 && wait.pressed == Pressed::Restarting
        }) else {
            return false;
        };
        wait.pressed = Pressed::Failed;
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Words {
    pub lead: String,
    pub rows: Vec<Row>,
    pub more: Option<String>,
    pub limit: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: &'static str,
    pub phase: &'static str,
    pub age: String,
}

fn unit(n: u64, unit: &str) -> String {
    let plural = if n == 1 { "" } else { "s" };
    format!("{n} {unit}{plural}")
}

fn row_words(row: &Work, elapsed: u64) -> Row {
    let kind = match row.kind.as_str() {
        "chat" => "Chat",
        "worker" => "Worker",
        "consultation" => "Review",
        "side_question" => "Side question",
        "automation" => "Automation",
        "summary" => "Summary",
        _ => "Other work",
    };
    let phase = match row.phase.as_deref() {
        Some("answer") => "writing a reply",
        Some("tool") => "running a tool",
        _ => "",
    };
    let seconds = (row.since_ms / 1000).saturating_add(elapsed);
    let age = if seconds < 60 {
        unit(seconds, "second")
    } else {
        unit(seconds / 60, "minute")
    };
    Row {
        kind,
        phase,
        age: format!("for {age}"),
    }
}
