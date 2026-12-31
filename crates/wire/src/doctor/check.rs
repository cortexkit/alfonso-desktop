//! Read-only checks: headings come from the start event, not arrival order.

use serde::Deserialize;
use serde_json::Value;

use super::{EndEvent, Event, Line, Run, Start};
use super::{nullable, nullable_object, object, objects};

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct GroupHeading {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct FromModule {
    pub module: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct CheckStart {
    pub run_id: String,
    pub started_ms: u64,
    #[serde(deserialize_with = "nullable")]
    pub computer: Option<String>,
    #[serde(deserialize_with = "objects")]
    pub groups: Vec<GroupHeading>,
    #[serde(deserialize_with = "nullable_object")]
    pub from: Option<FromModule>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct FromResult {
    pub module: String,
    pub explained: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Counts {
    pub attention: u64,
    pub fine: u64,
    pub no_checks: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct CheckEnd {
    #[serde(deserialize_with = "object")]
    pub counts: Counts,
    pub ok: bool,
    #[serde(deserialize_with = "nullable_object")]
    pub from: Option<FromResult>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Advice {
    pub label: String,
    pub command: String,
}

words!(Section { Attention = "attention", Fine = "fine" });
words!(Severity { Error = "error", Warning = "warning", Info = "info" });
words!(FixClass { Safe = "safe", Risky = "risky" });

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct FixOffer {
    pub class: FixClass,
    pub needs_stop: bool,
    pub steps: Vec<String>,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub key: String,
    pub id: Option<String>,
    pub owner: Option<String>,
    pub section: Section,
    pub severity: Severity,
    pub sentence: String,
    pub detail: Option<String>,
    pub commands: Option<Vec<String>>,
    pub next: Option<Vec<Advice>>,
    pub fix: Option<FixOffer>,
    pub explains_from: Option<bool>,
    pub evidence: Option<Value>,
    pub(super) unreadable_fix: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoSelection {
    NoFix,
    RepeatedKey,
    UnknownClass,
    UnreadableFix,
}

impl Finding {
    pub fn selectable_fix(&self) -> Result<&FixOffer, NoSelection> {
        if self
            .key
            .rsplit_once('~')
            .and_then(|(_, suffix)| suffix.parse::<u64>().ok())
            .is_some_and(|n| n >= 2)
        {
            return Err(NoSelection::RepeatedKey);
        }
        if self.unreadable_fix {
            return Err(NoSelection::UnreadableFix);
        }
        let fix = self.fix.as_ref().ok_or(NoSelection::NoFix)?;
        if matches!(fix.class, FixClass::Other(_)) {
            return Err(NoSelection::UnknownClass);
        }
        if !fix.is_complete() || self.key.starts_with("ck/") || self.key.contains([',', '@']) {
            return Err(NoSelection::UnreadableFix);
        }
        Ok(fix)
    }
}

impl FixOffer {
    pub(super) fn is_complete(&self) -> bool {
        !self.steps.is_empty()
            && self.digest.strip_prefix("sha256:").is_some_and(|hex| {
                hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    }
}

words!(GroupOutcome {
    Checked = "checked", TimedOut = "timed_out", Failed = "failed", NoChecks = "no_checks", Skipped = "skipped",
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupEvent {
    Start,
    Finding(Box<Finding>),
    Summary {
        sentence: String,
    },
    End {
        outcome: GroupOutcome,
        sentence: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Check,
    After,
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupLine {
    pub group: String,
    pub phase: Phase,
    pub event: GroupEvent,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GroupStatus {
    #[default]
    Waiting,
    Running,
    Ended {
        outcome: GroupOutcome,
        sentence: Option<String>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub title: Option<String>,
    pub findings: Vec<Finding>,
    pub summaries: Vec<String>,
    pub status: GroupStatus,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReceivedFindings {
    pub attention: usize,
    pub fine: usize,
    pub has_error: bool,
}

/// A check's groups, also used when a fix reports only group events.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckGroups {
    pub groups: Vec<Group>,
}

impl CheckGroups {
    pub fn running_groups(&self) -> impl Iterator<Item = &Group> {
        self.groups
            .iter()
            .filter(|g| g.status == GroupStatus::Running)
    }

    pub fn received_findings(&self) -> ReceivedFindings {
        let mut received = ReceivedFindings::default();
        for finding in self.groups.iter().flat_map(|group| &group.findings) {
            match finding.section {
                Section::Attention => received.attention += 1,
                Section::Fine => received.fine += 1,
                Section::Other(_) => {}
            }
            received.has_error |= finding.severity == Severity::Error;
        }
        received
    }

    pub(super) fn set_headings(&mut self, headings: &[GroupHeading]) {
        let previous = std::mem::take(&mut self.groups);
        for heading in headings {
            self.group_mut(&heading.id).title = Some(heading.title.clone());
        }
        for mut group in previous {
            let slot = self.group_mut(&group.id);
            group.title = slot.title.take().or(group.title);
            *slot = group;
        }
    }

    pub fn sort_received(&mut self, headings: &[GroupHeading]) {
        self.groups.sort_by_key(|group| {
            headings
                .iter()
                .position(|heading| heading.id == group.id)
                .unwrap_or(usize::MAX)
        });
        for group in &mut self.groups {
            if group.title.is_none() {
                group.title = headings
                    .iter()
                    .find(|heading| heading.id == group.id)
                    .map(|heading| heading.title.clone());
            }
        }
    }

    fn group_mut(&mut self, id: &str) -> &mut Group {
        let index = self
            .groups
            .iter()
            .position(|group| group.id == id)
            .unwrap_or_else(|| {
                self.groups.push(Group {
                    id: id.to_owned(),
                    ..Group::default()
                });
                self.groups.len() - 1
            });
        &mut self.groups[index]
    }

    pub(super) fn apply(&mut self, line: GroupLine) {
        let group = self.group_mut(&line.group);
        match line.event {
            GroupEvent::Start => group.status = GroupStatus::Running,
            GroupEvent::Finding(finding) => group.findings.push(*finding),
            GroupEvent::Summary { sentence } => group.summaries.push(sentence),
            GroupEvent::End { outcome, sentence } => {
                group.status = GroupStatus::Ended { outcome, sentence }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckOutcome {
    NoErrorFinding,
    ErrorFinding,
    Refused,
    OtherExit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CheckState {
    pub run: Run<CheckOutcome>,
    pub start: Option<CheckStart>,
    pub groups: CheckGroups,
    pub report: Option<CheckEnd>,
}

impl CheckState {
    pub fn apply(&mut self, line: Line) {
        match self.run.observe(line) {
            Some(Event::Start(Start::Check(start))) => {
                self.groups.set_headings(&start.groups);
                self.start = Some(start);
            }
            Some(Event::Group(line)) if line.phase == Phase::Check => self.groups.apply(*line),
            Some(Event::End(EndEvent { exit_code, check })) => {
                self.report = check;
                self.run.end(
                    exit_code,
                    match exit_code {
                        0 => CheckOutcome::NoErrorFinding,
                        1 => CheckOutcome::ErrorFinding,
                        2 => CheckOutcome::Refused,
                        _ => CheckOutcome::OtherExit,
                    },
                );
            }
            _ => {}
        }
    }

    pub fn process_ended(&mut self, exit_code: Option<i32>) {
        self.run.process_ended(exit_code);
    }

    pub fn running_groups(&self) -> impl Iterator<Item = &Group> {
        self.groups
            .running_groups()
            .filter(|_| matches!(self.run.completion, super::Completion::Running))
    }
}
