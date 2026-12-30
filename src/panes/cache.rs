//! Shows how much of each model prompt came from the provider's cache.

mod chart;
pub(crate) mod scenes;
mod table;

#[cfg(test)]
mod history_tests;
#[cfg(test)]
mod live_tests;

use alfonso_core::model::{Agent, ViewRef};
use alfonso_core::panes::cache::{
    self as rules, CacheRep, ChartWindow, Fared, Figures, Folds, Grid, Ledger, Rows, Sight, Step,
    Subject, Zoom,
};
use alfonso_core::panes::context as context_rules;
use alfonso_core::panes::empty::Empty;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::steps::{Bar, history::Edge};
use rune::{
    Color, Cursor, El, Key, KeyEvent, Mods, Shape, TextStyle, Tx, canvas_with, col, el, row, text,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use super::{About, Drawn, room};
use crate::dialog::line_width;
use crate::holder::pane_key;
use crate::palette::Palette;
use crate::shown::Shown;
use crate::source::cache_reads::Demand;
use crate::source::quick_sessions::area::{self, visit::CachePanes};
use crate::state::{App, InWindow, Which};
use crate::ui::scale::{META, S4, S16};
use crate::ui::{REGULAR, SEMIBOLD, accent, label, said_as_shown, typed};
use crate::views::Component;
use alfonso_core::views::PANE_HEADER as HEAD;

const GUTTER: f32 = 14.;
const END: f32 = 14.;
const STRIP_GAP: f32 = 12.;
const STRIP_Y: f32 = 10.;
const FIGURES_H: f32 = 22.;
const HIT_SIZE: f32 = 14.;
/// What stands after each figure and says what it counts.
const FIGURE_WORDS: f32 = 11.5;
const GRID_GAP: f32 = 3.;
const CARD_GAP: f32 = 8.;
const CARD_AROUND: f32 = HEAD + FIGURES_H + CARD_GAP + STRIP_Y;

/// Panes about the same Alfonso share a picked step. Each keeps its own
/// folds, cursor and zoom, and a quick session's pane its own pick too. Each
/// window keeps all of it in its `PaneViews`: picking or folding in one
/// window leaves another's chart as it was, and each window records what its
/// own panes measured for the poll's reads.
#[derive(Default)]
pub struct State {
    panes: RefCell<HashMap<u64, PaneState>>,
    picked: HashMap<String, u64>,
    pub(crate) demands: RefCell<HashMap<u64, Demand>>,
}

impl State {
    /// Lets go of the quick sessions' panes `gone` names.
    pub(crate) fn forget(&mut self, gone: impl Fn(u64) -> bool) {
        let picked = &mut self.picked;
        self.panes.get_mut().retain(|pane, _| {
            let left = gone(*pane);
            if left {
                picked.remove(&quick_subject(*pane));
            }
            !left
        });
    }
}

/// What a quick session's pane keeps its pick and its list under. A visit
/// draws each of its panes under a number no other pane in the app has or
/// gets again, so another visit to the same session, in this window or
/// another, shares neither.
fn quick_subject(pane: u64) -> String {
    format!("quick-{pane}")
}

#[derive(Default)]
struct PaneState {
    key: String,
    zoom: Zoom,
    /// The steps as last drawn, which the keys and presses act on.
    ledger: Option<Rc<Ledger>>,
    rows: Rc<Rows>,
    folds: Folds,
    sight: Sight,
    /// How far apart the chart's bars stand.
    pitch: f32,
    has_table: bool,
    /// How far down the table is scrolled.
    offset: Rc<Cell<f32>>,
    /// Counts the moves scrolling makes, so that only this pane is drawn
    /// again for them.
    moves: Shown<u64>,
    #[cfg(test)]
    table_builds: std::cell::Cell<usize>,
    help: Shown<ChartHelp>,
}

#[derive(Clone, Copy, Default)]
enum ChartHelp {
    #[default]
    Away,
    Waiting {
        bar: u64,
        due: f64,
    },
    // Keep the chart warm even while the pointer crosses a gap between bars.
    Ready(Option<u64>),
}

impl ChartHelp {
    fn bar(self) -> Option<u64> {
        match self {
            Self::Ready(bar) => bar,
            _ => None,
        }
    }

    fn set(help: &mut Shown<Self>, next: Self) -> bool {
        let changed = Shown::peek(help).bar() != next.bar();
        Shown::apply(help, |help| {
            *help = next;
            changed
        });
        changed
    }
}

// The pane states sit in a RefCell so a poll or a hover can change one chart's
// help through a shared borrow. A mutable borrow of the cache state would mark
// it written, and every pane that reads it would build again on every frame.
//
// Each window times its help on its own clock, so its own poll moves it on.
pub(crate) fn poll_help(s: &mut App, which: impl Which, now: f64) -> bool {
    let mut changed = false;
    let own = &s.windows.get(which).panes.cache;
    for cache in Shown::peek(own).panes.borrow_mut().values_mut() {
        if let ChartHelp::Waiting { bar, due } = *Shown::peek(&cache.help)
            && now >= due
        {
            changed |= ChartHelp::set(&mut cache.help, ChartHelp::Ready(Some(bar)));
        }
    }
    changed
}

fn hover_bar(s: &mut App, pane: u64, bar: u64, over: bool, tx: &mut Tx) {
    let own = &s.windows.get(tx.window_key()).panes.cache;
    let mut panes = Shown::peek(own).panes.borrow_mut();
    let help = &mut panes.entry(pane).or_default().help;
    let next = match (*Shown::peek(help), over) {
        (ChartHelp::Ready(_), true) => ChartHelp::Ready(Some(bar)),
        (ChartHelp::Waiting { bar: waiting, .. }, true) if bar == waiting => return,
        (_, true) => {
            let due = tx.clock() + rules::CHART_HELP_DELAY;
            tx.wake_at(due);
            ChartHelp::Waiting { bar, due }
        }
        (ChartHelp::Waiting { bar: waiting, .. }, false) if bar == waiting => ChartHelp::Away,
        (ChartHelp::Ready(Some(shown)), false) if bar == shown => ChartHelp::Ready(None),
        _ => return,
    };
    ChartHelp::set(help, next);
}

fn leave_chart(s: &mut App, which: impl Which, pane: u64) {
    if let Some(cache) = Shown::peek(&s.windows.get(which).panes.cache)
        .panes
        .borrow_mut()
        .get_mut(&pane)
    {
        ChartHelp::set(&mut cache.help, ChartHelp::Away);
    }
}

impl PaneState {
    /// Takes the steps to draw. Another subject starts with every turn closed
    /// and at its newest step.
    fn follow(&mut self, key: &str, ledger: Rc<Ledger>) {
        if self.key != key {
            key.clone_into(&mut self.key);
            self.folds = Folds::default();
            self.sight = Sight::default();
            self.offset = Rc::default();
        }
        self.ledger = Some(ledger);
    }

    fn open(&mut self, change: impl FnOnce(&mut Folds, &Ledger)) {
        if let Some(ledger) = &self.ledger {
            change(&mut self.folds, ledger);
            self.rows = Rc::new(Rows::new(ledger, &self.folds.opened));
        }
    }

    /// Opens the turn of the step `number`, brings it into the chart and
    /// returns its row.
    fn show(&mut self, number: u64) -> Option<String> {
        self.open(|folds, ledger| {
            folds.seen = Some(number);
            folds.open_step(ledger, number);
        });
        let ledger = self.ledger.as_ref()?;
        let at = ledger.at(number)?;
        self.sight.show(ledger, &self.rows, at);
        self.has_table
            .then(|| self.row_key(self.rows.of_step(ledger, at)))
    }

    fn row_key(&self, row: usize) -> String {
        self.ledger.as_ref().map_or_else(String::new, |ledger| {
            table::row_key(ledger, &self.rows, row)
        })
    }

    fn wants_older(&self) -> bool {
        self.ledger
            .as_ref()
            .is_some_and(|ledger| self.sight.wants_older(ledger, &self.rows))
    }

    /// Notes what scrolling did to what is in sight, and has the pane drawn
    /// again when that is something else.
    fn moved(&mut self, change: impl FnOnce(&mut Sight, &Ledger, &Rows) -> bool) -> bool {
        let Some(ledger) = self.ledger.clone() else {
            return false;
        };
        let wanted = self.sight.edge_line(&ledger, &self.rows);
        let changed = change(&mut self.sight, &ledger, &self.rows)
            || self.sight.edge_line(&ledger, &self.rows) != wanted;
        if changed {
            Shown::apply(&mut self.moves, |moves| {
                *moves += 1;
                true
            });
        }
        changed
    }
}

/// Whether the Cache pane `pane` of a window, about `key`, came near the
/// oldest steps held and more are to be read.
pub(crate) fn wants_older(s: &App, which: impl Which, pane: u64, key: &str) -> bool {
    Shown::peek(&s.windows.get(which).panes.cache)
        .panes
        .borrow()
        .get(&pane)
        .is_some_and(|cache| cache.key == key && cache.wants_older())
}

/// The number that names the step at `place`, from 1, in the first window's
/// pane `pane`, or 0 without such a step.
#[cfg(test)]
pub(crate) fn number_at(s: &App, pane: u64, place: usize) -> u64 {
    let panes = Shown::peek(&s.windows.first().panes.cache).panes.borrow();
    let ledger = panes.get(&pane).and_then(|cache| cache.ledger.as_ref());
    ledger
        .filter(|ledger| (1..=ledger.len()).contains(&place))
        .map_or(0, |ledger| ledger.number(place - 1))
}

/// Each pane keeps the steps it last drew, for its keys and presses. This
/// lets go of them, in every window, for each Alfonso that `shown` says is on
/// no page. A quick session's panes are left alone: [`State::forget`] drops
/// them whole once the person leaves the session.
pub(crate) fn let_go(s: &App, shown: impl Fn(&str) -> bool) {
    for window in s.windows.ids() {
        let own = Shown::peek(&s.windows.get(window).panes.cache);
        for (pane, cache) in own.panes.borrow_mut().iter_mut() {
            if cache.ledger.is_some() && cache.key != quick_subject(*pane) && !shown(&cache.key) {
                cache.ledger = None;
                cache.rows = Rc::default();
            }
        }
    }
}

/// [`wants_older`] of a quick session's pane.
pub(crate) fn quick_wants_older(s: &App, which: impl Which, pane: u64) -> bool {
    wants_older(s, which, pane, &quick_subject(pane))
}

/// Changes what pane `pane` has in sight, as it is scrolled. Only that pane
/// is drawn again, and only when it shows something else. Returns whether it
/// does.
fn scrolled(
    s: &App,
    which: impl Which,
    pane: u64,
    change: impl FnOnce(&mut Sight, &Ledger, &Rows) -> bool,
) -> bool {
    let own = Shown::peek(&s.windows.get(which).panes.cache);
    let mut panes = own.panes.borrow_mut();
    let Some(cache) = panes.get_mut(&pane) else {
        return false;
    };
    let changed = cache.moved(change);
    if cache.wants_older() {
        s.wake_for_poll();
    }
    changed
}

fn pick(state: &mut State, key: &str, number: u64, tx: &mut Tx) {
    state.picked.insert(key.into(), number);
    for (&pane, cache) in state.panes.get_mut() {
        if cache.key == key
            && let Some(row) = cache.show(number)
        {
            table::reveal(tx, pane, key, row);
        }
    }
}

/// Picks the newest step, `number`, and takes the panes that show it there.
fn pick_newest(state: &mut State, key: &str, number: u64, tx: &mut Tx) {
    state.picked.insert(key.into(), number);
    let mut panes = Vec::new();
    for (&pane, cache) in state.panes.get_mut() {
        if cache.key == key {
            cache.open(|folds, ledger| {
                folds.seen = Some(number);
                folds.open_step(ledger, number);
            });
            panes.push(pane);
        }
    }
    for pane in panes {
        to_newest(state, pane, key, tx);
    }
}

/// Takes pane `pane` back to the newest steps, chart and table.
fn to_newest(state: &mut State, pane: u64, key: &str, tx: &mut Tx) {
    if let Some(cache) = state.panes.get_mut().get_mut(&pane) {
        cache.sight.to_newest();
    }
    tx.scroll_to_instant(table::list_key(pane, key), 0., 0.);
}

pub(super) struct BarColours {
    pub(super) ok: Color,
    pub(super) new: Color,
    pub(super) part: Color,
    pub(super) bad: Color,
    cached: Color,
    reduced: Color,
}

impl BarColours {
    pub(super) fn new(p: &Palette) -> Self {
        Self {
            ok: p.ok,
            new: p.idle,
            part: p.bar_part,
            bad: p.bar_bad,
            cached: p.ok,
            reduced: p.info,
        }
    }

    fn square(&self, step: &Step) -> Color {
        match rules::fared(step) {
            Fared::Hit => self.ok,
            Fared::Part => self.part,
            Fared::Bust => self.bad,
            Fared::Unjudged => self.new,
        }
    }
}

/// A prompt's bar, with its cached part laid over the new tokens at the foot.
pub(super) fn stacked_bar(
    height: f32,
    cached_height: f32,
    radius: f32,
    top: Color,
    cached: Color,
) -> El {
    el().w_full()
        .h(height)
        .corners([radius, radius, 0., 0.])
        .fill(top)
        .child(
            el().h(cached_height)
                .fill(cached)
                .pin(Some(0.), None, Some(0.), Some(0.)),
        )
}

pub(super) struct StripBar {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) cached_share: f32,
    pub(super) top: Color,
}

/// A decorative strip in the space left by the figures beside it.
pub(super) fn bar_strip(
    bars: impl IntoIterator<Item = StripBar>,
    gap: f32,
    height: f32,
    cached: Color,
) -> El {
    let bars: Vec<_> = bars.into_iter().collect();
    canvas_with(move |size, _| bar_strip_shape(&bars, gap, size, cached))
        .h(height.max(0.))
        .grow(1.)
        .min_w(0.)
        // Clip the drawing itself, not just children as `clip_soft` would.
        .clip_rounded(0.)
        .a11y_hidden()
}

fn bar_strip_shape(bars: &[StripBar], gap: f32, [width, height]: [f32; 2], cached: Color) -> Shape {
    let used =
        bars.iter().map(|bar| bar.width).sum::<f32>() + gap * bars.len().saturating_sub(1) as f32;
    let mut x = width - used;
    let mut shape = Shape::new();
    for bar in bars {
        let foot = bar.height * bar.cached_share;
        // Rects snap their edges as element fills do. The cached fill is square,
        // even where it reaches the rounded top of the bar behind it.
        shape = shape
            .rounded_rect_corners(
                [x, height - bar.height, bar.width, bar.height],
                [1., 1., 0., 0.],
                bar.top,
            )
            .rect([x, height - foot, bar.width, foot], cached);
        x += bar.width + gap;
    }
    shape
}

#[cfg(test)]
mod strip_tests {
    use super::*;
    use crate::palette::Srgb;

    /// However many bars a strip holds, as the Fleet cards' cache rows do,
    /// it mounts as one drawing with no children, and a screen reader hears
    /// nothing of it: the figures beside it say what it shows.
    #[test]
    fn a_bar_strip_mounts_one_silent_drawing_for_any_number_of_bars() {
        fn draw(count: &usize, _: &mut rune::Cx<usize>) -> El {
            let p = Palette::of(&crate::palette::Theme::DEFAULT_LIGHT);
            let bars = (0..*count).map(|_| StripBar {
                width: 2.,
                height: 22.,
                cached_share: 0.75,
                top: p.bar_part,
            });
            row()
                .child(text("75.0%"))
                .child(bar_strip(bars, 1.5, 30., p.ok))
        }
        for count in [0, 1, 300] {
            let mut rt = rune::Runtime::new(count, draw, (1_500., 60.), rune::Env::new(false, 1.));
            rt.frame(0.);
            assert_eq!(
                rt.stats.layout_nodes, 3,
                "the row, its figure and one strip for {count} bars"
            );
            let elements = rt.elements();
            let (index, _) = elements
                .iter()
                .enumerate()
                .find(|(_, e)| e.role == "image")
                .expect("the strip is a drawing");
            assert!(
                !elements.iter().any(|e| e.parent == Some(index)),
                "the strip mounts no children"
            );
            assert!(
                !rt.accessibility_json()
                    .to_string()
                    .contains(r#""role":"image""#),
                "the strip is not read out as an image"
            );
        }
    }

    #[test]
    fn three_cache_bars_have_the_boxes_and_colours_of_the_element_row() {
        let [new, part, miss, ok] =
            [0x999999, 0xffcc00, 0xcc0000, 0x22aa22].map(|hex| Srgb::rgb(hex).color());
        let bars = [
            StripBar {
                width: 2.,
                height: 6.,
                cached_share: 0.,
                top: new,
            },
            StripBar {
                width: 3.,
                height: 8.,
                cached_share: 0.5,
                top: part,
            },
            StripBar {
                width: 4.,
                height: 5.,
                cached_share: 1.,
                top: miss,
            },
        ];
        let corners = [1., 1., 0., 0.];
        let full = Shape::new()
            .rounded_rect_corners([1., 4., 2., 6.], corners, new)
            .rounded_rect_corners([4.5, 2., 3., 8.], corners, part)
            .rect([4.5, 6., 3., 4.], ok)
            .rounded_rect_corners([9., 5., 4., 5.], corners, miss)
            .rect([9., 5., 4., 5.], ok);
        assert_eq!(
            bar_strip_shape(&bars, 1.5, [13., 10.], ok),
            full,
            "bar boxes and colours in the 13-point strip"
        );
        let narrow = Shape::new()
            .rounded_rect_corners([-4., 4., 2., 6.], corners, new)
            .rounded_rect_corners([-0.5, 2., 3., 8.], corners, part)
            .rect([-0.5, 6., 3., 4.], ok)
            .rounded_rect_corners([4., 5., 4., 5.], corners, miss)
            .rect([4., 5., 4., 5.], ok);
        assert_eq!(
            bar_strip_shape(&bars, 1.5, [8., 10.], ok),
            narrow,
            "narrowing preserves bar sizes and the right edge"
        );
    }
}

fn line(words: impl Into<String>, size: f32, height: f32, weight: f32, colour: Color) -> El {
    text(words.into())
        .font(TextStyle::new(size, weight).lh(height))
        .color(colour)
        .nowrap()
}

/// The parts of a cache drawing that differ between the design sample, a
/// live Alfonso and a quick session.
struct Source {
    key: String,
    /// The newest steps, in time order.
    recent: Vec<Step>,
    /// What was read of the stored steps, for those before them.
    stored: Option<(Arc<Vec<Bar>>, Edge)>,
    /// Whose stored steps those are.
    whose: Whose,
    subject: Subject,
    tint: Color,
    window: ChartWindow,
    /// What the pane says with no steps where it is tall enough for a
    /// title and a line.
    empty: Empty,
    header: Header,
    /// Where a quick session's visit notes how far down the turns are
    /// scrolled, for Back.
    scrolled: Option<Rc<Cell<f32>>>,
}

/// Whose stored steps a pane shows, for asking again for the older ones.
#[derive(Clone)]
enum Whose {
    Alfonso(String),
    Quick(QuickChatKey),
}

impl Whose {
    fn read_older_again(&self, s: &mut App) {
        match self {
            Self::Alfonso(agent) => s.data.retry_older_steps(agent),
            Self::Quick(chat) => s.data.quick_sessions.readers.retry_older_steps(chat),
        }
    }
}

/// What the header over the pane's content does to it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Header {
    /// A strip is drawn without one, in the room it would have taken.
    GivesWay,
    /// It stays over a strip too, which fits the height left under it.
    Stays,
    /// It stays to name the session, over the same content it has in a
    /// taller pane: the pane is never a strip.
    Names,
}

struct View<'a> {
    pane: u64,
    key: &'a str,
    /// The steps drawn, and the one before them, which the first is compared
    /// with.
    steps: &'a [Step],
    ledger: &'a Rc<Ledger>,
    whose: &'a Whose,
    subject: Subject,
    now: i64,
    zone: alfonso_core::clock::Zone,
    tint: Color,
    picked: Option<u64>,
    /// The picked step while the pane holds the keyboard, which its square
    /// and its bar ring; none while the keyboard is elsewhere. The table
    /// keeps its picked row either way, as the turn it shows.
    ring: Option<u64>,
    p: &'a Palette,
    bars: BarColours,
    /// The context window the chart's bars are measured against, and where
    /// in it Magic Context starts reducing the context.
    window: ChartWindow,
    scrolled: Option<Rc<Cell<f32>>>,
}

impl View<'_> {
    fn step_control(&self, at: usize, node: El, reveal: bool, show_help: bool) -> El {
        let number = self.steps[at].number;
        let key = self.key.to_string();
        let pane = self.pane;
        let label = rules::step_label(self.subject.noun(), &self.steps[at], self.zone);
        let tip = rules::tip(
            &self.steps[at],
            self.subject.noun(),
            self.now,
            self.window.tokens,
            rules::reduction_at(self.steps, at),
        );
        let node = if show_help {
            let node = node.help(tip);
            // The chart has already waited. Keep Rune's normal dismissal on
            // key, press or scroll instead of forcing the help to stay open.
            if reveal { node.help_delay(0.) } else { node }
        } else if !tip.starts_with(&label) {
            // Without a tooltip, keep the same spoken description Rune gives
            // from help that doesn't repeat the control's label.
            node.description(tip)
        } else {
            node
        };
        node.key(format!("cache-{pane}-plot-step-{number}"))
            .role("button")
            .label(label)
            .focusable(true)
            .tab_index(-1)
            .keyboard_focus_only()
            .focus_selected(self.picked == Some(number))
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if reveal {
                    crate::ui::focus(tx, pane_key(pane));
                }
                pick(
                    &mut s.windows.get_mut(tx.window_key()).panes.cache,
                    &key,
                    number,
                    tx,
                );
            })
    }
}

/// The steps the squares of `grid` show and the one before them, with the
/// grid's places counted among those.
fn grid_steps(ledger: &Ledger, mut grid: Grid) -> (Vec<Step>, Grid) {
    let from = grid.first.saturating_sub(1);
    grid.first -= from;
    (ledger.steps(from..ledger.len()), grid)
}

/// The line of totals for the steps in sight: how much of their prompts came
/// from the cache, how many of them lost it (busts), and with `ranged` which
/// steps they are. `room` is the line's width in points. Where the first two
/// don't fit in it, only the part from the cache is drawn and the number of
/// busts goes to the tooltip: a number cut at the pane's edge would read as
/// a smaller one.
fn totals_line(figures: Figures, ranged: bool, room: f32, p: &Palette) -> El {
    let wide = |value: &str, words: &str| {
        line_width(value, HIT_SIZE, HIT_SIZE, SEMIBOLD)
            + S4
            + line_width(words, FIGURE_WORDS, FIGURE_WORDS, REGULAR)
    };
    let both =
        wide(&figures.hit, figures.hit_label) + S16 + wide(&figures.busts, figures.bust_label)
            <= room;
    let detail = if both {
        figures.detail
    } else {
        let Figures {
            detail,
            busts,
            bust_label,
            ..
        } = &figures;
        format!("{detail}, {busts} {bust_label}")
    };
    let figure = |value: String, words, colour| {
        row()
            .gap(S4)
            .items_baseline()
            .child(said_as_shown(
                line(value.clone(), HIT_SIZE, HIT_SIZE, SEMIBOLD, colour),
                &value,
            ))
            .child(line(words, FIGURE_WORDS, FIGURE_WORDS, REGULAR, p.ink_3))
    };
    row()
        .h(FIGURES_H)
        .center_y()
        .gap(S16)
        .child(figure(figures.hit, figures.hit_label, p.ink))
        .children(both.then(|| {
            figure(
                figures.busts,
                figures.bust_label,
                if figures.warn { p.danger } else { p.ink },
            )
        }))
        .children((ranged && both).then(|| {
            text(figures.range)
                .font(META)
                .color(p.ink_3)
                .min_w(0.)
                .shrink()
                .truncate()
        }))
        .help(detail)
}

fn squares(v: &View, grid: Grid) -> El {
    col()
        .grow(1.)
        .min_w(0.)
        .gap(GRID_GAP)
        .clip_soft(0.)
        .children(grid.ranges(v.steps.len()).map(|range| {
            row().gap(GRID_GAP).children(range.map(|at| {
                let step = &v.steps[at];
                let square = el()
                    .size(grid.side, grid.side)
                    .radius(2.)
                    .fill(v.bars.square(step))
                    .border(
                        1.,
                        if v.ring == Some(step.number) {
                            v.tint
                        } else {
                            Color::TRANSPARENT
                        },
                    )
                    .border_layout();
                v.step_control(at, square, false, true)
            }))
        }))
}

fn caption(subject: Subject, p: &Palette) -> El {
    label(subject.caption().to_uppercase(), 10.5, SEMIBOLD, p.ink_3)
}

fn strip() -> El {
    row()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .center_y()
        .gap(STRIP_GAP)
        .px(GUTTER)
}

/// The pane's content for `agent`, in pane `pane`.
pub fn pane(s: &InWindow, pane: u64, agent: &Agent) -> Option<Drawn> {
    // Rune measures the sheet before the first frame is shown. Guessing a
    // size here builds a whole turn table even for the short Focus strip.
    let size = room(pane)?;
    let full = CacheRep::for_size(size[0], size[1], CARD_AROUND, GRID_GAP) == CacheRep::Full;
    let details = full || s.window().panes.cache.picked.contains_key(&agent.id);
    let subject_model = s.agent_model(&agent.id);
    let form = s.data.cache_form(&agent.id);
    let waiting_for_details = full && !s.sample() && form.only_compact;
    let turns = if waiting_for_details {
        &[][..]
    } else {
        subject_model.turns()
    };
    let subject = if s.sample() {
        Subject::Sample
    } else {
        Subject::Alfonso
    };
    // Use the reported window and reduction threshold when available. With
    // no managed window, measure against the tallest prompt in sight.
    let session = super::context::live::live_session(&s.data, &agent.id);
    let managed = context_rules::live_answer(&session, |session| s.data.breakdown(session))
        .ok()
        .and_then(|breakdown| breakdown.window.as_ref().and_then(|window| window.tokens));
    let threshold = context_rules::live_answer(&session, |session| s.data.meta(session))
        .ok()
        .and_then(|meta| meta.execute_threshold.as_ref())
        .and_then(|threshold| Some((threshold.percentage, threshold.tokens?)));
    let window = ChartWindow::alfonso(managed, threshold);
    let mut views: Vec<_> = if s.sample() {
        Vec::new()
    } else {
        rules::turn_views(turns).collect()
    };
    let recent = rules::agent_steps(turns, &s.data.cache_reasons(&views));
    let stored = if s.sample() || waiting_for_details {
        None
    } else if form.bars {
        Some(s.data.compact_cache(&agent.id).map_or_else(
            || (Arc::default(), Edge::More),
            |stored| (stored.older().clone(), stored.edge()),
        ))
    } else {
        s.data
            .loaded_steps(&agent.id)
            .map(|stored| (stored.older().clone(), stored.edge()))
    };
    // Why a live Alfonso has no step yet is read only while it has none.
    if recent.is_empty()
        && stored.as_ref().is_none_or(|(older, _)| older.is_empty())
        && subject == Subject::Alfonso
        && let Some(notice) = s.data.cache_notice(&agent.id)
    {
        drew(s, pane, &agent.id, views, full, details);
        return Some(super::notice(s, pane, Component::Cache, notice));
    }
    let drawn = draw(
        s,
        pane,
        size,
        Source {
            key: agent.id.clone(),
            recent,
            stored,
            whose: Whose::Alfonso(agent.id.clone()),
            subject,
            tint: accent(Some(agent), &s.palette).color(),
            window,
            empty: subject.empty_look(&agent.name),
            header: Header::GivesWay,
            scrolled: None,
        },
    );
    views.extend(older_views(s, pane));
    drew(s, pane, &agent.id, views, full, details);
    Some(drawn)
}

/// The rebuilt views of the older steps pane `pane` has in sight, in its
/// chart or its table, for reading why Magic Context rebuilt them.
fn older_views(s: &InWindow, pane: u64) -> Vec<ViewRef> {
    let panes = s.window().panes.cache.panes.borrow();
    let Some((cache, ledger)) = panes
        .get(&pane)
        .and_then(|cache| Some((cache, cache.ledger.as_ref()?)))
    else {
        return Vec::new();
    };
    cache
        .sight
        .steps_in_sight(ledger, &cache.rows)
        .into_iter()
        .flat_map(|steps| ledger.older_views(steps))
        .collect()
}

/// The content of the quick session `about`'s Cache pane `pane`, which names
/// the session when `headed`. It draws the steps Spending Tracker stored of
/// the session and nothing else: no window or threshold of Magic Context's,
/// and no reason for a lost prefix beyond the steps' own.
pub(super) fn quick(s: &InWindow, pane: u64, about: &About, headed: bool) -> Option<Drawn> {
    let About::Quick(chat, _) = about else {
        return None;
    };
    let size = room(pane)?;
    let visit = area::visit(s, s.id())?;
    let say = |why: &str| {
        let component = Component::Cache;
        Some(super::notice_headed(s, pane, component, why, headed))
    };
    if let Some(why) = super::out_of_reach(s, s.id()) {
        return say(why);
    }
    let reading = s.data.quick_sessions.readers.of(chat);
    let own = reading.filter(|reading| visit.cache() == CachePanes::Kept && reading.owns_steps());
    let stored = match own.map(|reading| reading.steps()) {
        None => return say(rules::UNAVAILABLE),
        Some(None) => return say(alfonso_core::panes::context_map::READING),
        Some(Some(Err(reason))) => return say(reason),
        Some(Some(Ok(stored))) => stored,
    };
    let subject = Subject::Session;
    let tabbed = !visit.tree().tabs_of(pane).is_empty();
    Some(draw(
        s,
        pane,
        size,
        Source {
            key: quick_subject(pane),
            recent: rules::stored_steps(stored.newest()),
            stored: Some((stored.older().clone(), stored.edge())),
            whose: Whose::Quick(chat.clone()),
            subject,
            tint: accent(None, &s.palette).color(),
            window: ChartWindow::default(),
            empty: subject.empty_look("this session"),
            header: match (headed, tabbed) {
                (true, _) => Header::Names,
                (false, true) => Header::Stays,
                (false, false) => Header::GivesWay,
            },
            scrolled: visit.scroll_of(pane, Component::Cache),
        },
    ))
}

/// The key of the part of a quick session's pane `pane` that scrolls: the
/// turns under the chart.
pub(super) fn scroll_key(pane: u64) -> String {
    table::list_key(pane, &quick_subject(pane))
}

fn drew(s: &InWindow, pane: u64, key: &str, views: Vec<ViewRef>, full: bool, details: bool) {
    let mut demands = s.window().panes.cache.demands.borrow_mut();
    if views.is_empty() && s.sample() {
        demands.remove(&pane);
        return;
    }
    let measured = rules::ReadDemand { views };
    if !demands.get(&pane).is_some_and(|demand| {
        demand.key == key
            && demand.full == full
            && demand.details == details
            && *demand.measured == measured
    }) {
        demands.insert(
            pane,
            Demand {
                key: key.to_owned(),
                measured: Rc::new(measured),
                details,
                full,
            },
        );
        s.wake_for_poll();
    }
}

fn draw(s: &InWindow, pane: u64, [w, h]: [f32; 2], source: Source) -> Drawn {
    let Source {
        key,
        recent,
        stored,
        whose,
        subject,
        tint,
        window,
        empty,
        header,
        scrolled,
    } = source;
    let own = &s.window().panes.cache;
    let mut states = own.panes.borrow_mut();
    let cache = states.entry(pane).or_default();
    let ledger = Rc::new(match (subject, stored) {
        (Subject::Sample, _) => Ledger::sample(recent),
        (_, stored) => Ledger::live(
            cache.ledger.as_deref(),
            stored
                .as_ref()
                .map(|(older, _)| older.clone())
                .unwrap_or_default(),
            recent,
            stored.map(|(_, edge)| edge),
        ),
    });
    if ledger.is_empty() {
        let headed = header == Header::Names;
        let mut drawn = super::notice_headed(s, pane, Component::Cache, subject.empty(), headed);
        // Under the pane's header, where a pane too short for a strip says
        // its one line.
        if !drawn.bare {
            let line = std::mem::replace(&mut drawn.body, el());
            let room = super::body_room(pane);
            drawn.body = super::empty(&s.palette, &crate::icons::GAUGE, &empty, room, |_| line);
        }
        return drawn;
    }
    let p = &s.palette;
    let picked = own.picked.get(&key).copied();
    cache.follow(&key, ledger.clone());
    let len = ledger.len();
    let v = View {
        pane,
        key: &key,
        steps: &[],
        ledger: &ledger,
        whose: &whose,
        subject,
        now: s.fleet_model().now,
        zone: s.zone(),
        tint,
        picked,
        ring: super::ringed(s, pane, picked),
        p,
        bars: BarColours::new(p),
        window,
        scrolled,
    };
    let rep = match CacheRep::for_size(w, h, CARD_AROUND, GRID_GAP) {
        CacheRep::Strip if header == Header::Names => CacheRep::Card,
        rep => rep,
    };
    let width = w - 2. * GUTTER;
    let body = match rep {
        CacheRep::Strip => {
            cache.has_table = false;
            let high = match header {
                Header::Stays => h - HEAD - 2. * super::EDGE,
                _ => h,
            };
            let grid = Grid::strip(len, width - STRIP_GAP - 170., high - 2. * STRIP_Y, GRID_GAP);
            let (steps, grid) = grid_steps(&ledger, grid);
            let v = View { steps: &steps, ..v };
            let (hit, busts) = rules::totals(&steps[grid.first..]).strip();
            strip()
                .key(format!("cache-{pane}-strip"))
                .child(caption(subject, p))
                .child(said_as_shown(
                    label(hit.clone(), HIT_SIZE, SEMIBOLD, p.ink),
                    &hit,
                ))
                .children(busts.map(|words| label(words, 11.5, SEMIBOLD, p.danger)))
                .child(squares(&v, grid))
        }
        CacheRep::Card => {
            cache.has_table = false;
            let grid = Grid::card(len, width, h - CARD_AROUND, GRID_GAP);
            let (steps, grid) = grid_steps(&ledger, grid);
            let v = View { steps: &steps, ..v };
            let shown = &steps[grid.first..];
            let range = rules::range_words(shown, false, subject.noun(), v.zone);
            col()
                .key(format!("cache-{pane}-card"))
                .w_full()
                .grow(1.)
                .min_h(0.)
                .px(GUTTER)
                .pb(STRIP_Y)
                .gap(CARD_GAP)
                .child(totals_line(
                    rules::totals(shown).figures(range),
                    false,
                    width,
                    p,
                ))
                .child(squares(&v, grid))
        }
        CacheRep::Full => chart::full(s, v, cache, w, h),
    };
    Drawn {
        recessed: false,
        column: None,
        body,
        bare: rep == CacheRep::Strip,
        count: None,
        trailing: None,
    }
}

/// A key pressed while the pane holds the keyboard. Returns whether it took it.
pub fn key(s: &mut App, pane: u64, agent: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    key_for(
        &mut s.windows.get_mut(tx.window_key()).panes.cache,
        pane,
        agent,
        ev,
        tx,
    )
}

/// [`key`] in a quick session's pane. The steps it moves through are those
/// stored of that session.
pub(super) fn quick_key(s: &mut App, pane: u64, about: &About, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(about, About::Quick(..)) {
        return false;
    }
    key_for(
        &mut s.windows.get_mut(tx.window_key()).panes.cache,
        pane,
        &quick_subject(pane),
        ev,
        tx,
    )
}

fn key_for(state: &mut State, pane: u64, key: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let zoom = typed::sign(ev).filter(|sign| matches!(*sign, "=" | "+" | "-"));
    if ev.mods != Mods::default() && zoom.is_none() {
        return false;
    }
    let cache = state.panes.get_mut().entry(pane).or_default();
    if let Some(sign) = zoom {
        cache.zoom.change(sign != "-");
        return true;
    }
    let letter = match &ev.key {
        Key::Text(text) => text.as_str(),
        _ => "",
    };
    let vertical = match (&ev.key, letter) {
        (Key::Down, _) | (_, "j") => Some(1),
        (Key::Up, _) | (_, "k") => Some(-1),
        _ => None,
    };
    if let Some(by) = vertical {
        if cache.key == key
            && let Some(ledger) = cache.ledger.clone()
        {
            cache.sight.by_hand(false);
            let before = cache.folds.cursor_turn(&ledger);
            let turn = cache.folds.step(&ledger, by);
            if by > 0 && turn == before {
                cache.sight.try_older();
            }
            if let Some(turn) = turn.filter(|_| cache.has_table) {
                let row = cache.row_key(cache.rows.of_turn(turn));
                table::reveal(tx, pane, key, row);
            }
        }
        return true;
    }
    let by = match &ev.key {
        Key::Enter => {
            if cache.key == key {
                cache.open(Folds::toggle);
            }
            return true;
        }
        Key::Left => -1,
        Key::Right => 1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(text) if text == "h" => -1,
        Key::Text(text) if text == "l" => 1,
        _ => return false,
    };
    let picked = state.picked.get(key).copied();
    let next = cache
        .ledger
        .as_ref()
        .filter(|_| cache.key == key)
        .and_then(|ledger| Some(ledger.number(rules::next_pick(ledger, picked, by)?)));
    match next {
        Some(number) if by == isize::MAX => pick_newest(state, key, number, tx),
        Some(number) => pick(state, key, number, tx),
        None => {}
    }
    // Under the oldest step held stands what is before it.
    if by == isize::MIN
        && let Some(cache) = state.panes.get_mut().get_mut(&pane)
        && cache.has_table
    {
        cache.sight.hold_chart();
        tx.scroll_to_bottom_instant(table::list_key(pane, key));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Runtime;

    use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};
    use crate::views::Component;

    fn window(size: (f32, f32)) -> (Runtime<App>, u64, u64) {
        let mut rt = window_of(size);
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let steps = rt.state.model.turns(&agent);
        let (last, previous) = (steps[steps.len() - 1].turn, steps[steps.len() - 2].turn);
        rt.update(move |s, _| s.show_pane_alone(agent, Component::Cache));
        settle(&mut rt, 5);
        (rt, last, previous)
    }

    fn press(rt: &mut Runtime<App>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt, 2);
    }

    #[test]
    fn cache_chart_help_waits_120_ms_then_follows_neighbouring_bars() {
        let (mut rt, last, previous) = window((520., 900.));
        let idle_wake = rt.wake_deadline();
        let [last_x, y, last_w, h] = rect_of(&rt, &format!("cache-2-plot-step-{last}")).unwrap();
        let [prev_x, _, prev_w, _] =
            rect_of(&rt, &format!("cache-2-plot-step-{previous}")).unwrap();
        let y = y + h / 2.;
        let hover = |rt: &mut Runtime<App>, x| {
            rt.pointer_move(x, y);
            rt.frame(0.);
        };
        let shown = |rt: &Runtime<App>, step| {
            let title = format!("Turn {} ·", alfonso_core::model::number(step as f64));
            rt.help_tooltip()
                .is_some_and(|(words, _)| words.starts_with(&title))
        };

        hover(&mut rt, last_x + last_w / 2.);
        assert!(rt.help_tooltip().is_none(), "help opened on pointer entry");
        rt.frame(0.119);
        assert!(rt.help_tooltip().is_none(), "help opened before 120 ms");
        rt.frame(0.002);
        assert!(
            shown(&rt, last),
            "the hovered bar's help didn't open after 120 ms"
        );

        let gap = (prev_x + prev_w + last_x) / 2.;
        hover(&mut rt, gap);
        assert!(rt.help_tooltip().is_none(), "help stayed open between bars");
        hover(&mut rt, prev_x + prev_w / 2.);
        assert!(shown(&rt, previous), "a neighbouring bar waited again");

        rt.pointer_move(0., 0.);
        rt.frame(0.);
        assert!(
            rt.help_tooltip().is_none(),
            "help stayed open outside the chart"
        );
        hover(&mut rt, last_x + last_w / 2.);
        assert!(
            rt.help_tooltip().is_none(),
            "returning to the chart skipped the wait"
        );
        rt.frame(0.121);
        assert!(shown(&rt, last));
        rt.pointer_move(0., 0.);
        rt.frame(0.);
        assert!(rt.help_tooltip().is_none());
        assert_eq!(rt.wake_deadline(), idle_wake, "hover left a wake behind");
        assert!(!rt.frame(0.5), "the idle window drew another frame");
    }

    #[test]
    fn cache_chart_bar_keeps_its_spoken_description_without_hover_help() {
        let mut rt = window_of((1440., 900.));
        rt.update(|s, _| {
            let agent = crate::live_context_readings(s).expect("pinned readings");
            s.show_pane_alone(agent, Component::Cache);
        });
        settle(&mut rt, 5);
        let tree = rt.accessibility_tree();
        let (_, bar) = tree
            .nodes
            .iter()
            .find(|(_, node)| {
                node.description()
                    .is_some_and(|words| words.contains("\nContext 280,885"))
            })
            .expect("a bar from the pinned usage feed");
        // Only the feed's one day was read, so how many steps came before
        // isn't known: the bar goes by its time.
        assert!(
            bar.label().is_some_and(|words| words.starts_with("Step, ")),
            "{:?}",
            bar.label()
        );
        assert!(
            bar.description()
                .is_some_and(|words| { words.starts_with("Step · ") })
        );
        assert!(rt.help_tooltip().is_none());
    }

    #[test]
    fn a_full_cache_chart_keeps_the_open_turn_as_new_steps_arrive() {
        let mut rt = window_of((1100., 760.));
        let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
        let mut sample = rt.state.model.turns(&agent)[0].clone();
        sample.bust = None;
        sample.run_id = Some("long-turn".into());
        let draw = |rt: &mut Runtime<App>, count: u64| {
            rt.update(|s, _| {
                let turns = (1..=count)
                    .map(|turn| {
                        let mut row = sample.clone();
                        row.turn = turn;
                        row.t += turn as i64 * 1000;
                        row
                    })
                    .collect();
                s.model.cache.insert(agent.clone(), turns);
            });
            settle(rt, 4);
        };
        rt.update(|s, _| s.show_pane_alone(agent.clone(), Component::Cache));
        draw(&mut rt, 600);
        let head = |rt: &Runtime<App>| {
            rt.elements()
                .into_iter()
                .filter(|e| !e.exiting)
                .filter_map(|e| e.key)
                .find(|key| key.starts_with("cache-2-turn-") && !key.contains("rows"))
                .unwrap()
        };
        let start = head(&rt);
        let bounds = rect_of(&rt, &start).unwrap();
        click(&mut rt, bounds);
        assert!(rect_of(&rt, "cache-2-step-600").is_some());
        draw(&mut rt, 601);
        let latest = rect_of(&rt, "cache-2-step-601").expect("the turn should still be open");
        let previous = rect_of(&rt, "cache-2-step-600").unwrap();
        assert!(latest[1] < previous[1]);
        press(&mut rt, Key::Enter);
        draw(&mut rt, 602);
        assert!(rect_of(&rt, "cache-2-step-602").is_none());
    }

    #[test]
    fn pressing_a_bar_opens_its_turn_and_the_keys_move_or_fold_it() {
        let (mut rt, last, previous) = window((520., 900.));
        let step = |number| format!("cache-2-step-{number}");
        assert!(rect_of(&rt, &step(last)).is_none());
        let bar = labelled(&rt, &format!("Turn {last}")).expect("newest bar");
        click(&mut rt, bar);
        assert!(rect_of(&rt, &step(last)).is_some());
        press(&mut rt, Key::Left);
        assert!(rect_of(&rt, &step(previous)).is_some());
        assert!(
            rt.help_tooltip().is_none(),
            "a keyboard pick opened hover help"
        );
        press(&mut rt, Key::Enter);
        assert!(rect_of(&rt, &step(previous)).is_none());
        press(&mut rt, Key::Up);
        press(&mut rt, Key::Enter);
        assert!(rect_of(&rt, &step(last)).is_none());
    }

    #[test]
    fn wheel_and_keys_zoom_the_plot_about_its_newest_bar() {
        let (mut rt, last, _) = window((520., 900.));
        rt.update(|_, tx| tx.focus(pane_key(2), false));
        let newest = format!("cache-2-plot-step-{last}");
        let bar = |rt: &Runtime<App>| {
            let [x, _, w, _] = rect_of(rt, &newest).unwrap();
            (x + w, w)
        };
        let (right, width) = bar(&rt);
        press(&mut rt, Key::Text("=".into()));
        assert_eq!(bar(&rt), (right, width + 1.));
        let [x, y, w, h] = rect_of(&rt, "cache-2-plot").unwrap();
        rt.wheel_event(rune::WheelEvent::new(0., -20.).at(x + w / 2., y + h / 2.));
        settle(&mut rt, 2);
        assert_eq!(bar(&rt), (right, width));
    }

    #[test]
    fn a_short_window_draws_a_bare_strip_and_a_tall_window_draws_the_chart_and_table() {
        let (short, last, _) = window((760., 166.));
        let sheet = rect_of(&short, &pane_key(2)).unwrap();
        assert!(sheet[3] < 92.);
        assert!(rect_of(&short, "cache-2-strip").is_some());
        assert!(top_of(&short, "CACHE").is_some());
        assert!(labelled(&short, &format!("Turn {last}")).is_some());
        assert!(rect_of(&short, "cache-2-plot").is_none());
        let (card, _, _) = window((760., 195.));
        assert!(rect_of(&card, "cache-2-card").is_some());
        assert!(rect_of(&card, "cache-2-plot").is_none());
        let (tall, _, _) = window((520., 900.));
        assert!(rect_of(&tall, "cache-2-plot").is_some());
        assert!(top_of(&tall, "Cache hit").is_some());
        assert!(rect_of(&tall, "cache-2-strip").is_none());
    }

    #[test]
    fn a_known_window_draws_its_line_and_the_threshold_at_its_share_of_it() {
        // The sample alone names no window: its bars are measured against
        // the tallest prompt, and neither line is drawn.
        let (plain, _, _) = window((520., 900.));
        assert!(rect_of(&plain, "cache-2-window").is_none());
        assert!(rect_of(&plain, "cache-2-threshold").is_none());

        // The pinned Magic Context replies give a window of 99,000 tokens
        // and a threshold at 64,350 of them.
        let mut rt = window_of((520., 900.));
        rt.update(|s, _| {
            let agent = crate::live_context_readings(s).expect("pinned readings");
            s.show_pane_alone(agent, Component::Cache);
        });
        settle(&mut rt, 5);
        let [_, window, _, _] = rect_of(&rt, "cache-2-window").expect("the window's line");
        let [_, threshold, _, _] = rect_of(&rt, "cache-2-threshold").expect("the threshold's line");
        let [_, top, _, height] = rect_of(&rt, "cache-2-plot").unwrap();
        let bottom = top + height;
        // Each line is one point high and stands on its level. The window's
        // line is inside the frame's border, one point above the plot's
        // bottom; the threshold's is over the bars, which stand on the bottom.
        let room = (bottom - 1.) - (window + 1.);
        let share = (bottom - (threshold + 1.)) / room;
        assert!((share - 0.65).abs() < 0.01, "the threshold is at {share}");
        assert!(top_of(&rt, "99k").is_some(), "the axis names the window");
    }
}
