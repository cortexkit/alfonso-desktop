//! The Models tab: a table that says what each model may do for each task.
//! A plan's row sets the rule its models follow, and a model can have one of
//! its own. The table has a scroller of its own both ways, because the page
//! can only build the rows near sight inside a scroller that goes up and
//! down, and the tasks go off sideways. Its head and its first column stay
//! in place.
//!
//! Tab stops at the table once, at the cell the keyboard was at last. From
//! there the arrows go from cell to cell.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use alfonso_core::panes::settings::routing_page::models::{Row, Shape};
use alfonso_core::panes::settings::routing_page::words::{self, Names};
use alfonso_core::wire::routing_page::{Number, Page, Target};
use rune::{Align, Cursor, El, GrowthSpec, Key, KeyEvent, Mods, TextStyle, Tx, col, el, row, text};

use super::super::{Fit, editor, fields, scroll, views, views_mut};
use super::{CARD_GAP, SMALL, SMALL_SIZE, STRONG, dot, part_key, sub, tint, wrapping};
use crate::icons;
use crate::palette::Palette;
use crate::source::routing_page::presses;
use crate::state::{App, InWindow, WindowId};
use crate::ui::action::{Size, Weight};
use crate::ui::scale::{
    ACTION_LABEL, BODY, CONTROL_LARGE, RADIUS_CARD, RADIUS_CHIP, RADIUS_PANEL, S2, S4, S6, S8, S10,
    S12, S16, S24, pill,
};
use crate::ui::{REGULAR, icon};

mod cell;
mod menu;
mod rows;
#[cfg(all(test, tests_in = "settings"))]
mod tests;

use cell::Around;
use rows::{At, Move, RowId, Rows};

/// The least and the most the first column takes, with the models' names.
/// Between them it takes the room that the tasks' columns leave.
const MODEL_LEAST: f32 = 250.;
const MODEL_MOST: f32 = 330.;
/// Where the page is folded for a narrow window, the first column leaves
/// more of it to the tasks.
const MODEL_FOLDED: f32 = 200.;
/// The least a task's column takes, which most names fit in two lines.
const COLUMN_LEAST: f32 = 88.;
/// The room over and under the row of tabs, which its own height leaves out.
const TABS_ROOM: f32 = 30.;
const HEAD_LEAST: f32 = 42.;
const PLAN_ROW: f32 = 46.;
const MODEL_ROW: f32 = 38.;
/// The least of the table the page keeps in sight in a low window, where the
/// page itself scrolls.
const TABLE_LEAST: f32 = 280.;
/// How far past sight the list builds rows, and when it builds the next, in
/// heights of the table. With twenty tasks a row is some fifty elements.
const BEYOND: f32 = 0.35;
const BEYOND_EDGE: f32 = 0.2;
const FIND_WIDTH: f32 = 260.;
/// The bar of a model's score beside its number.
const SCORE_BAR: f32 = 44.;
const SCORE_BAR_HEIGHT: f32 = 5.;
const SCORE_WIDTH: f32 = 32.;
const GLYPH: f32 = 14.;
const CLEAR: f32 = 18.;

/// What one window keeps of this tab.
#[derive(Default)]
pub(super) struct View {
    /// What the search box holds.
    search: String,
    /// The plans that show all their models.
    opened: BTreeSet<String>,
    /// Where the keyboard is in the table, or was last.
    at: Option<At>,
    /// Whether the keyboard is in the table.
    within: bool,
    /// Whether keys moved it there, so that it shows.
    by_keys: bool,
    /// The cell whose menu is open.
    menu: Option<At>,
    /// The rows as they were worked out last.
    rows: RefCell<Option<Rc<Rows>>>,
}

impl View {
    /// The window leaves the tab. It comes back to the same search and the
    /// same rows.
    pub(super) fn leave(&mut self) {
        self.menu = None;
        self.within = false;
        self.by_keys = false;
    }
}

/// How wide the table's columns are.
#[derive(Clone, Copy)]
struct Sizes {
    model: f32,
    column: f32,
    /// All of them together.
    table: f32,
}

impl Sizes {
    fn of(fit: Fit, columns: usize) -> Self {
        let count = columns as f32;
        // The card's edges take a point each.
        let room = fit.width - 2.;
        let least = if fit.folded {
            MODEL_FOLDED
        } else {
            MODEL_LEAST
        };
        let model = (room - count * COLUMN_LEAST).clamp(least, MODEL_MOST);
        let column = ((room - model) / count.max(1.)).max(COLUMN_LEAST);
        Self {
            model,
            column,
            table: model + count * column,
        }
    }
}

fn find_key(pane: u64) -> String {
    part_key(pane, "models-find")
}

fn legend_key(pane: u64) -> String {
    part_key(pane, "models-legend")
}

/// The key of the table's own scroller.
fn table_key(pane: u64) -> String {
    part_key(pane, "models-table")
}

pub(super) fn page(s: &InWindow, pane: u64, fit: Fit, _names: &Names, page: &Page) -> El {
    let p = &s.palette;
    if page.plans.is_empty() {
        return super::no_plan(pane, words::NO_MODELS, p);
    }
    let Some(rows) = rows::shown(s, s.id()) else {
        return el();
    };
    let off =
        s.data.routing_page.draft().drawn_off().is_some() || presses::advanced_in_use(&s.data);
    let search = &views(s, s.id()).routing_page.models.search;
    let content = if rows.list.is_empty() && !search.trim().is_empty() {
        sub(words::no_model_matches(search.trim()), p)
            .role("status")
            .key(part_key(pane, "models-none"))
    } else {
        table(s, pane, fit, &rows, off)
    };
    col()
        .w_full()
        .min_w(0.)
        .child(
            row()
                .key(part_key(pane, "models-top"))
                .w_full()
                .min_w(0.)
                .gap(S12)
                .center_y()
                .flex_wrap()
                .child(find(s, pane))
                .child(sub(words::MODELS_ABOUT, p).shrink()),
        )
        .child(legend(pane, p))
        .child(content)
        .children(menu::draw(s, pane, &rows, off))
}

/// The box that finds a model or a plan. Escape empties it, and leaves it
/// when it is empty.
fn find(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let window = s.id();
    let held = views(s, window).routing_page.models.search.clone();
    let input = editor::Input {
        name: find_key(pane),
        label: words::FIND_MODEL.into(),
        text: held.clone(),
        invalid: false,
    };
    let input = input
        .editor(s, move |s: &mut App, text| look_for(s, window, text))
        .placeholder(words::FIND_MODEL, p.ink_3)
        .single_line()
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key != Key::Escape || ev.mods != Mods::default() {
                return false;
            }
            if views(s, window).routing_page.models.search.is_empty() {
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            } else {
                clear(s, window, pane, tx);
            }
            true
        });
    let clear = (!held.is_empty()).then(|| {
        fields::activate(
            row()
                .role("button")
                .label(alfonso_core::panes::settings::words::CLEAR_SEARCH)
                .focusable(true)
                .cursor(Cursor::Pointer)
                .size(CLEAR, CLEAR)
                .center()
                .radius(RADIUS_CHIP)
                .hover_fill(p.sheet_2)
                .child(icon(&icons::X, GLYPH, p.ink_3).a11y_hidden()),
            part_key(pane, "models-find-clear"),
            move |s, tx| clear(s, window, pane, tx),
        )
    });
    row()
        .w(FIND_WIDTH)
        .min_w(0.)
        .h(CONTROL_LARGE)
        .px(S10)
        .gap(S8)
        .center_y()
        .radius(RADIUS_CARD)
        .fill(p.raised)
        .border(1., p.rule)
        .border_layout()
        .focus_border(p.item_ring)
        .child(icon(&icons::SEARCH, GLYPH, p.ink_3).a11y_hidden())
        .child(input)
        .children(clear)
}

fn look_for(s: &mut App, window: WindowId, text: String) {
    if s.windows.has(window) && views(s, window).routing_page.models.search != text {
        views_mut(s, window).routing_page.models.search = text;
    }
}

/// Empties the box, and the keyboard stays in it.
fn clear(s: &mut App, window: WindowId, pane: u64, tx: &mut Tx) {
    look_for(s, window, String::new());
    s.panes.settings.editors.forget(&find_key(pane));
    crate::ui::focus_when_shown(tx, find_key(pane));
}

/// What the shapes mean.
fn legend(pane: u64, p: &Palette) -> El {
    let entry = |mark: El, said: &'static str| {
        row()
            .gap(S6)
            .center_y()
            .child(mark)
            .child(text(said).font(SMALL).color(p.ink_3).nowrap())
    };
    let own = cell::outlined(
        el().size(CLEAR + S2, CLEAR)
            .radius(RADIUS_CHIP)
            .a11y_hidden(),
        p,
    );
    row()
        .key(legend_key(pane))
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(S16)
        .py(S12)
        .child(entry(
            cell::shape(Shape::Automatic, p.ink, p),
            words::AUTOMATIC,
        ))
        .child(entry(
            cell::shape(Shape::Named, p.ink, p),
            words::ONLY_WHEN_NAMED,
        ))
        .child(entry(cell::shape(Shape::Never, p.ink_3, p), words::NEVER))
        .child(entry(
            cell::shape(Shape::Place(1), p.ink, p),
            words::PLACE_IN_ORDER,
        ))
        .child(entry(own, words::DIFFERS))
}

/// How high the table can be so that the page under the tabs fits its room,
/// from what stands above it as it was laid out last.
fn most_height(pane: u64) -> f32 {
    let laid_out = |key: &str| rune::memo::layout_size(key).map_or(0., |[_, h]| h);
    let room = laid_out(&scroll(pane, "page"));
    if room == 0. {
        return TABLE_LEAST;
    }
    let above: f32 = [
        part_key(pane, "tabs"),
        part_key(pane, "locked"),
        part_key(pane, "models-top"),
        legend_key(pane),
    ]
    .iter()
    .map(|key| laid_out(key))
    .sum();
    let whole = room - above - TABS_ROOM - super::super::END - S4 - CARD_GAP;
    whole.max(TABLE_LEAST.min(room - S24)).max(HEAD_LEAST * 2.)
}

fn table(s: &InWindow, pane: u64, fit: Fit, rows: &Rc<Rows>, off: bool) -> El {
    let p = &s.palette;
    let window = s.id();
    let sizes = Sizes::of(fit, rows.columns.len());
    let count = rows.list.len();
    let (keyed, built) = (rows.clone(), rows.clone());
    let list = col()
        .key(part_key(pane, "models-rows"))
        .role("rowgroup")
        .w(sizes.table)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            MODEL_ROW,
            move |_: &App, i| RowId::of(&keyed.list[i]).key(pane).into(),
            move |s: &App, i| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Settings.built();
                draw_row(s, window, pane, sizes, &built, i, off)
            },
        )
        .virtual_rows_version(rows.version)
        .virtual_overscan(BEYOND, BEYOND_EDGE);
    let within = views(s, window).routing_page.models.within;
    let scroller = col()
        .key(table_key(pane))
        .role("grid")
        .label(words::MODELS_TAB)
        .row_count(count + 1)
        .column_count(rows.columns.len() + 1)
        .w_full()
        .min_w(0.)
        .max_h(most_height(pane))
        .scroll_xy()
        .focusable(true)
        // While the keyboard is in it, Tab leaves the table.
        .tab_index(if within { -1 } else { 0 })
        .keyboard_focus_only()
        .no_focus_ring()
        .on_focus_change(move |s: &mut App, focused, tx| {
            if focused {
                enter(s, window, pane, tx);
            }
        })
        .on_focus_within_change(move |s: &mut App, within, tx| {
            keyboard(s, window, within, within && tx.focus_visible());
        })
        .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| key(s, window, pane, ev, tx))
        .child(col().w(sizes.table).child(head(rows, sizes, p)).child(list));
    col()
        .w_full()
        .min_w(0.)
        .radius(RADIUS_PANEL)
        .fill(p.raised)
        .border(1., p.rule)
        .border_layout()
        .clip_rounded(RADIUS_PANEL)
        .child(scroller)
}

/// The tasks' names over their columns.
fn head(rows: &Rows, sizes: Sizes, p: &Palette) -> El {
    let title = |said: &str| {
        text(said.to_owned())
            .font(ACTION_LABEL)
            .color(p.ink_3)
            .min_w(0.)
            .shrink()
            .wrap_anywhere()
    };
    let cell = |at: usize, width: f32| {
        row()
            .role("columnheader")
            .column_index(at + 1)
            .w(width)
            .shrink_by(0.)
            .center_y()
            .py(S6)
            .fill(p.raised)
    };
    row()
        .role("row")
        .row_index(1)
        .w(sizes.table)
        .min_h(HEAD_LEAST)
        .items_stretch()
        .fill(p.raised)
        .sticky_top(0.)
        .child(
            cell(0, sizes.model)
                .label(words::MODEL_COLUMN)
                .px(S16)
                .sticky_left(0.)
                .child(title(words::MODEL_COLUMN).a11y_hidden()),
        )
        .children(rows.columns.iter().enumerate().map(|(at, (_, name))| {
            cell(at + 1, sizes.column)
                .label(name.clone())
                .px(S4)
                .justify_center()
                .child(title(name).align(Align::Center).a11y_hidden())
        }))
}

fn draw_row(
    s: &App,
    window: WindowId,
    pane: u64,
    sizes: Sizes,
    rows: &Rows,
    at: usize,
    off: bool,
) -> El {
    let p = &s.palette;
    let own = &views(s, window).routing_page.models;
    let around = Around {
        s,
        pane,
        page: &rows.page,
        sizes,
        off,
        at: own.at.as_ref(),
        by_keys: own.by_keys,
        menu: own.menu.as_ref(),
    };
    let row_of = |height: f32| {
        row()
            .role("row")
            .row_index(at + 2)
            .w(sizes.table)
            .min_h(height)
            .items_stretch()
            .border_sides([1., 0., 0., 0.], p.rule)
            .border_layout()
    };
    // The first cell stays in place over the others, so it has a ground.
    let first = |ground: rune::Color| {
        row()
            .role("rowheader")
            .column_index(1)
            .w(sizes.model)
            .shrink_by(0.)
            .min_w(0.)
            .center_y()
            .px(S16)
            .py(S4)
            .gap(S8)
            .fill(ground)
            .sticky_left(0.)
    };
    let cells = |target: &Target, ground: rune::Color| {
        let cells = rows::cells(&rows.list[at]).iter().enumerate();
        let drawn = cells.map(|(column, cell)| match cell {
            Some(cell) => around.cell(target, column, cell),
            // Routing gives no rule for this row and this task.
            None => el().w(sizes.column).shrink_by(0.),
        });
        row()
            .center_y()
            .fill(ground)
            .children(drawn.collect::<Vec<_>>())
    };
    match &rows.list[at] {
        Row::Plan {
            plan, name, about, ..
        } => {
            let target = Target::Plan(plan.clone());
            let said = col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .child(wrapping(name, STRONG, p.ink).a11y_hidden())
                .child(wrapping(about, SMALL, p.ink_3).a11y_hidden())
                .children(refusals(s, rows, &target, p));
            row_of(PLAN_ROW)
                .child(
                    first(p.sheet_2)
                        .label(format!("{name}. {about}"))
                        .child(said),
                )
                .child(cells(&target, p.sheet_2))
        }
        Row::OtherModels => row_of(MODEL_ROW).fill(p.sheet_2).child(
            first(p.sheet_2)
                .label(words::OTHER_MODELS)
                .child(wrapping(words::OTHER_MODELS, STRONG, p.ink).a11y_hidden()),
        ),
        Row::Model {
            model, name, score, ..
        } => {
            let target = Target::Model(model.clone());
            let said = col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .child(
                    text(name.clone())
                        .font(BODY)
                        .color(p.ink)
                        .min_w(0.)
                        .wrap_anywhere()
                        .max_lines(2)
                        .a11y_hidden(),
                )
                .children(refusals(s, rows, &target, p));
            let spoken = match score {
                Some(score) => format!("{name}, {score}"),
                None => name.clone(),
            };
            row_of(MODEL_ROW)
                .child(
                    first(p.raised)
                        .label(spoken)
                        .child(dot(tint(s, model)))
                        .child(said)
                        .children(score.map(|score| scored(&rows.page, score, sizes, p))),
                )
                .child(cells(&target, p.raised))
        }
        Row::Fold { plan, words, open } => {
            let at = At {
                row: RowId::Fold(plan.clone()),
                task: String::new(),
            };
            let plan = plan.clone();
            let button = fields::activate(
                fields::command(p, words, Weight::Plain, Size::Compact, true)
                    .expanded(*open)
                    .tab_index(-1),
                at.key(pane),
                move |s: &mut App, tx| fold(s, pane, &plan, tx),
            );
            row_of(MODEL_ROW).child(first(p.raised).child(button))
        }
    }
}

/// A model's score as a number, and as a bar between the limits of the scale
/// the page serves. In a narrow column the bar leaves its room to the name.
fn scored(page: &Page, score: Number, sizes: Sizes, p: &Palette) -> El {
    let limits = &page.quality_scale.top_score;
    let limits = limits.min.zip(limits.max);
    let limits = limits.filter(|_| sizes.model >= MODEL_LEAST);
    let share = limits.and_then(|(min, max)| {
        let span = max.get() - min.get();
        (span > 0.).then(|| ((score.get() - min.get()) / span).clamp(0., 1.) as f32)
    });
    let bar = share.map(|share| {
        row()
            .size(SCORE_BAR, SCORE_BAR_HEIGHT)
            .radius(pill(SCORE_BAR_HEIGHT))
            .fill(p.sheet_3)
            .child(
                el().size(SCORE_BAR * share, SCORE_BAR_HEIGHT)
                    .radius(pill(SCORE_BAR_HEIGHT))
                    .fill(p.ink_4),
            )
    });
    row()
        .shrink_by(0.)
        .gap(S8)
        .center_y()
        .a11y_hidden()
        .children(bar)
        .child(
            text(score.to_string())
                .font(SCORE_TEXT)
                .color(p.ink_3)
                .w(SCORE_WIDTH)
                .align(Align::End)
                .nowrap(),
        )
}

const SCORE_TEXT: TextStyle = TextStyle::new(SMALL_SIZE, REGULAR).lh(16.);

/// Why routing refused the last change to a cell of this row, under the
/// row's name, which stays in sight whatever the cell's column does.
fn refusals(s: &App, rows: &Rows, target: &Target, p: &Palette) -> Vec<El> {
    let draft = s.data.routing_page.draft();
    let refused = rows.columns.iter().filter_map(|(task, name)| {
        let refusal = draft.refusal(&cell::control(target, task))?;
        let why = words::invalid(refusal.reason.as_ref());
        Some(
            col()
                .role("status")
                .label(format!("{name}. {why}"))
                .w_full()
                .min_w(0.)
                .pt(S2)
                .child(wrapping(name, SMALL, p.ink_2).a11y_hidden())
                .child(wrapping(why, SMALL, p.danger).a11y_hidden()),
        )
    });
    refused.collect()
}

/// Shows the rest of a plan's models, or hides them. The button moves to the
/// end of them, so a key's press goes on to the first model it brought.
fn fold(s: &mut App, pane: u64, plan: &str, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    presses::pressed(s, window);
    let before = rows::shown(s, window);
    let own = &mut views_mut(s, window).routing_page.models;
    let opens = own.opened.insert(plan.to_owned());
    if !opens {
        own.opened.remove(plan);
    }
    let (Some(before), Some(after)) = (before, rows::shown(s, window)) else {
        return;
    };
    let column = own_task(s, window, &after);
    let brought = after
        .list
        .iter()
        .map(RowId::of)
        .find(|row| opens && before.position(row).is_none());
    let row = brought.unwrap_or_else(|| RowId::Fold(plan.to_owned()));
    if tx.by_keys() || !opens {
        go(s, window, pane, At { row, task: column }, tx);
    }
}

/// The column the keyboard is in, or the first.
fn own_task(s: &App, window: WindowId, rows: &Rows) -> String {
    let at = views(s, window).routing_page.models.at.as_ref();
    let at = at.filter(|at| !at.task.is_empty());
    at.map(|at| at.task.clone())
        .or_else(|| rows.columns.first().map(|(id, _)| id.clone()))
        .unwrap_or_default()
}

/// The keyboard came to the table or left it.
fn keyboard(s: &mut App, window: WindowId, within: bool, by_keys: bool) {
    if !s.windows.has(window) {
        return;
    }
    let own = &views(s, window).routing_page.models;
    if (own.within, own.by_keys) != (within, by_keys) {
        let own = &mut views_mut(s, window).routing_page.models;
        own.within = within;
        own.by_keys = by_keys;
    }
}

/// Tab came to the table: the keyboard goes on to the cell it was at last,
/// or to the first.
fn enter(s: &mut App, window: WindowId, pane: u64, tx: &mut Tx) {
    if !s.windows.has(window) {
        return;
    }
    let Some(rows) = rows::shown(s, window) else {
        return;
    };
    let last = views(s, window).routing_page.models.at.clone();
    let at = last.filter(|at| rows.has(at)).or_else(|| rows.first());
    if let Some(at) = at {
        go(s, window, pane, at, tx);
    }
}

/// Moves the keyboard to `at` and brings it into sight: up and down by its
/// row, which may not be built yet, and then sideways by the room the cell
/// needs beside the pinned column.
fn go(s: &mut App, window: WindowId, pane: u64, at: At, tx: &mut Tx) {
    let key = at.key(pane);
    let row = at.row.key(pane);
    let is_cell = matches!(at.row, RowId::Of(_));
    let own = &mut views_mut(s, window).routing_page.models;
    own.at = Some(at);
    own.by_keys = tx.by_keys();
    tx.instant();
    if tx.by_keys() || tx.focus_visible() {
        // In a low window the page scrolls too, and the table fits in it. Tab
        // comes here by the table taking the focus, which is no key's press.
        tx.scroll_into_view_in(scroll(pane, "page"), table_key(pane));
    }
    tx.scroll_into_view_in(table_key(pane), row);
    if is_cell {
        tx.scroll_into_view_in(table_key(pane), cell::reach_key(pane));
    }
    crate::ui::focus_when_shown(tx, key);
}

fn key(s: &mut App, window: WindowId, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let by = match ev.key {
        Key::Up => Move::Up,
        Key::Down => Move::Down,
        Key::Left => Move::Left,
        Key::Right => Move::Right,
        Key::Home => Move::Start,
        Key::End => Move::End,
        Key::PageUp => Move::PageUp,
        Key::PageDown => Move::PageDown,
        _ => return false,
    };
    if ev.mods != Mods::default() || !s.windows.has(window) {
        return false;
    }
    let Some(rows) = rows::shown(s, window) else {
        return false;
    };
    // A screen reader can put the keyboard on a cell without a press.
    let focused = tx.focused().unwrap_or_default().to_owned();
    let last = views(s, window).routing_page.models.at.clone();
    let last = last.filter(|at| at.key(pane) == focused || focused == table_key(pane));
    let Some(from) = last.or_else(|| rows.keyed(pane, &focused)) else {
        return false;
    };
    if let Some(to) = rows.step(&from, by) {
        go(s, window, pane, to, tx);
    }
    // At the table's edge the page doesn't scroll away under the keyboard.
    true
}
