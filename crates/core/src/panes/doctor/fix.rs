//! What a fix may do, and the account of fixes attempted in one doctor's visit.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::doctor::check::{
    CheckGroups, CheckState, Finding, FixClass, Group, GroupHeading, Phase,
};
use crate::doctor::fix::{
    ConfirmOutcome, Confirmation, FixEvent, FixResult, FixRow, FixState, FixStatus, FixStep,
    SkipReason,
};
use crate::doctor::{Completion, Event, Line};
use crate::gate::{Gate, Operation, Press};
use crate::hold::Holds;

use super::{Body, CalledFrom, Card, Mark, Row, StartFailure, View, card, checking, group_results};

/// What the app says of a fix whose class is safe.
pub const SAFE_NOTE: &str = "Nothing of yours is deleted.";
pub const FIX_IT: &str = "Fix it";
pub const FIX_AGAIN: &str = "Fix it again";
pub const OUTCOMES_HEADING: &str = "WHAT THE FIXES DID";
pub const APPLY: &str = "Apply the fix";
pub const HOLD_APPLY: &str = "Hold to apply the fix";
pub const CANCEL: &str = "Cancel";
pub const BACK_TO_CHAT: &str = "Back to the chat";
pub const CHECK_DISABLED: &str = "Check again, disabled while a fix is running";
pub const HOLD: Duration = crate::hold::DURATION;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer(Finding);

impl Offer {
    pub fn new(finding: &Finding) -> Option<Self> {
        finding.selectable_fix().ok()?;
        Some(Self(finding.clone()))
    }

    pub fn finding(&self) -> &Finding {
        &self.0
    }

    fn plan(&self) -> &crate::doctor::check::FixOffer {
        self.0
            .selectable_fix()
            .expect("an offer has a selectable plan")
    }

    pub fn risky(&self) -> bool {
        self.plan().class == FixClass::Risky
    }

    pub fn operation(&self) -> Operation {
        Operation {
            kind: "doctor.fix",
            target: format!("{}@{}", self.0.key, self.plan().digest),
            choice: if self.risky() { "risky" } else { "safe" }.into(),
        }
    }

    pub fn arm(
        &self,
        control: &str,
        press: Press,
        holds: &mut Holds,
        gate: &mut Gate,
        now: Instant,
    ) -> Option<u64> {
        if !self.risky() || press == Press::Refused {
            return None;
        }
        holds.start(control, self.operation(), press, HOLD, gate, now)
    }

    /// The grey line beside the button: the fix's own first step, and for a
    /// safe fix what its class promises. The doctor's contract defines a safe
    /// fix as one that deletes or rewrites none of the person's data and
    /// widens no access, so the app may say so; a risky fix's steps say
    /// themselves what it can lose, and the app adds nothing to them.
    fn note(&self) -> String {
        let step = self.plan().steps[0].trim_end();
        if self.risky() {
            return step.to_owned();
        }
        let stop = if step.ends_with(['.', '!', '?']) {
            ""
        } else {
            "."
        };
        format!("{step}{stop} {SAFE_NOTE}")
    }

    fn action(&self, open: bool, disabled: bool, retry: bool) -> Action {
        if open && !disabled {
            Action::Steps {
                heading: "What the fix does",
                steps: self.plan().steps.clone(),
                risky: self.risky().then(|| {
                    let owner = self
                        .0
                        .owner
                        .as_deref()
                        .unwrap_or_else(|| self.0.key.split('/').next().unwrap_or(&self.0.key));
                    format!("{owner} marks this fix as risky.")
                }),
                apply: if self.risky() { HOLD_APPLY } else { APPLY },
                cancel: CANCEL,
                quiet: "This computer asks you to verify it\u{2019}s you.",
            }
        } else {
            Action::Offered {
                button: if retry { FIX_AGAIN } else { FIX_IT },
                spoken: match (disabled, retry) {
                    (true, true) => "Fix it again, disabled while a fix is running",
                    (true, false) => "Fix it, disabled while a fix is running",
                    (false, true) => FIX_AGAIN,
                    (false, false) => FIX_IT,
                },
                note: self.note(),
                disabled,
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Offered {
        button: &'static str,
        spoken: &'static str,
        note: String,
        disabled: bool,
    },
    Steps {
        heading: &'static str,
        steps: Vec<String>,
        risky: Option<String>,
        apply: &'static str,
        cancel: &'static str,
        quiet: &'static str,
    },
    Waiting {
        line: &'static str,
        quiet: &'static str,
        cancel: Option<&'static str>,
    },
    Applying {
        line: &'static str,
        step: Option<FixStep>,
    },
    Pending,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Fixed {
        at: i64,
        sentence: String,
        part_sentence: Option<String>,
    },
    Skipped(String),
    Quiet(String),
    Error(String),
}

impl Outcome {
    /// The line of a fixed finding, with `when` the window's words for a
    /// moment ([`crate::model::written_at`]).
    pub fn fixed_line(&self, when: impl FnOnce(i64) -> Option<String>) -> Option<String> {
        let Self::Fixed {
            at,
            sentence,
            part_sentence,
        } = self
        else {
            return None;
        };
        let sentence = part_sentence.as_deref().unwrap_or(sentence);
        Some(when(*at).map_or_else(
            || format!("Fixed. {sentence}"),
            |at| format!("Fixed at {at}. {sentence}"),
        ))
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct OutcomeCard {
    pub card: Card,
    pub outcome: Outcome,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Back {
    pub line: String,
    pub button: &'static str,
}

pub struct Panel {
    pub view: View,
    pub retained: Vec<OutcomeCard>,
    pub outcomes: HashMap<String, Outcome>,
    pub back: Option<Back>,
    pub actions: HashMap<String, Action>,
}

impl Panel {
    pub fn action(&self, key: &str) -> Option<&Action> {
        self.actions.get(key)
    }
}

pub fn key_hints(
    narrow: bool,
    results: bool,
    can_check: bool,
    action: Option<&Action>,
) -> Vec<(&'static [&'static str], &'static str)> {
    let mut hints = super::key_hints(narrow, results, can_check);
    if let Some(hint) = hints.iter_mut().find(|(keys, _)| *keys == ["Return"]) {
        hint.1 = match action {
            Some(Action::Steps { risky: Some(_), .. }) => HOLD_APPLY,
            Some(Action::Steps { .. }) => APPLY,
            _ => "Open or press",
        };
    }
    hints
}

pub fn escape_action(action: Option<&Action>) -> &'static str {
    match action {
        Some(Action::Steps { .. }) => "Close the steps",
        Some(Action::Waiting {
            cancel: Some(_), ..
        }) => "Cancel the fix",
        _ => super::BACK,
    }
}

/// The exit notification follows stdout. Until then no card may apply again,
/// even if the program has already printed the result or its end line.
#[derive(Debug)]
pub struct Run {
    pub state: FixState,
    pub selected: Offer,
    results_at: Vec<(String, i64)>,
    exit_observed: bool,
    pub ended_at: Option<i64>,
    pub cancel_requested: bool,
    pub exited: bool,
}

impl Run {
    pub fn new(selected: Offer, headings: Vec<GroupHeading>) -> Self {
        let state = FixState::new([selected.finding().key.as_str()], headings);
        Self {
            state,
            selected,
            results_at: Vec::new(),
            exit_observed: false,
            ended_at: None,
            cancel_requested: false,
            exited: false,
        }
    }

    pub fn apply(&mut self, line: Line, at: i64) -> bool {
        let event = line.as_ref().ok().map(|line| &line.event);
        let row = match event {
            Some(Event::Fix {
                command_id: None,
                event: FixEvent::Progress { key, .. },
            }) if key == &self.selected.finding().key => {
                Some((key.clone(), self.status(key).cloned()))
            }
            Some(Event::Fix {
                command_id: None,
                event:
                    FixEvent::Result { key, .. }
                    | FixEvent::Skipped { key, .. }
                    | FixEvent::Started { key },
            }) => Some((key.clone(), self.status(key).cloned())),
            _ => None,
        };
        let after = matches!(event, Some(Event::Group(line)) if line.phase == Phase::After)
            .then(|| self.state.after.clone());
        let waiting = self.waiting();
        let can_cancel = self.can_cancel();
        self.state.apply(line);
        let changed_row = row.is_some_and(|(key, old)| {
            let status = self.status(&key);
            let changed = old.as_ref() != status;
            if changed
                && matches!(
                    status,
                    Some(FixStatus::Result { .. } | FixStatus::Skipped { .. })
                )
            {
                self.results_at.retain(|(old, _)| old != &key);
                self.results_at.push((key, at));
            }
            changed
        });
        changed_row
            || after.is_some_and(|after| after != self.state.after)
            || waiting != self.waiting()
            || can_cancel != self.can_cancel()
    }

    fn status(&self, key: &str) -> Option<&FixStatus> {
        self.state
            .progress
            .rows
            .iter()
            .find(|row| row.key == key)
            .map(|row| &row.status)
    }

    fn waiting(&self) -> bool {
        matches!(
            self.state.progress.confirmation,
            Confirmation::Waiting { .. }
        )
    }

    pub fn exit(&mut self, code: Option<i32>, at: i64) {
        self.state.process_ended(code);
        self.ended_at = Some(at);
        self.exited = true;
    }

    pub fn can_cancel(&self) -> bool {
        !self.exited
            && !self.cancel_requested
            && matches!(self.state.run.completion, Completion::Running)
            && self.waiting()
    }
}

const CHANGED: &str = "The problem changed before the fix ran. Nothing was applied.";
const STOPPED: &str = "The fix stopped before it finished. Check again to see what changed.";
const STILL_THERE: &str = "The fix ran, but the check after it still finds this.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Retry {
    None,
    PriorOrCurrent,
    ChangedPlan,
    AfterCheck,
    ChangedPlanAfterCheck,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Retained {
    finding: Finding,
    fallback: Option<Offer>,
    outcome: Outcome,
    retry: Retry,
    checked_after: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Session {
    retained: Vec<Retained>,
    after: Option<(CheckGroups, i64)>,
    nested_fix_running: bool,
    warned_unknown_nested_result: bool,
}

fn find<'a>(groups: &'a CheckGroups, key: &str) -> Option<&'a Finding> {
    groups
        .groups
        .iter()
        .flat_map(|group| &group.findings)
        .find(|f| f.key == key)
}

impl Session {
    pub fn running(&self, direct: Option<&Run>) -> bool {
        direct.is_some_and(|run| !run.exited) || self.nested_fix_running
    }

    pub fn set_nested_fix_running(&mut self, running: bool) -> bool {
        std::mem::replace(&mut self.nested_fix_running, running) != running
    }

    pub fn observe_nested_result(
        &mut self,
        before: &CheckState,
        row: &FixRow,
        at: i64,
        warn_unknown: impl FnOnce(),
    ) -> bool {
        let groups = self
            .after
            .as_ref()
            .map_or(&before.groups, |(groups, _)| groups);
        let Some(finding) = self.find_held(groups, &row.key) else {
            if !std::mem::replace(&mut self.warned_unknown_nested_result, true) {
                warn_unknown();
            }
            return false;
        };
        result(finding, &row.status, at).is_some_and(|outcome| self.keep(outcome))
    }

    pub fn observe_nested_check(
        &mut self,
        before: &CheckState,
        mut groups: CheckGroups,
        at: i64,
    ) -> bool {
        if let Some(start) = &before.start {
            groups.sort_received(&start.groups);
        }
        let changed = self.keep_after_check(groups, at);
        self.refresh_retry_offers();
        changed
    }

    fn find_held<'a>(&'a self, groups: &'a CheckGroups, key: &str) -> Option<&'a Finding> {
        find(groups, key).or_else(|| {
            self.retained
                .iter()
                .find(|entry| entry.finding.key == key)
                .map(|entry| &entry.finding)
        })
    }

    fn keep(&mut self, outcome: Retained) -> bool {
        if self.retained.last() == Some(&outcome) {
            return false;
        }
        self.retained
            .retain(|entry| entry.finding.key != outcome.finding.key);
        self.retained.push(outcome);
        true
    }

    /// Commit direct results as their lines arrive, so a later assistant
    /// result can't be overwritten by drawing or finishing the older run.
    pub fn commit(&mut self, before: &CheckState, run: &mut Run) {
        self.observe(before, run);
        run.results_at.clear();
        run.exit_observed = run.exited;
    }

    pub fn known_finding_keys<'a>(
        &'a self,
        before: &'a CheckState,
    ) -> impl Iterator<Item = &'a str> {
        let groups = self
            .after
            .as_ref()
            .map_or(&before.groups, |(groups, _)| groups);
        groups
            .groups
            .iter()
            .flat_map(|group| &group.findings)
            .map(|finding| finding.key.as_str())
            .chain(self.retained.iter().map(|item| item.finding.key.as_str()))
    }

    pub fn offer(&self, before: &CheckState, key: &str) -> Option<Offer> {
        let groups = self
            .after
            .as_ref()
            .map_or(&before.groups, |(groups, _)| groups);
        let current = find(groups, key);
        if let Some(retained) = self.retained.iter().find(|item| item.finding.key == key) {
            return match retained.retry {
                Retry::None => None,
                Retry::AfterCheck if retained.checked_after => Offer::new(current?),
                Retry::AfterCheck => None,
                Retry::PriorOrCurrent => match current {
                    Some(current) => Offer::new(current),
                    None => retained.fallback.clone(),
                },
                Retry::ChangedPlanAfterCheck if !retained.checked_after => None,
                Retry::ChangedPlan | Retry::ChangedPlanAfterCheck => {
                    Offer::new(current?).filter(|offer| {
                        retained
                            .fallback
                            .as_ref()
                            .is_none_or(|old| old.operation() != offer.operation())
                    })
                }
            };
        }
        Offer::new(current?)
    }

    /// Keep the displayed offer with a result, even when the next check no
    /// longer mentions that key. A retry is still revalidated by the doctor.
    pub fn observe(&mut self, before: &CheckState, run: &Run) {
        let prior = self
            .after
            .as_ref()
            .map_or(&before.groups, |(groups, _)| groups);
        let mut outcomes = Vec::new();
        for (key, at) in &run.results_at {
            let Some(finding) = (if key == &run.selected.finding().key {
                Some(run.selected.finding())
            } else {
                self.find_held(prior, key)
            }) else {
                continue;
            };
            let Some(row) = run.state.progress.rows.iter().find(|row| &row.key == key) else {
                continue;
            };
            outcomes.extend(result(finding, &row.status, *at));
        }
        let observing_exit = run.exited && !run.exit_observed;
        if observing_exit {
            let key = &run.selected.finding().key;
            let reason = match &run.state.progress.confirmation {
                Confirmation::Answered {
                    outcome: ConfirmOutcome::Declined,
                    ..
                } => Some("You declined on this computer."),
                Confirmation::Answered {
                    outcome: ConfirmOutcome::Cancelled,
                    ..
                } => Some("You cancelled."),
                Confirmation::Answered {
                    outcome: ConfirmOutcome::Unavailable,
                    ..
                } => Some("This computer couldn’t ask you to verify it’s you."),
                _ => None,
            };
            let extra = if !matches!(run.state.run.completion, Completion::Ended { .. }) {
                Some((Outcome::Error(STOPPED.into()), Retry::None))
            } else if let Some(reason) = reason {
                Some((
                    Outcome::Quiet(format!("Nothing was changed. {reason}")),
                    Retry::PriorOrCurrent,
                ))
            } else {
                run.state
                    .run
                    .last_error
                    .as_ref()
                    .map(|error| (Outcome::Error(error.sentence.clone()), Retry::None))
            };
            if let Some((outcome, retry)) = extra {
                outcomes.retain(|entry| &entry.finding.key != key);
                outcomes.push(Retained {
                    finding: run.selected.finding().clone(),
                    fallback: Some(run.selected.clone()),
                    outcome,
                    retry,
                    checked_after: false,
                });
            }
        }
        for outcome in outcomes {
            self.keep(outcome);
        }
        if observing_exit
            && let (Some(groups), Some(at), Completion::Ended { .. }) =
                (&run.state.after, run.ended_at, &run.state.run.completion)
        {
            self.keep_after_check(groups.clone(), at);
        }
        if observing_exit {
            self.refresh_retry_offers();
        }
    }

    fn keep_after_check(&mut self, groups: CheckGroups, at: i64) -> bool {
        let after = (groups, at);
        let mut changed = self.after.as_ref() != Some(&after);
        if changed {
            self.after = Some(after);
        }
        // Every result held now is older than this check: both callers pass
        // a check once, at the moment it completes (the end of the window's
        // own fix run, or of the assistant's fix), and no second fix runs
        // meanwhile. So the check supersedes them all. A result taken after
        // this call starts unchecked, and waits for the next completed check.
        for retained in &mut self.retained {
            changed |= !std::mem::replace(&mut retained.checked_after, true);
        }
        changed
    }

    fn refresh_retry_offers(&mut self) {
        if let Some((groups, _)) = &self.after {
            for retained in &mut self.retained {
                if matches!(retained.retry, Retry::PriorOrCurrent)
                    && let Some(finding) = find(groups, &retained.finding.key)
                    && let Some(offer) = Offer::new(finding)
                {
                    retained.fallback = Some(offer);
                }
            }
        }
    }

    /// The doctor's panel, with `when` the window's words for a moment
    /// ([`crate::model::written_at`]).
    pub fn panel(&self, display: Display<'_>, when: impl Fn(i64) -> Option<String>) -> Panel {
        let Display {
            before,
            failed,
            from,
            checked_at,
            opened,
            run,
        } = display;
        let view = super::view(before, failed, from, checked_at);
        let running = self.running(run);
        let mut snapshot = None;
        if let Some(run) =
            run.filter(|run| !run.results_at.is_empty() || run.exited && !run.exit_observed)
        {
            let mut updated = self.clone();
            updated.observe(before, run);
            snapshot = Some(updated);
        }
        let session = snapshot.as_ref().unwrap_or(self);
        let mut panel = Panel {
            view,
            retained: Vec::new(),
            outcomes: HashMap::new(),
            back: None,
            actions: HashMap::new(),
        };
        if let Some(after) = run
            .filter(|run| !run.exited)
            .and_then(|run| run.state.after.as_ref())
        {
            set_status(&mut panel.view, before, Some("checking…".into()));
            let mut groups = Vec::new();
            if let Some(start) = &before.start {
                for heading in &start.groups {
                    groups.push(
                        after
                            .groups
                            .iter()
                            .find(|g| g.id == heading.id)
                            .cloned()
                            .unwrap_or_else(|| Group {
                                id: heading.id.clone(),
                                title: Some(heading.title.clone()),
                                ..Group::default()
                            }),
                    );
                }
            }
            groups.extend(
                after
                    .groups
                    .iter()
                    .filter(|g| !groups_id_in_start(before, &g.id))
                    .cloned(),
            );
            panel.view.body =
                Body::Checking(checking(&groups, groups.iter().any(|g| g.id == "modules")));
            return panel;
        }
        if let Some((after, at)) = &session.after {
            set_status(
                &mut panel.view,
                before,
                when(*at).map(|at| format!("checked at {at}")),
            );
            panel.view.body = Body::Results(group_results(after, None, from));
            if !running
                && let CalledFrom::RefusedMessage { alfonso, .. } = from
                && session
                    .retained
                    .iter()
                    .any(|entry| matches!(entry.outcome, Outcome::Fixed { .. }))
            {
                let ready = if after.received_findings().attention == 0 {
                    " It can be sent now."
                } else {
                    ""
                };
                panel.back = Some(Back {
                    line: format!("Your message to {alfonso} is still in its chat.{ready}"),
                    button: BACK_TO_CHAT,
                });
            }
        }
        let results = match &mut panel.view.body {
            Body::Results(results)
            | Body::CantRun {
                kept: Some(results),
                ..
            } => results,
            _ => return panel,
        };
        let action = |key: &str, retry| -> Option<Action> {
            if let Some(run) = run.filter(|run| !run.exited) {
                let status = run
                    .state
                    .progress
                    .rows
                    .iter()
                    .find(|row| row.key == key)
                    .map(|row| &row.status);
                match status {
                    Some(FixStatus::Started { step }) => {
                        let step = step
                            .as_ref()
                            .filter(|_| key == run.selected.finding().key)
                            .and_then(|step| {
                                Some(FixStep {
                                    sentence: part_words(&step.sentence)?,
                                    count: step.count,
                                })
                            });
                        return Some(Action::Applying {
                            line: "Applying the fix…",
                            step,
                        });
                    }
                    Some(FixStatus::Requested | FixStatus::Planned)
                        if key == run.selected.finding().key
                            && matches!(
                                run.state.progress.confirmation,
                                Confirmation::Waiting { .. }
                            ) =>
                    {
                        return Some(Action::Waiting {
                            line: crate::computer_check::waiting_with(
                                "Waiting for you to verify it\u{2019}s you.",
                            ),
                            quiet: "If you don’t see the prompt, look for it behind this window.",
                            cancel: run.can_cancel().then_some(CANCEL),
                        });
                    }
                    Some(FixStatus::Requested | FixStatus::Planned)
                        if key == run.selected.finding().key =>
                    {
                        return Some(Action::Pending);
                    }
                    _ => {}
                }
            }
            session
                .offer(before, key)
                .map(|offer| offer.action(opened == Some(key), running, retry))
        };
        let mut add_action = |card: &mut Card, suppress: bool, retry: bool| {
            if !suppress && let Some(action) = action(&card.key, retry) {
                card.fix_note = None;
                card.commands
                    .retain(|advice| advice.command != "ck doctor --fix");
                panel.actions.insert(card.key.clone(), action);
            }
        };
        for item in &session.retained {
            let terminal = matches!(item.outcome, Outcome::Fixed { .. });
            let skipped = matches!(item.outcome, Outcome::Skipped(_));
            let retry = matches!(item.outcome, Outcome::Error(_))
                || matches!(&item.outcome, Outcome::Quiet(words) if words == CHANGED);
            if let Some(listed) = results.rows.iter_mut().find_map(|row| match row {
                Row::Card(card) if card.key == item.finding.key => Some(card),
                _ => None,
            }) {
                listed.fix_note = None;
                if skipped {
                    listed.mark = Mark::Warning;
                }
                listed
                    .commands
                    .retain(|advice| advice.command != "ck doctor --fix");
                let still_there = terminal && item.checked_after;
                add_action(listed, terminal && !still_there, retry || still_there);
                let outcome = if still_there {
                    let words = match &item.outcome {
                        Outcome::Fixed {
                            part_sentence: Some(words),
                            ..
                        } => {
                            format!("{STILL_THERE} {words}")
                        }
                        _ => STILL_THERE.into(),
                    };
                    Outcome::Quiet(words)
                } else {
                    item.outcome.clone()
                };
                panel.outcomes.insert(listed.key.clone(), outcome);
                continue;
            }
            let mut card = card(&item.finding, from);
            if skipped {
                card.mark = Mark::Warning;
            }
            // A retained result is not advice to run the old command by hand.
            card.commands
                .retain(|advice| advice.command != "ck doctor --fix");
            card.fix_note = None;
            add_action(&mut card, terminal, retry);
            panel.retained.push(OutcomeCard {
                card,
                outcome: item.outcome.clone(),
            });
        }
        for row in &mut results.rows {
            if let Row::Card(card) = row
                && !panel.outcomes.contains_key(&card.key)
            {
                add_action(card, false, false);
            }
        }
        panel
    }
}

fn part_words(text: &str) -> Option<String> {
    // Test for visible content before invisible characters get rendered as codes.
    text.chars()
        .any(|c| !c.is_whitespace() && crate::visible_text::shows(c))
        .then(|| crate::visible_text::plain(text, false))
}

fn result(finding: &Finding, status: &FixStatus, at: i64) -> Option<Retained> {
    let (outcome, retry) = match status {
        FixStatus::Result {
            outcome: FixResult::Fixed,
            sentence,
            part_sentence,
        } => (
            Outcome::Fixed {
                at,
                sentence: sentence.clone(),
                part_sentence: part_sentence.as_deref().and_then(part_words),
            },
            Retry::AfterCheck,
        ),
        FixStatus::Result {
            outcome: FixResult::Refused | FixResult::Failed,
            sentence,
            part_sentence,
        } => (
            Outcome::Error(
                part_sentence
                    .as_deref()
                    .and_then(part_words)
                    .unwrap_or_else(|| sentence.clone()),
            ),
            Retry::PriorOrCurrent,
        ),
        FixStatus::Result {
            outcome: FixResult::NoResult,
            sentence,
            ..
        } => (Outcome::Error(sentence.clone()), Retry::PriorOrCurrent),
        FixStatus::Result {
            outcome: FixResult::Changed,
            ..
        } => (Outcome::Quiet(CHANGED.into()), Retry::ChangedPlan),
        FixStatus::Skipped {
            reason: SkipReason::Gone | SkipReason::NoFix,
            sentence,
        } => (Outcome::Skipped(sentence.clone()), Retry::AfterCheck),
        FixStatus::Skipped {
            reason: SkipReason::Changed,
            sentence,
        } => (
            Outcome::Skipped(sentence.clone()),
            Retry::ChangedPlanAfterCheck,
        ),
        FixStatus::Skipped {
            reason: SkipReason::RiskyNeedsForce,
            sentence,
        } => (Outcome::Skipped(sentence.clone()), Retry::PriorOrCurrent),
        _ => return None,
    };
    Some(Retained {
        finding: finding.clone(),
        fallback: Offer::new(finding),
        outcome,
        retry,
        checked_after: false,
    })
}

pub struct Display<'a> {
    pub before: &'a CheckState,
    pub failed: Option<StartFailure<'a>>,
    pub from: &'a CalledFrom,
    /// When the check ended, in the window's words.
    pub checked_at: Option<String>,
    pub opened: Option<&'a str>,
    pub run: Option<&'a Run>,
}

fn groups_id_in_start(before: &CheckState, id: &str) -> bool {
    before
        .start
        .as_ref()
        .is_some_and(|start| start.groups.iter().any(|group| group.id == id))
}

fn set_status(view: &mut View, before: &CheckState, status: Option<String>) {
    let computer = before
        .start
        .as_ref()
        .and_then(|start| start.computer.as_deref());
    view.quiet = match (computer, status) {
        (Some(computer), Some(status)) => Some(format!("{computer} · {status}")),
        (Some(computer), None) => Some(computer.into()),
        (None, status) => status,
    };
}

#[cfg(test)]
mod tests;
