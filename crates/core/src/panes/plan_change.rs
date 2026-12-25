//! What the plan-change view shows: the mark that a newer plan waits for an
//! Alfonso, the dialog of what changed in it, and the words around Apply now
//! and the choice beside it to apply at the runner's next context reduction.
//!
//! The mark and the line in the Alfonso pane come from the fleet row's
//! `plan` ([`Waiting`]); the dialog's body from `runner_head.pending_changes`
//! ([`Pending`]); the foot from the same reply, whether the Alfonso is in a
//! turn, and what Apply now (`runner_head.flush`) answered.

use std::fmt::Write as _;

use crate::clock::Zone;
use crate::model::written_at;
use crate::unified_diff::{self, DiffLine, Hunk};
use crate::wire::head_model::Selection;
use crate::wire::health::ModuleNames;
use crate::wire::model_names::Names;
use crate::wire::plan_change::{
    Applies, ApplyMode, Flushed, NotApplied, Outcome, Pending, ToolChange, Waiting, When,
};

#[cfg(test)]
mod tests;

/// The mark's words in the message box.
pub const MARK: &str = "New plan";
/// The dialog's width, in points; a narrow window takes less.
pub const WIDTH: f32 = 720.;
/// The head's button that opens what the model sees now.
pub const SEE_NOW: &str = "What it sees now";
/// The headings over the body's parts.
pub const MODEL: &str = "Model";
pub const TOOLS: &str = "Tools";
pub const INSTRUCTIONS: &str = "Instructions";
/// The foot's button, before and while it is sent.
pub const APPLY: &str = "Apply now";
pub const APPLYING: &str = "Applying…";
/// The button beside Apply now, offered while the runner can apply the plan
/// at its next context reduction, before and while it is sent.
pub const NEXT_VIEW: &str = "Apply on next context reduction";
pub const SCHEDULING: &str = "Scheduling…";
/// The dialog footer's button once the plan is scheduled or nothing waits.
pub const CLOSE: &str = "Close";
/// The key hints the foot shows.
pub const ROW_HINT: &str = "Row";
pub const OPEN_HINT: &str = "Open";
/// What the body says while the read is under way.
pub const READING: &str = "Reading…";
/// A changed item larger than Prefrontal keeps, so it has no diff.
pub const TOO_LONG: &str = "Changed; too long to show here";
/// The last line of a diff Prefrontal cut short.
pub const CUT: &str = "The rest is too long to show.";
/// The title of instructions whose module Prefrontal doesn't name.
const NO_MODULE: &str = "Instructions";
const INTERNAL_ONLY: &str = "Only internal details change; nothing the model sees.";

/// A press belongs to one fleet row, even if its window closes before the
/// reply. A receipt bridges the gap until the watch replaces that row.
pub struct Submission {
    pub plan: Waiting,
    pub state: Apply,
    /// Scheduling can advance the generation beyond the one in the review.
    pub through: Option<u64>,
}

impl Submission {
    pub fn holds(&self, plan: &Waiting) -> bool {
        if self.state.sending() {
            return true;
        }
        match (
            self.through.max(self.plan.pending_generation),
            plan.pending_generation,
        ) {
            (Some(through), Some(current)) => current <= through,
            _ => self.plan == *plan,
        }
    }
}

pub fn offered(plan: &Waiting, submission: Option<&Submission>) -> bool {
    !plan.scheduled() && !submission.is_some_and(|sent| sent.holds(plan))
}

/// Both the dialog and its shortcut use this decision. The fleet may have
/// moved on before the read returns, or the read can be ahead of the watch.
pub fn reviewed(
    original: &Waiting,
    current: Option<&Waiting>,
    detail: &Pending,
    submission: Option<&Submission>,
    working: bool,
) -> Apply {
    let Some(current) = current else {
        return Apply::Failed(NotApplied::Changed);
    };
    if !detail.pending {
        return Apply::NothingWaited;
    }
    if detail.scheduled()
        || current.scheduled() && current.pending_generation == original.pending_generation
    {
        return Apply::Queued {
            after_turn: working,
        };
    }
    if !same_plan(original, current)
        || detail.pending_generation.is_none()
        || current
            .pending_generation
            .is_some_and(|generation| detail.pending_generation != Some(generation))
    {
        return Apply::Failed(NotApplied::Changed);
    }
    if let Some(sent) = submission.filter(|sent| sent.holds(current)) {
        return sent.state.clone();
    }
    if detail.waits_for_next_view() || current.apply_mode == Some(ApplyMode::NextView) {
        return Apply::AtNextView;
    }
    Apply::Ready
}

/// Whether the fleet row `current` still names the plan reviewed as
/// `original`. Setting a plan to apply at the next context reduction
/// changes only its mode on the row, so a row in that mode, of the same
/// generation, is the same plan.
fn same_plan(original: &Waiting, current: &Waiting) -> bool {
    current == original
        || current.apply_mode == Some(ApplyMode::NextView)
            && current.pending_generation.is_some()
            && Waiting {
                apply_mode: original.apply_mode,
                applies: original.applies.clone(),
                ..current.clone()
            } == *original
}

/// The detail read can be the first report of a plan scheduled elsewhere.
/// Only bridge the matching row: a late read must never hide a new choice.
pub fn scheduled_read(
    original: &Waiting,
    current: &Waiting,
    detail: &Pending,
) -> Option<Submission> {
    if !detail.scheduled()
        || original != current
        || current
            .pending_generation
            .is_some_and(|generation| detail.pending_generation != Some(generation))
    {
        return None;
    }
    Some(Submission {
        plan: original.clone(),
        state: Apply::Queued { after_turn: false },
        through: detail.pending_generation,
    })
}

/// "1 change", "3 changes".
pub fn changes(count: u64) -> String {
    if count == 1 {
        "1 change".into()
    } else {
        format!("{count} changes")
    }
}

/// The fleet reports a distance between versions. Only the dialog has
/// the actual differences to count.
pub fn summary(plan: &Waiting) -> Option<&'static str> {
    (plan.internal_only == Some(true)).then_some("internal details only")
}

/// Whether the person chose to apply the plan at the runner's next context
/// reduction, as the fleet row's mode says.
fn at_next_view(plan: &Waiting) -> bool {
    plan.apply_mode == Some(ApplyMode::NextView)
}

/// The quiet words after the mark: when the plan waits for the next
/// context reduction, and when it changes only internal details.
pub fn mark_note(plan: &Waiting) -> Option<String> {
    let parts: Vec<&str> = [
        at_next_view(plan).then_some("at next context reduction"),
        summary(plan),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" \u{b7} "))
}

/// That a newer plan waits, and for the next context reduction when the
/// person chose that.
fn waits(plan: &Waiting) -> &'static str {
    if at_next_view(plan) {
        "A newer plan waits for the next context reduction"
    } else {
        "A newer plan waits"
    }
}

/// What a screen reader says of the mark in the message box.
pub fn mark_label(plan: &Waiting) -> String {
    let waits = waits(plan);
    match summary(plan) {
        Some(words) => format!("{waits}: {words}. Open it."),
        None => format!("{waits}. Open it."),
    }
}

/// The line in the Alfonso pane.
pub fn pane_line(plan: &Waiting) -> String {
    let waits = waits(plan);
    match summary(plan) {
        Some(words) => format!("{waits} \u{b7} {words}"),
        None => waits.into(),
    }
}

/// The dialog's title.
pub fn title(name: &str) -> String {
    format!("{name}\u{2019}s next plan")
}

/// How a tool changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Changed,
    Added,
    Removed,
}

impl ToolKind {
    pub fn word(self) -> &'static str {
        match self {
            Self::Changed => "Changed",
            Self::Added => "Added",
            Self::Removed => "Removed",
        }
    }
}

/// One tool's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolRow {
    pub kind: ToolKind,
    pub name: String,
    /// "Changed · from AFT", or the word alone when no module is named.
    pub sub: String,
    /// What changed in its input, in plain words, for a changed tool whose
    /// schemas Prefrontal sent.
    pub note: Option<String>,
}

/// One line of an instruction diff as the dialog draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// A line of the diff, as core reads it.
    Diff(DiffLine),
    /// "12 unchanged lines": the run of lines between two parts of the diff.
    Folded(String),
    /// A quiet line saying what can't be shown.
    Note(&'static str),
}

/// One module's instructions that changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextGroup {
    /// The module's name as the person reads it.
    pub module: String,
    /// "3 lines changed", or that it is too long to show.
    pub sub: String,
    /// The lines the group opens to; empty when there is nothing to show.
    pub lines: Vec<Line>,
}

impl TextGroup {
    /// Whether the group has lines to open to.
    pub fn opens(&self) -> bool {
        !self.lines.is_empty()
    }
}

/// What the dialog's body shows of a reply in which a plan waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The model before and after, by name, when it changes.
    pub model: Option<(String, String)>,
    pub tools: Vec<ToolRow>,
    pub texts: Vec<TextGroup>,
    /// The wording of the notices the Alfonso is sent changes. The model
    /// reads those notices, so this is never an internal detail.
    notices: bool,
    /// Prefrontal reports a change it puts in no known category, and
    /// nothing the model sees changes with it.
    internal_only: bool,
}

impl Shown {
    /// How many rows the arrows move through: the tools, then the
    /// instruction groups.
    pub fn rows(&self) -> usize {
        self.tools.len() + self.texts.len()
    }

    /// What the body says in place of the list when a plan waits but lists
    /// nothing. A reply from before Prefrontal reported its change flags
    /// lists nothing only when the notices' wording changed, so that stays
    /// the reading when neither flag says otherwise.
    pub fn empty_line(&self, name: &str) -> Option<String> {
        if self.rows() > 0 || self.model.is_some() {
            None
        } else if self.internal_only {
            Some(INTERNAL_ONLY.into())
        } else {
            Some(format!(
                "Only the wording of the notices {name} is sent changes."
            ))
        }
    }
}

/// A module's name as the person reads it.
fn module_name(names: &ModuleNames, module: &str) -> String {
    crate::panes::flows::module_name(names, module)
}

/// A model's name as the message box gives it.
fn model_name(selection: &Selection, names: &Names) -> String {
    crate::panes::model_dialog::chat_model(Some(selection), None, "", names)
        .map_or_else(|| selection.model.clone(), |named| named.words)
}

/// "a", "a and b", "a, b and c".
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What changed in a tool's input, in plain words, from its schemas before
/// and after: the fields it gains, loses, or whose definition changes.
/// Nothing when either schema is missing or they are the same.
pub fn input_change(tool: &ToolChange) -> Option<String> {
    let (before, after) = (tool.before_schema.as_ref()?, tool.after_schema.as_ref()?);
    if before == after {
        return None;
    }
    let fields = |schema: &serde_json::Value| {
        schema
            .get("properties")
            .and_then(serde_json::Value::as_object)
            .cloned()
            .unwrap_or_default()
    };
    let (old, new) = (fields(before), fields(after));
    let gained: Vec<&str> = new
        .keys()
        .filter(|key| !old.contains_key(*key))
        .map(String::as_str)
        .collect();
    let lost: Vec<&str> = old
        .keys()
        .filter(|key| !new.contains_key(*key))
        .map(String::as_str)
        .collect();
    let changed: Vec<&str> = old
        .iter()
        .filter(|(key, value)| new.get(*key).is_some_and(|now| now != *value))
        .map(|(key, _)| key.as_str())
        .collect();
    let mut parts = Vec::new();
    if !gained.is_empty() {
        parts.push(format!("its input gains {}", listed(&gained)));
    }
    if !lost.is_empty() {
        parts.push(format!("its input loses {}", listed(&lost)));
    }
    if !changed.is_empty() {
        let verb = if changed.len() == 1 {
            "changes"
        } else {
            "change"
        };
        parts.push(format!("its input\u{2019}s {} {verb}", listed(&changed)));
    }
    if parts.is_empty() {
        parts.push("its input changes".into());
    }
    let sentence = parts.join("; ");
    let mut chars = sentence.chars();
    let first = chars.next()?.to_uppercase();
    Some(format!("{first}{}.", chars.as_str()))
}

fn tool_sub(kind: ToolKind, module: Option<String>) -> String {
    match module {
        Some(module) => format!("{} \u{b7} from {module}", kind.word()),
        None => kind.word().to_owned(),
    }
}

/// The lines of one item's diff: its hunks, with the unchanged lines between
/// two hunks folded into one line that says how many there are.
pub fn diff_lines(hunks: &[Hunk]) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut next_old: Option<u32> = None;
    for hunk in hunks {
        if let Some(next) = next_old {
            let gap = hunk.old_start.saturating_sub(next);
            if gap > 0 {
                lines.push(Line::Folded(unchanged(gap)));
            }
        }
        let mut old = hunk.old_start;
        for line in &hunk.lines {
            if matches!(line, DiffLine::Same { .. } | DiffLine::Removed { .. }) {
                old += 1;
            }
            lines.push(Line::Diff(line.clone()));
        }
        next_old = Some(old);
    }
    lines
}

/// "1 unchanged line", "12 unchanged lines".
fn unchanged(count: u32) -> String {
    if count == 1 {
        "1 unchanged line".into()
    } else {
        format!("{count} unchanged lines")
    }
}

/// "1 line changed", "3 lines changed".
fn lines_changed(count: usize) -> String {
    if count == 1 {
        "1 line changed".into()
    } else {
        format!("{count} lines changed")
    }
}

/// One module's instructions while [`shown`] gathers them: its lines, how
/// many it removes and adds, and whether any of its items had a diff.
struct GroupBuild {
    module: String,
    lines: Vec<Line>,
    removed: usize,
    added: usize,
    any_diff: bool,
}

/// What the body shows of `pending`, with modules and models named as the
/// person reads them. Tools come changed first, then added, then removed;
/// the instructions are grouped by the module that wrote them, in the order
/// Prefrontal lists them.
pub fn shown(pending: &Pending, modules: &ModuleNames, models: &Names) -> Shown {
    let named = |module: Option<&str>| module.map(|module| module_name(modules, module));
    let mut tools: Vec<ToolRow> = pending
        .tools_changed
        .iter()
        .map(|tool| ToolRow {
            kind: ToolKind::Changed,
            name: tool.name.clone(),
            sub: tool_sub(ToolKind::Changed, named(tool.module.as_deref())),
            note: input_change(tool),
        })
        .collect();
    for (kind, names) in [
        (ToolKind::Added, &pending.tools_added),
        (ToolKind::Removed, &pending.tools_removed),
    ] {
        tools.extend(names.iter().map(|name| ToolRow {
            kind,
            name: name.clone(),
            sub: tool_sub(kind, named(pending.module_of(name))),
            note: None,
        }));
    }
    let mut groups: Vec<GroupBuild> = Vec::new();
    for item in &pending.system_text {
        let module = named(item.module.as_deref()).unwrap_or_else(|| NO_MODULE.into());
        let at = match groups.iter().position(|group| group.module == module) {
            Some(at) => at,
            None => {
                groups.push(GroupBuild {
                    module,
                    lines: Vec::new(),
                    removed: 0,
                    added: 0,
                    any_diff: false,
                });
                groups.len() - 1
            }
        };
        let group = &mut groups[at];
        let Some(diff) = &item.diff else {
            group.lines.push(Line::Note(TOO_LONG));
            continue;
        };
        group.any_diff = true;
        let hunks: Vec<Hunk> = unified_diff::parse(diff)
            .files
            .into_iter()
            .flat_map(|file| file.hunks)
            .collect();
        for line in hunks.iter().flat_map(|hunk| &hunk.lines) {
            match line {
                DiffLine::Removed { .. } => group.removed += 1,
                DiffLine::Added { .. } => group.added += 1,
                DiffLine::Same { .. } => {}
            }
        }
        group.lines.extend(diff_lines(&hunks));
        if item.truncated {
            group.lines.push(Line::Note(CUT));
        }
    }
    let texts = groups
        .into_iter()
        .map(|group| TextGroup {
            module: group.module,
            sub: if group.any_diff {
                lines_changed(group.removed.max(group.added))
            } else {
                TOO_LONG.into()
            },
            lines: if group.any_diff {
                group.lines
            } else {
                Vec::new()
            },
        })
        .collect();
    Shown {
        model: match (&pending.model_before, &pending.model_after) {
            (Some(before), Some(after)) if pending.model_changes() => {
                Some((model_name(before, models), model_name(after, models)))
            }
            _ => None,
        },
        tools,
        texts,
        notices: pending.notice_templates_changed,
        internal_only: pending.pending
            && pending.other_plan_details_changed
            && !pending.notice_templates_changed
            && !pending.model_changes()
            && !pending.tools_change()
            && pending.system_text.is_empty(),
    }
}

/// The head's second line while a plan waits: "Waiting since 11:37 · a new
/// model, 3 changes to tools, 2 to its instructions". Parts with nothing in
/// them are left out. A change to the notices' wording is named without a
/// count, and a plan that changes only internal details says so.
pub fn waiting_line(since: Option<i64>, shown: &Shown, now: i64, zone: Zone) -> String {
    let mut line = match since {
        Some(since) => format!("Waiting since {}", written_at(since, now, zone)),
        None => "Waiting".to_owned(),
    };
    if let Some(changes) = differences(shown) {
        let _ = write!(line, " \u{b7} {changes}");
    }
    line
}

/// Keep the breakdown after scheduling, without suggesting another press.
pub fn differences(shown: &Shown) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if shown.model.is_some() {
        parts.push("a new model".into());
    }
    let mut named_changes = false;
    if !shown.tools.is_empty() {
        parts.push(format!("{} to tools", changes(shown.tools.len() as u64)));
        named_changes = true;
    }
    if !shown.texts.is_empty() {
        let count = shown.texts.len() as u64;
        parts.push(if named_changes {
            format!("{count} to its instructions")
        } else {
            format!("{} to its instructions", changes(count))
        });
    }
    if shown.notices {
        parts.push("the wording of its notices".into());
    }
    if shown.internal_only {
        parts.push("internal details only".into());
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// What the body says when the read found nothing waiting.
pub fn nothing_waits(name: &str) -> String {
    format!("Nothing waits: {name} works with its newest plan.")
}

/// The foot's first line: when the plan applies by itself, or, while a turn
/// runs, when Apply now takes effect. Nothing for a word this app doesn't
/// know.
pub fn when_line(name: &str, applies: Option<&Applies>, working: bool) -> Option<String> {
    if working {
        return Some(format!(
            "{name} is working. Apply now takes effect with its next message, after this turn."
        ));
    }
    Some(match applies? {
        Applies::Rebuild => {
            format!("It applies by itself at {name}\u{2019}s next cache rebuild.")
        }
        Applies::NextRun => format!("It applies by itself with {name}\u{2019}s next message."),
    })
}

/// The foot's second line: what Apply now costs. Anthropic signs a model's
/// thinking against the tools it had, so on Anthropic's models a change of
/// tools leaves that earlier thinking out of later requests.
pub fn cost_line(name: &str, tools_change: bool, provider: Option<&str>) -> String {
    if tools_change && provider == Some("anthropic") {
        format!(
            "Apply now writes {name}\u{2019}s prompt cache again once. Because its tools change, the model also loses its earlier thinking; the conversation stays."
        )
    } else {
        format!("Apply now writes {name}\u{2019}s prompt cache again once; the conversation stays.")
    }
}

/// The provider whose route the new plan runs on: the model it names, or
/// the one in use when it names none.
pub fn provider(pending: &Pending) -> Option<&str> {
    pending
        .model_after
        .as_ref()
        .or(pending.model_before.as_ref())
        .map(|selection| selection.provider.as_str())
}

/// Where Apply now, and the next-view button beside it, stand in one
/// opening of the dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Apply {
    /// Not pressed yet.
    #[default]
    Ready,
    /// Sent; its answer hasn't come.
    Sending,
    /// The next-view request was sent; its answer hasn't come.
    SendingNextView,
    /// Accepted for the next run. Even an idle runner has not used it yet.
    Queued { after_turn: bool },
    /// The plan waits for the runner's next context reduction: a next-view
    /// press was accepted, or the read or the fleet row says it was set.
    /// Apply now can still apply it sooner.
    AtNextView,
    /// Nothing waited, so nothing was applied.
    NothingWaited,
    /// It wasn't applied, or may not have been; the person may press again.
    Failed(NotApplied),
    /// The next-view request didn't set the plan, or may not have. The plan
    /// still waits as it did, and Apply now is offered.
    FailedNextView(NotApplied),
}

/// Whether the reply offers the next-view choice at all: a plan waits, of a
/// known generation to guard the request with, the runner can apply it at
/// its next context reduction, and it isn't set to already.
pub fn next_view_offered(pending: &Pending) -> bool {
    pending.pending
        && pending.next_view_supported
        && pending.pending_generation.is_some()
        && !pending.waits_for_next_view()
}

impl Apply {
    /// A refusal for a different version requires a fresh review.
    pub fn takes_press(&self) -> bool {
        matches!(
            self,
            Self::Ready | Self::AtNextView | Self::Failed(_) | Self::FailedNextView(_)
        ) && !matches!(
            self,
            Self::Failed(NotApplied::Changed) | Self::FailedNextView(NotApplied::Changed)
        )
    }

    /// Whether either button's request is on its way.
    pub fn sending(&self) -> bool {
        matches!(self, Self::Sending | Self::SendingNextView)
    }

    /// Whether a press on the button for `when` may send its request now,
    /// with `pending` the reply the dialog shows. The next-view button is
    /// not offered again once the runner said it can't take it.
    pub fn offers(&self, when: When, pending: &Pending) -> bool {
        match when {
            When::Now => self.takes_press(),
            When::NextView => {
                next_view_offered(pending)
                    && self.takes_press()
                    && !matches!(
                        self,
                        Self::AtNextView | Self::FailedNextView(NotApplied::NextViewUnsupported)
                    )
            }
        }
    }

    /// The next-view button's words, or none when it isn't drawn.
    pub fn next_view_button(&self, pending: &Pending) -> Option<&'static str> {
        match self {
            Self::SendingNextView => Some(SCHEDULING),
            state if state.offers(When::NextView, pending) => Some(NEXT_VIEW),
            _ => None,
        }
    }

    /// The foot's button.
    pub fn button(&self) -> &'static str {
        match self {
            Self::Sending => APPLYING,
            Self::SendingNextView => APPLY,
            state if state.takes_press() => APPLY,
            _ => CLOSE,
        }
    }

    /// Records that the press was let through and the flush sent.
    pub fn start(&mut self) {
        *self = Self::Sending;
    }

    /// Records that the next-view press was let through and sent.
    pub fn start_next_view(&mut self) {
        *self = Self::SendingNextView;
    }

    /// An acceptance does not give the time of application.
    pub fn finish(&mut self, result: Result<Flushed, NotApplied>) {
        *self = match result {
            Ok(Flushed {
                outcome: Outcome::Accepted | Outcome::AlreadyPending,
                run_in_progress,
                ..
            }) => Self::Queued {
                after_turn: run_in_progress == Some(true),
            },
            Ok(Flushed {
                outcome: Outcome::Unchanged,
                ..
            }) => Self::NothingWaited,
            Ok(Flushed {
                outcome: Outcome::Other(word),
                ..
            }) => {
                log_line!("plan change: a flush outcome this app doesn't know: {word}");
                Self::Failed(NotApplied::Unknown(
                    "The answer couldn\u{2019}t be read.".into(),
                ))
            }
            Err(failed) => Self::Failed(failed),
        };
    }

    /// The next-view request's answer. Prefrontal reports
    /// `applies_from_next_run` when the plan had to apply from the next run
    /// anyway; it then reads as Apply now's acceptance. A second request
    /// while one is set answers `already_pending`, the same waiting state.
    pub fn finish_next_view(&mut self, result: Result<Flushed, NotApplied>) {
        *self = match result {
            Ok(Flushed {
                outcome: Outcome::Accepted | Outcome::AlreadyPending,
                applies_from_next_run: Some(true),
                run_in_progress,
                ..
            }) => Self::Queued {
                after_turn: run_in_progress == Some(true),
            },
            Ok(Flushed {
                outcome: Outcome::Accepted | Outcome::AlreadyPending,
                ..
            }) => Self::AtNextView,
            Ok(Flushed {
                outcome: Outcome::Unchanged,
                ..
            }) => Self::NothingWaited,
            Ok(Flushed {
                outcome: Outcome::Other(word),
                ..
            }) => {
                log_line!("plan change: a next-view outcome this app doesn't know: {word}");
                Self::FailedNextView(NotApplied::Unknown(
                    "The answer couldn\u{2019}t be read.".into(),
                ))
            }
            Err(failed) => Self::FailedNextView(failed),
        };
    }

    /// Takes the answer to the request sent for `when`.
    pub fn finish_for(&mut self, when: When, result: Result<Flushed, NotApplied>) {
        match when {
            When::Now => self.finish(result),
            When::NextView => self.finish_next_view(result),
        }
    }

    /// The foot's line once Apply now was answered, and whether it reads
    /// as done (rather than as a failure).
    pub fn answer(&self, name: &str) -> Option<(String, bool)> {
        Some(match self {
            Self::Ready | Self::Sending | Self::SendingNextView => return None,
            Self::AtNextView => (
                format!("Applies at {name}\u{2019}s next context reduction."),
                true,
            ),
            Self::Queued { after_turn } => (
                if *after_turn {
                    format!("Applies with {name}’s next message, after this turn.")
                } else {
                    format!("Applies with {name}’s next message.")
                },
                true,
            ),
            Self::NothingWaited => (
                format!("Nothing was waiting: {name} already works with its newest plan."),
                true,
            ),
            Self::Failed(failed) => (not_applied(name, failed), false),
            Self::FailedNextView(failed) => (not_set(name, failed), false),
        })
    }
}

/// The line under a plan waiting for the next context reduction: the
/// deadline at which it applies by itself if none has come. Nothing when
/// Prefrontal gave no deadline or it has passed.
pub fn by_itself(at_ms: Option<i64>, now: i64, zone: Zone) -> Option<String> {
    let at = at_ms.filter(|at| *at > now)?;
    Some(format!(
        "If none comes by {}, it applies by itself then.",
        written_at(at, now, zone)
    ))
}

/// Why the next-view request didn't set the plan, or may not have, in words
/// for the person.
pub fn not_set(name: &str, failed: &NotApplied) -> String {
    match failed {
        NotApplied::Unknown(words) => {
            format!("{words} It may have been set; press {NEXT_VIEW} again to make sure.")
        }
        other => not_applied(name, other),
    }
}

/// Why Apply now didn't apply the plan, or may not have, in words for the
/// person.
pub fn not_applied(name: &str, failed: &NotApplied) -> String {
    match failed {
        NotApplied::Changed => "The plan changed. Reopen it to review the latest changes.".into(),
        NotApplied::NextViewUnsupported => format!(
            "{name}\u{2019}s runner can\u{2019}t apply it at the next context reduction right now, so the plan still waits."
        ),
        NotApplied::NotOnRunner => {
            format!("{name} doesn\u{2019}t run on a runner, so there is no plan to apply.")
        }
        NotApplied::Refused { busy: true } => crate::wire::BUSY_WRITE.into(),
        NotApplied::Refused { busy: false } => {
            format!("{name}\u{2019}s plan wasn\u{2019}t applied: this computer refused.")
        }
        NotApplied::Unreached(words) => words.clone(),
        NotApplied::Unknown(words) => {
            format!("{words} It may have been applied; press Apply now again to make sure.")
        }
    }
}

/// The rows the arrows move through and which instruction groups are open,
/// for one opening of the dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// The ringed row, counting the tools first; none until an arrow moves.
    pub picked: Option<usize>,
    /// Which instruction groups are open, by their place; the first opens
    /// with the dialog.
    pub open: Vec<bool>,
}

impl Rows {
    /// The rows of a freshly read body: the first instruction group open.
    pub fn new(shown: &Shown) -> Self {
        Self {
            picked: None,
            open: (0..shown.texts.len())
                .map(|at| at == 0 && shown.texts[at].opens())
                .collect(),
        }
    }

    /// Moves the ring `by` rows, staying within the `count` there are.
    /// Returns the row it moved to, if it moved.
    pub fn step(&mut self, by: isize, count: usize) -> Option<usize> {
        if count == 0 {
            return None;
        }
        let next = match self.picked {
            None if by > 0 => 0,
            None => count - 1,
            Some(at) => at.saturating_add_signed(by).min(count - 1),
        };
        (self.picked != Some(next)).then(|| {
            self.picked = Some(next);
            next
        })
    }

    /// Opens or folds the instruction group at `group`, when it has lines.
    pub fn toggle(&mut self, shown: &Shown, group: usize) -> bool {
        if !shown.texts.get(group).is_some_and(TextGroup::opens) {
            return false;
        }
        if let Some(open) = self.open.get_mut(group) {
            *open = !*open;
            return true;
        }
        false
    }

    /// Return on the ringed row: opens or folds it when it is an
    /// instruction group. A tool's row has nothing to open.
    pub fn open_picked(&mut self, shown: &Shown) -> bool {
        match self.picked {
            Some(at) if at >= shown.tools.len() => self.toggle(shown, at - shown.tools.len()),
            _ => false,
        }
    }

    pub fn is_open(&self, group: usize) -> bool {
        self.open.get(group).copied().unwrap_or(false)
    }
}
