//! Explore's controls and table, with figures and picks supplied by core.

use alfonso_core::analytics::runs::transfer;
use alfonso_core::analytics::{Shortcut, Tab, spend};
use rune::{Align, Cursor, El, TextStyle, Tx, col, el, row, text};

use super::{
    computer_note, figure_note, figure_notes, immediate_help, line, overview, read_notice,
};
use crate::state::InWindow;
use crate::ui::scale::{BODY, CONTROL_REGULAR, LABEL, META, RADIUS_CONTROL, S4, S6, S8, S12};
use crate::{
    icons::{ARROW_RIGHT_LEFT, CHEVRON_DOWN, CHEVRON_RIGHT},
    menu::{Item, Opened},
    palette::Palette,
    state::App,
    ui::{REGULAR, SEMIBOLD, icon},
};

/// The type size of the table's figures.
const FIGURE: f32 = 11.5;
/// The room above and below a figure in its cell.
const CELL_ROOM: f32 = 5.;
const NAME_WIDTH: f32 = 220.;
const FOLDER_WIDTH: f32 = 292.;
const FIGURE_MIN: f32 = 72.;

pub(super) fn wide_folder_column(pane: u64) -> bool {
    // Keep room for two numeric columns, including the pane and table insets.
    let needed = FOLDER_WIDTH + 2. * (FIGURE_MIN + super::GUTTER + S6 + 1.);
    super::room(pane).is_none_or(|[width, _]| width >= needed)
}

pub(super) fn controls(s: &InWindow, pane: u64, model: spend::ExploreControls, summary: El) -> El {
    let p = &s.palette;
    let caption = |words| line(words, 12., REGULAR, p.ink_3);
    let pair = |label, control| {
        row()
            .center_y()
            .gap(S8)
            .child(caption(label))
            .child(control)
    };
    let choices = row()
        .min_w(0.)
        .shrink()
        .flex_wrap()
        .center_y()
        .gap(S8)
        .children(model.origin.map(|origin| {
            pair(
                "Usage",
                overview::stepper(pane, "origin", origin, Shortcut::Origin, p),
            )
        }))
        .child(
            row()
                .center_y()
                .gap(S8)
                .child(pair(
                    model.rows.heading,
                    dimension(s, pane, true, model.rows),
                ))
                .child(swap(s, pane)),
        )
        .child(pair(
            model.columns.heading,
            dimension(s, pane, false, model.columns),
        ))
        .child(pair(
            model.values_heading,
            overview::stepper(pane, "values", model.metric, Shortcut::Metric, p),
        ));
    row()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .center_y()
        .gaps(S12, S8)
        .child(choices)
        .child(summary)
}

/// Keeps the table separate from the controls, whose choices are already current.
pub(super) fn body(s: &InWindow, pane: u64, model: spend::Explore<'_>, wide_folders: bool) -> El {
    let p = &s.palette;
    let body = col().w_full().min_w(0.).gap(S12);
    match model.table {
        Ok(mut table) => {
            let notes = figure_notes(
                model
                    .computers
                    .iter()
                    .cloned()
                    .chain(table.shared_credit.take())
                    .map(|note| computer_note(note, p))
                    .chain(
                        table
                            .credit
                            .take()
                            .into_iter()
                            .chain(table.coverage.take())
                            .map(|words| figure_note(words, p.ink_3)),
                    ),
            );
            body.children(model.stale.map(|words| figure_note(words, p.page_warning)))
                .child(pivot(
                    s,
                    pane,
                    table,
                    super::ring(s, pane),
                    bound_help(model.computers.as_ref()),
                    wide_folders,
                    p,
                ))
                .children(notes.map(|notes| notes.pl(S6 + S8 + 1.)))
        }
        Err(reason) => body.child(read_notice(s, pane, &reason)),
    }
}

fn bound_help(note: Option<&alfonso_core::analytics::coverage::Line>) -> Option<&str> {
    note.filter(|note| note.warning)
        .map(|note| note.words.as_str())
}

pub(super) fn summary(s: &InWindow, pane: u64, model: &spend::Explore<'_>) -> El {
    let Ok(table) = &model.table else { return el() };
    path(s, pane, &table.path, bound_help(model.computers.as_ref()))
}

/// The key of Show runs in `pane`.
pub(crate) fn show_runs_key(pane: u64) -> String {
    format!("analytics-{pane}-show-runs")
}

/// The selected figure, or the table's total, and Show runs,
/// which opens the Runs tab on that figure's work.
fn path(s: &InWindow, pane: u64, path: &spend::ExplorePath, bound: Option<&str>) -> El {
    let p = &s.palette;
    let window = s.id();
    let figure = super::runs_entry::Figure::of(s, path.steps.clone());
    let face = overview::agent_face(
        s,
        path.agent.as_deref(),
        format!("analytics-{pane}-explore-path-avatar"),
    );
    let detail_face = overview::agent_face(
        s,
        path.detail_agent.as_deref(),
        format!("analytics-{pane}-explore-path-detail-avatar"),
    );
    let words_key = format!("analytics-{pane}-explore-summary");
    let words = row()
        .min_w(0.)
        .shrink()
        .center_y()
        .gap(S6)
        .role("label")
        .label(path.label.clone())
        .children(face)
        .child(
            line(&path.name, FIGURE, SEMIBOLD, p.ink)
                .truncate()
                .min_w(0.)
                .shrink()
                .a11y_hidden(),
        )
        .children(
            path.detail
                .as_ref()
                .map(|_| text("·").font(BODY).color(p.ink_2).a11y_hidden()),
        )
        .children(detail_face)
        .children(path.detail.clone().map(|detail| {
            line(detail, FIGURE, REGULAR, p.ink_2)
                .truncate()
                .min_w(0.)
                .shrink()
                .a11y_hidden()
        }))
        .child(line(&path.figure, FIGURE, SEMIBOLD, p.ink).a11y_hidden());
    let bound = bound.filter(|_| path.figure.starts_with('≥'));
    let words = explained(words, s, words_key, bound);
    let show = row()
        .key(show_runs_key(pane))
        .role("button")
        .label(transfer::SHOW_RUNS)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center_y()
        .gap(S4)
        .px(S8)
        .h(CONTROL_REGULAR)
        .radius(RADIUS_CONTROL)
        .border(1., p.rule)
        .border_layout()
        .fill(p.sheet)
        .hover_fill(p.sheet_2)
        .child(
            text(transfer::SHOW_RUNS)
                .font(LABEL)
                .color(p.link_ink)
                .a11y_hidden(),
        )
        .child(icon(&CHEVRON_RIGHT, 10., p.link_ink).a11y_hidden())
        .on_press(move |s: &mut App, tx: &mut Tx| {
            super::runs_entry::show_runs(s, window, pane, &figure, tx);
        });
    // Reserve room for a selection even when the summary only says Total.
    // Wrapping depends on that reservation, not the length of the picked names.
    row()
        .w(240.)
        .h(26.)
        .min_w(0.)
        .grow(1.)
        .shrink()
        .center_y()
        .justify_end()
        .gap(S12)
        .child(words)
        // Runs can include outside usage, but cannot select it alone.
        .children(figure_is_managed(s).then_some(show))
}

fn figure_is_managed(s: &App) -> bool {
    use alfonso_core::wire::analytics::first_recorded::Origin;
    crate::shown::Shown::peek(&s.data.analytics)
        .drawn_selection()
        .origin
        == Origin::CortexKit
}

pub(super) fn swap_key(pane: u64) -> String {
    format!("analytics-{pane}-swap")
}

fn swap(s: &App, pane: u64) -> El {
    const LABEL: &str = "Swap rows and columns";
    let button = crate::ui::kit::icon_button(s, LABEL, &ARROW_RIGHT_LEFT, false, true, |s, _| {
        s.data.analytics.swap_dimensions();
    })
    .focusable(true)
    .press_on_return();
    immediate_help(button, s, swap_key(pane), LABEL.into())
}

fn anchor(pane: u64, rows: bool) -> String {
    let side = if rows { "rows" } else { "columns" };
    format!("analytics-{pane}-{side}")
}

/// Opens the dimension list under its button; the pane's letter key still steps directly.
fn dimension(s: &InWindow, pane: u64, rows: bool, model: spend::DimensionPicker) -> El {
    let window = s.id();
    let p = &s.palette;
    let key = anchor(pane, rows);
    let open = s
        .windows
        .get(window)
        .menu
        .as_ref()
        .is_some_and(|menu| menu.anchored_to(&key));
    let button = crate::menu::trigger(row(), open)
        .role("button")
        .label(model.label)
        .focusable(true)
        .press_on_return()
        .cursor(Cursor::Pointer)
        .center_y()
        .h(26.)
        .gap(5.)
        .px(S8);
    let button = crate::ui::field(button, p)
        .hover_fill(p.sheet_2)
        .child(line(model.name, 12., SEMIBOLD, p.ink))
        .child(icon(&CHEVRON_DOWN, 10., p.ink_2))
        .on_press(move |s: &mut App| {
            s.panes.analytics.hovered_help = None;
            *s.windows.get_mut(window).menu =
                Some(dimension_menu(pane, rows, model.heading, &model.choices));
        });
    if open {
        button.key(key)
    } else {
        immediate_help(button, s, key, model.tooltip)
    }
}

fn dimension_menu(
    pane: u64,
    rows: bool,
    heading: &'static str,
    choices: &[spend::Dimension],
) -> Opened {
    let checked = choices.iter().position(|choice| choice.selected);
    let items = choices
        .iter()
        .map(|choice| {
            let grouping = choice.grouping;
            Item::action(choice.name, move |s, _| {
                s.data.analytics.set_dimension(rows, grouping);
            })
        })
        .collect();
    Opened::new(anchor(pane, rows), heading, items)
        .align_start()
        .checked(checked)
        .return_to(crate::holder::pane_key(pane))
}

/// Shows the same menu as a press, over the Explore scene's recorded report.
pub(super) fn scene_menu(s: &mut App, pane: u64, rows: bool) {
    let model = spend::explore_controls(&s.data.analytics);
    let picker = if rows { model.rows } else { model.columns };
    *s.windows.get_mut(s.windows.first_id()).menu =
        Some(dimension_menu(pane, rows, picker.heading, &picker.choices));
}

/// Draws the figures (including totals) in report order, with a shared column grid.
fn pivot(
    s: &App,
    pane: u64,
    model: spend::ExploreTable,
    ring: bool,
    bound: Option<&str>,
    wide_folders: bool,
    p: &Palette,
) -> El {
    let total = model.total_heading;
    let name_width = if model.folded_folder_rows && wide_folders {
        FOLDER_WIDTH
    } else {
        NAME_WIDTH
    };
    // Each total and its heading select the same target. They need distinct
    // element keys so keyboard navigation still lands on the heading.
    let subtotal = |heading: &spend::ExploreHeading, value: spend::ExploreFigure| {
        let label = format!("{}, {total}: {}", heading.name, value.spoken());
        let help = value
            .help
            .or_else(|| bound.filter(|_| value.words.starts_with('≥')));
        let item = column().child(figure(value.words, true, None, p));
        let (item, key) = match &heading.pick {
            Some(pick) => (
                overview::pickable(item, pane, label, Some(pick.clone()), false, p),
                format!("subtotal-{}", super::target_key(pane, &pick.target)),
            ),
            None => (
                item.role("label").label(label),
                format!("analytics-{pane}-subtotal-{}", heading.name),
            ),
        };
        explained(item, s, key, help)
    };
    let totals: Vec<_> = model
        .columns
        .iter()
        .zip(model.column_totals)
        .map(|(h, v)| subtotal(h, v))
        .collect();
    let header = row()
        .w_full()
        .min_w(0.)
        .center_y()
        .child(name(model.corner, None, name_width, false, true, None, p))
        .children(model.columns.into_iter().map(|heading| {
            let face = overview::agent_face(
                s,
                heading.agent.as_deref(),
                format!(
                    "analytics-{pane}-explore-column-avatar-{}",
                    heading.agent.as_deref().unwrap_or("none")
                ),
            );
            let label = heading.spoken();
            let help = folder_help(pane, &heading);
            let item = column().child(column_heading(heading.name, face, p));
            let item = overview::pickable(item, pane, label.clone(), heading.pick, ring, p);
            if let Some(key) = help {
                immediate_help(item, s, key, label)
            } else {
                item
            }
        }))
        .child(column().child(column_heading(total.into(), None, p)));
    let rows = model.rows.into_iter().flat_map(|entry| {
        let row_total = subtotal(&entry.heading, entry.total);
        let rest = format!("analytics-{pane}-cell-{}", entry.heading.name);
        let face = overview::agent_face(
            s,
            entry.heading.agent.as_deref(),
            format!(
                "analytics-{pane}-explore-row-avatar-{}",
                entry.heading.agent.as_deref().unwrap_or("none")
            ),
        );
        let label = entry.heading.spoken();
        let help = folder_help(pane, &entry.heading);
        let name_item = overview::pickable(
            name(
                entry.heading.name,
                entry.heading.worker_checkouts,
                name_width,
                entry.heading.folder_path,
                false,
                face,
                p,
            ),
            pane,
            label.clone(),
            entry.heading.pick,
            ring,
            p,
        );
        let name_item = if let Some(key) = help {
            immediate_help(name_item, s, key, label)
        } else {
            name_item
        };
        let entry = row()
            .w_full()
            .min_w(0.)
            .child(name_item)
            .children(entry.cells.into_iter().enumerate().map(|(at, cell)| {
                let key = match &cell.pick {
                    Some(pick) => super::target_key(pane, &pick.target),
                    None => format!("{rest}-{at}"),
                };
                let help = cell
                    .value
                    .help
                    .or_else(|| bound.filter(|_| cell.value.words.starts_with('≥')));
                let item = column().child(figure(cell.value.words, false, cell.weight, p));
                let item = overview::pickable(item, pane, cell.label, cell.pick, ring, p);
                explained(item, s, key, help)
            }))
            .child(row_total);
        [entry, rule(p)]
    });
    let total_help = bound.filter(|_| model.total.starts_with('≥'));
    let grand = column()
        .role("button")
        .label(format!("{total}: {}", model.total))
        .description("Clear the selection")
        .focusable(false)
        .cursor(Cursor::Pointer)
        .hover_fill(p.sheet_3)
        .child(grand_total(model.total, p))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if s.data.analytics.tab == Tab::Explore && s.data.analytics.can_act_on_content() {
                s.data.analytics.picked = None;
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            }
        });
    let footer = row()
        .w_full()
        .min_w(0.)
        .child(name(total.into(), None, name_width, false, true, None, p))
        .children(totals)
        .child(explained(
            grand,
            s,
            format!("analytics-{pane}-grand-total"),
            total_help,
        ));
    overview::surface(p)
        .key(format!("analytics-{pane}-explore-grid"))
        .w_full()
        .min_w(0.)
        .padding(S6)
        .child(header)
        .child(rule(p))
        .children(rows)
        .child(footer)
}

fn folder_help(pane: u64, heading: &spend::ExploreHeading) -> Option<String> {
    heading.folder_path.then(|| {
        heading.pick.as_ref().map_or_else(
            || format!("analytics-{pane}-folder-{}", heading.name),
            |pick| super::target_key(pane, &pick.target),
        )
    })
}

/// Keeps the row labels left aligned, even when a narrow pane clips the table.
fn name(
    mut words: String,
    checkouts: Option<String>,
    width: f32,
    folder_path: bool,
    bold: bool,
    face: Option<El>,
    p: &Palette,
) -> El {
    let suffix = checkouts.map(|count| format!("· {count}"));
    if folder_path {
        let suffix_width = suffix
            .as_ref()
            .map_or(0., |count| folder_text_width(count) + S6);
        words = folder_tail(&words, width - 2. * (S8 + 1.) - suffix_width);
    }
    let path = line(words, FIGURE, if bold { SEMIBOLD } else { REGULAR }, p.ink)
        .min_w(0.)
        .shrink()
        .truncate();
    let path = if suffix.is_some() {
        path
    } else {
        path.w_full()
    };
    row()
        .w(width)
        .px(S8)
        .py(5.)
        .gap(S6)
        .center_y()
        .children(face)
        .child(path)
        .children(suffix.map(|count| {
            line(count, FIGURE, REGULAR, p.ink_3)
                .shrink_by(0.)
                .a11y_hidden()
        }))
}

fn folder_text_width(words: &str) -> f32 {
    rune::text::measure(words, &[], TextStyle::new(FIGURE, REGULAR), None)
        .0
        .ceil()
}

/// Keep the repository name, adding parent folders only where there is room.
fn folder_tail(path: &str, room: f32) -> String {
    if folder_text_width(path) <= room {
        return path.into();
    }
    let mut shown = "…".to_owned();
    for (at, _) in path.rmatch_indices(['/', '\\']) {
        let candidate = format!("…{}", &path[at..]);
        if folder_text_width(&candidate) > room {
            break;
        }
        shown = candidate;
    }
    if shown == "…" {
        let tail = path.rsplit(['/', '\\']).next().unwrap_or(path);
        for (at, _) in tail.char_indices().rev() {
            let candidate = format!("…{}", &tail[at..]);
            if folder_text_width(&candidate) > room {
                break;
            }
            shown = candidate;
        }
    }
    shown
}

/// Gives each numeric column the same share of the width and the same minimum.
fn column() -> El {
    col().w(0.).min_w(FIGURE_MIN).grow(1.)
}

/// Wraps a name too long for its column without drawing over the next heading.
fn column_heading(words: String, face: Option<El>, p: &Palette) -> El {
    row()
        .w_full()
        .min_w(0.)
        .px(S8)
        .py(5.)
        .gap(S6)
        .items_start()
        .children(face.map(|face| el().h(META.line_height).center_y().child(face)))
        .child(
            line(words, META.size, SEMIBOLD, p.ink)
                .w_full()
                .min_w(0.)
                .shrink()
                .align(Align::End)
                .wrap(),
        )
}

/// Gives a column's figure its key, and what its dash stands for when the
/// pointer rests on it.
fn explained(item: El, s: &App, key: String, help: Option<&str>) -> El {
    match help {
        Some(words) => immediate_help(item, s, key, words.into()),
        None => item.key(key),
    }
}

/// The table's own total, which wraps in a narrow column: it alone says in
/// words that nothing is valued yet.
fn grand_total(words: String, p: &Palette) -> El {
    row().w_full().min_w(0.).px(S8).py(CELL_ROOM).child(
        line(words, FIGURE, SEMIBOLD, p.ink)
            .w_full()
            .min_w(0.)
            .shrink()
            .align(Align::End)
            .wrap(),
    )
}

/// Paints a right-aligned value; the shading uses the supplied share of the largest cell.
fn figure(words: String, bold: bool, weight: Option<f64>, p: &Palette) -> El {
    let cell = row()
        .w_full()
        .min_w(0.)
        .px(S8)
        .py(CELL_ROOM)
        .justify_end()
        .child(line(
            words,
            FIGURE,
            if bold { SEMIBOLD } else { REGULAR },
            p.ink,
        ));
    if let Some(weight) = weight {
        cell.fill(p.heat(weight))
    } else {
        cell
    }
}

/// Separates table rows without drawing a frame around each figure.
fn rule(p: &Palette) -> El {
    el().w_full().h(1.).fill(p.rule)
}
