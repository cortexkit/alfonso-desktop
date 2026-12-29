//! The dialog that reads a consult or campaign: the chart on the left and the
//! picked step on the right. Core chooses their words, layout, and picks.

mod map;
pub(crate) mod scene;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use alfonso_core::history::Shown;
use alfonso_core::panes::ask_dialog::{Edge, WidthChange};
use alfonso_core::panes::run_map::{self as rules, Side, StateMark, StepFacts, View};
use alfonso_core::panes::run_tree::{Tree, lay_out};
use alfonso_core::panes::work::Kind;
use alfonso_core::panes::work_side::{self as side_rules, SideTab, WorkLayout, Worker};
use alfonso_core::wire::graph::{Graph, Runs};
use alfonso_core::wire::transcript::Key as SessionKey;
use rune::{Color, Cursor, El, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text};

use super::{LINE_HEIGHT, step_log, work, work_side};
use crate::chat::{pane as chat, subject::Subject};
use crate::dialog::{
    Dialog, FOOT_HEIGHT, Foot, Frame, Ground, Head, frame_text, head_tile, resize,
};
use crate::holder::pane_key;
use crate::palette::Palette;
use crate::source::run_chart_reads::Opening;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{S4, S6, S8, S10, S12, S16};
use crate::ui::{REGULAR, SEMIBOLD};

pub(crate) const SIDE: &str = "run-chart-side";
// The two modal transcript readers share the step log's pagination and retention scope.
pub(crate) const READER_PANE: u64 = crate::dialog::work::PANE;
const DIVIDER: f32 = 1.;

/// The view of the run in this dialog, kept when an updated chart arrives.
pub struct Opened {
    pub(crate) run: String,
    /// Names this dialog's own read among those of every window.
    chart: Opening,
    agent: String,
    title: String,
    view: Cell<Option<View>>,
    room: Cell<(f32, f32)>,
    tree: RefCell<Option<(String, Rc<Tree>)>>,
    drag: Option<(Option<usize>, View)>,
    opening_zoom: Option<f32>,
    drawn: Cell<(f32, f32)>,
    resizing: Option<resize::Drag<Handle, WorkLayout>>,
    pub(crate) side: work_side::Side,
}

impl Opened {
    pub fn reading(&self) -> Shown {
        Shown::Run {
            run: self.run.clone(),
            agent: self.agent.clone(),
            title: self.title.clone(),
        }
    }

    pub(crate) fn session(&self, s: &App) -> Option<(Subject, SessionKey)> {
        Subject::step(&self.run, &self.agent, runs(s, self)?.picked_step()?)
    }

    fn worker(&self, s: &App) -> Option<Worker> {
        Worker::from_step(runs(s, self)?.picked_step()?)
    }

    /// Whether the chart's first read failed; none before it answered.
    pub(crate) fn read_failed(&self, s: &App) -> Option<bool> {
        Some(runs(s, self)?.read.as_ref()?.is_err())
    }

    fn tree(&self, graph: &Graph) -> Rc<Tree> {
        let mut held = self.tree.borrow_mut();
        if let Some((_, tree)) = held
            .as_ref()
            .filter(|(version, _)| version == &graph.version)
        {
            return tree.clone();
        }
        let tree = Rc::new(lay_out(&graph.nodes));
        *held = Some((graph.version.clone(), tree.clone()));
        tree
    }
}

/// What was read for the chart `opened`.
fn runs<'a>(s: &'a App, opened: &Opened) -> Option<&'a Runs> {
    s.data.run_charts.get(&opened.chart).map(|read| &read.runs)
}

impl App {
    /// Ends the read of each chart whose dialog no window holds any more,
    /// open or under another dialog. Everything that closes, replaces or
    /// moves a dialog asks this, and so does a window that closes: what one
    /// window does with its dialogs leaves the charts of the others alone.
    pub(crate) fn settle_run_charts(&mut self) {
        let open: Vec<Opening> = self
            .windows
            .iter()
            .flat_map(|window| {
                window
                    .dialog
                    .iter()
                    .chain(window.covered_dialogs.iter().map(|(under, _)| under))
            })
            .filter_map(|dialog| match dialog {
                Dialog::RunChart(opened) => Some(opened.chart.clone()),
                _ => None,
            })
            .collect();
        let held = crate::shown::Shown::peek(&self.data.run_charts);
        if held.openings().any(|opening| !open.contains(opening)) {
            self.data.run_charts.keep(&open);
        }
    }
}

fn opened(s: &mut App, which: impl Which) -> Option<&mut Opened> {
    match &mut *s.windows.get_mut(which).dialog {
        Some(Dialog::RunChart(opened)) => Some(opened),
        _ => None,
    }
}

pub(crate) fn side_in_sight(s: &App, which: impl Which) -> Option<(SideTab, Worker)> {
    let Some(Dialog::RunChart(opened)) = &*s.windows.get(which).dialog else {
        return None;
    };
    let worker = opened.worker(s)?;
    Some((opened.side.wanted(&s.work_side, &worker)?, worker))
}

/// The ids of the models that the chart open in window `which` names, each
/// once.
pub(crate) fn model_ids(s: &App, which: impl Which) -> Vec<String> {
    let Some(Dialog::RunChart(opened)) = &*s.windows.get(which).dialog else {
        return Vec::new();
    };
    let graph = runs(s, opened).and_then(|runs| runs.read.as_ref()?.as_ref().ok());
    let mut ids: Vec<String> = Vec::new();
    for node in graph.into_iter().flat_map(|graph| &graph.nodes) {
        if let Some(model) = &node.model
            && !ids.contains(model)
        {
            ids.push(model.clone());
        }
    }
    ids
}

/// Opens the run, leaving the chart ready for keyboard navigation.
pub(crate) fn open(s: &mut App, run: &str, agent: &str, title: &str, tx: &mut Tx) {
    install(s, tx.window_key(), run, agent, title);
    tx.instant();
    crate::ui::focus(tx, map::CHART);
}

fn install(s: &mut App, which: impl Which, run: &str, agent: &str, title: &str) {
    let chart = s.data.run_charts.begin(run);
    s.open_dialog(
        which,
        Dialog::RunChart(Box::new(Opened {
            run: run.into(),
            chart,
            agent: agent.into(),
            title: title.into(),
            view: Cell::new(None),
            room: Cell::new((0., 0.)),
            tree: RefCell::new(None),
            drag: None,
            opening_zoom: None,
            drawn: Cell::default(),
            resizing: None,
            side: work_side::Side::default(),
        })),
    );
}

pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.focused() == Some(map::CHART) {
        // Arrows move through the chart until the reader or its step log has focus.
        map::key(s, ev, tx) || side_key(s, ev, tx)
    } else {
        step_log::row_has_focus(READER_PANE, tx) && side_key(s, ev, tx)
    }
}

fn side_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(Dialog::RunChart(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return false;
    };
    opened
        .worker(s)
        .is_some_and(|worker| work_side::key(s, READER_PANE, &worker, ev, tx))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Handle {
    Edge(Edge),
    Split,
}

fn gesture(s: &mut App, which: impl Which, handle: Handle, span: f32, event: resize::Gesture) {
    let Some(Dialog::RunChart(opened)) = &mut *s.windows.get_mut(which).dialog else {
        return;
    };
    let prefs = &mut s.work_side;
    if let Some(change) = resize::Drag::follow(
        &mut opened.resizing,
        &mut prefs.layout,
        (handle, span),
        event,
        |before, span, dx| match handle {
            Handle::Edge(edge) => before.with_run(edge.width(span, dx)),
            Handle::Split => before.move_split(span, dx),
        },
        |before| match handle {
            Handle::Edge(_) => before.reset_run(),
            Handle::Split => before.reset_split(),
        },
        true,
    ) {
        prefs.save(&s.saves, change, s.windows.get(which).gate.looks_only());
    }
}

pub(crate) fn edges(window: WindowId, width: f32) -> [El; 2] {
    resize::edges(
        ["run-edge-left", "run-edge-right"],
        move |s, edge, event| {
            gesture(s, window, Handle::Edge(edge), width, event);
        },
    )
}

pub(crate) fn resize_key(s: &mut App, which: impl Which, ev: &KeyEvent) -> bool {
    let Some(Dialog::RunChart(opened)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let (width, transcript) = opened.drawn.get();
    let prefs = &mut s.work_side;
    let layout = if let Some(key) = resize::width_key(ev) {
        prefs.layout.run_width_key(key, width)
    } else if let Some(layout) =
        prefs
            .layout
            .split_key(resize::key_name(ev), ev.mods.cmd, ev.mods.alt, transcript)
    {
        layout
    } else {
        return false;
    };
    prefs.layout = layout;
    prefs.save(
        &s.saves,
        WidthChange::Commit,
        s.windows.get(which).gate.looks_only(),
    );
    true
}

fn divider(s: &InWindow, transcript: f32) -> El {
    let window = s.id();
    // The easy-to-grab area straddles the ruled line without moving either
    // column. It reaches over both columns, so the line paints after them;
    // it stays inside the dialog, under anything opened over it.
    el().w(DIVIDER).h_full().paint_order(1).child(
        resize::handle(
            "run-split",
            "Share the dialog between the chart and the transcript",
            move |s, event| gesture(s, window, Handle::Split, transcript, event),
        )
        .pin(Some(-4.), Some(0.), None, Some(0.))
        .w(9.)
        .child(el().w(DIVIDER).h_full().fill(s.palette.rule)),
    )
}

pub(crate) fn draw(s: &InWindow, opened: &Opened, window: [f32; 2]) -> Frame {
    let p = &s.palette;
    let width = s.work_side.layout.run_in(window[0]);
    let columns = width - DIVIDER;
    // Its read began before the dialog opened. Without one the chart says
    // that it is being read.
    let unread;
    let runs = match runs(s, opened) {
        Some(runs) => runs,
        None => {
            unread = Runs::showing(&opened.run);
            &unread
        }
    };
    let graph = runs.read.as_ref().and_then(|read| read.as_ref().ok());
    let worker = opened.worker(s);
    let (transcript_width, side_room) = s.work_side.layout.run_columns(columns, worker.is_some());
    opened.drawn.set((width, transcript_width));
    opened
        .side
        .saw(s, side_room.unwrap_or_default(), worker.as_ref());
    let details = worker.as_ref().zip(side_room).and_then(|(worker, room)| {
        opened
            .side
            .wanted(&s.work_side, worker)
            .map(|_| work_side::draw(s, READER_PANE, &opened.side, Some(worker), room))
    });
    let side = rules::side(runs, &s.data.model_names, s.fleet_model().now, s.zone());
    let has_transcript = matches!(side, Side::Transcript(_));
    let side = match side {
        Side::Empty => el(),
        Side::Facts(facts) => draw_facts(facts, s),
        Side::Transcript(_) => transcript(s, opened, runs, opened.side.fits()),
    };
    let head = header(s, opened, graph);
    let mut foot = Foot::new([
        alfonso_core::history::HISTORY_HINT,
        side_rules::WIDTH_HINT,
        rules::SPLIT_HINT,
    ]);
    if has_transcript {
        foot.hints.extend([
            (&["j", "k"] as &[_], rules::TRANSCRIPT_HINT),
            (&["Page Up", "Page Down", "Space"], side_rules::PAGE_HINT),
            (&["Home", "End"], side_rules::ENDS_HINT),
        ]);
    }
    if let Some(worker) = &worker {
        opened.side.hints(s, worker, &mut foot);
    }
    if graph.is_some() {
        foot.hints.extend(rules::CHART_HINTS);
    }
    let height = (rules::dialog_height(window[1]) - head.height(width) - FOOT_HEIGHT).max(0.);
    Frame {
        width,
        label: opened.title.clone(),
        ground: Ground::Flat(p.sheet),
        scroll: false,
        focus_surface: false,
        head,
        body: col()
            .key("run-dialog")
            .w_full()
            .h(height)
            .min_h(0.)
            .shrink()
            .child(
                row()
                    .w_full()
                    .grow(1.)
                    .min_h(0.)
                    .shrink()
                    .child(map::draw(s, opened, runs, graph))
                    .child(divider(s, transcript_width))
                    .child(
                        col()
                            .key(SIDE)
                            .w(transcript_width)
                            .h_full()
                            .min_h(0.)
                            .fill(p.sheet)
                            .child(side),
                    )
                    .children(details),
            ),
        foot,
    }
}

fn header(s: &App, opened: &Opened, graph: Option<&Graph>) -> Head {
    let p = &s.palette;
    let kind = match graph.map(|g| g.kind.as_str()) {
        Some("consult") => Kind::Athena,
        _ => Kind::Campaign,
    };
    let mut head = Head::new(s, &opened.title);
    head.tile = Some(head_tile(work::kind_icon(kind), p.sheet_2, p.ink_2));
    head.subtitle_content = graph.map(|graph| {
        let line = frame_text(rules::head_line(graph), 12., 16., REGULAR, p.ink_3)
            .min_w(0.)
            .shrink()
            .truncate();
        let line = match rules::pause_tip(graph, s.fleet_model().now, s.zone()) {
            Some(tip) => line.help(tip),
            None => line,
        };
        row()
            .min_w(0.)
            .shrink()
            .center_y()
            .gap(S6)
            .child(dot(graph.shown_state(), 7., p))
            .child(line)
    });
    head
}

fn transcript(s: &InWindow, opened: &Opened, runs: &Runs, details_fit: bool) -> El {
    let (subject, session) = opened.session(s).expect("the step has a session");
    let step = runs.picked_step();
    let p = &s.palette;
    let body = if s.data.chat_refused(&session) {
        super::transcript_notice(
            s,
            READER_PANE,
            &alfonso_core::wire::transcript::NotReadable::words(sentences::Language::English),
        )
        .body
    } else {
        chat::reader(s, READER_PANE, subject.clone()).unwrap_or_else(|| {
            let notice = rules::step_notice(step).map_or_else(
                || s.data.transcript_notice(Some(&session), rules::READING),
                str::to_owned,
            );
            words(notice, 12.5, REGULAR, p.ink_3).wrap().px(S16).py(S10)
        })
    };
    col()
        .key(pane_key(READER_PANE))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .focusable(true)
        .no_focus_ring()
        .on_key(move |s: &mut App, ev, tx| {
            // A row of the step log leaves its Return to the reader.
            let readers = ev.key == rune::Key::Enter && step_log::row_has_focus(READER_PANE, tx);
            if !readers && crate::ui::presses_a_control(ev, tx) {
                return false;
            }
            side_key(s, ev, tx) || chat::read_key(s, READER_PANE, &subject, ev, tx)
        })
        .child(
            row()
                .w_full()
                .min_w(0.)
                .shrink()
                .center_y()
                .gap(S8)
                .px(S16)
                .py(7.)
                .child(words(
                    alfonso_core::panes::work_side::WorkSession::CAPTION.to_uppercase(),
                    10.5,
                    SEMIBOLD,
                    p.ink_3,
                ))
                .children(step.map(|step| {
                    words(&step.label, 11.5, REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate()
                }))
                .children(details_fit.then(|| el().grow(1.)))
                .children(details_fit.then(|| work_side::switch(s))),
        )
        .child(body)
}

fn draw_facts(facts: StepFacts<'_>, s: &App) -> El {
    let p = &s.palette;
    let now = s.fleet_model().now;
    let list = col()
        .w_full()
        .padding(S16)
        .gap(S4)
        .children(facts.lines.into_iter().map(|(name, value)| {
            row()
                .w_full()
                .min_w(0.)
                .gap(S10)
                .py(3.)
                .border_sides([0., 0., 1., 0.], p.sheet_3)
                .border_layout()
                .child(words(name, 12., REGULAR, p.ink_3).w(90.))
                .child(
                    words(value, 12., REGULAR, p.ink)
                        .min_w(0.)
                        .shrink()
                        .wrap_anywhere(),
                )
        }))
        .children(
            facts
                .heading
                .map(|heading| words(heading, 11.5, REGULAR, p.ink_3).pt(S12)),
        )
        .children(facts.held.into_iter().enumerate().map(|(i, step)| {
            let status = rules::status(step, now, s.zone());
            let id = step.id.clone();
            row()
                .key(format!("held-{i}"))
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S8)
                .py(3.)
                .role("button")
                .focusable(true)
                .cursor(Cursor::Pointer)
                .label(rules::step_label(step, now, s.zone()))
                .on_press(move |s: &mut App, tx: &mut Tx| map::pick(s, &id, tx))
                .child(dot(step.shown_state(), 7., p))
                .child(
                    words(&step.label, 12., REGULAR, p.ink)
                        .min_w(0.)
                        .shrink()
                        .grow(1.)
                        .truncate(),
                )
                .child(
                    words(status, 11.5, REGULAR, p.ink_3)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
        }));
    col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .child(list)
}

fn words(value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    scaled_words(value, size, size * LINE_HEIGHT, weight, color)
}

fn scaled_words(value: impl Into<String>, size: f32, height: f32, weight: f32, color: Color) -> El {
    text(value.into())
        .font(TextStyle::new(size, weight).lh(height))
        .color(color)
        .nowrap()
}

fn dot(state: &str, size: f32, p: &Palette) -> El {
    let dot = el().size(size, size).radius(size / 2.).a11y_hidden();
    match rules::state_mark(state) {
        StateMark::Done => dot.fill(p.ok),
        StateMark::Active => dot.fill(p.warn),
        StateMark::Failed => dot.fill(p.danger),
        StateMark::Held => dot.fill(p.ink_3),
        StateMark::Faint => dot.fill(p.ink_4),
        StateMark::Hollow => dot.border(1., p.ink_3).border_layout(),
    }
}

#[cfg(test)]
mod tests;
