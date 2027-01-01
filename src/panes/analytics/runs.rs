//! The Runs tab: one window's executions over the dates Analytics shows,
//! the lines for calls outside any execution after them, and the totals
//! fixed under the table. What each window reads is in
//! [`crate::source::runs_tab`]; every word and figure comes from core's
//! Runs rules.

use std::ops::Range;

use alfonso_core::analytics::runs::cost::{self, Cost, DeducedCell, NOTE_SEPARATOR};
use alfonso_core::analytics::runs::filters;
use alfonso_core::analytics::runs::groups::{self, GroupLine};
use alfonso_core::analytics::runs::live::{self, Group, Window};
use alfonso_core::analytics::runs::{list as table, words};
use alfonso_core::analytics::{self as rules, Frame, Shortcut, coverage, spend};
use alfonso_core::wire::runs::v2::{Execution, ExecutionKey, Filter, Listing, RunnerKind, Totals};
use rune::{
    Align, Color, Cursor, El, GrowthSpec, Key, KeyEvent, Mods, Side, Span, TextStyle, Tx, col, el,
    rich, row, text,
};

use super::{Drawn, GUTTER, viewport};
use crate::palette::Palette;
use crate::source::runs_tab;
use crate::state::{App, InWindow, WindowId};
use crate::ui::SEMIBOLD;
use crate::ui::action::{self, Size, Weight};
use crate::ui::scale::{
    BODY, CAPTION, CONTROL_LARGE, LABEL, META, RADIUS_DIALOG, RADIUS_PANEL, S2, S4, S6, S8, S10,
    S12, S16, TEXT, TITLE, pill,
};
use crate::views::Component;

/// A row's height: a large control's height with room above and below,
/// which holds two lines in every column. Only a cost in several currencies
/// that is also incomplete has a third line, and its row grows for it.
const ROW_MIN: f32 = CONTROL_LARGE + 2. * S10;

/// Below this width the table folds the runner under the model, and drops
/// the pictures and the cache bars. At it, every column still holds its
/// usual words.
const COMPACT_BELOW: f32 = 940.;

/// The width of the popover that explains the figures.
const ABOUT_WIDTH: f32 = 326.;

/// The width of a cache bar beside its share.
const CACHE_BAR: f32 = 32.;

/// The side of an Alfonso's picture beside its name: one of the sizes
/// creatures are drawn at.
const PICTURE: f32 = 24.;

/// A column's width: so many points, which never give way, or a share of the
/// room those columns leave.
#[derive(Clone, Copy)]
enum Width {
    Fixed(f32),
    Share(f32),
}

/// How wide `words` stand in `style`, rounded up to whole points.
fn width_of(words: &str, style: TextStyle) -> f32 {
    rune::text::measure(words, &[], style, None).0.ceil()
}

fn widest(lines: impl IntoIterator<Item = f32>) -> f32 {
    lines.into_iter().fold(0., f32::max)
}

/// The table's columns at a width: where it is narrow, the model and the
/// runner share one column, and nothing is pictured.
///
/// The columns of the start, the runner, the cost and the deduced cost are
/// as wide as the longest words they usually hold, in the type of this
/// computer, so none of them wraps or is cut. The room comes from the
/// Alfonso, work and model columns, whose names can be cut short.
#[derive(Clone, Copy)]
struct Layout {
    compact: bool,
    start: f32,
    runner: f32,
    cost: f32,
    deduced: f32,
}

impl Layout {
    fn of(width: f32) -> Self {
        Layout {
            compact: width < COMPACT_BELOW,
            start: widest(
                words::widest_starts()
                    .map(|words| width_of(&words, META))
                    .chain([width_of(table::STARTED, CAPTION)]),
            ),
            runner: widest(
                [
                    words::runner_name(RunnerKind::Thalamus),
                    words::UNKNOWN_RUNNER,
                ]
                .map(|name| width_of(name, META)),
            ),
            cost: widest(
                [Cost::NoCallsInRange, Cost::PartlyCovered]
                    .iter()
                    .flat_map(Cost::lines)
                    .map(|line| width_of(&line.words, BODY)),
            ),
            deduced: widest([
                width_of(table::DEDUCED, CAPTION),
                width_of(&cost::pending(28), META),
            ]),
        }
    }

    /// The columns before the cache share, in order.
    fn leading(self) -> Vec<Width> {
        if self.compact {
            vec![
                Width::Fixed(self.start),
                Width::Share(0.95),
                Width::Share(0.85),
                Width::Share(1.15),
            ]
        } else {
            vec![
                Width::Fixed(self.start),
                Width::Share(1.3),
                Width::Share(0.85),
                Width::Share(1.),
                Width::Fixed(self.runner),
            ]
        }
    }

    /// The cache share, cost and deduced cost columns.
    fn figures(self) -> [Width; 3] {
        let cache = if self.compact { 55. } else { 78. };
        [cache, self.cost, self.deduced].map(Width::Fixed)
    }

    /// The room the columns before the cache share take together, for a
    /// line that spans them: all that the figures leave.
    fn span(self) -> Width {
        Width::Share(1.)
    }

    /// The room between the two lines of a cell. Where a small picture stands
    /// before an Alfonso's name, it keeps clear of the line under it, and the
    /// other cells keep the same room, so that the lines of a row line up.
    fn between(self) -> f32 {
        if self.compact { S8 } else { 0. }
    }

    fn gap(self) -> f32 {
        if self.compact { S8 } else { S12 }
    }

    fn pad(self) -> f32 {
        if self.compact { S10 } else { S12 }
    }

    /// One line of the table, its cells in its columns.
    fn line(self) -> El {
        row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(self.gap())
            .px(self.pad())
    }
}

/// A cell in a column of `width`.
fn cell(width: Width, child: El) -> El {
    let cell = match width {
        Width::Fixed(w) => el().w(w).shrink_by(0.),
        Width::Share(share) => el().grow(share).shrink(),
    };
    cell.min_w(0.).child(child)
}

fn words_in(words: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(words.into()).font(style).color(ink)
}

/// One or two lines: the first in `style`, the second smaller and quieter,
/// each cut short rather than pushed out of its cell.
fn two_lines(first: String, second: Option<String>, style: TextStyle, p: &Palette) -> El {
    col()
        .w_full()
        .min_w(0.)
        .child(words_in(first, style, p.ink).truncate().min_w(0.))
        .children(second.map(|second| words_in(second, META, p.ink_3).truncate().min_w(0.)))
}

/// Lines set at the cell's end, as figures are. The column holds the usual
/// ones whole; a larger figure than those wraps rather than lose its end.
fn figure_lines(lines: impl IntoIterator<Item = (String, TextStyle, Color)>) -> El {
    col()
        .w_full()
        .min_w(0.)
        .items_end()
        .children(lines.into_iter().map(|(words, style, ink)| {
            words_in(words, style, ink)
                .wrap()
                .align(Align::End)
                .min_w(0.)
        }))
}

fn amounts(
    cost: &Cost,
    style: TextStyle,
    p: &Palette,
) -> impl Iterator<Item = (String, TextStyle, Color)> {
    let quiet = matches!(cost, Cost::Plan | Cost::Unavailable);
    let ink = if quiet { p.ink_3 } else { p.ink };
    cost.lines()
        .into_iter()
        .map(move |line| (line.words, style, ink))
}

/// Only individual rows need the qualification under the amount. The
/// totals line already starts with “Known cost” when prices are missing.
fn cost_cell(cost: &Cost, p: &Palette) -> El {
    let note = cost.beneath().map(|text| (text.to_owned(), META, p.ink_3));
    figure_lines(amounts(cost, BODY, p).chain(note))
}

fn deduced_cell(deduced: &DeducedCell, style: TextStyle, p: &Palette) -> El {
    figure_lines(
        std::iter::once((deduced.words.clone(), style, p.ink)).chain(
            deduced
                .beneath
                .clone()
                .map(|beneath| (beneath, META, p.ink_3)),
        ),
    )
}

pub(crate) fn scroll_key(pane: u64) -> String {
    format!("analytics-{pane}-runs-scroll")
}

/// The key of the row of execution `key` in `pane`.
pub(crate) fn run_key(pane: u64, key: &ExecutionKey) -> String {
    format!(
        "analytics-{pane}-run-{}",
        serde_json::to_string(key).unwrap_or_default()
    )
}

/// The key of a group's heading, which opens and closes its lines.
pub(crate) fn group_key(pane: u64, group: Group) -> String {
    let name = match group {
        Group::Earlier => "earlier",
        Group::Unmanaged => "unmanaged",
    };
    format!("analytics-{pane}-runs-{name}")
}

pub(crate) fn about_key(pane: u64) -> String {
    format!("analytics-{pane}-runs-about")
}

pub(crate) fn try_again_key(pane: u64) -> String {
    format!("analytics-{pane}-runs-try-again")
}

/// The key of the table card in `pane`.
pub(crate) fn table_key(pane: u64) -> String {
    format!("analytics-{pane}-runs-table")
}

const ABOUT_PANEL: &str = "analytics-runs-about-panel";
const UNMANAGED_CHECK: &str = "analytics-runs-unmanaged";

/// The Runs tab of Analytics pane `pane`: the shared title and tabs, then
/// this window's list, or why it isn't shown.
pub(super) fn pane(s: &InWindow, pane: u64, frame: Frame) -> Drawn {
    let waiting = runs_tab::window(s, s.id()).is_some_and(|runs| runs.waiting().pending());
    let head = col()
        .key("analytics-heading")
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .child(super::header(s, pane, &frame))
        .child(super::tabs(s, pane, frame, None));
    Drawn {
        body: col()
            .w_full()
            .h_full()
            .min_w(0.)
            .min_h(0.)
            .child(head)
            .child(
                (!waiting)
                    .then(|| crate::panes::first_picture::analytics_body(s, pane))
                    .flatten()
                    .unwrap_or_else(|| body(s, pane)),
            ),
        count: None,
        // Analytics is its own header on the recessed sheet even while reading.
        bare: true,
        trailing: None,
        recessed: true,
        column: None,
    }
}

pub(super) fn opening_ready(s: &App, window: WindowId) -> bool {
    live::range(s.data.analytics.span, super::at(s)).is_err()
        || runs_tab::window(s, window).is_some_and(|runs| {
            runs.blocked().is_some()
                || (runs.shows_computers(&s.data.analytics)
                    && runs.listing().is_some_and(|listing| {
                        listing.totals().is_some() || listing.failure().is_some()
                    }))
        })
}

/// What stands under the tabs: the filters, then the list once a read
/// answered, or the line in its place. An entry from Explore that Runs
/// can't filter as asked shows only why, with Clear filters: no filters
/// to change, since applying any would silently drop the choice it can't
/// use.
fn body(s: &InWindow, pane: u64) -> El {
    let window = s.id();
    let blocked = runs_tab::window(s, window).and_then(Window::blocked);
    let waiting = wait(s, window);
    let damage = drawn_listing(s, window).and_then(|listing| match listing.failure()? {
        alfonso_core::wire::runs::v2::Failure::Damaged(damage) => {
            Some((damage, listing.totals().is_some()))
        }
        _ => None,
    });
    if let Some((damage, false)) = damage {
        return crate::ui::sight::scroller(el().w_full().grow(1.).min_h(0.))
            .child(crate::panes::damaged_notice(s, pane, "Runs", damage, false));
    }
    let bar = blocked.is_none().then(|| {
        col()
            .w_full()
            .min_w(0.)
            .px(GUTTER)
            .pb(S12)
            .child(super::runs_filters::bar(s, window, pane))
    });
    col()
        .w_full()
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .children(bar)
        .children(
            damage.map(|(damage, _)| crate::panes::damaged_notice(s, pane, "Runs", damage, true)),
        )
        .child(list(s, window, pane).opacity(waiting.opacity()))
}

pub(super) fn wait(s: &App, window: WindowId) -> rules::Waiting {
    runs_tab::window(s, window).map_or(rules::Waiting::Ready, Window::waiting)
}

fn drawn_listing(s: &App, window: WindowId) -> Option<&Listing> {
    let runs = runs_tab::window(s, window)?;
    if runs.holding_previous() || runs.shows_computers(&s.data.analytics) {
        runs.drawn_listing()
    } else {
        None
    }
}

/// The list under the filters, or the line in its place: an entry from
/// Explore that Runs can't filter as asked says why and reads nothing.
fn list(s: &App, window: WindowId, pane: u64) -> El {
    if let Some(blocked) = runs_tab::window(s, window).and_then(Window::blocked) {
        return col()
            .w_full()
            .min_w(0.)
            .child(said(s, pane, &blocked.words()))
            .child(row().px(GUTTER).child(clear_filters(s, window, pane)));
    }
    if let Err(reason) = live::range(s.data.analytics.span, super::at(s)) {
        let message = match reason {
            live::RangeError::TooLong => live::TOO_LONG,
            live::RangeError::Unavailable => live::READ_FAILED,
        };
        return said(s, pane, message);
    }
    let listing = drawn_listing(s, window);
    let Some((listing, totals)) = listing.and_then(|listing| Some((listing, listing.totals()?)))
    else {
        let Some(failed) = listing.and_then(Listing::failure) else {
            let words = if s.sample() {
                live::UNLINKED
            } else {
                live::READING
            };
            return said(s, pane, words);
        };
        return col()
            .w_full()
            .min_w(0.)
            .child(said(
                s,
                pane,
                coverage::runs_failure(failed, live::READ_FAILED),
            ))
            .child(
                row()
                    .px(GUTTER)
                    .child(try_again(s, window, pane, Size::Form)),
            );
    };
    let width = super::room(pane).map_or(COMPACT_BELOW, |[w, _]| w - 2. * GUTTER);
    let lay = Layout::of(width);
    let p = &s.palette;
    let update_failed = listing
        .failure()
        .filter(|reason| !matches!(reason, alfonso_core::wire::runs::v2::Failure::Damaged(_)))
        .map(|reason| {
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S12)
                .child(
                    words_in(
                        coverage::runs_failure(reason, live::UPDATE_FAILED),
                        TEXT,
                        p.ink_2,
                    )
                    .wrap()
                    .min_w(0.)
                    .shrink(),
                )
                .child(try_again(s, window, pane, Size::Compact))
        });
    let runs = runs_tab::window(s, window);
    let notes = super::figure_notes(
        runs.and_then(|runs| runs.computers_line(&s.data.machines()))
            .into_iter()
            .chain(listing.coverage().and_then(coverage::credit_line))
            .map(|note| super::computer_note(note, p))
            .chain(
                runs.and_then(Window::drawn_note)
                    .map(|note| super::figure_note(note, p.ink_3)),
            ),
    );
    col()
        .w_full()
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .px(GUTTER)
        .pb(GUTTER)
        .gap(S12)
        .children(update_failed)
        .child(summary(s, pane, totals))
        .child(table_card(s, window, pane, listing, totals, lay))
        .children(notes)
}

/// The button below a blocked Explore entry or an empty filtered list.
pub(crate) fn clear_filters_key(pane: u64) -> String {
    format!("analytics-{pane}-runs-clear-blocked")
}

/// Identify the particular result whose filters the button will clear.
#[derive(PartialEq)]
enum Clear {
    Blocked(alfonso_core::analytics::runs::transfer::Blocked),
    Empty(u64),
}

fn clear_target(s: &App, window: WindowId) -> Option<Clear> {
    let runs = runs_tab::window(s, window)?;
    if let Some(blocked) = runs.blocked() {
        return Some(Clear::Blocked(blocked));
    }
    let listing = runs.drawn_listing()?;
    table::no_matches(listing).then(|| Clear::Empty(listing.visit_number()))
}

/// Clear filters, which opens the whole range unfiltered on purpose. A
/// press drawn for an entry since replaced does nothing.
fn clear_filters(s: &App, window: WindowId, pane: u64) -> El {
    let target = clear_target(s, window);
    action::button(
        &s.palette,
        filters::CLEAR_FILTERS,
        Weight::Plain,
        Size::Form,
        true,
    )
    .on_press(move |s: &mut App, tx: &mut Tx| {
        let shown = s.data.analytics.tab == rules::Tab::Runs
            && s.shown_panes(window)
                .contains(&(pane, Component::Analytics));
        if !shown
            || wait(s, window).pending()
            || target.is_none()
            || clear_target(s, window) != target
        {
            return;
        }
        runs_tab::edit(s, window, Window::clear_filters);
        crate::ui::focus(tx, crate::holder::pane_key(pane));
    })
    .key(clear_filters_key(pane))
}

/// A line in place of the list, in the shared notice layout, which stands
/// inside the frame's gutter as the other tabs' notices do.
fn said(s: &App, pane: u64, words: &str) -> El {
    col()
        .w_full()
        .min_w(0.)
        .px(GUTTER)
        .child(super::notice_words(s, pane, words))
}

/// Try again, which reads the window's list again and keeps what is shown.
/// Standing alone under a failed read it takes the taller form height;
/// beside the line that says an update failed, the shorter row height.
fn try_again(s: &App, window: WindowId, pane: u64, size: Size) -> El {
    action::button(&s.palette, live::TRY_AGAIN, Weight::Plain, size, true)
        .on_press(move |s: &mut App, _: &mut Tx| {
            runs_tab::edit(s, window, Window::try_again);
        })
        .key(try_again_key(pane))
}

/// How many runs the totals count and how many run now, and at the line's
/// end the control that explains the figures.
fn summary(s: &App, pane: u64, totals: &Totals) -> El {
    let p = &s.palette;
    let running = table::running(totals).map(|running| {
        row()
            .center_y()
            .gap(S6)
            .child(dot(p.info))
            .child(words_in(running, META, p.ink_2))
    });
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .child(words_in(table::count(totals.executions), TITLE, p.ink))
        .children(running)
        .child(el().grow(1.).min_w(0.))
        .child(about_button(s, pane))
}

fn dot(ink: Color) -> El {
    el().size(S6, S6).radius(pill(S6)).fill(ink).a11y_hidden()
}

/// Opens the popover that says what the figures mean.
fn about_button(s: &App, pane: u64) -> El {
    let p = &s.palette;
    row()
        .key(about_key(pane))
        .role("button")
        .label(table::ABOUT)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center_y()
        .gap(S6)
        .px(S6)
        .py(S2)
        .radius(S4)
        .hover_fill(p.sheet_3)
        .child(words_in(table::ABOUT, META, p.ink_3))
        .child(crate::ui::icon(&crate::icons::INFO, S12, p.ink_3))
        .on_press(move |s: &mut App, tx: &mut Tx| open_about(s, pane, tx))
}

/// The table: its headings, the executions and then the lines for calls
/// outside any of them in one scroll, and the totals fixed under it.
fn table_card(
    s: &App,
    window: WindowId,
    pane: u64,
    listing: &Listing,
    totals: &Totals,
    lay: Layout,
) -> El {
    let p = &s.palette;
    let table = col()
        .key(table_key(pane))
        .w_full()
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .radius(RADIUS_PANEL)
        .border(1., p.rule)
        .border_layout()
        .fill(p.sheet)
        .clip_rounded(RADIUS_PANEL)
        .child(headings(p, lay));
    if table::no_matches(listing) {
        let hint = table::filter_hint(&listing.scope().query.filter);
        return table.child(
            col()
                .w_full()
                .grow(1.)
                .center()
                .gap(S8)
                .child(words_in(table::NO_MATCHES, TITLE, p.ink))
                .child(words_in(hint, TEXT, p.ink))
                .child(row().pt(S8).child(clear_filters(s, window, pane))),
        );
    }
    // Only the rows near sight are built: a list can hold thousands.
    let owners = listing
        .coverage()
        .map(|report| coverage::names(report, &s.data.machines()));
    let rows = col()
        .key(format!("analytics-{pane}-runs-rows"))
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            listing.len(),
            ROW_MIN,
            move |s: &App, at| {
                runs_tab::window(s, window)
                    .and_then(Window::drawn_listing)
                    .and_then(|listing| listing.rows().nth(at))
                    .map_or_else(
                        || format!("analytics-{pane}-run-at-{at}").into(),
                        |row| run_key(pane, &row.key).into(),
                    )
            },
            move |s: &App, at| execution_row(s, window, pane, at, lay, owners.as_ref()),
        )
        // The rows drawn decide which are refreshed after a change; the
        // poll that follows sends those reads.
        .on_visible_rows(move |s: &mut App, visible: Range<usize>| {
            runs_tab::in_sight(s, window, visible);
            false
        });
    let filter = listing.scope().query.filter.clone();
    let scroller = viewport(pane, scroll_key(pane)).child(
        col()
            .w_full()
            .min_w(0.)
            .child(rows)
            .children(non_run(s, window, pane, totals, &filter, lay)),
    );
    table
        .child(scroller)
        .child(totals_line(s, listing, totals, lay))
}

/// The column headings, in the table's order.
fn headings(p: &Palette, lay: Layout) -> El {
    let names: &[&str] = if lay.compact {
        &[
            table::STARTED,
            table::ALFONSO,
            table::WORK,
            table::MODEL_AND_HARNESS,
        ]
    } else {
        &[
            table::STARTED,
            table::ALFONSO,
            table::WORK,
            table::MODEL,
            table::HARNESS,
        ]
    };
    let heading = |words: &str| words_in(words, CAPTION, p.ink_2).truncate().min_w(0.);
    lay.line()
        .min_h(CONTROL_LARGE)
        .fill(p.table_head)
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .children(
            lay.leading()
                .iter()
                .zip(names)
                .map(|(width, name)| cell(*width, heading(name))),
        )
        .children(
            lay.figures()
                .into_iter()
                .zip([table::CACHE, table::COST, table::DEDUCED])
                .map(|(width, name)| cell(width, col().w_full().items_end().child(heading(name)))),
        )
}

fn tone(tone: words::Tone, p: &Palette) -> Color {
    match tone {
        words::Tone::Info => p.info,
        words::Tone::Ok => p.ok,
        words::Tone::Danger => p.danger,
        words::Tone::Warn => p.warn,
        words::Tone::Ink3 => p.ink_3,
    }
}

/// Row `at` of window `window`'s list: an execution, selected by a press.
fn execution_row(
    s: &App,
    window: WindowId,
    pane: u64,
    at: usize,
    lay: Layout,
    owners: Option<&std::collections::BTreeMap<String, String>>,
) -> El {
    let Some(listing) = runs_tab::window(s, window).and_then(Window::drawn_listing) else {
        return el();
    };
    // The list changed between the count and this row's build.
    let Some(execution) = listing.rows().nth(at) else {
        return el();
    };
    let selected = listing.selected() == Some(&execution.key);
    let p = &s.palette;
    let owner = owners.and_then(|owners| owners.get(&execution.key.computer));
    let shown = RowWords::of(s, execution, owner);
    let key = execution.key.clone();
    let visit = listing.visit_number();
    let mut line = lay
        .line()
        .key(format!("{}-row", run_key(pane, &execution.key)))
        .min_h(ROW_MIN)
        .py(S2)
        .role("row")
        .label(shown.spoken.clone())
        .focus_selected(selected)
        .cursor(Cursor::Pointer)
        .hover_fill(p.table_hover)
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        // A press selects the execution and opens its detail at once.
        .on_press(move |s: &mut App, tx: &mut Tx| {
            crate::dialog::run_detail::press_row(s, window, pane, visit, &key, tx);
        });
    if selected {
        line = line.fill(p.picked_wash);
    }
    let leading = lay.leading();
    let started = col()
        .w_full()
        .min_w(0.)
        .gap(lay.between())
        .child(words_in(shown.start.time, BODY, p.ink).truncate().min_w(0.))
        .children(
            shown
                .start
                .date
                .map(|date| words_in(date, META, p.ink_3).truncate().min_w(0.)),
        );
    // The computer that ran it stands after the status, so that a list of
    // several computers has rows as high as one of a single computer.
    let computer = owner.map(|name| {
        words_in(name, META, p.ink_2)
            .truncate()
            .min_w(0.)
            .shrink()
            .help(name)
    });
    let status = row()
        .min_w(0.)
        .center_y()
        .gap(S6)
        .child(dot(tone(shown.tone, p)))
        .child(
            words_in(shown.status, META, p.in_words(tone(shown.tone, p)))
                .truncate()
                .min_w(0.),
        )
        .children(
            computer
                .is_some()
                .then(|| words_in("\u{b7}", META, p.ink_3)),
        )
        .children(computer);
    // On a line as high as the first line of the other columns.
    let name = words_in(shown.alfonso, TITLE.lh(BODY.line_px()), p.ink)
        .truncate()
        .min_w(0.)
        .shrink();
    let agent_id = execution.attribution.alfonso.as_deref();
    let picture = if lay.compact {
        super::overview::agent_face(
            s,
            agent_id,
            format!("{}-avatar", run_key(pane, &execution.key)),
        )
    } else {
        Some(match agent_id.and_then(|id| s.face(id)) {
            Some((agent, mood)) => {
                let source = s.fleet_model().source;
                crate::ui::avatar_for(s, agent, mood, source, PICTURE).a11y_hidden()
            }
            None => el().size(PICTURE, PICTURE),
        })
    };
    let alfonso = |first: El| {
        col()
            .w_full()
            .min_w(0.)
            .gap(lay.between())
            .child(first)
            .child(status)
    };
    let who = if lay.compact {
        alfonso(
            row()
                .w_full()
                .min_w(0.)
                .center_y()
                .gap(S6)
                .children(picture)
                .child(name),
        )
        .shrink()
    } else {
        row()
            .w_full()
            .min_w(0.)
            .center_y()
            .gap(S8)
            .children(picture)
            .child(alfonso(name).shrink())
    };
    let two_lines = |first, second| two_lines(first, second, BODY, p).gap(lay.between());
    let work = two_lines(shown.work.0, shown.work.1);
    let mut cells = vec![started, who, work];
    // A model stands by its name, and its tip says its exact id.
    let model = |cell: El| match shown.models.tip() {
        Some(ids) => cell.help(ids),
        None => cell,
    };
    if lay.compact {
        cells.push(model(two_lines(
            shown.models.inline(),
            Some(shown.runners.compact()),
        )));
    } else {
        let (name, more) = shown.models.cell();
        cells.push(model(two_lines(name, more)));
        let (runner, beneath) = shown.runners.cell();
        cells.push(two_lines(runner, beneath));
    }
    let [cache_w, cost_w, deduced_w] = lay.figures();
    line.children(
        leading
            .iter()
            .zip(cells)
            .map(|(width, child)| cell(*width, child)),
    )
    .child(cell(
        cache_w,
        cache_cell(shown.cache, &shown.cache_words, lay, p),
    ))
    .child(cell(cost_w, cost_cell(&shown.cost, p).gap(lay.between())))
    .child(cell(
        deduced_w,
        deduced_cell(&shown.deduced, BODY, p).gap(lay.between()),
    ))
}

/// The cache share at the cell's end, with a bar beside it where the table
/// is wide.
fn cache_cell(share: Option<f64>, words: &str, lay: Layout, p: &Palette) -> El {
    let bar = share.filter(|_| !lay.compact).map(|share| {
        el().w(CACHE_BAR)
            .h(S4)
            .radius(pill(S4))
            .fill(p.sheet_3)
            .child(
                el().w(CACHE_BAR * share.clamp(0., 1.) as f32)
                    .h(S4)
                    .radius(pill(S4))
                    .fill(p.info),
            )
            .a11y_hidden()
    });
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .justify_end()
        .gap(S8)
        .children(bar)
        .child(words_in(words, BODY, p.ink).truncate().min_w(0.))
}

/// What one execution's row says, from core's words for it.
struct RowWords {
    start: words::StartCell,
    status: &'static str,
    tone: words::Tone,
    alfonso: String,
    work: (String, Option<String>),
    models: words::Models,
    runners: words::Runners,
    cache: Option<f64>,
    cache_words: String,
    cost: Cost,
    deduced: DeducedCell,
    spoken: String,
}

impl RowWords {
    fn of(s: &App, row: &Execution, owner: Option<&String>) -> Self {
        let names = spend::Names::of(&s.data.fleet);
        let registry = words::Registry::default();
        let labels = words::Labels {
            names: &names,
            registry: &registry,
        };
        let (status, tone) = words::status(row.status);
        // The list shows each execution's figures over the dates shown.
        let range = row.range.as_ref();
        let cost = cost::figure(row.no_calls, range, &row.whole, None);
        let deduced = cost::deduced(&cost, range.and_then(|range| range.deduced.as_ref()));
        let cache = range.and_then(|range| words::cache_share(&range.tokens));
        let cache_words =
            range.map_or_else(|| cost::DASH.into(), |range| words::cache(&range.tokens));
        let start = words::start_cell(row, s.zone());
        let alfonso = words::alfonso(row, labels);
        let work = table::work(row);
        let models = words::Models::of(&row.models, &s.data.model_names);
        let runners = words::Runners::of(row);
        let spoken = [
            Some(start.time.clone()),
            start.date.clone(),
            Some(alfonso.clone()),
            owner.cloned(),
            Some(status.to_owned()),
            Some(work.0.clone()),
            work.1.clone(),
            Some(models.names.join(", ")).filter(|models| !models.is_empty()),
            Some(runners.all().join(", ")),
            Some(format!("{} {cache_words}", table::CACHE)),
            Some(format!("{} {}", table::COST, cost.spoken())),
            Some(format!("{} {}", table::DEDUCED, deduced.spoken())),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(", ");
        RowWords {
            start,
            status,
            tone,
            alfonso,
            work,
            models,
            runners,
            cache,
            cache_words,
            cost,
            deduced,
            spoken,
        }
    }
}

/// The lines after the executions for calls that belong to none: earlier
/// calls without run data and unmanaged usage, each under a heading that
/// opens and closes its lines, and the plan fees no call carried, which is
/// one line of its own. None of them is an execution that can be selected.
fn non_run(
    s: &App,
    window: WindowId,
    pane: u64,
    totals: &Totals,
    filter: &Filter,
    lay: Layout,
) -> Vec<El> {
    let shown = groups::non_run(totals, filter);
    let held = runs_tab::window(s, window);
    let mut lines = Vec::new();
    for (group, title, entries) in [
        (Group::Earlier, words::EARLIER, &shown.earlier),
        (Group::Unmanaged, words::UNMANAGED, &shown.unmanaged),
    ] {
        let Some(entries) = entries.as_ref().filter(|entries| !entries.is_empty()) else {
            continue;
        };
        let open = held.is_some_and(|runs| runs.is_open(group));
        lines.push(group_heading(s, window, pane, group, title, open, lay));
        if open {
            lines.extend(entries.iter().map(|line| group_line(s, line, lay, true)));
        }
    }
    lines.extend(
        shown
            .unallocated
            .as_ref()
            .map(|line| group_line(s, line, lay, false)),
    );
    lines
}

/// A group's heading across the table, which opens or closes its lines
/// with a press, Space or Return, and which Tab reaches.
fn group_heading(
    s: &App,
    window: WindowId,
    pane: u64,
    group: Group,
    title: &str,
    open: bool,
    lay: Layout,
) -> El {
    let p = &s.palette;
    let glyph = if open {
        &crate::icons::CHEVRON_DOWN
    } else {
        &crate::icons::CHEVRON_RIGHT
    };
    let heading = lay
        .line()
        .key(group_key(pane, group))
        .min_h(ROW_MIN)
        .py(S8)
        .role("button")
        .label(title)
        .expanded(open)
        .focusable(true)
        .cursor(Cursor::Pointer)
        .hover_fill(p.table_hover)
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .child(crate::ui::icon(glyph, S12, p.ink_3))
        .child(words_in(title, TITLE, p.ink).truncate().min_w(0.).shrink());
    crate::ui::pressable(heading, move |s: &mut App, _: &mut Tx| {
        runs_tab::edit(s, window, |runs| {
            runs.toggle(group);
            true
        });
    })
}

/// One line for calls outside any execution: its name and how many calls
/// over the columns before the cache share, then the cache share, cost
/// and deduced cost in their own columns. A group's lines are indented
/// under its heading.
fn group_line(s: &App, line: &GroupLine, lay: Layout, indented: bool) -> El {
    let p = &s.palette;
    let name = row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .pl(if indented { S16 + S4 } else { 0. })
        .child(
            words_in(line.label.clone(), BODY, p.ink)
                .truncate()
                .min_w(0.)
                .shrink(),
        )
        .children(
            line.calls
                .clone()
                .map(|calls| words_in(calls, META, p.ink_3).truncate().min_w(0.)),
        );
    let spoken = [
        Some(line.label.clone()),
        line.calls.clone(),
        Some(format!("{} {}", table::CACHE, line.cache)),
        Some(format!("{} {}", table::COST, line.cost.spoken())),
        Some(format!("{} {}", table::DEDUCED, line.deduced.spoken())),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let [cache_w, cost_w, deduced_w] = lay.figures();
    lay.line()
        .min_h(ROW_MIN)
        .py(S2)
        .role("row")
        .label(spoken)
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .child(cell(lay.span(), name))
        .child(cell(
            cache_w,
            figure_lines([(line.cache.clone(), BODY, p.ink)]),
        ))
        .child(cell(cost_w, cost_cell(&line.cost, p)))
        .child(cell(deduced_w, deduced_cell(&line.deduced, BODY, p)))
}

/// The totals, fixed under the table: the service's own figures for the
/// whole query, with what they leave out on a line beneath that wraps
/// rather than being cut.
fn totals_line(s: &App, listing: &Listing, totals: &Totals, lay: Layout) -> El {
    let p = &s.palette;
    let label = table::totals_label(totals, listing.incomplete());
    let said = table::totals_words(totals).join(NOTE_SEPARATOR);
    let cost = cost::totals(totals);
    let deduced = cost::deduced(&cost, totals.deduced.as_ref());
    let note = cost::totals_note(totals).join(NOTE_SEPARATOR);
    let [cache_w, cost_w, deduced_w] = lay.figures();
    let words = rich(
        format!("{label}{NOTE_SEPARATOR}{said}"),
        vec![Span::new(0, label.len()).weight(SEMIBOLD)],
    )
    .font(LABEL)
    .color(p.ink_2)
    .truncate()
    .min_w(0.);
    let spoken = [
        format!("{label}, {said}"),
        format!("{} {}", table::COST, cost.spoken_value()),
        format!("{} {}", table::DEDUCED, deduced.spoken()),
        note.clone(),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(", ");
    col()
        .key("runs-totals")
        .w_full()
        .min_w(0.)
        .py(S8)
        .gap(S4)
        .fill(p.raised)
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .role("group")
        .label(spoken)
        .child(
            lay.line()
                .child(cell(lay.span(), words))
                .child(cell(cache_w, el()))
                .child(cell(cost_w, figure_lines(amounts(&cost, TITLE, p))))
                .child(cell(deduced_w, deduced_cell(&deduced, TITLE, p))),
        )
        .children((!note.is_empty()).then(|| {
            row()
                .w_full()
                .min_w(0.)
                .px(lay.pad())
                .child(words_in(note, META, p.ink_3).wrap().min_w(0.).shrink())
        }))
}

/// The figures popover open in one window, over the Runs tab of one of its
/// Analytics panes, and where the keyboard was before it opened.
pub(crate) struct About {
    window: WindowId,
    pane: u64,
    previous: crate::title_panel::Focus,
}

fn open_about(s: &mut App, pane: u64, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if s.panes
        .analytics
        .runs_about
        .as_ref()
        .is_some_and(|about| about.window == window)
    {
        close_about(s, tx);
        return;
    }
    s.panes.analytics.runs_about = Some(About {
        window,
        pane,
        previous: crate::title_panel::Focus::capture(tx),
    });
    tx.instant();
    crate::ui::focus(tx, ABOUT_PANEL.to_owned());
}

/// Opens the figures popover over the first window's Runs tab for a
/// picture, as a press on its control does. A picture has no keyboard to
/// give back, so closing it would leave the keyboard where it is.
pub(crate) fn about_scene(s: &mut App) {
    let window = s.windows.first_id();
    let Some((pane, _)) = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
    else {
        return;
    };
    s.panes.analytics.runs_about = Some(About {
        window,
        pane,
        previous: crate::title_panel::Focus::default(),
    });
}

fn close_about(s: &mut App, tx: &mut Tx) {
    if let Some(about) = s.panes.analytics.runs_about.take() {
        about.previous.restore(tx);
    }
}

fn about_keys(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key != Key::Escape || ev.mods != Mods::default() {
        return false;
    }
    close_about(s, tx);
    true
}

/// The popover that says what the figures mean, under the control that
/// opened it, with the check that lists unmanaged usage after the words on
/// cost. A Runner or Status filter keeps the list to runs, so the check is
/// off then, and says why.
pub(crate) fn draw_about(s: &App, window: WindowId, layer: &mut Vec<El>) {
    let Some(about) = s.panes.analytics.runs_about.as_ref() else {
        return;
    };
    if about.window != window
        || s.data.analytics.tab != rules::Tab::Runs
        || !s
            .shown_panes(window)
            .contains(&(about.pane, Component::Analytics))
    {
        return;
    }
    let p = &s.palette;
    let held = runs_tab::window(s, window);
    let include = held.is_some_and(Window::include_unmanaged);
    let runs_only = held.is_some_and(|runs| groups::runs_only(runs.filter()));
    let title = table::title(s.data.analytics.span.dates(super::at(s).date_naive()));
    let check = rune_kit::Checkbox::new(include)
        .label(table::SHOW_UNMANAGED)
        .disabled(runs_only)
        .on_toggle_tx(move |s: &mut App, _: &mut Tx| {
            runs_tab::edit(s, window, |runs| {
                let include = !runs.include_unmanaged();
                runs.set_include_unmanaged(include)
            });
        })
        .build(&s.kit)
        .key(UNMANAGED_CHECK);
    let said = |words: &str| words_in(words, TEXT, p.ink_2).wrap().min_w(0.);
    let contents = col()
        .w_full()
        .min_w(0.)
        .padding(S16)
        .gap(S8)
        .child(words_in(title.clone(), TITLE, p.ink).wrap().min_w(0.))
        .child(said(table::STARTS_EARLIER))
        .children(table::TERMS.map(|(term, meaning)| {
            rich(
                format!("{term} {meaning}"),
                vec![Span::new(0, term.len()).weight(SEMIBOLD)],
            )
            .font(TEXT)
            .color(p.ink_2)
            .wrap()
            .min_w(0.)
        }))
        .child(said(table::DASH_MEANS))
        .child(el().w_full().h(1.).fill(p.rule))
        .child(check)
        .children(runs_only.then(|| words_in(groups::RUNS_ONLY, META, p.ink_3).wrap().min_w(0.)));
    // Pressing outside only closes the popover, so it keeps the arrow.
    layer.push(
        rune_kit::scrim_tx("analytics-runs-about-outside", close_about).cursor(Cursor::Default),
    );
    let panel = col()
        .key(ABOUT_PANEL)
        .role("dialog")
        .label(title)
        .focusable(true)
        .on_key_preview(about_keys)
        .anchored_fit(about_key(about.pane), Side::Bottom, Align::End, S6)
        .w(ABOUT_WIDTH)
        .min_h(0.)
        .shrink()
        .child(
            rune_kit::popover::fit_scroll(contents)
                .w_full()
                .min_h(0.)
                .shrink(),
        );
    layer.push(crate::ui::floating(panel, p, RADIUS_DIALOG));
}

/// Keys on the Runs tab, which come before Analytics' own: Up and Down
/// select executions, Return opens the selected one's detail, f opens the
/// first filter's picker, and only the tabs' digits and the date keys keep
/// the meaning they have on the other tabs. No other key reaches
/// Analytics' steps down, picks or shortcuts from here.
pub(super) fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match &ev.key {
        Key::Enter => {
            // A held Return opens the detail once.
            if !tx.key_repeat() {
                crate::dialog::run_detail::open(s, pane, tx);
            }
            true
        }
        Key::Up | Key::Down => {
            let window = s.windows.id_of(tx.window_key());
            let by = if ev.key == Key::Up { -1 } else { 1 };
            runs_tab::edit(s, window, |runs| runs.step(by));
            let selected = runs_tab::window(s, window)
                .and_then(Window::listing)
                .and_then(Listing::selected)
                .cloned();
            if let Some(key) = selected {
                tx.instant();
                tx.scroll_into_view_in(scroll_key(pane), run_key(pane, &key));
            }
            true
        }
        Key::Text(typed) => {
            if super::date_key(s, pane, typed, tx) {
                return true;
            }
            if typed == "f" {
                let window = s.windows.id_of(tx.window_key());
                // A blocked entry has no filters to open: only Clear
                // filters leaves it.
                if runs_tab::window(s, window)
                    .and_then(Window::blocked)
                    .is_some()
                {
                    return false;
                }
                if !tx.key_repeat() {
                    let first = filters::GROUPS[0];
                    super::runs_filters::open_picker(s, window, pane, first, tx);
                }
                return true;
            }
            let Some(choice @ Shortcut::Tab(_)) = rules::shortcut(typed) else {
                return false;
            };
            super::shortcut(s, pane, tx, choice);
            true
        }
        _ => false,
    }
}

/// Whether window `which` shows the Runs tab's figures popover.
#[cfg(test)]
pub(crate) fn about_open(s: &App, which: impl crate::state::Which) -> bool {
    let window = s.windows.id_of(which);
    s.panes
        .analytics
        .runs_about
        .as_ref()
        .is_some_and(|about| about.window == window)
}

#[cfg(test)]
tests_in! { analytics: mod tests; }
