//! The system prompt is the only approval. These events describe its result.

use serde::Deserialize;

use super::check::{CheckGroups, FixClass, GroupHeading, Phase};
use super::{Event, Line, Run};

words!(SkipReason {
    Gone = "gone", Changed = "changed", NoFix = "no_fix", RiskyNeedsForce = "risky_needs_force",
});
words!(FixResult {
    Fixed = "fixed", Refused = "refused", Failed = "failed", Changed = "changed", NoResult = "no_result",
});
words!(ConfirmOutcome {
    Approved = "approved", Declined = "declined", Cancelled = "cancelled", Unavailable = "unavailable",
});

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct PlanEntry {
    pub key: String,
    pub owner: String,
    pub class: FixClass,
    pub steps: Vec<String>,
    pub needs_stop: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfirmationEvent {
    Wait { prompt: String },
    Result { outcome: ConfirmOutcome },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Confirmation {
    #[default]
    NotRequested,
    Waiting {
        prompt: String,
    },
    Answered {
        prompt: Option<String>,
        outcome: ConfirmOutcome,
    },
}

impl Confirmation {
    pub(super) fn apply(&mut self, event: ConfirmationEvent) {
        *self = match event {
            ConfirmationEvent::Wait { prompt } => Self::Waiting { prompt },
            ConfirmationEvent::Result { outcome } => Self::Answered {
                prompt: match std::mem::take(self) {
                    Self::Waiting { prompt } => Some(prompt),
                    Self::Answered { prompt, .. } => prompt,
                    Self::NotRequested => None,
                },
                outcome,
            },
        };
    }

    pub(super) fn did_not_approve(&self) -> bool {
        matches!(
            self,
            Self::Answered {
                outcome: ConfirmOutcome::Declined
                    | ConfirmOutcome::Cancelled
                    | ConfirmOutcome::Unavailable,
                ..
            }
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixStep {
    pub sentence: String,
    pub count: Option<(u64, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FixEvent {
    Skipped {
        key: String,
        reason: SkipReason,
        sentence: String,
    },
    Plan {
        fixes: Vec<PlanEntry>,
    },
    Confirmation(ConfirmationEvent),
    Started {
        key: String,
    },
    Progress {
        key: String,
        step: FixStep,
    },
    Result {
        key: String,
        outcome: FixResult,
        sentence: String,
        part_sentence: Option<String>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FixStatus {
    #[default]
    Requested,
    Skipped {
        reason: SkipReason,
        sentence: String,
    },
    Planned,
    Started {
        step: Option<FixStep>,
    },
    Result {
        outcome: FixResult,
        sentence: String,
        part_sentence: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixRow {
    pub key: String,
    pub plan: Option<PlanEntry>,
    pub status: FixStatus,
}

/// Fixes from an assistant command have the same rows and confirmation as a
/// standalone fix, but no independent stream end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixProgress {
    pub rows: Vec<FixRow>,
    pub confirmation: Confirmation,
}

impl FixProgress {
    pub(super) fn apply(&mut self, event: FixEvent) {
        match event {
            FixEvent::Skipped {
                key,
                reason,
                sentence,
            } => {
                self.row(&key).status = FixStatus::Skipped { reason, sentence };
            }
            FixEvent::Plan { fixes } => {
                for plan in fixes {
                    let row = self.row(&plan.key);
                    row.status = FixStatus::Planned;
                    row.plan = Some(plan);
                }
            }
            FixEvent::Confirmation(event) => self.confirmation.apply(event),
            FixEvent::Started { key } => self.row(&key).status = FixStatus::Started { step: None },
            FixEvent::Progress { key, step } => {
                // Progress describes work already started; it never creates a row.
                if let Some(row) = self.rows.iter_mut().find(|row| row.key == key)
                    && let FixStatus::Started { step: current } = &mut row.status
                {
                    *current = Some(step);
                }
            }
            FixEvent::Result {
                key,
                outcome,
                sentence,
                part_sentence,
            } => {
                self.row(&key).status = FixStatus::Result {
                    outcome,
                    sentence,
                    part_sentence,
                };
            }
        }
    }

    fn row(&mut self, key: &str) -> &mut FixRow {
        let index = self
            .rows
            .iter()
            .position(|row| row.key == key)
            .unwrap_or_else(|| {
                self.rows.push(FixRow {
                    key: key.to_owned(),
                    plan: None,
                    status: FixStatus::Requested,
                });
                self.rows.len() - 1
            });
        &mut self.rows[index]
    }

    fn all_skipped(&self) -> bool {
        !self.rows.is_empty()
            && self
                .rows
                .iter()
                .all(|row| matches!(row.status, FixStatus::Skipped { .. }))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixOutcome {
    Fixed,
    Failed,
    NothingChanged,
    Refused,
    OtherExit,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FixState {
    pub run: Run<FixOutcome>,
    pub progress: FixProgress,
    pub after: Option<CheckGroups>,
    after_headings: Vec<GroupHeading>,
}

impl FixState {
    /// The caller knows the requested keys before stdout names their fates.
    /// Only give headings from an earlier check of this computer.
    pub fn new<'a>(
        requested_keys: impl IntoIterator<Item = &'a str>,
        after_headings: Vec<GroupHeading>,
    ) -> Self {
        let mut state = Self {
            after_headings,
            ..Self::default()
        };
        for key in requested_keys {
            state.progress.row(key);
        }
        state
    }

    pub fn apply(&mut self, line: Line) {
        match self.run.observe(line) {
            Some(Event::Fix {
                command_id: None,
                event,
            }) => self.progress.apply(event),
            Some(Event::Group(line)) if line.phase == Phase::After => {
                let after = self.after.get_or_insert_with(CheckGroups::default);
                after.apply(*line);
                after.sort_received(&self.after_headings);
            }
            Some(Event::End(end)) => self.run.end(
                end.exit_code,
                match end.exit_code {
                    0 => FixOutcome::Fixed,
                    1 => FixOutcome::Failed,
                    2 if self.progress.all_skipped()
                        || self.progress.confirmation.did_not_approve() =>
                    {
                        FixOutcome::NothingChanged
                    }
                    2 => FixOutcome::Refused,
                    _ => FixOutcome::OtherExit,
                },
            ),
            _ => {}
        }
    }

    pub fn process_ended(&mut self, exit_code: Option<i32>) {
        self.run.process_ended(exit_code);
    }
}
