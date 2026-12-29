//! The detail of one Runs execution, opened with Return over the list:
//! when it started and how long it ran (or, for a run that reaches past
//! the dates shown, when it finished), its figures by model or for the
//! dates shown beside its whole run, and its calls, which show on request.
//!
//! What the detail holds and reads belongs to the window's Runs in core
//! ([`Window::detail`]); this dialog only marks that the window shows it.
//! Until the detail's own read answers, the dialog draws the list's row,
//! which carries the same figures over the same dates, so the summary
//! never waits for a page of calls. Each poll of the window brings the
//! dialog in line with core: when core closes the detail (its execution
//! left the list, the service has no such execution, or the list stopped
//! being read), the dialog closes and the keyboard goes to the row the
//! list selected in its place; when a confirmed replacement took the
//! execution's place, the dialog shows it with its calls hidden, any menu
//! closed, and the keyboard on its title.

use std::cell::Cell;
use std::hash::{DefaultHasher, Hash, Hasher};

use alfonso_core::analytics::coverage;
use alfonso_core::analytics::runs::cost::{Cost, DeducedCell};
use alfonso_core::analytics::runs::detail::{self as rules, FigureRow, Layout};
use alfonso_core::analytics::runs::live::{self, Window};
use alfonso_core::analytics::runs::words;
use alfonso_core::wire::runs::v2::{Detail, DetailPages, Execution, ExecutionKey, Listing, Range};
use chrono::Offset as _;
use rune::{Align, Color, Cursor, El, GrowthSpec, TextStyle, Tx, col, el, row, text};

use super::run_transcript::offer::Offer;
use super::{Dialog, Foot, Frame, Ground, Head, Weight, form_button};
use crate::palette::Palette;
use crate::panes::analytics::runs::{run_key, scroll_key};
use crate::source::runs_tab;
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::{
    BODY, CAPTION, CONTROL_SMALL, HEADING, LABEL, META, RADIUS_CARD, RADIUS_CONTROL, S2, S4, S6,
    S8, S12, S16, TEXT, TITLE, pill,
};

/// The detail open over a window's Runs list.
pub struct Opened {
    /// The Analytics pane whose list opened it, which takes the keyboard
    /// back when it closes.
    pub(crate) pane: u64,
    /// The execution the dialog last showed. When the window's detail
    /// names another, a confirmed replacement took its place.
    key: ExecutionKey,
    /// Where the last draw of the calls left them: the end of the lines in
    /// sight, and how many lines there were. An answer makes the end count
    /// as out of sight until a draw says otherwise, and an answer that
    /// leaves the lines as they were makes the list report nothing new, so
    /// the window's poll repeats this report for the same lines.
    calls_seen: Cell<Option<(usize, usize)>>,
}

/// The title, which takes the keyboard when the dialog opens and when a
/// replacement takes the execution's place.
pub(crate) const TITLE_KEY: &str = "run-detail-title";
/// Show calls, or Hide calls once they show.
pub(crate) const CALLS_KEY: &str = "run-detail-calls";
/// Try again after a read of the detail or of its calls failed.
pub(crate) const TRY_AGAIN_KEY: &str = "run-detail-try-again";
/// Close, in the foot.
pub(crate) const CLOSE_KEY: &str = "run-detail-close";
/// Why no run's transcript can be opened, where Open transcript would be.
pub(crate) const TRANSCRIPT_NOTE_KEY: &str = "run-detail-transcript-note";
const CALL_ROWS: &str = "run-detail-call-rows";

/// The dialog's width where the window has room.
const WIDTH: f32 = 662.;
/// The widths after the flexible first column: calls, cache, cost and deduced cost.
const FIGURE_COLUMNS: [f32; 4] = [76., 70., 96., 112.];
/// The width of a call's time, which holds the date and the time to the
/// second.
const CALL_TIME: f32 = 132.;
/// A call line's height: one line of body text with room above and below.
/// Only the lines near sight are built.
const CALL_ROW: f32 = 18. + 2. * S6;
/// The side of the Alfonso's picture in the head: one of the sizes
/// creatures are drawn at.
const PICTURE: f32 = 32.;

/// The key of call `at` in the list of calls.
pub(crate) fn call_key(at: usize) -> String {
    format!("run-detail-call-{at}")
}

/// The detail open on top of window `which`, if any.
pub(crate) fn opened(s: &App, which: impl Which) -> Option<&Opened> {
    match &*s.windows.get(which).dialog {
        Some(Dialog::RunDetail(opened)) => Some(opened),
        _ => None,
    }
}

/// Whether window `which` holds a detail anywhere in its dialogs, on top
/// or under a dialog that covers it.
fn held(s: &App, which: WindowId) -> bool {
    let window = s.windows.get(which);
    window
        .dialog
        .iter()
        .chain(window.covered_dialogs.iter().map(|(dialog, _)| dialog))
        .any(|dialog| matches!(dialog, Dialog::RunDetail(_)))
}

/// Opens the detail of the execution the list in `pane` selects, over the
/// list's own dates and filters, and gives the keyboard to its title.
/// Returns whether it opened: not without a selection, nor for a list not
/// being read.
pub(crate) fn open(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    if !open_in(s, window, pane) {
        return false;
    }
    tx.instant();
    crate::ui::focus_when_shown(tx, TITLE_KEY);
    true
}

/// A press on the row of execution `key`, drawn in window `window`'s list
/// in `pane` during its visit `visit`: it selects the execution and opens
/// its detail. The press counts only while that window still shows the
/// Runs tab in that pane with no dialog over it, for the same visit, and
/// the list still holds the execution. A press queued before the tab
/// changed, before a dialog opened over the list, or before a replacement
/// took the execution's place while the pointer was held does nothing.
pub(crate) fn press_row(
    s: &mut App,
    window: WindowId,
    pane: u64,
    visit: u64,
    key: &ExecutionKey,
    tx: &mut Tx,
) {
    // The window the press came from is open, so asking for it is safe.
    let current = s.windows.id_of(tx.window_key()) == window
        && crate::panes::analytics::runs_filters::shown(s, window, pane)
        && {
            let held = s.windows.get(window);
            held.dialog.is_none() && held.covered_dialogs.is_empty()
        }
        && runs_tab::window(s, window)
            .filter(|runs| runs.shows_computers(&s.data.analytics))
            .and_then(Window::listing)
            .is_some_and(|listing| listing.visit_number() == visit && listing.row(key).is_some());
    if !current {
        return;
    }
    runs_tab::edit(s, window, |runs| runs.select(key.clone()));
    crate::ui::focus(tx, crate::holder::pane_key(pane));
    open(s, pane, tx);
}

/// Opens the detail of the execution window `window`'s list selects, over
/// `pane`, without moving the keyboard: [`open`] for a press, and for a
/// picture. Returns whether it opened.
pub(crate) fn open_in(s: &mut App, window: WindowId, pane: u64) -> bool {
    let Some(key) = runs_tab::window(s, window)
        .filter(|runs| runs.shows_computers(&s.data.analytics))
        .and_then(Window::listing)
        .and_then(Listing::selected)
        .cloned()
    else {
        return false;
    };
    let mut opened = false;
    runs_tab::edit(s, window, |runs| {
        opened = runs.open_detail(key.clone());
        opened
    });
    if opened {
        s.open_dialog(
            window,
            Dialog::RunDetail(Box::new(Opened {
                pane,
                key,
                calls_seen: Cell::new(None),
            })),
        );
    }
    opened
}

/// The window's Runs no longer show a detail once its dialog has gone,
/// whichever way it went: closed, or replaced by another dialog. Nothing
/// more is read for it, and any answer still on its way is ignored.
pub(crate) fn release(s: &mut App, which: WindowId) {
    if held(s, which) {
        return;
    }
    let open = runs_tab::window(s, which).is_some_and(|runs| runs.detail().is_some());
    if open {
        runs_tab::edit(s, which, Window::close_detail);
    }
}

/// After the dialog closed: the keyboard goes back to the list in `pane`,
/// on the row it selects, which is in view.
pub(crate) fn closed(s: &App, pane: u64, tx: &mut Tx) {
    crate::ui::focus(tx, crate::holder::pane_key(pane));
    let window = s.windows.id_of(tx.window_key());
    let selected = runs_tab::window(s, window)
        .and_then(Window::listing)
        .and_then(Listing::selected);
    if let Some(key) = selected {
        tx.scroll_into_view_in(scroll_key(pane), run_key(pane, key));
    }
}

/// Brings the detail open on top of the window whose frame this is in line
/// with its Runs in core, in that window's poll. Returns whether the
/// dialog changed.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let Some(shown) = opened(s, window).map(|opened| opened.key.clone()) else {
        release(s, window);
        return false;
    };
    let pages = runs_tab::window(s, window).and_then(Window::detail);
    let Some(key) = pages.map(|pages| pages.key().clone()) else {
        // The detail lost its subject or its list stopped being read: it
        // closes, and the keyboard goes to the list's selection. History
        // forgets it, so no step opens it again.
        super::close(s, tx);
        history::forget(s, window, &shown);
        return true;
    };
    if key != shown {
        // A confirmed replacement took the execution's place. Core already
        // hid its calls; the menu goes, and the title takes the keyboard.
        // History forgets the execution replaced: the detail now shows its
        // replacement, and going back never shows the old one again.
        if let Some(Dialog::RunDetail(opened)) = &mut *s.windows.get_mut(window).dialog {
            opened.key = key;
            opened.calls_seen.set(None);
        }
        *s.windows.get_mut(window).menu = None;
        history::forget(s, window, &shown);
        tx.instant();
        crate::ui::focus_when_shown(tx, TITLE_KEY);
        return true;
    }
    let lines = pages
        .filter(|pages| pages.expanded())
        .and_then(DetailPages::detail)
        .map(|detail| detail.items.len());
    let seen = opened(s, window).and_then(|opened| opened.calls_seen.get());
    if let (Some(lines), Some((end, count))) = (lines, seen)
        && lines == count
    {
        runs_tab::calls_in_sight(s, window, end >= count);
    }
    false
}

/// Whether a press drawn for the detail of `key` still finds that detail
/// open in window `window`. A press drawn before a replacement or a close
/// does nothing.
pub(super) fn current(s: &App, window: WindowId, key: &ExecutionKey) -> bool {
    opened(s, window).is_some_and(|opened| opened.key == *key)
        && runs_tab::window(s, window)
            .and_then(Window::detail)
            .is_some_and(|pages| pages.key() == key)
}

/// The execution the detail open in window `window` shows, as it draws it:
/// from the detail's own read once it answered, else from the list's row.
pub(super) fn shown(s: &App, window: WindowId) -> Option<&Execution> {
    let held = runs_tab::window(s, window)?;
    let pages = held.detail()?;
    pages
        .detail()
        .map(|detail| &detail.row)
        .or_else(|| held.listing()?.row(pages.key()))
}

fn words_in(words: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(words.into()).font(style).color(ink)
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

/// The name of the clock at the moment `ms`, as the Analytics header names
/// the clock of the dates shown, so a start and a finish on either side of
/// a clock change each say their own. Without a moment, or with one the
/// clock can't place, the clock of the dates shown.
fn zone_at(s: &App, ms: Option<i64>) -> String {
    let offset = match ms.and_then(|ms| s.zone().at(ms)) {
        Some(at) => at.offset().fix().local_minus_utc(),
        None => crate::panes::analytics::at(s)
            .offset()
            .fix()
            .local_minus_utc(),
    };
    alfonso_core::analytics::zone_name(offset)
}

/// The dialog over window `s`: the execution the window's detail shows,
/// from its own read once it answered, else from the list's row.
pub(super) fn draw(s: &InWindow, opened: &Opened) -> Frame {
    let window = s.id();
    let p = &s.palette;
    let held = runs_tab::window(s, window).filter(|runs| runs.shows_computers(&s.data.analytics));
    let pages = held.and_then(Window::detail);
    let listing = held.and_then(Window::listing);
    let key = pages.map_or(&opened.key, DetailPages::key);
    let read = pages.and_then(DetailPages::detail);
    let execution = read
        .map(|detail| &detail.row)
        .or_else(|| listing.and_then(|listing| listing.row(key)));
    let mut foot = Foot::new([]);
    foot.actions.push(form_button(
        s,
        CLOSE_KEY,
        alfonso_core::panes::ask_dialog::CLOSE,
        Weight::Plain,
        |s, tx| {
            // A press while another dialog covers this one closes nothing.
            if self::opened(s, tx.window_key()).is_some() {
                super::close(s, tx);
            }
        },
    ));
    let (Some(execution), Some(listing)) = (execution, listing) else {
        // Only for the frame before the poll closes a detail whose list
        // is gone.
        return Frame {
            width: WIDTH,
            label: rules::READING.into(),
            ground: Ground::Flat(p.sheet),
            focus_surface: false,
            scroll: true,
            head: Head::new(s, rules::READING),
            body: col().w_full().padding(S16),
            foot,
        };
    };
    let title = rules::title(execution);
    let heading = words_in(title.clone(), HEADING, p.ink)
        .key(TITLE_KEY)
        .role("heading")
        .label(title.clone())
        .focusable(true)
        .tab_index(-1)
        .min_w(0.)
        .shrink()
        .truncate();
    let mut head = Head::new(s, title.clone()).title_content(heading);
    let names = alfonso_core::analytics::spend::Names::of(&s.data.fleet);
    let registry = words::Registry::of(s.data.projects.registry.as_ref());
    let labels = words::Labels {
        names: &names,
        registry: &registry,
    };
    head.subtitle = Some(words::subtitle(execution, &title, labels));
    head.tile = execution
        .attribution
        .alfonso
        .as_deref()
        .and_then(|id| s.model.agent(id))
        .map(|agent| crate::ui::avatar(s, agent, PICTURE));
    let (status, ink) = words::status(execution.status);
    head.commands.push(
        row()
            .center_y()
            .gap(S6)
            .child(
                el().size(S6, S6)
                    .radius(pill(S6))
                    .fill(tone(ink, p))
                    .a11y_hidden(),
            )
            .child(words_in(status, META, p.in_words(tone(ink, p)))),
    );
    let range = listing.scope().query.range;
    // Open transcript follows Close; when no run can be opened, why stands
    // after the calls instead.
    let transcript = super::run_transcript::detail_offer(s, window, execution);
    foot.actions
        .extend(super::run_transcript::button(s, key, &transcript));
    let unavailable = match transcript {
        Offer::Nothing(words) => Some(
            words_in(words, TEXT, p.ink_2)
                .key(TRANSCRIPT_NOTE_KEY)
                .role("status")
                .wrap()
                .min_w(0.),
        ),
        Offer::One(_) | Offer::Menu(_) => None,
    };
    // The list supplies the row only until the detail answers. The two
    // reads need not agree about the computer's name or availability.
    let computers = if read.is_some() {
        pages.and_then(DetailPages::coverage)
    } else {
        listing.coverage()
    };
    let owner = computers
        .and_then(|report| coverage::names(report, &s.data.machines()).remove(&key.computer));
    let body = col()
        .w_full()
        .min_w(0.)
        .px(S16)
        .py(S12)
        .gap(S12)
        .children(owner.map(|name| words_in(name, TITLE, p.ink).wrap().min_w(0.)))
        .children(
            computers
                .filter(|c| c.partial())
                .and_then(|report| coverage::line(report, &s.data.machines()))
                .map(|note| words_in(note.words, META, p.page_warning).min_w(0.).wrap()),
        )
        .child(summary(s, execution, read, range))
        .child(calls(s, window, key, pages))
        .children(unavailable);
    Frame {
        width: WIDTH,
        label: title,
        ground: Ground::Flat(p.sheet),
        focus_surface: false,
        scroll: true,
        head,
        body,
        foot,
    }
}

/// Everything above the calls: when it started, how long it ran and in which
/// program, the figures, the full run's cache, output and fee share, and what
/// the figures leave out. A field or a line nothing is known about is left out.
fn summary(s: &App, execution: &Execution, read: Option<&Detail>, range: Range) -> El {
    let p = &s.palette;
    let now = s.model.now;
    let zone = s.zone();
    let names = &s.data.model_names;
    let layout = rules::layout(execution, range, now);
    let second = match layout {
        Layout::Normal => (rules::DURATION.to_owned(), words::duration(execution, now)),
        Layout::Continued => (
            rules::finished_heading(&zone_at(s, execution.ended_at_ms)),
            words::finished_value(execution, zone),
        ),
    };
    let (third, runners) = rules::third_field(execution, layout, names);
    let started = (
        words::start_heading(execution, &zone_at(s, execution.started_at_ms)),
        words::start_value(execution, zone),
    );
    let fields = row()
        .w_full()
        .min_w(0.)
        .gap(S16)
        .children(
            [started, second]
                .into_iter()
                .filter_map(|(label, value)| Some(field(p, label, vec![rules::known(value)?]))),
        )
        .child(field(p, third, runners));
    // The full run's pricing counts are known only once every page of its
    // calls is loaded.
    let pricing = read.and_then(rules::whole_pricing);
    let tables = match layout {
        Layout::Normal => vec![table(
            p,
            rules::MODEL,
            rules::model_table(execution, names, pricing),
        )],
        Layout::Continued => {
            let period = s
                .data
                .analytics
                .span
                .button_dates(crate::panes::analytics::at(s).date_naive());
            let mut tables = vec![table(
                p,
                rules::PERIOD,
                rules::period_table(execution, &period, pricing),
            )];
            if let Some(models) = rules::full_run_by_model(execution, names) {
                tables.push(
                    words_in(rules::FULL_RUN_BY_MODEL, TITLE, p.ink)
                        .role("heading")
                        .min_w(0.)
                        .wrap(),
                );
                tables.push(table(p, rules::MODEL, models));
            }
            tables
        }
    };
    let lines = rules::lines(&execution.whole);
    let lines = (!lines.is_empty()).then(|| {
        col().w_full().min_w(0.).children(
            lines
                .into_iter()
                .map(|(label, value)| amount_line(p, label, value)),
        )
    });
    let explanation = rules::explanation(execution, layout, range, zone)
        .map(|words| words_in(words, TEXT, p.ink_2).wrap().min_w(0.));
    col()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .child(fields)
        .children(tables)
        .children(lines)
        .children(explanation)
}

/// One of the fields under the head: its name, then its value, one
/// line each where it has several.
fn field(p: &Palette, label: String, values: Vec<String>) -> El {
    let spoken = format!("{label}: {}", values.join(", "));
    col()
        .w(0.)
        .grow(1.)
        .shrink()
        .min_w(0.)
        .gap(S2)
        .role("text")
        .label(spoken)
        .child(
            words_in(label, META, p.ink_3)
                .wrap()
                .min_w(0.)
                .a11y_hidden(),
        )
        .children(
            values
                .into_iter()
                .map(|value| words_in(value, TITLE, p.ink).wrap().min_w(0.).a11y_hidden()),
        )
}

/// A name with its amount at the line's end, such as the full run's
/// output.
fn amount_line(p: &Palette, label: &str, value: String) -> El {
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .py(S4)
        .role("text")
        .label(format!("{label}: {value}"))
        .child(
            words_in(label, TEXT, p.ink_2)
                .wrap()
                .min_w(0.)
                .shrink()
                .a11y_hidden(),
        )
        .child(el().grow(1.).min_w(0.))
        .child(
            words_in(value, TITLE, p.ink)
                .wrap()
                .align(Align::End)
                .min_w(0.)
                .shrink()
                .a11y_hidden(),
        )
}

/// One line of a figures table: the name, then the figure columns.
fn table_line(first: El, figures: [El; 4]) -> El {
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S8)
        .px(S12)
        .py(S8)
        .child(el().w(0.).grow(1.).shrink().min_w(0.).child(first))
        .children(
            FIGURE_COLUMNS
                .into_iter()
                .zip(figures)
                .map(|(width, figure)| el().w(width).shrink().min_w(0.).child(figure)),
        )
}

/// Lines set at the column's end, as figures are, wrapping rather than
/// losing their end.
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

/// The figures of executions, models or periods, under their headings,
/// with the full run last and set heavier.
fn table(p: &Palette, first: &str, rows: Vec<FigureRow>) -> El {
    let heading = |words: &str| words_in(words, CAPTION, p.ink_2).truncate().min_w(0.);
    let headings = [rules::CALLS, rules::CACHE, rules::COST, rules::DEDUCED]
        .map(|name| col().w_full().min_w(0.).items_end().child(heading(name)));
    col()
        .w_full()
        .min_w(0.)
        .radius(RADIUS_CARD)
        .border(1., p.rule)
        .border_layout()
        .clip_rounded(RADIUS_CARD)
        .child(table_line(heading(first), headings).fill(p.table_head))
        .children(rows.into_iter().map(|row| figure_row(p, row)))
}

fn figure_row(p: &Palette, row: FigureRow) -> El {
    let style = if row.total { TITLE } else { BODY };
    let spoken = format!(
        "{}, {} {}, {} {}, {} {}, {} {}",
        row.label,
        rules::CALLS,
        row.calls,
        rules::CACHE,
        row.cache,
        rules::COST,
        row.cost.spoken(),
        rules::DEDUCED,
        row.deduced.spoken(),
    );
    let figures = table_line(
        words_in(row.label, style, p.ink).truncate().min_w(0.),
        [
            figure_lines([(row.calls, style, p.ink)]),
            figure_lines([(row.cache, style, p.ink)]),
            cost_lines(&row.cost, style, p),
            deduced_lines(&row.deduced, style, p),
        ],
    );
    let spoken = match &row.credit {
        Some(words) => format!("{spoken}. {words}"),
        None => spoken,
    };
    col()
        .w_full()
        .min_w(0.)
        .child(figures)
        .children(row.credit.map(|words| {
            col().w_full().min_w(0.).px(S12).pb(S8).child(
                words_in(words, META, p.ink_3)
                    .wrap()
                    .min_w(0.)
                    .a11y_hidden(),
            )
        }))
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .role("row")
        .label(spoken)
}

fn cost_lines(cost: &Cost, style: TextStyle, p: &Palette) -> El {
    let quiet = matches!(cost, Cost::Plan | Cost::Unavailable);
    let ink = if quiet { p.ink_3 } else { p.ink };
    let note = cost
        .beneath()
        .map(|words| (words.to_owned(), META, p.ink_3));
    figure_lines(
        cost.lines()
            .into_iter()
            .map(|line| (line.words, style, ink))
            .chain(note),
    )
}

fn deduced_lines(deduced: &DeducedCell, style: TextStyle, p: &Palette) -> El {
    figure_lines(
        std::iter::once((deduced.words.clone(), style, p.ink)).chain(
            deduced
                .beneath
                .clone()
                .map(|beneath| (beneath, META, p.ink_3)),
        ),
    )
}

/// The calls, after the figures: Show calls whenever any are loaded or more
/// can be read, and the calls in the service's order once shown. The next
/// page is read only while they show and the last one is in sight. With
/// none to show, it says so. A failed read keeps whatever is shown, with
/// Try again beside why.
fn calls(s: &App, window: WindowId, key: &ExecutionKey, pages: Option<&DetailPages>) -> El {
    let p = &s.palette;
    let Some(pages) = pages else {
        return el();
    };
    let failed = pages.failure().is_some();
    let section = col().w_full().min_w(0.).gap(S8);
    let Some(detail) = pages.detail() else {
        return section.child(if failed {
            failure(s, key, rules::READ_FAILED)
        } else {
            words_in(rules::READING, TEXT, p.ink_3)
                .role("status")
                .wrap()
                .min_w(0.)
        });
    };
    if !rules::offers_calls(detail) {
        return section
            .child(words_in(rules::NO_CALLS, TEXT, p.ink_3).wrap().min_w(0.))
            .children(failed.then(|| failure(s, key, rules::READ_FAILED)));
    }
    let expanded = pages.expanded();
    section
        .child(toggle(s, key, expanded))
        .children(expanded.then(|| call_list(window, detail)))
        .children(failed.then(|| {
            // Shown calls stay; only reading more of them failed. Hidden,
            // the failure is the first page's.
            let words = if expanded {
                rules::CALLS_FAILED
            } else {
                rules::READ_FAILED
            };
            failure(s, key, words)
        }))
}

/// Show calls, or Hide calls while they show.
fn toggle(s: &App, key: &ExecutionKey, expanded: bool) -> El {
    let p = &s.palette;
    let words = if expanded {
        rules::HIDE_CALLS
    } else {
        rules::SHOW_CALLS
    };
    let key = key.clone();
    row()
        .key(CALLS_KEY)
        .role("button")
        .label(words)
        .expanded(expanded)
        .controls(CALL_ROWS)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .h(CONTROL_SMALL)
        // Its words start where the lines over it do, and the room around
        // them, which the pointer fills, stands outside.
        .ml(-S6)
        .self_start()
        .px(S6)
        .gap(S4)
        .center_y()
        .radius(RADIUS_CONTROL)
        .hover_fill(p.sheet_3)
        .child(words_in(words, LABEL, p.link_ink).a11y_hidden())
        .child(
            crate::ui::icon(
                if expanded {
                    &crate::icons::CHEVRON_UP
                } else {
                    &crate::icons::CHEVRON_DOWN
                },
                S12,
                p.ink_3,
            )
            .a11y_hidden(),
        )
        .on_press(move |s: &mut App, tx: &mut Tx| toggle_calls(s, &key, tx))
}

/// Shows or hides the calls of the detail of `key`, as pressed.
fn toggle_calls(s: &mut App, key: &ExecutionKey, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !current(s, window, key) {
        return;
    }
    // The list mounts again when shown and reports where its end is then.
    if let Some(opened) = opened(s, window) {
        opened.calls_seen.set(None);
    }
    runs_tab::edit(s, window, |runs| {
        let show = !runs.detail().is_some_and(DetailPages::expanded);
        let changed = runs.expand_calls(show);
        // An empty list with more to read has its end in sight as soon as
        // it shows.
        let empty = runs
            .detail()
            .and_then(DetailPages::detail)
            .is_some_and(|detail| detail.items.is_empty());
        if show && empty {
            runs.calls_end_in_sight(true);
        }
        changed
    });
    tx.instant();
    crate::ui::focus(tx, CALLS_KEY);
}

/// The calls loaded, oldest first. Only the lines near sight are built;
/// whether the last is in sight decides when the next page is read.
fn call_list(window: WindowId, detail: &Detail) -> El {
    let count = detail.items.len();
    // The lines are built again when another page or a first page read
    // again changes them; the keys alone are their places.
    let mut version = DefaultHasher::new();
    count.hash(&mut version);
    for item in [detail.items.first(), detail.items.last()]
        .into_iter()
        .flatten()
    {
        (&item.step_ref, &item.segment_ref, item.occurred_at_ms).hash(&mut version);
    }
    col()
        .key(CALL_ROWS)
        .w_full()
        .min_w(0.)
        .role("list")
        .label(rules::CALLS)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            CALL_ROW,
            |_: &App, at| call_key(at).into(),
            move |s: &App, at| call_row(s, window, at),
        )
        .virtual_rows_version(version.finish())
        .on_visible_rows(move |s: &mut App, visible: std::ops::Range<usize>| {
            runs_tab::calls_in_sight(s, window, visible.end >= count);
            if let Some(opened) = opened(s, window) {
                opened.calls_seen.set(Some((visible.end, count)));
            }
            false
        })
}

/// Call `at` of window `window`'s detail: when it was made, by which
/// provider and model.
fn call_row(s: &App, window: WindowId, at: usize) -> El {
    let p = &s.palette;
    let item = runs_tab::window(s, window)
        .and_then(Window::detail)
        .and_then(DetailPages::detail)
        .and_then(|detail| detail.items.get(at));
    // The calls changed between the count and this line's build.
    let Some(item) = item else {
        return el();
    };
    let line = rules::call_line(item, s.zone(), &s.data.model_names);
    let cell = |words: String, ink: Color| words_in(words, BODY, ink).truncate().min_w(0.);
    row()
        .key(call_key(at))
        .w_full()
        .min_w(0.)
        .h(CALL_ROW)
        .center_y()
        .gap(S12)
        .px(S12)
        .role("text")
        .label(format!("{}, {}, {}", line.time, line.provider, line.model))
        .focusable(true)
        .keyboard_focus_only()
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .child(
            el().w(CALL_TIME)
                .shrink()
                .min_w(0.)
                .child(cell(line.time, p.ink_2).a11y_hidden()),
        )
        .child(
            el().w(0.)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .child(cell(line.provider, p.ink).a11y_hidden()),
        )
        .child(
            el().w(0.)
                .grow(1.)
                .shrink()
                .min_w(0.)
                .child(cell(line.model, p.ink).a11y_hidden()),
        )
}

/// Why a read of the detail failed, with Try again, which reads again
/// once and keeps what is shown.
fn failure(s: &App, key: &ExecutionKey, words: &str) -> El {
    let p = &s.palette;
    let key = key.clone();
    row()
        .w_full()
        .min_w(0.)
        .center_y()
        .gap(S12)
        .child(
            words_in(words, TEXT, p.ink_2)
                .role("status")
                .wrap()
                .min_w(0.)
                .shrink(),
        )
        .child(
            crate::ui::action::compact(s, live::TRY_AGAIN, None, true, move |s, tx| {
                let window = s.windows.id_of(tx.window_key());
                if current(s, window, &key) {
                    runs_tab::edit(s, window, Window::try_detail_again);
                }
            })
            .key(TRY_AGAIN_KEY),
        )
}

pub(crate) mod history;

#[cfg(test)]
mod tests;
