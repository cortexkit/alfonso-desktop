//! The delegated work dialog and the side beside a model session's transcript.

use crate::clock::Zone;
use std::time::{Duration, Instant};

use super::{
    ask_dialog, breakdown, context,
    run_map::{RunWidths, TRANSCRIPT_LEAST as RUN_TRANSCRIPT_LEAST},
};
use crate::analytics::runs;
use crate::model::{Work, WorkTask, clock_seconds, number, written_at, written_at_seconds};
use crate::wire::context::{Breakdown, SessionRead, SessionRef};
use crate::wire::graph::Node;
use crate::wire::runs::v2::{Execution, ExecutionId, Status};
use crate::wire::session_facts::{SessionFacts, SessionFactsReads};
use crate::wire::transcript::{Key, Message, Transcript, Transcripts};

/// The file in Alfonso's configuration folder that remembers the dialog width and open side.
pub const LAYOUT_FILE: &str = "work-dialog.json";

/// How far one press of the split keys moves the line between the chart
/// and the transcript.
pub const SPLIT_STEP: f32 = 40.;

/// The widths chosen; none for each dialog's default.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct WorkLayout {
    /// A delegated transcript dialog.
    pub work: Option<f32>,
    /// A run chart's dialog.
    pub run: Option<f32>,
    /// The transcript's width beside the run chart.
    pub transcript: Option<f32>,
    /// Whether the details beside a transcript are open; none
    /// until the person first opens or closes it, which shows it open.
    pub details: Option<bool>,
}

impl WorkLayout {
    /// The transcript dialog's width in a window `viewport` points wide.
    pub fn work_in(&self, viewport: f32) -> f32 {
        self::dialog_width(self.work, viewport)
    }

    /// The run dialog's width in a window `viewport` points wide: as wide as
    /// the window allows, up to 1400 points, until the person chooses.
    pub fn run_in(&self, viewport: f32) -> f32 {
        self.run_widths().run_in(viewport)
    }

    /// The transcript's width beside a chart, in a dialog whose columns
    /// share `columns` points, each side keeping its minimum width.
    pub fn transcript_in(&self, columns: f32) -> f32 {
        self.run_widths().transcript_in(columns)
    }

    /// Leaves the chart its minimum and uses the rest for the transcript and its optional side.
    pub fn run_columns(&self, columns: f32, session: bool) -> (f32, Option<f32>) {
        use super::run_map::CHART_LEAST;

        let mut transcript = self.transcript_in(columns);
        let available = columns - CHART_LEAST;
        if !session || !side_fits(available) {
            return (transcript, None);
        }
        if self.details_open() {
            transcript = transcript.clamp(TRANSCRIPT_LEAST, available - SIDE_W);
        }
        // Use the same width rule as the worker side, allowing for the transcript space
        // already claimed by the splitter.
        let for_side = available - transcript.max(TRANSCRIPT_LEAST) + TRANSCRIPT_LEAST;
        (transcript, Some(for_side.max(SIDE_W + TRANSCRIPT_LEAST)))
    }

    fn run_widths(&self) -> RunWidths {
        RunWidths {
            run: self.run,
            transcript: self.transcript,
        }
    }

    /// Keeps the delegated transcript dialog at a chosen width within the bounds.
    pub fn with_work(self, width: f32) -> Self {
        Self {
            work: Some(ask_dialog::bounded(width)),
            ..self
        }
    }

    /// Keeps the run chart dialog at a chosen width within the bounds.
    pub fn with_run(self, width: f32) -> Self {
        Self {
            run: Some(ask_dialog::bounded(width)),
            ..self
        }
    }

    /// Restores the delegated transcript dialog's width without affecting the run chart.
    pub fn reset_work(self) -> Self {
        Self { work: None, ..self }
    }

    /// Restores the run chart's dialog width without moving its divider.
    pub fn reset_run(self) -> Self {
        Self { run: None, ..self }
    }

    /// Restores the space the transcript takes beside the chart.
    pub fn reset_split(self) -> Self {
        Self {
            transcript: None,
            ..self
        }
    }

    /// Changes the delegated transcript width without changing the other choices.
    pub fn work_width_key(self, key: ask_dialog::WidthKey, width: f32) -> Self {
        Self {
            work: key.choice(width),
            ..self
        }
    }

    /// The run's Reset width key also resets the split; double-clicking an outer edge does not.
    pub fn run_width_key(self, key: ask_dialog::WidthKey, width: f32) -> Self {
        match key {
            ask_dialog::WidthKey::Reset => self.reset_run().reset_split(),
            _ => Self {
                run: key.choice(width),
                ..self
            },
        }
    }

    /// Moves the chart divider right by `dx`, leaving those points to the chart.
    pub fn move_split(self, transcript: f32, dx: f32) -> Self {
        self.with_transcript(transcript - dx)
    }

    /// The run's split shortcuts, with the platform shortcut and Alt held.
    pub fn split_key(self, key: &str, shortcut: bool, alt: bool, transcript: f32) -> Option<Self> {
        match (shortcut, alt, key) {
            (true, true, "left") => Some(self.with_transcript(transcript + SPLIT_STEP)),
            (true, true, "right") => Some(self.with_transcript(transcript - SPLIT_STEP)),
            _ => None,
        }
    }

    /// Whether the transcript details open beside it.
    pub fn details_open(&self) -> bool {
        self::details_open(self.details)
    }

    /// Keeps the transcript at the chosen width, without shrinking it past its least.
    pub fn with_transcript(self, width: f32) -> Self {
        Self {
            transcript: Some(width.max(RUN_TRANSCRIPT_LEAST)),
            ..self
        }
    }
}

/// The dialog to open for a row of Delegated work.
pub enum Opening<'a> {
    /// A consult or campaign with a recorded run chart.
    Chart {
        /// The run whose chart opens.
        run: &'a str,
        /// The title of the work from which the chart opens.
        title: &'a str,
    },
    /// A mason's or sidekick's recorded model session.
    Transcript(Box<WorkSession>),
}

/// Charts take precedence over sessions. Work that recorded neither opens nothing.
pub fn opening(item: &Work) -> Option<Opening<'_>> {
    if let Some(run) = &item.run {
        return Some(Opening::Chart {
            run,
            title: &item.title,
        });
    }
    let tasks = item.tasks();
    let first = tasks.first()?;
    Some(Opening::Transcript(Box::new(WorkSession {
        kind: item.kind.clone(),
        title: item.title.clone(),
        session: Some(first.key.clone()),
        tasks,
        facts: WorkFacts {
            id: item.id.clone(),
            model: item.model.clone(),
            variant: item.variant.clone(),
            started: item.started_at,
            ended: item.ended_at,
            state: item.shown_state().to_string(),
            spend_limit: super::work::at_spend_limit(item)
                .then(|| item.spend_limit.clone().map(Box::new)),
        },
    })))
}

/// The work a transcript dialog shows, with its chosen session and the other tasks.
#[derive(Clone)]
pub struct WorkSession {
    /// Its kind, as the Delegated work pane lists it.
    pub kind: String,
    /// Its title, as the Delegated work pane lists it.
    pub title: String,
    /// The session shown, when recorded: one of `tasks`.
    pub session: Option<Key>,
    /// The work's recorded sessions in task order, each with its own label.
    pub tasks: Vec<WorkTask>,
    /// What the details say besides the session's own facts.
    pub facts: WorkFacts,
}

impl WorkSession {
    /// The transcript header's caption.
    pub const CAPTION: &str = "Run transcript";
    /// The transcript's note until the selected session's first page answers.
    pub const READING: &str = "Reading its session…";

    /// The work's kind and title together, as shown above the transcript.
    pub fn heading(&self) -> String {
        format!("{} · {}", self.kind, self.title)
    }

    /// A single task needs no selector unless its chat is no longer kept.
    pub fn task_choices(&self) -> bool {
        self.tasks.len() > 1 || self.selected_released()
    }

    /// Whether `task` is the one being read.
    pub fn shows(&self, task: &WorkTask) -> bool {
        self.session.as_ref() == Some(&task.key)
    }

    pub fn selected_released(&self) -> bool {
        self.tasks
            .iter()
            .any(|task| task.released && self.shows(task))
    }

    /// A released task can still be selected, but no longer has a chat to read.
    pub fn readable_session(&self) -> Option<&Key> {
        self.session.as_ref().filter(|_| !self.selected_released())
    }
}

/// What the Delegated work row says of a mason or sidekick, for the Details tab.
#[derive(Clone, Debug, Default)]
pub struct WorkFacts {
    /// The work's reference, shown at the foot of the side.
    pub id: String,
    /// The row's `provider/model`, shown until the session's own model arrives.
    pub model: Option<String>,
    /// The effort recorded with that model, not an effort inferred from another session.
    pub variant: Option<String>,
    /// When the work started, if recorded.
    pub started: Option<i64>,
    /// When the work finished, if recorded.
    pub ended: Option<i64>,
    /// The state shown on the Delegated work row, such as running or paused.
    pub state: String,
    /// Set while the runner holds the work paused at a spending limit: the
    /// limit, when Prefrontal names it.
    pub spend_limit: Option<Option<Box<crate::model::SpendLimitPause>>>,
}

/// The transcript dialog's width at the window's width, using the saved choice if any.
pub fn dialog_width(saved: Option<f32>, viewport: f32) -> f32 {
    match saved {
        Some(width) => ask_dialog::width_in(Some(width), width, viewport),
        None => (viewport - 96.).clamp(420., 980.),
    }
}

/// The transcript dialog's body height at the window's height, before adding task choices.
pub fn dialog_height(viewport: f32) -> f32 {
    (viewport * 0.78).max(320.)
}

/// Whether the side is open; it starts open until the person chooses otherwise.
pub fn details_open(saved: Option<bool>) -> bool {
    saved.unwrap_or(true)
}

/// What the side knows about the session shown and the work it ran for.
#[derive(Clone)]
pub struct Worker {
    /// The harness and session being read.
    pub key: Key,
    runner: String,
    /// The work's title for a reader opened on part of its context.
    pub name: String,
    /// The work's reference, when the module supplies it.
    pub id: Option<String>,
    model: Option<String>,
    variant: Option<String>,
    started: Option<i64>,
    ended: Option<i64>,
    running: bool,
    breakdown: bool,
    omit_missing: bool,
    /// Set while the runner holds the work paused at a spending limit: the
    /// limit, when Prefrontal names it.
    spend_limit: Option<Option<Box<crate::model::SpendLimitPause>>>,
}

impl Worker {
    /// What the Details side says of a worker paused at a spending limit:
    /// the same sentences as a paused run's chat line.
    pub fn spend_limit_words(&self, now: i64, zone: Zone) -> Option<String> {
        Some(match self.spend_limit.as_ref()? {
            Some(pause) => crate::panes::spending::pause::paused(
                &pause.limit,
                pause.card_id.is_some(),
                now,
                zone,
            ),
            None => "Paused: a spending limit was reached.".into(),
        })
    }
}

impl Worker {
    /// Facts for the selected task of an opened row of Delegated work.
    pub fn from_work(work: &WorkSession) -> Option<Self> {
        let key = work.readable_session()?;
        let task = work.tasks.iter().find(|task| &task.key == key)?;
        Some(Self {
            key: key.clone(),
            runner: task.runner.clone(),
            name: work.heading(),
            id: Some(work.facts.id.clone()),
            model: work.facts.model.clone(),
            variant: work.facts.variant.clone(),
            started: work.facts.started,
            ended: work.facts.ended,
            running: matches!(work.facts.state.as_str(), "running" | "waiting" | "paused"),
            breakdown: work.kind == "Mason",
            omit_missing: false,
            spend_limit: work.facts.spend_limit.clone(),
        })
    }

    /// Facts for the selected step of a run chart.
    pub fn from_step(step: &Node) -> Option<Self> {
        let session = step.session.as_ref()?;
        Some(Self {
            id: None,
            name: step.label.clone(),
            key: session.chat_key(),
            runner: session.runner.clone(),
            model: step.model.clone(),
            variant: step.variant.clone(),
            started: step.started,
            ended: step.ended,
            running: matches!(step.shown_state(), "running" | "waiting" | "paused"),
            // A chart's execution step is a mason's run.
            breakdown: step.kind == "execution",
            omit_missing: true,
            spend_limit: None,
        })
    }

    /// Magic Context needs the full binding, not only the transcript key.
    pub fn context_session(&self) -> SessionRef {
        SessionRef {
            harness: self.key.0.clone(),
            runner: self.runner.clone(),
            session: self.key.1.clone(),
        }
    }

    /// Only a mason runs with a breakdown; sidekick tasks and consult sessions do not.
    pub fn breakdown_session(&self) -> Option<SessionRef> {
        self.breakdown.then(|| self.context_session())
    }

    /// The facts reader follows the chat's revision and also refreshes during a live turn.
    fn read_position(&self, chat: Option<&Transcript>) -> (u64, bool) {
        (
            chat.map_or(0, Transcript::revision),
            self.running || chat.is_some_and(Transcript::in_turn),
        )
    }
}

/// Session facts and context breakdown reads due while the side is open.
pub struct ReadPlan {
    /// The chat's revision, recorded with a new facts read.
    pub revision: u64,
    /// A live turn or work whose row still says it is running.
    pub running: bool,
    /// Time until the next facts read; `None` until the chat or facts change.
    pub facts_in: Option<Duration>,
    /// The breakdown to read, if it is unread or the facts are being refreshed.
    pub breakdown: Option<SessionRef>,
    /// Whether to mark the breakdown's last read as due again.
    pub refresh_breakdown: bool,
}

impl ReadPlan {
    /// Whether to start a facts read now.
    pub fn facts_due(&self) -> bool {
        self.facts_in == Some(Duration::ZERO)
    }
}

/// Follows the session's facts and, for a mason, refreshes its breakdown alongside them.
pub fn read_plan(
    worker: &Worker,
    chats: &Transcripts,
    facts: &SessionFactsReads,
    breakdowns: &SessionRead<Breakdown>,
    now: Instant,
) -> ReadPlan {
    let (revision, running) = worker.read_position(chats.of(&worker.key));
    let facts_in = if chats.is_not_readable(&worker.key) {
        None
    } else {
        facts.due_in(&worker.key, revision, running, now)
    };
    let refresh_breakdown = facts_in == Some(Duration::ZERO) && running;
    let breakdown = worker
        .breakdown_session()
        .filter(|session| refresh_breakdown || !breakdowns.asked(session));
    ReadPlan {
        revision,
        running,
        facts_in,
        breakdown,
        refresh_breakdown,
    }
}

/// The Details button's visible title.
pub const SWITCH_TITLE: &str = "Details";

/// The transcript shortcuts when the details side does not take the arrows.
pub const SCROLL_HINT: &str = "Scroll";
pub const PAGE_HINT: &str = "Scroll a page";
pub const ENDS_HINT: &str = "Top or bottom";
pub const TAB_HINT: &str = "Details or Steps";
pub const PART_HINT: &str = "Pick context part";
pub const OPEN_PART_HINT: &str = "Open a part of the context";
pub const STEP_HINT: &str = "Pick step";
pub const OPEN_STEP_HINT: &str = "Open step";

type SideHint = (&'static [&'static str], &'static str);

/// Keys the open side offers, in the order they appear in the footer.
pub fn side_hints(tab: SideTab, has_parts: bool) -> &'static [SideHint] {
    match (tab, has_parts) {
        (SideTab::Steps, _) => &[
            (&["t"], TAB_HINT),
            (&["↑", "↓"], STEP_HINT),
            (&["Return"], OPEN_STEP_HINT),
        ],
        (SideTab::Details, true) => &[
            (&["t"], TAB_HINT),
            (&["b", "Shift+b"], PART_HINT),
            (&["Return"], OPEN_PART_HINT),
        ],
        (SideTab::Details, false) => &[(&["t"], TAB_HINT)],
    }
}

pub const WIDTH_HINT: (&[&str], &str) = (
    if cfg!(target_os = "macos") {
        &["⌘+", "⌘−", "⌘0"]
    } else {
        &["Ctrl++", "Ctrl+−", "Ctrl+0"]
    },
    "Change or reset width",
);
/// The Details button's spoken label.
pub const SWITCH_LABEL: &str = "Show details";
/// The label of the control that closes the transcript dialog.
pub const CLOSE_LABEL: &str = "Close";
/// What the side says when there is no session to describe.
pub const NO_SESSION: &str = "This work has no session to describe.";
/// A final chat refusal stops the facts read; the work record remains available.
pub const COUNTS_UNAVAILABLE: &str = "Token counts are unavailable for this chat.";

/// The side's two tabs, in the order they are shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideTab {
    /// Model, whole-session tokens, time and context breakdown.
    #[default]
    Details,
    /// The session's steps, in transcript order as in the Step log pane.
    Steps,
}

impl SideTab {
    /// The tabs from left to right.
    pub const ALL: [Self; 2] = [Self::Details, Self::Steps];

    /// The tab's name, also spoken by a screen reader.
    pub fn label(self) -> &'static str {
        match self {
            Self::Details => "Details",
            Self::Steps => "Steps",
        }
    }

    /// The tab reached by `t`.
    pub fn other(self) -> Self {
        match self {
            Self::Details => Self::Steps,
            Self::Steps => Self::Details,
        }
    }
}

/// The side's width, leaving the transcript its own room. Both tabs share it,
/// so switching between them doesn't move the transcript; it is as wide as
/// a step row needs, which is more than the details need.
pub fn side_width(pane: f32) -> f32 {
    (pane - TRANSCRIPT_LEAST).clamp(SIDE_W, WIDEST)
}

const SIDE_W: f32 = 280.;
const TRANSCRIPT_LEAST: f32 = 360.;
const WIDEST: f32 = 440.;

/// In a narrower transcript the side must stay shut and its switch stay out of the header.
pub fn side_fits(pane: f32) -> bool {
    pane >= SIDE_W + TRANSCRIPT_LEAST
}

/// The actions that the transcript's keys can hand to the side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideAction {
    /// Open or close the side.
    Toggle,
    /// Show its other tab.
    SwitchTab,
    /// Pick a breakdown part, stepping forward or backward.
    PickPart(isize),
    /// Pick a step in the log, stepping forward or backward.
    PickStep(isize),
    /// Open or close the picked step.
    OpenStep,
    /// Open the picked breakdown part.
    OpenPart,
}

/// The transcript keys the side can take.
pub enum SideKey<'a> {
    /// A letter, with Shift read separately for `b`.
    Letter(&'a str, bool),
    /// An arrow moving through steps.
    Move(isize),
    /// Return.
    Confirm,
}

/// Hands keys to the side only when its switch or the relevant tab is visible.
/// Arrows stay with the transcript while the Details tab is shown.
pub fn side_key(
    key: SideKey<'_>,
    fits: bool,
    open: bool,
    tab: SideTab,
    has_parts: bool,
) -> Option<SideAction> {
    use SideAction::*;
    use SideKey::*;
    match (key, fits, open, tab) {
        (Letter("i", _), true, _, _) => Some(Toggle),
        (Letter("t", _), true, true, _) => Some(SwitchTab),
        (Letter("b", shift), true, true, SideTab::Details) if has_parts => {
            Some(PickPart(if shift { -1 } else { 1 }))
        }
        (Move(by), true, true, SideTab::Steps) => Some(PickStep(by)),
        (Confirm, true, true, SideTab::Steps) => Some(OpenStep),
        (Confirm, true, true, SideTab::Details) if has_parts => Some(OpenPart),
        _ => None,
    }
}

/// What a Details section shows after its caption.
pub enum SectionBody<'a> {
    /// Label and value pairs, in order.
    Rows(Vec<Figure>),
    /// A note in place of figures that cannot be shown.
    Note(&'a str),
    /// The breakdown's bar, legend and total.
    Breakdown(breakdown::Shown),
}

/// One section of the Details tab.
pub struct Section<'a> {
    /// The caption above its contents.
    pub caption: &'static str,
    /// The lines or breakdown underneath the caption.
    pub body: SectionBody<'a>,
}

impl Section<'_> {
    /// A chart need not show a caption when the step supplied none of its rows.
    pub fn shown(&self) -> bool {
        !matches!(&self.body, SectionBody::Rows(rows) if rows.is_empty())
    }
}

/// A figure shown as a label and value, with a dash when the value is unknown.
pub struct Figure {
    /// The left-hand label.
    pub label: &'static str,
    /// The value opposite it.
    pub value: String,
    /// Whether the figure is set in under the one above it.
    pub inset: bool,
}

impl Figure {
    fn row(label: &'static str, value: Option<String>) -> Self {
        Self {
            label,
            value: value.unwrap_or_else(|| context::DASH.into()),
            inset: false,
        }
    }

    /// The pair spoken as one line by a screen reader.
    pub fn spoken(&self) -> String {
        format!("{}: {}", self.label, self.value)
    }
}

/// The Details sections in order, using the last good session facts when available.
pub fn details<'a>(
    worker: &Worker,
    facts: Result<&SessionFacts, Option<&'a str>>,
    breakdown: Option<&'a Result<Breakdown, String>>,
    now: i64,
    zone: Zone,
) -> [Section<'a>; 4] {
    use Figure as F;
    use SectionBody::{Breakdown as Legend, Note, Rows};

    let row = |label, value: Option<String>| {
        (!worker.omit_missing || value.is_some()).then(|| F::row(label, value))
    };

    // Prefer the model as the session's runner names it; otherwise use the Delegated work row.
    let (provider, model, variant) = match facts {
        Ok(SessionFacts {
            model: Some(model), ..
        }) => (
            model.provider.clone(),
            Some(model.model.clone()),
            model.variant.clone().or_else(|| {
                model
                    .default_variant
                    .as_ref()
                    .map(|effort| format!("{effort} (default)"))
            }),
        ),
        _ => {
            let (provider, model) = match worker.model.as_deref().map(|m| m.split_once('/')) {
                Some(Some((provider, model))) => (Some(provider.into()), Some(model.into())),
                Some(None) => (None, worker.model.clone()),
                None => (None, None),
            };
            (provider, model, worker.variant.clone())
        }
    };
    let model = Rows(
        [
            row("Provider", provider),
            row("Model", model),
            row("Effort", variant),
        ]
        .into_iter()
        .flatten()
        .collect(),
    );
    let count = |n: Option<u64>| n.map(|n| number(n as f64));
    let tokens = match facts {
        Ok(SessionFacts {
            usage: Some(usage), ..
        }) => {
            let mut rows: Vec<_> = [
                row("New input", count(usage.input)),
                row("Read from cache", count(usage.cached_input)),
                row("Written to cache", count(usage.cache_write)),
                row("Output", count(usage.output)),
            ]
            .into_iter()
            .flatten()
            .collect();
            if let Some(reasoning) = usage.reasoning {
                rows.push(Figure {
                    inset: true,
                    ..F::row("of which reasoning", count(Some(reasoning)))
                });
            }
            rows.extend(row("Steps", count(usage.steps)));
            if let Some(unreported) = usage.unreported_steps.filter(|&n| n > 0) {
                rows.push(F::row("Steps without counts", count(Some(unreported))));
            }
            Rows(rows)
        }
        Ok(SessionFacts { usage: None, .. }) => Note("No step has reported its tokens yet."),
        Err(None) => Note("Reading…"),
        Err(Some(reason)) => Note(reason),
    };
    let time = Rows(
        [
            row(
                "Started",
                worker.started.map(|at| written_at(at, now, zone)),
            ),
            if worker.running {
                row("Finished", Some("Still running".into()))
            } else {
                row("Finished", worker.ended.map(|at| written_at(at, now, zone)))
            },
            match (worker.started, worker.ended, worker.running) {
                (Some(start), _, true) => row("Running for", Some(span(now - start))),
                (Some(start), Some(end), false) => row("Took", Some(span(end - start))),
                _ => row("Took", None),
            },
        ]
        .into_iter()
        .flatten()
        .collect(),
    );
    let context = if worker.breakdown {
        match breakdown {
            None => Note("Reading…"),
            Some(Err(reason)) => Note(reason),
            Some(Ok(breakdown)) if !breakdown.managed => Note(context::UNMANAGED),
            Some(Ok(breakdown)) => Legend(breakdown::live_shown(breakdown)),
        }
    } else if !worker.omit_missing {
        Note(
            "Magic Context keeps no breakdown for sidekicks and Athena seats: they run without it.",
        )
    } else {
        Rows(Vec::new())
    };
    [
        Section {
            caption: "Model",
            body: model,
        },
        Section {
            caption: "Tokens · whole session",
            body: tokens,
        },
        Section {
            caption: "Time",
            body: time,
        },
        Section {
            caption: "Context breakdown",
            body: context,
        },
    ]
}

/// The parts that a mason's transcript can open, in the same order as the legend.
pub fn openable(read: Option<&Result<Breakdown, String>>) -> Vec<String> {
    match read {
        Some(Ok(breakdown)) if breakdown.managed => breakdown::live_shown(breakdown)
            .openable(true)
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

/// Moves the breakdown pick by places, wrapping at either end. An empty legend has no pick.
pub fn pick_part(cursor: Option<usize>, by: isize, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match cursor {
        None if by < 0 => count - 1,
        None => 0,
        Some(at) => (at as isize + by).rem_euclid(count as isize) as usize,
    })
}

/// The part that Return reaches, when the pick still names a row in the legend.
pub fn picked_part(shown: &breakdown::Shown, cursor: Option<usize>) -> Option<&str> {
    shown.picked(cursor, true)
}

// The side of a run's transcript, opened from an execution of Analytics'
// Runs. It is Delegated work's side over another subject: the Details tab
// tells the execution's own whole figures, which the service already gave
// the detail under the reader, and the Steps tab lists the run's whole
// session.

/// The words of the line that marks where the selected run starts, in
/// the chat and among the steps.
pub const SELECTED_RUN: &str = "Selected run";
/// The caption over a run's steps: the session holds other runs too.
pub const WHOLE_SESSION: &str = "Whole session";

/// The start of `execution` that a run's transcript names: only a run of
/// its own has one. A job's start is the job's, not that of the run its
/// transcript shows, and nothing else (a sort key, a feed time, a
/// neighbouring prompt's time) stands in for it.
fn run_start(execution: &Execution) -> Option<i64> {
    match execution.key.id {
        ExecutionId::Run(_) => execution.started_at_ms,
        ExecutionId::Job { .. } => None,
    }
}

/// The line before the selected run's first input in its transcript:
/// "Selected run · 18:22:11" for a run of its own whose start is known,
/// else "Selected run" alone. The list of steps never names the time.
pub fn run_divider(execution: &Execution, zone: Zone) -> String {
    match run_start(execution) {
        Some(ms) => format!("{SELECTED_RUN} \u{b7} {}", clock_seconds(ms, zone)),
        None => SELECTED_RUN.into(),
    }
}

/// The line under the transcript's title: "Run transcript", with the
/// day and time it started for a run of its own whose start is known.
pub fn run_subtitle(execution: &Execution, zone: Zone) -> String {
    match run_start(execution) {
        Some(_) => format!(
            "{} \u{b7} {}",
            WorkSession::CAPTION,
            runs::words::start_value(execution, zone)
        ),
        None => WorkSession::CAPTION.into(),
    }
}

/// The Details tab beside a run's transcript: the models and runners, the
/// tokens and calls, and the times of the whole execution, from the
/// service's whole figures alone, never those of the list's dates, of one
/// page of calls or of one run of a job. Each token count is shown as the
/// service gave it, and one it didn't give shows a dash. A job's figures
/// say they are the whole job's, even for a job of one run.
pub fn run_details(
    execution: &Execution,
    names: &crate::wire::model_names::Names,
    now: i64,
    zone: Zone,
) -> [Section<'static>; 3] {
    use Figure as F;
    let job = matches!(execution.key.id, ExecutionId::Job { .. });
    let models = runs::words::Models::of(&execution.models, names).0;
    let model = SectionBody::Rows(vec![
        F::row(
            "Harness",
            Some(runs::words::Runners::of(execution).all().join(", ")),
        ),
        F::row("Model", (!models.is_empty()).then(|| models.join(", "))),
    ]);
    let whole = &execution.whole;
    let count = |n: Option<u64>| n.map(|n| number(n as f64));
    let mut tokens = vec![
        F::row("New input", count(whole.tokens.input)),
        F::row("Read from cache", count(whole.tokens.cache_read)),
        F::row("Written to cache", count(whole.tokens.cache_write)),
        F::row("Output", count(whole.tokens.output)),
    ];
    // Reasoning is part of the output, never added to it; as beside a
    // delegated transcript, its line shows only when it was counted.
    if let Some(reasoning) = whole.tokens.reasoning {
        tokens.push(Figure {
            inset: true,
            ..F::row("of which reasoning", count(Some(reasoning)))
        });
    }
    tokens.push(F::row("Calls", count(Some(whole.calls))));
    let running = execution.status == Status::Running;
    let time = SectionBody::Rows(vec![
        F::row(
            "Started",
            execution
                .started_at_ms
                .map(|at| written_at_seconds(at, now, zone)),
        ),
        if running {
            F::row("Finished", Some("Still running".into()))
        } else {
            F::row(
                "Finished",
                execution
                    .ended_at_ms
                    .map(|at| written_at_seconds(at, now, zone)),
            )
        },
        F::row(
            if running { "Running for" } else { "Took" },
            Some(runs::words::duration(execution, now)),
        ),
    ]);
    [
        Section {
            caption: "Model",
            body: model,
        },
        Section {
            caption: if job {
                "Tokens \u{b7} whole job"
            } else {
                "Tokens \u{b7} selected run"
            },
            body: SectionBody::Rows(tokens),
        },
        Section {
            caption: if job { "Time \u{b7} whole job" } else { "Time" },
            body: time,
        },
    ]
}

/// The input paired with message `anchor`, the first message of the
/// selected run, among `messages`, the whole session as read so far, in
/// order: the message right before it, when both carry their numbers in
/// the session and those follow one another, neither number nor message
/// id occurs twice, and that message is an input from the person or a
/// module, not a tool's result or the system's instructions. The reader
/// leaves out messages it can't read, so a gap in the numbers, a number
/// twice or a message with none proves nothing. Whether the transcript's
/// rows keep the two together is the caller's to check.
pub fn paired_input<'a>(messages: &'a [Message], anchor: &str) -> Option<&'a Message> {
    use crate::wire::transcript::{Part, Role};
    let mut at = messages
        .iter()
        .enumerate()
        .filter(|(_, message)| message.message_id == anchor);
    let (at, answer) = at.next().filter(|_| at.next().is_none())?;
    let input = messages.get(at.checked_sub(1)?)?;
    let (Some(asked), Some(answered)) = (input.ordinal, answer.ordinal) else {
        return None;
    };
    let once = |pick: &dyn Fn(&Message) -> bool| messages.iter().filter(|m| pick(m)).count() == 1;
    let paired = asked.checked_add(1) == Some(answered)
        && once(&|m| m.ordinal == Some(asked))
        && once(&|m| m.ordinal == Some(answered))
        && once(&|m| m.message_id == input.message_id)
        && input.role == Role::User
        && !input
            .parts
            .iter()
            .any(|part| matches!(part, Part::Tool { .. }));
    paired.then_some(input)
}

/// A length of time in words, such as "42s", "5m 0s" or "1h 3m".
fn span(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    match seconds {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {}s", s / 60, s % 60),
        s => format!("{}h {}m", s / 3600, (s % 3600) / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::super::run_map::{CHART_LEAST, TRANSCRIPT};

    #[test]
    fn work_dialogs_keep_their_widths_within_bounds() {
        let layout = WorkLayout::default();
        assert_eq!(layout.run_in(2000.), 1400., "the run dialog's default");
        assert_eq!(
            layout.work_in(2000.),
            980.,
            "the transcript dialog's default"
        );
        assert_eq!(layout.with_run(3000.).run_in(4000.), ask_dialog::WIDEST);
        assert_eq!(
            layout.with_run(1800.).run_in(1200.),
            1136.,
            "inside the window"
        );
        assert_eq!(layout.transcript_in(1000.), TRANSCRIPT);
        assert_eq!(
            layout.with_transcript(900.).transcript_in(1000.),
            1000. - CHART_LEAST,
            "the chart keeps its least"
        );
        assert_eq!(
            layout.with_transcript(10.).transcript_in(1000.),
            RUN_TRANSCRIPT_LEAST
        );
    }
    use super::*;
    use crate::wire::session_facts::{SessionModel, SessionUsage};

    #[test]
    fn a_length_of_time_reads_in_its_largest_two_units() {
        assert_eq!(super::span(42_000), "42s");
        assert_eq!(super::span(300_000), "5m 0s");
        assert_eq!(super::span(3_780_000), "1h 3m");
        assert_eq!(
            super::span(-5),
            "0s",
            "a clock that went back reads as none"
        );
    }

    fn item(kind: &str, state: &str) -> Work {
        serde_json::from_value(serde_json::json!({
            "id": "wi_1", "type": kind, "title": "Read the notes", "state": state,
            "model": "given/model", "started_at": 0, "ended_at": 42_000,
            "session": {"runner":"broca","harness":"broca","session":"session-1"},
        }))
        .unwrap()
    }

    fn worker(state: &str) -> Worker {
        let Some(Opening::Transcript(work)) = opening(&item("Mason", state)) else {
            panic!("the row has a session");
        };
        Worker::from_work(&work).unwrap()
    }

    #[test]
    fn chart_takes_precedence_over_tasks_and_work_with_no_session_does_not_open() {
        for kind in ["Athena", "Spec"] {
            let mut item = item(kind, "done");
            item.run = Some("run-1".into());
            assert!(matches!(
                opening(&item),
                Some(Opening::Chart { run: "run-1", .. })
            ));
        }
        let mut item = item("Sidekick", "done");
        item.session = None;
        assert!(opening(&item).is_none());
        item.executions = ["First question", "Second question"]
            .into_iter()
            .enumerate()
            .map(|(i, label)| crate::model::Execution {
                execution_id: None,
                raw_session: None,
                session: format!("session-{i}"),
                run_ids: vec![],
                runner: Some("broca".into()),
                harness: Some("broca".into()),
                label: Some(label.into()),
                task: None,
                released: false,
            })
            .collect();
        let Some(Opening::Transcript(work)) = opening(&item) else {
            panic!("tasks can be read")
        };
        assert!(work.task_choices());
        assert!(work.shows(&work.tasks[0]));
        assert!(!work.shows(&work.tasks[1]));
        assert_eq!(work.heading(), "Sidekick · Read the notes");
    }

    #[test]
    fn details_keeps_absent_counts_distinct_from_zero_and_prefers_the_sessions_model() {
        let facts = SessionFacts {
            model: Some(SessionModel {
                model: "actual".into(),
                provider: None,
                variant: None,
                default_variant: Some("high".into()),
            }),
            usage: Some(SessionUsage {
                input: Some(0),
                reasoning: Some(9),
                unreported_steps: Some(2),
                ..SessionUsage::default()
            }),
        };
        let details = details(
            &worker("running"),
            Ok(&facts),
            None,
            62_000,
            crate::clock::Zone::Local,
        );
        assert_eq!(
            details.each_ref().map(|section| section.caption),
            [
                "Model",
                "Tokens · whole session",
                "Time",
                "Context breakdown"
            ]
        );
        let rows = |index: usize| match &details[index].body {
            SectionBody::Rows(rows) => rows.iter().map(Figure::spoken).collect::<Vec<_>>(),
            _ => panic!("expected figures"),
        };
        assert_eq!(
            rows(0),
            ["Provider: –", "Model: actual", "Effort: high (default)"]
        );
        assert_eq!(
            rows(1),
            [
                "New input: 0",
                "Read from cache: –",
                "Written to cache: –",
                "Output: –",
                "of which reasoning: 9",
                "Steps: –",
                "Steps without counts: 2"
            ]
        );
        assert_eq!(
            &rows(2)[1..],
            ["Finished: Still running", "Running for: 1m 2s"]
        );
        assert!(matches!(details[3].body, SectionBody::Note("Reading…")));
    }

    #[test]
    fn details_distinguishes_unread_refused_and_unreported_totals() {
        let worker = worker("done");
        for (facts, expected) in [
            (Err(None), "Reading…"),
            (Err(Some("No reply")), "No reply"),
            (
                Ok(&SessionFacts::default()),
                "No step has reported its tokens yet.",
            ),
        ] {
            let [model, tokens, time, _] =
                details(&worker, facts, None, 62_000, crate::clock::Zone::Local);
            assert!(matches!(tokens.body, SectionBody::Note(note) if note == expected));
            assert!(
                matches!(model.body, SectionBody::Rows(rows) if rows[0].value == "given" && rows[1].value == "model")
            );
            assert!(
                matches!(time.body, SectionBody::Rows(rows) if rows[2].spoken() == "Took: 42s")
            );
        }
    }

    #[test]
    fn only_the_visible_tab_takes_its_keys_and_breakdown_picks_wrap() {
        use SideAction::*;
        use SideKey::*;
        let (details, steps) = (SideTab::Details, SideTab::Steps);
        assert_eq!(
            side_key(Letter("i", false), true, false, details, true),
            Some(Toggle)
        );
        assert_eq!(
            side_key(Letter("i", false), false, false, details, true),
            None
        );
        assert_eq!(
            side_key(Letter("t", false), true, false, details, true),
            None
        );
        assert_eq!(
            side_key(Letter("t", false), true, true, details, true),
            Some(SwitchTab)
        );
        assert_eq!(
            side_key(Letter("b", true), true, true, details, true),
            Some(PickPart(-1))
        );
        assert_eq!(side_key(Letter("b", false), true, true, steps, false), None);
        assert_eq!(side_key(Move(1), true, true, details, true), None);
        assert_eq!(
            side_key(Move(1), true, true, steps, false),
            Some(PickStep(1))
        );
        assert_eq!(side_key(Confirm, true, true, steps, false), Some(OpenStep));
        assert_eq!(side_key(Confirm, true, true, details, true), Some(OpenPart));
        assert_eq!(pick_part(None, -1, 3), Some(2));
        assert_eq!(pick_part(Some(2), 1, 3), Some(0));
        assert_eq!(pick_part(Some(0), 1, 0), None);
    }

    #[test]
    fn work_side_offers_no_context_part_keys_without_parts() {
        let details = SideTab::Details;
        assert_eq!(side_hints(details, false), &[(&["t"] as &[_], TAB_HINT)]);
        for key in [
            SideKey::Letter("b", false),
            SideKey::Letter("b", true),
            SideKey::Confirm,
        ] {
            assert_eq!(side_key(key, true, true, details, false), None);
        }
    }

    /// A made-up execution: a run of its own, or a job's, with the whole
    /// figures `whole`, figures for the list's dates `range` that must
    /// never show, and a start and end.
    fn execution(job: bool, started: Option<i64>, whole: serde_json::Value) -> Execution {
        let range = serde_json::json!({
            "calls": 900, "cost": [], "covered_by_plan_calls": 0,
            "list_value": list_value(),
            "tokens": {"input": 901, "cache_read": 902, "cache_write": 903, "output": 904,
                       "reasoning": 905},
        });
        let id = if job {
            serde_json::json!({"job_kind": "worker", "id": "job-1"})
        } else {
            serde_json::json!({"runner": "broca", "run_id": "run-1"})
        };
        serde_json::from_value(serde_json::json!({
            "key": {"computer": "c", "kind": if job { "job" } else { "run" }, "id": id},
            "sort_start_ms": 1, "started_at_ms": started, "ended_at_ms": 1_797_272_536_000_i64,
            "status": "succeeded",
            "runners": [{"runner": "broca", "harness": "broca"}],
            "models": [{"provider": "anthropic", "model": "sonnet", "range": range, "whole": whole}],
            "range": range,
            "whole": whole,
        }))
        .expect("an execution")
    }

    fn figures(tokens: serde_json::Value, calls: u64) -> serde_json::Value {
        serde_json::json!({
            "calls": calls, "cost": [], "covered_by_plan_calls": 0,
            "list_value": list_value(),
            "tokens": tokens,
        })
    }

    fn list_value() -> serde_json::Value {
        serde_json::json!({"currency": "USD", "nanos": 0, "not_yet_valued_hours": 0,
            "unvalued": {"by_reason": {}, "measurements": 0, "tokens": 0}})
    }

    fn spoken(section: &Section<'_>) -> Vec<String> {
        match &section.body {
            SectionBody::Rows(rows) => rows.iter().map(Figure::spoken).collect(),
            _ => panic!("expected figures"),
        }
    }

    const STARTED: i64 = 1_797_272_531_000;

    #[test]
    fn a_runs_details_show_each_whole_count_as_given_and_never_the_dates() {
        let zone = crate::clock::Zone::Utc;
        let tokens = serde_json::json!({"input": 4, "cache_read": 41_453, "cache_write": 5_243,
                                        "output": 209, "reasoning": 17});
        let run = execution(false, Some(STARTED), figures(tokens, 3));
        let [model, tokens, time] = run_details(&run, &Default::default(), STARTED, zone);
        assert_eq!(
            [model.caption, tokens.caption, time.caption],
            ["Model", "Tokens \u{b7} selected run", "Time"]
        );
        assert_eq!(spoken(&model), ["Harness: Model Runner", "Model: sonnet"]);
        // Each role as the service gave it: new input apart from the
        // cache, and reasoning a part of the output, not added to it.
        assert_eq!(
            spoken(&tokens),
            [
                "New input: 4",
                "Read from cache: 41,453",
                "Written to cache: 5,243",
                "Output: 209",
                "of which reasoning: 17",
                "Calls: 3"
            ]
        );
        assert_eq!(
            spoken(&time),
            ["Started: 18:22:11", "Finished: 18:22:16", "Took: 5 s"]
        );
    }

    #[test]
    fn counts_the_service_left_out_read_as_a_dash_and_a_job_says_so() {
        let zone = crate::clock::Zone::Utc;
        // Only some roles counted, and a job of one run.
        let partial = serde_json::json!({"input": 0, "output": 12});
        let job = execution(true, Some(STARTED), figures(partial, 1));
        let [_, tokens, time] = run_details(&job, &Default::default(), STARTED, zone);
        assert_eq!(
            [tokens.caption, time.caption],
            ["Tokens \u{b7} whole job", "Time \u{b7} whole job"]
        );
        assert_eq!(
            spoken(&tokens),
            [
                "New input: 0",
                "Read from cache: \u{2013}",
                "Written to cache: \u{2013}",
                "Output: 12",
                "Calls: 1"
            ]
        );
        // A run that made no call: no count at all, and none of them zero.
        let idle = execution(false, None, figures(serde_json::json!({}), 0));
        let [_, tokens, time] = run_details(&idle, &Default::default(), STARTED, zone);
        assert_eq!(
            spoken(&tokens),
            [
                "New input: \u{2013}",
                "Read from cache: \u{2013}",
                "Written to cache: \u{2013}",
                "Output: \u{2013}",
                "Calls: 0"
            ]
        );
        assert_eq!(spoken(&time)[0], "Started: \u{2013}");
    }

    #[test]
    fn only_a_run_of_its_own_names_its_start_beside_its_line_and_title() {
        let zone = crate::clock::Zone::Utc;
        let run = execution(false, Some(STARTED), figures(serde_json::json!({}), 1));
        assert_eq!(run_divider(&run, zone), "Selected run \u{b7} 18:22:11");
        assert_eq!(
            run_subtitle(&run, zone),
            "Run transcript \u{b7} 14 Dec, 18:22:11"
        );
        for other in [
            execution(true, Some(STARTED), figures(serde_json::json!({}), 1)),
            execution(false, None, figures(serde_json::json!({}), 1)),
        ] {
            assert_eq!(run_divider(&other, zone), "Selected run");
            assert_eq!(run_subtitle(&other, zone), "Run transcript");
        }
    }

    fn message(id: &str, ordinal: Option<u64>, role: &str) -> Message {
        let mut message = serde_json::json!({"messageId": id, "role": role,
            "parts": [{"type": "text", "text": "words"}]});
        if let Some(ordinal) = ordinal {
            message["ordinal"] = ordinal.into();
        }
        serde_json::from_value(message).expect("a message")
    }

    #[test]
    fn only_an_input_numbered_right_before_the_reply_is_paired_with_it() {
        let input = |id| message(id, Some(4), "user");
        let reply = message("r", Some(5), "assistant");
        let paired =
            |messages: &[Message]| paired_input(messages, "r").map(|m| m.message_id.clone());
        assert_eq!(paired(&[input("p"), reply.clone()]).as_deref(), Some("p"));
        let called = serde_json::json!({"messageId": "p", "ordinal": 4, "role": "user", "parts": [
            {"type": "text", "text": "words"},
            {"type": "tool", "tool": "bash", "status": "completed", "arguments": {"command": "ls"}},
        ]});
        let called: Message = serde_json::from_value(called).expect("a message with a call");
        for (case, messages) in [
            ("the first message", vec![reply.clone()]),
            ("a gap", vec![message("p", Some(3), "user"), reply.clone()]),
            ("no number", vec![message("p", None, "user"), reply.clone()]),
            (
                "a number twice",
                vec![input("o"), input("p"), reply.clone()],
            ),
            (
                "the reply twice",
                vec![input("p"), reply.clone(), reply.clone()],
            ),
            (
                "a tool's result",
                vec![message("p", Some(4), "tool"), reply.clone()],
            ),
            (
                "the system",
                vec![message("p", Some(4), "system"), reply.clone()],
            ),
            (
                "a model's reply",
                vec![message("p", Some(4), "assistant"), reply.clone()],
            ),
            ("a call's input", vec![called, reply.clone()]),
        ] {
            assert_eq!(paired(&messages), None, "{case}");
        }
    }
}
