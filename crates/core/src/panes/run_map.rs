//! The rules of the chart dialog for a consult or campaign, without a window.

use super::run_tree::Tree;
use super::viewport::{Limits, fit_scale};
pub use super::viewport::{STEP, View};
use crate::clock::Zone;
use crate::model::written_at;
use crate::phrases::capitalized;
use crate::wire::graph::{Graph, Node, Runs, SessionRef};
use crate::wire::model_names::{self, Names};
use alfonso_wire::model_options::Options;

/// How far the chart may be zoomed out and in.
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 2.;
const ZOOM: Limits = Limits(MIN_ZOOM, MAX_ZOOM);
/// The run opens at least this large, so its cards can be read, even when
/// the whole run would only fit smaller; 0 fits it whole.
const OPEN_ZOOM: f32 = 0.8;
/// Room left around the chart when it is fitted, and above it when opened.
const MARGIN: f32 = 30.;

/// The chart's pick and zoom keys, separate from the transcript's scrolling keys.
pub const CHART_HINTS: &[(&[&str], &str)] = &[
    (&["Home", "End"], "First or last step"),
    (&["←", "→", "↑", "↓", "h", "j", "k", "l"], "Pick step"),
    (&["+", "−"], "Zoom"),
    (&["0"], "Fit"),
];
/// Scrolls text when the transcript, rather than the chart, holds focus.
pub const TRANSCRIPT_HINT: &str = "Scroll transcript";
pub const SPLIT_HINT: (&[&str], &str) = (
    if cfg!(target_os = "macos") {
        &["⌘⌥←", "⌘⌥→"]
    } else {
        &["Ctrl+Alt+←", "Ctrl+Alt+→"]
    },
    "Resize chart and transcript",
);
impl View {
    /// The view that fits `bounds` in a map of `size`, centred across and
    /// starting near the top. `opening` keeps it at least [`OPEN_ZOOM`]
    /// and at most 1, so a large run opens readable at its first step
    /// rather than tiny.
    pub fn fit(bounds: (f32, f32, f32, f32), size: (f32, f32), opening: bool) -> View {
        let (x0, y0, x1, y1) = bounds;
        let (w, h) = size;
        let fits = fit_scale(
            ((x1 - x0).max(1.), (y1 - y0).max(1.)),
            (w - 2. * MARGIN, h - 2. * MARGIN),
        );
        let k = if opening {
            fits.clamp(OPEN_ZOOM, 1.)
        } else {
            fits.clamp(MIN_ZOOM, 1.)
        };
        View {
            x: w / 2. - (x0 + x1) / 2. * k,
            y: MARGIN - y0 * k,
            k,
        }
    }

    /// This view zoomed by `factor`, keeping the map's point `about` still.
    pub fn zoomed(self, factor: f32, about: (f32, f32)) -> View {
        ZOOM.zoomed(self, factor, about)
    }

    /// Zooms by `factor` about the middle of a map of `size`.
    pub fn zoomed_at_centre(self, factor: f32, size: (f32, f32)) -> View {
        ZOOM.zoomed_at_centre(self, factor, size)
    }

    /// Pans by the wheel's point delta, or zooms about `about` with the window modifier held.
    pub fn scrolled(self, delta: (f32, f32), zoom: bool, about: (f32, f32)) -> View {
        ZOOM.scrolled(self, delta, zoom, about)
    }

    /// Zooms about the pointer by the magnification the trackpad reports.
    pub fn pinched(self, delta: f32, about: (f32, f32)) -> View {
        ZOOM.pinched(self, delta, about)
    }

    /// This view moved the least that brings the chart's `rect` into a map
    /// of `size`, with a margin.
    pub fn revealing(self, rect: (f32, f32, f32, f32), size: (f32, f32)) -> View {
        let (x, y) = self.at((rect.0, rect.1));
        let (w, h) = (rect.2 * self.k, rect.3 * self.k);
        let shift = |start: f32, length: f32, room: f32| {
            let margin = 16.;
            if start < margin {
                margin - start
            } else if start + length > room - margin {
                (room - margin - start - length).max(margin - start)
            } else {
                0.
            }
        };
        View {
            x: self.x + shift(x, w, size.0),
            y: self.y + shift(y, h, size.1),
            k: self.k,
        }
    }
}

/// Where a chart key moves the step picked.
#[derive(Clone, Copy)]
pub enum Pick {
    /// Left or right along a row, or up or down between rows.
    Towards(i32, i32),
    /// The first step in the run.
    First,
    /// The last step in the run.
    Last,
}

/// The step picked by the person, or the first if it hasn't been picked yet or is gone.
pub fn picked_index(runs: &Runs, graph: &Graph) -> Option<usize> {
    let step = runs.picked_step()?;
    graph.nodes.iter().position(|n| n.id == step.id)
}

/// The step a chart key reaches, by its index in the run.
pub fn key_pick(pick: Pick, runs: &Runs, graph: &Graph, tree: &Tree) -> Option<usize> {
    match pick {
        Pick::Towards(dx, dy) => tree.towards(picked_index(runs, graph).unwrap_or(0), dx, dy),
        Pick::First => (!graph.nodes.is_empty()).then_some(0),
        Pick::Last => graph.nodes.len().checked_sub(1),
    }
}

/// What the chart says while it has no steps to draw.
pub fn unread(runs: &Runs) -> Option<&str> {
    match &runs.read {
        None => Some("Reading the run\u{2026}"),
        Some(Err(reason)) => Some(reason),
        Some(Ok(_)) => None,
    }
}

/// The mark beside a step's or a run's state.
pub enum StateMark {
    /// A completed step.
    Done,
    /// A step running or waiting for its delivered work to be reviewed.
    Active,
    /// A failed step.
    Failed,
    /// A quiet dot for work that is paused or waiting.
    Held,
    /// A faint dot for queued and other steps.
    Faint,
    /// A hollow ring for a step cancelled or skipped.
    Hollow,
}

/// Paused and waiting steps are quieter than running ones. Steps that ended without running
/// their course are hollow, so they cannot look like steps waiting their turn.
pub fn state_mark(state: &str) -> StateMark {
    use super::work::Phase;
    match Phase::of(state) {
        Phase::Done => StateMark::Done,
        Phase::Running | Phase::Delivered => StateMark::Active,
        Phase::Failed => StateMark::Failed,
        Phase::Paused | Phase::WorkerWaiting => StateMark::Held,
        Phase::Stopped | Phase::Skipped => StateMark::Hollow,
        _ => StateMark::Faint,
    }
}

/// The name of the kind of run.
pub fn kind_words(kind: &str) -> &str {
    match kind {
        "consult" => "Athena consult",
        "campaign" => "Spec campaign",
        other => other,
    }
}

/// The words for a run or step in this state.
pub fn state_words(state: &str) -> String {
    use super::work::Phase;
    match Phase::of(state) {
        Phase::Waiting | Phase::WorkerWaiting => "Waiting".into(),
        Phase::Delivered => "Delivered, waiting for review".into(),
        Phase::Other => state.into(),
        _ => super::work::state_words(state),
    }
}

/// How long a step took, or has run so far; none when its start is unknown.
pub fn took(node: &Node, now: i64) -> Option<String> {
    let start = node.started?;
    let end = node.ended.or_else(|| {
        super::work::Phase::of(node.shown_state())
            .session_open()
            .then_some(now)
    })?;
    let seconds = end
        .saturating_sub(start)
        .saturating_sub(node.paused_total_ms.unwrap_or(0).max(0))
        .max(0)
        / 1000;
    Some(match seconds {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {}s", s / 60, s % 60),
        s => format!("{}h {}m", s / 3600, (s % 3600) / 60),
    })
}

/// A step's model and the effort asked of it by name, as one line.
fn model_line(node: &Node, names: &Names) -> Option<String> {
    let model = model_names::shown(node.model.as_ref()?, None, names);
    Some(match &node.variant {
        Some(effort) => format!("{model} \u{b7} {}", Options::Effort.words(effort)),
        None => model,
    })
}

/// A step's state, with how long it took when known; paused and waiting
/// workers say when that state began instead.
pub fn status(node: &Node, now: i64, zone: Zone) -> String {
    if !super::work::Phase::of(node.shown_state()).over() {
        if let Some(paused) = &node.paused {
            return paused.since(now, zone);
        }
        if let Some(words) = node
            .run_state
            .as_ref()
            .and_then(|state| state.waiting_words(now, zone))
        {
            return words;
        }
    }
    match took(node, now) {
        Some(took) => format!("{} \u{b7} {took}", state_words(node.shown_state())),
        None if never_ran(node) => "Stopped before it started".into(),
        None => state_words(node.shown_state()),
    }
}

/// A step cancelled before it ever started, such as a campaign's slices
/// that never ran because the campaign was cancelled. Its card is drawn
/// faded with a hollow dot, so it never reads as a step still to come.
pub fn never_ran(node: &Node) -> bool {
    super::work::Phase::of(node.shown_state()) == super::work::Phase::Stopped
        && node.started.is_none()
}

/// A step card's lines under its label and state: the model it ran on, and
/// why it stopped, paused or was retried, each when known. A failed or
/// retried step shows both, so its model never gives way to the reason.
pub fn card_lines(node: &Node, names: &Names) -> (Option<String>, Option<String>) {
    let why = node
        .paused
        .as_ref()
        .and_then(|paused| paused.reason.clone())
        .or_else(|| node.detail.as_deref().map(capitalized));
    (model_line(node, names), why)
}

/// What a screen reader says about a step card, including why it is paused if known.
pub fn card_label(node: &Node, now: i64, zone: Zone) -> String {
    match node
        .paused
        .as_ref()
        .and_then(|paused| paused.reason.as_ref())
    {
        Some(reason) => format!("{}, {}: {reason}", node.label, status(node, now, zone)),
        None => step_label(node, now, zone),
    }
}

/// What a screen reader says about a step in a list.
pub fn step_label(node: &Node, now: i64, zone: Zone) -> String {
    format!("{}, {}", node.label, status(node, now, zone))
}

/// The state and detail in the head of a box of steps.
pub fn group_meta(node: &Node, now: i64, zone: Zone) -> String {
    [
        Some(status(node, now, zone)),
        node.detail.as_deref().map(capitalized),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" \u{b7} ")
}

/// What a screen reader says about the head of a box of steps.
pub fn group_label(node: &Node, meta: &str) -> String {
    format!("{}, {meta}", node.label)
}

/// The run's kind, state and size, as the dialog's header says them. The
/// state is the run's as its steps show it ([`Graph::shown_state`]).
pub fn head_line(g: &Graph) -> String {
    let count = match g.total {
        Some(total) => format!("first {} of {total} steps", g.nodes.len()),
        None if g.nodes.len() == 1 => "1 step".to_string(),
        None => format!("{} steps", g.nodes.len()),
    };
    format!(
        "{} \u{b7} {} \u{b7} {count}",
        kind_words(&g.kind),
        state_words(g.shown_state())
    )
}

/// Why the steps holding the run are paused, if there are any.
pub fn pause_tip(graph: &Graph, now: i64, zone: Zone) -> Option<String> {
    let words = graph
        .pauses()
        .iter()
        .map(|paused| paused.words(now, zone))
        .collect::<Vec<_>>()
        .join("\n");
    (!words.is_empty()).then_some(words)
}

/// The lines of known facts about a step that ran in no session.
pub struct StepFacts<'a> {
    /// A label and its value, in the order they show.
    pub lines: Vec<(&'static str, String)>,
    /// The heading above the steps this one holds, when it can hold steps.
    pub heading: Option<&'static str>,
    /// The steps this one holds, in the run's order.
    pub held: Vec<&'a Node>,
}

/// What is known of a step that ran in no session, including the steps it holds.
fn step_facts<'a>(
    graph: &'a Graph,
    node: &Node,
    names: &Names,
    now: i64,
    zone: Zone,
) -> StepFacts<'a> {
    let mut facts: Vec<(&str, String)> = vec![(
        "State",
        node.run_state
            .as_ref()
            .and_then(|state| state.waiting_words(now, zone))
            .unwrap_or_else(|| state_words(node.shown_state())),
    )];
    if let Some(paused) = &node.paused {
        facts[0].1 = paused.since(now, zone);
        if let Some(reason) = &paused.reason {
            facts.push(("Why", reason.clone()));
        }
    }
    if let Some(took) = took(node, now) {
        facts.push(("Took", took));
    }
    if let Some(start) = node.started {
        facts.push(("Started", written_at(start, now, zone)));
    }
    if let Some(model) = model_line(node, names) {
        facts.push(("Model", model));
    }
    if let Some(detail) = &node.detail {
        facts.push(("Detail", capitalized(detail)));
    }
    let held: Vec<&Node> = graph
        .nodes
        .iter()
        .filter(|n| n.group.as_deref() == Some(node.id.as_str()))
        .collect();
    let heading = match node.kind.as_str() {
        "round" => "Steps in this round",
        "slice" => "Attempts in this slice",
        "verify" => "Attempts at this check",
        _ => "",
    };
    let heading = if heading.is_empty() {
        None
    } else if held.is_empty() {
        Some("Nothing has run in it yet.")
    } else {
        Some(heading)
    };
    StepFacts {
        lines: facts,
        heading,
        held,
    }
}

/// What the dialog shows beside the chart for the step picked.
pub enum Side<'a> {
    /// Nothing is picked yet.
    Empty,
    /// The transcript of the session this step ran in.
    Transcript(&'a SessionRef),
    /// The facts of a step that ran in no session.
    Facts(StepFacts<'a>),
}

/// The picked step's transcript if it ran in a session, or what is known of it.
pub fn side<'a>(runs: &'a Runs, names: &Names, now: i64, zone: Zone) -> Side<'a> {
    let graph = runs.read.as_ref().and_then(|read| read.as_ref().ok());
    match (graph, runs.picked_step()) {
        (Some(graph), Some(step)) => match &step.session {
            Some(session) => Side::Transcript(session),
            None => Side::Facts(step_facts(graph, step, names, now, zone)),
        },
        _ => Side::Empty,
    }
}

/// What the transcript of the picked step says before it has messages to show.
pub fn step_notice(step: Option<&Node>) -> Option<&'static str> {
    let Some(step) = step else {
        return Some("Pick a step in the run\u{2019}s chart to read what it did.");
    };
    step.session
        .is_none()
        .then_some("This step ran in no model session, so there is nothing to read.")
}

/// What the transcript of a step says while its session is on its way.
pub const READING: &str = "Reading the step\u{2019}s session\u{2026}";

/// The settings file holding the person's choices of widths for Delegated
/// work dialogs: one file for the transcript dialog and this one, named once.
pub use super::work_side::LAYOUT_FILE as WORK_LAYOUT_FILE;
/// The usual width of the transcript beside the chart.
pub const TRANSCRIPT: f32 = 440.;
/// The least room the transcript beside the chart keeps.
pub const TRANSCRIPT_LEAST: f32 = 320.;
/// The least room the chart keeps.
pub const CHART_LEAST: f32 = 280.;

/// The person's saved widths of the run dialog and its transcript side, when chosen.
#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
pub struct RunWidths {
    /// The run dialog's width, or none for as wide as the window allows up to 1400 points.
    pub run: Option<f32>,
    /// The transcript side's width, or none for its usual width.
    pub transcript: Option<f32>,
}

impl RunWidths {
    /// The dialog's width in a window `viewport` points wide.
    pub fn run_in(self, viewport: f32) -> f32 {
        match self.run {
            Some(width) => super::ask_dialog::width_in(Some(width), width, viewport),
            None => (viewport - 64.).clamp(720., 1400.),
        }
    }

    /// The transcript's width beside the chart, sharing `columns` points while each keeps its least.
    pub fn transcript_in(self, columns: f32) -> f32 {
        let most = (columns - CHART_LEAST).max(TRANSCRIPT_LEAST);
        self.transcript
            .unwrap_or(TRANSCRIPT)
            .clamp(TRANSCRIPT_LEAST, most)
    }
}

/// The run dialog's height in a window `viewport` points high.
pub fn dialog_height(viewport: f32) -> f32 {
    (viewport * 0.86).max(420.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::clock;

    #[test]
    fn step_detail_starts_with_a_capital_in_the_chart_and_beside_it() {
        let graph = crate::wire::graph::tests::sample("paused-campaign");
        let mut node = graph.nodes[0].clone();
        node.paused = None;
        let names = Names::new();
        for (detail, expected) in [
            ("answered", "Answered"),
            ("Already answered.", "Already answered."),
        ] {
            node.detail = Some(detail.into());
            assert_eq!(card_lines(&node, &names).1.as_deref(), Some(expected));
            let facts = step_facts(&graph, &node, &names, 0, Zone::Utc);
            assert!(facts.lines.contains(&("Detail", expected.into())));
            assert!(group_meta(&node, 0, Zone::Utc).ends_with(expected));
        }
    }

    /// A step's facts say the day it started when that wasn't today, and
    /// the year when that isn't this one.
    #[test]
    fn a_step_started_on_another_day_says_that_day() {
        let graph = crate::wire::graph::tests::sample("paused-campaign");
        let mut node = graph.nodes[0].clone();
        let utc = |y, m, d| {
            chrono::NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(17, 26, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        };
        node.started = Some(utc(2026, 11, 12));
        let started = |now| {
            step_facts(&graph, &node, &Names::new(), now, Zone::Utc)
                .lines
                .into_iter()
                .find(|(label, _)| *label == "Started")
                .unwrap()
                .1
        };
        assert_eq!(started(utc(2026, 11, 12) + 3_600_000), "17:26");
        assert_eq!(started(utc(2026, 12, 4)), "12 Nov 17:26");
        assert_eq!(started(utc(2027, 1, 4)), "12 Nov 2026 17:26");
    }

    #[test]
    fn a_steps_active_duration_excludes_all_owner_pauses() {
        let graph = crate::wire::graph::tests::sample("paused-campaign");
        let mut node = graph
            .nodes
            .iter()
            .find(|node| node.run_state.is_some())
            .unwrap()
            .clone();
        let now = 1_800_000_100_000;
        assert_eq!(took(&node, now), Some("0s".into()));
        // A resumed worker retains the pause total, and completion freezes its duration.
        node.paused = None;
        node.run_state = None;
        node.state = "running".into();
        node.started = Some(now - 300_000);
        node.paused_total_ms = Some(120_000);
        assert_eq!(took(&node, now), Some("3m 0s".into()));
        node.state = "done".into();
        node.ended = Some(now);
        assert_eq!(took(&node, now + 300_000), Some("3m 0s".into()));
        node.paused_total_ms = None;
        assert_eq!(took(&node, now), Some("5m 0s".into()));
        node.started = None;
        assert_eq!(took(&node, now), None);
    }

    /// A paused step says since when its owner holds it, where another says
    /// how long it took, and its facts give the owner's reason.
    #[test]
    fn a_paused_step_says_since_when_and_why() {
        let graph = crate::wire::graph::tests::sample("paused-campaign");
        let run = graph.nodes.iter().find(|n| n.paused.is_some()).unwrap();
        let at = run.paused.as_ref().unwrap().at;
        assert_eq!(
            status(run, at + 60_000, crate::clock::Zone::Local),
            format!("Paused since {}", clock(at, crate::clock::Zone::Local))
        );
        assert_eq!(state_words("paused"), "Paused");
        let done = graph.nodes.iter().find(|n| n.state == "done").unwrap();
        assert!(!status(done, at, crate::clock::Zone::Local).starts_with("Paused"));
    }

    /// A seat that failed and was retried shows the model it ran on and why,
    /// each on its own line, so the reason never hides the model.
    #[test]
    fn a_retried_seat_shows_its_model_and_why() {
        // A recorded campaign whose attempts were retried, each with the
        // readable reason its reply gives and the model it ran on.
        let graph = crate::wire::graph::tests::sample("replaced-steps-campaign");
        let seat = graph
            .nodes
            .iter()
            .find(|n| {
                n.detail.as_deref() == Some("retried: stopped at its deadline while still writing")
            })
            .expect("the sample retried an attempt at its deadline");
        let (model, why) = card_lines(seat, &Names::new());
        assert_eq!(model.as_deref(), Some("GPT-6 Astra"));
        assert_eq!(
            why.as_deref(),
            Some("Retried: stopped at its deadline while still writing")
        );
    }

    /// A slice a cancelled campaign never started says so, rather than
    /// reading like a step still to come; one cancelled after it ran keeps
    /// how long it ran.
    #[test]
    fn a_step_cancelled_before_it_started_says_so() {
        let graph = crate::wire::graph::tests::sample("truncated-round-group");
        let mut node = graph
            .nodes
            .iter()
            .find(|n| n.state == "cancelled")
            .expect("the sample cancels a step")
            .clone();
        assert!(status(&node, 0, crate::clock::Zone::Local).starts_with("Stopped \u{b7} "));
        assert!(!never_ran(&node));
        node.started = None;
        node.ended = None;
        assert_eq!(
            status(&node, 0, crate::clock::Zone::Local),
            "Stopped before it started"
        );
        assert!(never_ran(&node));
    }

    /// A campaign its reply still calls running, whose only live step is
    /// paused, says Paused in the dialog's header.
    #[test]
    fn a_campaign_held_by_its_paused_step_reads_paused() {
        let graph = crate::wire::graph::tests::sample("paused-campaign");
        assert_eq!(graph.state, "running");
        assert_eq!(
            head_line(&graph),
            format!(
                "Spec campaign \u{b7} Paused \u{b7} {} steps",
                graph.nodes.len()
            )
        );
    }

    /// Opening fits a small run whole at no more than full size, and keeps a
    /// large one readable, centred across and starting near the top.
    #[test]
    fn a_run_opens_centred_and_readable() {
        let small = View::fit((-100., 0., 100., 200.), (1000., 800.), true);
        assert_eq!(small.k, 1., "a small run isn't drawn larger than full size");
        assert_eq!(small.x, 500., "the run's middle is the map's middle");
        assert_eq!(small.y, MARGIN);
        let large = View::fit((-2000., 0., 2000., 4000.), (1000., 800.), true);
        assert_eq!(large.k, OPEN_ZOOM, "a large run opens readable, not tiny");
        let whole = View::fit((-2000., 0., 2000., 4000.), (1000., 800.), false);
        assert!(
            whole.k < OPEN_ZOOM,
            "0 fits the whole run, however small that makes it"
        );
        assert!(whole.k >= MIN_ZOOM);
    }

    /// Zooming keeps the point under the pointer still, within its limits.
    #[test]
    fn zooming_keeps_the_point_under_the_pointer_still() {
        let view = View {
            x: 100.,
            y: 50.,
            k: 1.,
        };
        let about = (400., 300.);
        let zoomed = view.zoomed(1.5, about);
        // The chart's point that was under the pointer is still there.
        let chart = ((about.0 - view.x) / view.k, (about.1 - view.y) / view.k);
        let (x, y) = zoomed.at(chart);
        assert!((x - about.0).abs() < 0.01 && (y - about.1).abs() < 0.01);
        assert_eq!(view.zoomed(100., about).k, MAX_ZOOM);
        assert_eq!(view.zoomed(0.001, about).k, MIN_ZOOM);
    }

    /// Picking a step out of sight moves the view the least that shows it.
    #[test]
    fn a_step_out_of_sight_is_brought_into_view() {
        let view = View {
            x: 0.,
            y: 0.,
            k: 1.,
        };
        let shown = view.revealing((900., 100., 210., 66.), (1000., 800.));
        assert!(shown.x < 0., "the view moved left");
        let (x, _) = shown.at((900., 100.));
        assert!(
            x + 210. <= 1000. - 16. + 0.01,
            "the step's right edge is in view"
        );
        assert_eq!(view.revealing((100., 100., 210., 66.), (1000., 800.)), view);
    }
}
