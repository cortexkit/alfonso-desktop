//! The doctor's words, grouping, and keyboard stops, without a window.
//!
//! A moment the doctor names (when a message was refused, when a check
//! ended, when a fix was made) comes in as the words the window says it in,
//! [`crate::model::written_at`] for the window's clock: the time alone
//! today and with its day before that, since a refused message can be days
//! old.

use crate::doctor::Completion;
use crate::doctor::check::{
    Advice, CheckEnd, CheckGroups, CheckOutcome, CheckState, Finding, FixClass, Group,
    GroupOutcome, GroupStatus, NoSelection, Section, Severity,
};
use crate::visible_text;

pub mod fix;
pub mod talk;

#[cfg(test)]
mod tests;

pub const TITLE: &str = "The doctor";
pub const CHECK_AGAIN: &str = "Check again";
pub const BACK: &str = "Back to Alfonso";
pub const TALK: &str = "TALK WITH THE DOCTOR";
pub const TABS: [&str; 2] = ["What the doctor found", "Talk with the doctor"];
pub const REPORT: &str = "A report holds what the doctor found, with names and paths taken out.";

pub fn key_hints(
    narrow: bool,
    results: bool,
    can_check: bool,
) -> Vec<(&'static [&'static str], &'static str)> {
    let mut hints: Vec<(&[&str], &str)> = vec![(&["Tab", "Shift+Tab"], "Focus controls")];
    if narrow {
        hints.push((&["←", "→"], "Switch tabs"));
    }
    if results {
        hints.extend([
            (&["↑", "↓"][..], "Move through findings"),
            (&["Return"][..], "Open or press"),
        ]);
    }
    if can_check {
        hints.push((&["r"], CHECK_AGAIN));
    }
    hints
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CalledFrom {
    #[default]
    CommandList,
    RefusedMessage {
        alfonso: String,
        /// When this computer refused the message, in words.
        at: Option<String>,
    },
    CantReach,
    DamagedRead {
        page: &'static str,
    },
}

impl CalledFrom {
    fn line(&self) -> Option<String> {
        match self {
            Self::CommandList => None,
            Self::RefusedMessage {
                alfonso,
                at: Some(at),
            } => Some(format!(
                "Called from your message to {alfonso}, which this computer refused at {at}."
            )),
            Self::RefusedMessage { alfonso, at: None } => Some(format!(
                "Called from your message to {alfonso}, which this computer refused."
            )),
            Self::CantReach => Some(
                "Called from the notice that Alfonso can’t reach CortexKit on this computer."
                    .into(),
            ),
            Self::DamagedRead { page } => Some(format!("Called from {page}.")),
        }
    }

    fn explanation(&self) -> Option<String> {
        match self {
            Self::CommandList => None,
            Self::RefusedMessage { alfonso, .. } => Some(format!(
                "This is why your message to {alfonso} was refused."
            )),
            Self::CantReach => Some("This is why Alfonso shows nothing.".into()),
            Self::DamagedRead { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Waiting,
    Checking,
    Fine,
    Warning,
    Error,
    Info,
    NotChecked,
}

impl Mark {
    pub fn label(self, words: &str) -> String {
        let mark = match self {
            Self::Waiting => "Waiting",
            Self::Checking => "Checking",
            Self::Fine => "Fine",
            Self::Warning | Self::Error | Self::Info => "Needs attention",
            Self::NotChecked => "Not checked",
        };
        format!("{mark}: {words}")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct GroupRow {
    pub id: String,
    pub title: String,
    pub mark: Mark,
    pub progress: Option<String>,
    pub quiet: Option<String>,
    pub failures: Vec<GroupRow>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Card {
    pub key: String,
    pub mark: Mark,
    pub sentence: String,
    pub detail: Option<String>,
    pub explanation: Option<String>,
    pub steps: Vec<String>,
    pub commands: Vec<Advice>,
    // The class is present only when the reader can build a safe selection.
    pub fix_class: Option<FixClass>,
    pub fix_note: Option<String>,
}

impl Card {
    pub fn terminal_instruction(&self) -> Option<&'static str> {
        match self.steps.len() {
            0 => None,
            1 => Some("Run this in a terminal:"),
            _ => Some("Run these in a terminal, one after the other:"),
        }
    }
}

pub fn command_copyable(value: &str) -> bool {
    visible_text::plain(value, false) == value
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    Fine,
    NoChecks,
    NotChecked,
}

impl Fold {
    pub const fn title(self) -> &'static str {
        match self {
            Self::Fine => "Fine",
            Self::NoChecks => "No checks yet",
            Self::NotChecked => "Not checked",
        }
    }

    pub fn spoken(self, words: &str) -> String {
        match self {
            Self::Fine => Mark::Fine,
            Self::NoChecks | Self::NotChecked => Mark::NotChecked,
        }
        .label(words)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct FoldRow {
    pub kind: Fold,
    pub quiet: String,
    pub lines: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Row {
    Card(Card),
    Fold(FoldRow),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Results {
    pub count: String,
    pub rows: Vec<Row>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Notice {
    pub sentence: String,
    pub paths: Vec<String>,
    pub command: Option<Advice>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Body {
    Checking(Vec<GroupRow>),
    Results(Results),
    CantRun {
        notice: Notice,
        kept: Option<Results>,
    },
}

impl Body {
    pub const fn heading(&self) -> Option<&'static str> {
        match self {
            Self::Checking(_) => Some("THE DOCTOR IS CHECKING THIS COMPUTER"),
            Self::Results(_) | Self::CantRun { kept: Some(_), .. } => Some("WHAT THE DOCTOR FOUND"),
            Self::CantRun { kept: None, .. } => None,
        }
    }

    pub const fn results(&self) -> Option<&Results> {
        match self {
            Self::Results(results)
            | Self::CantRun {
                kept: Some(results),
                ..
            } => Some(results),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct View {
    pub quiet: Option<String>,
    pub called_from: Option<String>,
    pub body: Body,
}

/// What the app says when the installed `ck` isn't where it looks, and when
/// it is but the system wouldn't start it.
pub const NOT_FOUND: &str =
    "CortexKit’s ck program isn’t on this computer where Alfonso looks for it.";
pub const CANT_START: &str = "CortexKit’s ck program is on this computer but couldn’t be started.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartFailure<'a> {
    /// The searched paths, even when no path was available.
    NotFound(&'a [String]),
    /// The first installed candidate could not be started by the system.
    CantStart(&'a str),
}

/// Use the local time when the window received `ck doctor`'s end event,
/// not the program's start time, to say when the check finished: the
/// window gives it in words, `checked_at`.
pub fn view(
    state: &CheckState,
    start_failure: Option<StartFailure<'_>>,
    from: &CalledFrom,
    checked_at: Option<String>,
) -> View {
    let computer = state
        .start
        .as_ref()
        .and_then(|start| start.computer.as_deref());
    let completion = &state.run.completion;
    let running = start_failure.is_none() && matches!(completion, Completion::Running);
    let checked = start_failure.is_none()
        && matches!(
            completion,
            Completion::Ended {
                exit_code: 0 | 1,
                ..
            }
        );
    let status = if running {
        Some("checking…".to_owned())
    } else if checked {
        checked_at.map(|at| format!("checked at {at}"))
    } else {
        None
    };
    let quiet = match (computer, status) {
        (Some(computer), Some(status)) => Some(format!("{computer} · {status}")),
        (None, status) => status,
        (Some(computer), None) => Some(computer.into()),
    };
    let groups = &state.groups.groups;
    let body = match (start_failure, completion) {
        (Some(StartFailure::NotFound(paths)), _) => Body::CantRun {
            notice: Notice {
                sentence: NOT_FOUND.into(),
                paths: paths.to_vec(),
                command: None,
            },
            kept: None,
        },
        (Some(StartFailure::CantStart(path)), _) => Body::CantRun {
            notice: Notice {
                sentence: CANT_START.into(),
                paths: vec![path.into()],
                command: None,
            },
            kept: None,
        },
        (None, Completion::Running) => Body::Checking(checking(
            groups,
            state
                .start
                .as_ref()
                .is_some_and(|start| start.groups.iter().any(|g| g.id == "modules")),
        )),
        (None, Completion::TooOld) => Body::CantRun {
            notice: Notice {
                sentence: "The doctor needs a newer CortexKit.".into(),
                paths: Vec::new(),
                command: Some(Advice {
                    label: String::new(),
                    command: "ck upgrade".into(),
                }),
            },
            kept: None,
        },
        (
            None,
            Completion::Ended {
                outcome: CheckOutcome::Refused,
                ..
            },
        ) if state.run.last_error.is_some() => {
            cant_run(&state.run.last_error.as_ref().unwrap().sentence, None)
        }
        (None, _) if checked => Body::Results(results(state, from)),
        (None, _) => {
            let results = results(state, from);
            let kept = (!results.rows.is_empty()).then_some(results);
            cant_run("The doctor stopped before it finished.", kept)
        }
    };
    View {
        quiet,
        called_from: from.line(),
        body,
    }
}

fn cant_run(sentence: &str, kept: Option<Results>) -> Body {
    Body::CantRun {
        notice: Notice {
            sentence: sentence.into(),
            paths: Vec::new(),
            command: None,
        },
        kept,
    }
}

fn is_module(group: &Group) -> bool {
    group.id.starts_with("module:")
}

fn title(group: &Group) -> &str {
    group.title.as_deref().unwrap_or("Other parts")
}

fn attention(group: &Group) -> bool {
    group
        .findings
        .iter()
        .any(|finding| finding.section == Section::Attention)
}

fn group_row(group: &Group) -> GroupRow {
    let (mark, ending) = match &group.status {
        GroupStatus::Ended {
            outcome: GroupOutcome::Failed | GroupOutcome::TimedOut,
            sentence,
        } => (Mark::Warning, sentence.as_ref()),
        _ if attention(group) => (Mark::Warning, None),
        GroupStatus::Waiting => (Mark::Waiting, None),
        GroupStatus::Running => (Mark::Checking, None),
        GroupStatus::Ended {
            outcome: GroupOutcome::Checked,
            ..
        } => (Mark::Fine, None),
        GroupStatus::Ended { .. } => (Mark::NotChecked, None),
    };
    GroupRow {
        id: group.id.clone(),
        title: title(group).into(),
        mark,
        progress: None,
        quiet: ending.or_else(|| group.summaries.last()).cloned(),
        failures: Vec::new(),
    }
}

fn checking(groups: &[Group], anchored_modules: bool) -> Vec<GroupRow> {
    let modules = groups
        .iter()
        .filter(|group| is_module(group))
        .collect::<Vec<_>>();
    let parent = groups.iter().find(|group| group.id == "modules");
    let mut folded = false;
    let mut rows = Vec::new();
    for group in groups {
        if !folded && (group.id == "modules" || (!anchored_modules && is_module(group))) {
            let mut row = parent.map_or_else(
                || GroupRow {
                    id: "modules".into(),
                    title: "Other parts".into(),
                    mark: Mark::Waiting,
                    progress: None,
                    quiet: None,
                    failures: Vec::new(),
                },
                group_row,
            );
            let ended = modules
                .iter()
                .filter(|group| matches!(group.status, GroupStatus::Ended { .. }))
                .count();
            if !modules.is_empty() {
                row.progress = Some(format!("{ended} of {}", modules.len()));
                if modules.iter().any(|group| attention(group)) {
                    row.mark = Mark::Warning;
                } else if parent.is_none() && ended == modules.len() {
                    row.mark = if modules.iter().any(|group| {
                        matches!(
                            group.status,
                            GroupStatus::Ended {
                                outcome: GroupOutcome::Checked,
                                ..
                            }
                        )
                    }) {
                        Mark::Fine
                    } else {
                        Mark::NotChecked
                    };
                } else if parent.is_none()
                    && modules
                        .iter()
                        .any(|group| group.status != GroupStatus::Waiting)
                {
                    row.mark = Mark::Checking;
                }
            }
            row.failures = modules
                .iter()
                .filter(|group| {
                    matches!(
                        group.status,
                        GroupStatus::Ended {
                            outcome: GroupOutcome::Failed | GroupOutcome::TimedOut,
                            ..
                        }
                    )
                })
                .map(|group| group_row(group))
                .collect();
            rows.push(row);
            folded = true;
        } else if group.id != "modules" && !is_module(group) {
            rows.push(group_row(group));
        }
    }
    rows
}

fn card(finding: &Finding, from: &CalledFrom) -> Card {
    let (fix_class, fix_note) = match finding.selectable_fix() {
        Ok(fix) => (Some(fix.class.clone()), fix.steps.first().cloned()),
        Err(NoSelection::UnknownClass | NoSelection::UnreadableFix) => {
            (None, Some("This fix needs a newer Alfonso.".into()))
        }
        Err(NoSelection::NoFix | NoSelection::RepeatedKey) => (None, None),
    };
    Card {
        key: finding.key.clone(),
        mark: match finding.severity {
            Severity::Error => Mark::Error,
            Severity::Warning => Mark::Warning,
            Severity::Info | Severity::Other(_) => Mark::Info,
        },
        sentence: visible_text::plain(&finding.sentence, false),
        detail: finding
            .detail
            .as_ref()
            .map(|text| visible_text::plain(text, true)),
        explanation: if finding.explains_from == Some(true) {
            from.explanation()
        } else {
            None
        },
        steps: finding.commands.clone().unwrap_or_default(),
        commands: finding.next.clone().unwrap_or_default(),
        fix_class,
        fix_note,
    }
}

fn results(state: &CheckState, from: &CalledFrom) -> Results {
    group_results(&state.groups, state.report.as_ref(), from)
}

fn group_results(groups: &CheckGroups, report: Option<&CheckEnd>, from: &CalledFrom) -> Results {
    let groups = &groups.groups;
    let findings = || groups.iter().flat_map(|group| &group.findings);
    let mut rows: Vec<_> = findings()
        .filter(|f| f.section == Section::Attention)
        .map(|f| Row::Card(card(f, from)))
        .collect();
    let attention = report.map_or(rows.len() as u64, |r| r.counts.attention);
    let count = match attention {
        0 => "Nothing needs attention".into(),
        1 => "1 thing needs attention".into(),
        n => format!("{n} things need attention"),
    };

    let summaries: Vec<_> = groups
        .iter()
        .flat_map(|group| group.summaries.iter().cloned())
        .collect();
    // A summary is a few words with no full stop ("CortexKit service running"), so the
    // closed line sets them apart with the dot the app's other lines use.
    let quiet = summaries.join(" \u{b7} ");
    let lines: Vec<_> = summaries
        .into_iter()
        .chain(
            findings()
                .filter(|f| f.section != Section::Attention)
                .map(|f| f.sentence.clone()),
        )
        .collect();
    if !lines.is_empty() {
        rows.push(Row::Fold(FoldRow {
            kind: Fold::Fine,
            quiet,
            lines,
        }));
    }

    let mut no_checks = Vec::new();
    let mut not_checked = Vec::new();
    for group in groups {
        if let GroupStatus::Ended { outcome, sentence } = &group.status {
            match outcome {
                GroupOutcome::NoChecks => no_checks.push(title(group).to_owned()),
                GroupOutcome::Failed | GroupOutcome::TimedOut | GroupOutcome::Skipped => {
                    not_checked.push(sentence.clone().unwrap_or_else(|| title(group).into()))
                }
                _ => {}
            }
        }
    }
    let n = report.map_or(no_checks.len() as u64, |r| r.counts.no_checks);
    if n > 0 {
        rows.push(Row::Fold(FoldRow {
            kind: Fold::NoChecks,
            quiet: if n == 1 {
                "1 part of CortexKit has no checks of its own yet.".into()
            } else {
                format!("{n} parts of CortexKit have no checks of their own yet.")
            },
            lines: no_checks,
        }));
    }
    if !not_checked.is_empty() {
        rows.push(Row::Fold(FoldRow {
            kind: Fold::NotChecked,
            quiet: if not_checked.len() == 1 {
                "1 part couldn’t be checked.".into()
            } else {
                format!("{} parts couldn’t be checked.", not_checked.len())
            },
            lines: not_checked,
        }));
    }
    Results { count, rows }
}

/// Start at the nearest end when no row is picked, and stop at either edge.
pub fn step(picked: Option<usize>, len: usize, down: bool) -> Option<usize> {
    let last = len.checked_sub(1)?;
    Some(match picked.filter(|&i| i <= last) {
        Some(i) if down => (i + 1).min(last),
        Some(i) => i.saturating_sub(1),
        None if down => 0,
        None => last,
    })
}
