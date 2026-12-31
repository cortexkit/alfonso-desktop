//! The turns beneath the cache chart. Only the rows scroll; the header stays put.

use std::borrow::Cow;

use alfonso_core::panes::cache::{
    Column, Columns, EdgeLine, Row, RowCells, RowKind, TableRow, TableSelection, Writing,
};
use rune::{Align, GrowthSpec, ScrollSpec, WheelEvent};

use super::chart::Measures;
use super::*;
use crate::ui::MEDIUM;
use crate::ui::scale::{S4, S6, S8};

const ROW_H: f32 = 28.;
/// The line under a row that says what happened to its prefix.
const REASON_H: f32 = 18.;
const EDGE_H: f32 = 36.;
/// A table narrower than this has the line at its oldest end reach under the
/// button back to the newest, and keeps room for the button below the line.
const EDGE_BESIDE_BUTTON: f32 = 640.;
const HEADER_H: f32 = 30.;
const CELL_X: f32 = 12.;
const STATUS_SIZE: f32 = 12.;
const TABLE_ABOVE: f32 = 14.;
pub(super) const MIN_HEIGHT: f32 = TABLE_ABOVE + HEADER_H + ROW_H;
fn right(i: usize) -> bool {
    (2..6).contains(&i)
}

fn cell(w: f32, indent: bool) -> El {
    row()
        .w(w)
        .min_w(0.)
        .px(CELL_X)
        .pl(if indent { CELL_X + 12. } else { CELL_X })
        .center_y()
}

fn text_cell(
    w: f32,
    indent: bool,
    right: bool,
    words: &str,
    size: f32,
    weight: f32,
    color: Color,
) -> El {
    let mut cell = cell(w, indent);
    let room = w - 2. * CELL_X - if indent { 12. } else { 0. };
    if room < size && !words.is_empty() {
        // Reserve room for an ellipsis even when the label area is very narrow.
        if right {
            cell = cell.justify_end();
        }
        return cell.child(label("…", size, weight, color));
    }
    cell.child(
        label(words, size, weight, color)
            .w_full()
            .min_w(0.)
            .truncate()
            .align(if right { Align::End } else { Align::Start }),
    )
}

fn status_cell(w: f32, status: &str, speed: Option<&str>, bust: bool, p: &Palette) -> El {
    let status = if bust {
        row()
            .h(18.)
            .px(S6)
            .radius(9.)
            .center_y()
            .fill(p.danger.alpha(0.12))
            .child(line(status, 11., 18., REGULAR, p.danger))
    } else {
        label(status, STATUS_SIZE, REGULAR, p.ink_3)
    };
    match speed {
        Some(speed) => cell(w, false).clip_soft(0.).gap(S4).child(status).child(
            label(format!("· {speed}"), STATUS_SIZE, REGULAR, p.ink_3)
                .key("request-speed")
                .a11y_hidden(),
        ),
        None => cell(w, false).clip_soft(0.).child(status),
    }
}

fn row_cells(
    p: &Palette,
    columns: &Columns,
    cells: RowCells,
    bust: bool,
    indented: bool,
    speed: Option<String>,
) -> El {
    let w = columns.widths;
    let cell_words = |i, text: String, weight, color| {
        let node = text_cell(
            w[i],
            i == 0 && indented,
            right(i),
            &text,
            12.,
            weight,
            color,
        );
        said_as_shown(node, &text)
    };
    let measure = |words: &str, size| {
        rune::text::measure(words, &[], TextStyle::new(size, REGULAR), None)
            .0
            .ceil()
    };
    // Keep the status in place and use only room left in its own column.
    let speed = speed.filter(|speed| {
        let status_width = if bust {
            measure(cells.status, 11.) + 2. * S6
        } else {
            measure(cells.status, STATUS_SIZE)
        };
        status_width + S4 + measure(&format!("· {speed}"), STATUS_SIZE) <= w[1] - 2. * CELL_X
    });
    let status = if bust || speed.is_some() {
        status_cell(w[1], cells.status, speed.as_deref(), bust, p)
    } else {
        text_cell(w[1], false, false, cells.status, 12., REGULAR, p.ink_3)
    };
    row()
        .h(ROW_H)
        .center_y()
        .child(cell_words(0, cells.time, REGULAR, p.ink_2))
        .child(status)
        .child(cell_words(2, cells.hit, SEMIBOLD, p.ink))
        .children(
            cells
                .context
                .map(|ctx| cell_words(3, ctx.words, REGULAR, p.ink_2).label(ctx.label)),
        )
        .children(
            cells
                .cached
                .map(|words| cell_words(4, words, REGULAR, p.ink_2)),
        )
        .children(
            cells
                .new
                .map(|words| cell_words(5, words, REGULAR, p.ink_2)),
        )
        .child(cell_words(6, cells.steps, REGULAR, p.ink_3))
}

pub(super) fn list_key(pane: u64, subject: &str) -> String {
    // A different session starts at the newest turn, not at the old offset.
    format!("cache-{pane}-turn-rows-{subject}")
}

/// The key of the column that holds the rows.
pub(super) fn rows_key(pane: u64) -> String {
    format!("cache-{pane}-rows")
}

fn edge_key(pane: u64) -> String {
    format!("cache-{pane}-edge")
}

/// What one table's rows are drawn from. Rune builds only the rows in and
/// near sight, after the pane was drawn, so each is made from this then.
struct Lines {
    pane: u64,
    key: String,
    ledger: Rc<Ledger>,
    rows: Rc<Rows>,
    columns: Columns,
    selection: TableSelection,
    now: i64,
    zone: alfonso_core::clock::Zone,
    subject: Subject,
    window: Option<u64>,
    whose: Whose,
    edge: Option<EdgeLine>,
    /// The room under the edge line.
    below_edge: f32,
}

/// The key of the row `row` within its table, which it keeps while older
/// turns are read.
pub(super) fn row_key(ledger: &Ledger, rows: &Rows, row: usize) -> String {
    match rows.get(row) {
        Row::Turn { turn, .. } => format!("turn-{}", ledger.turn_number(turn)),
        Row::Step(at) => format!("step-{}", ledger.number(at)),
    }
}

impl Lines {
    fn len(&self) -> usize {
        self.rows.len() + usize::from(self.edge.is_some())
    }

    fn key(&self, row: usize) -> String {
        if row >= self.rows.len() {
            return edge_key(self.pane);
        }
        let key = row_key(&self.ledger, &self.rows, row);
        format!("cache-{}-{key}", self.pane)
    }

    /// How high the row `row` is drawn: its figures, the line under them and
    /// the rule below.
    fn height(&self, row: usize) -> f32 {
        if row >= self.rows.len() {
            return EDGE_H + self.below_edge;
        }
        let noted = self.ledger.row_noted(self.rows.get(row));
        let rule = row + 1 < self.rows.len();
        ROW_H + if noted { REASON_H + S6 } else { 0. } + f32::from(u8::from(rule))
    }

    /// Changes with every change of the rows or their order.
    fn version(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash as _, Hasher as _};
        let ledger = &self.ledger;
        let mut hash = DefaultHasher::new();
        (ledger.len(), ledger.number(0), ledger.turns()).hash(&mut hash);
        // The oldest turn is named by its first step once that is known, and
        // its row has to take that key even if nothing in it changed.
        let oldest = ledger.turns().checked_sub(1);
        oldest.map(|turn| ledger.turn_number(turn)).hash(&mut hash);
        for step in ledger.recent() {
            // The prompt and a lost prefix decide how high its row is.
            (step.number, &step.run_id, step.prompt, step.bust).hash(&mut hash);
        }
        (&self.rows, self.edge.is_some()).hash(&mut hash);
        self.below_edge.to_bits().hash(&mut hash);
        hash.finish()
    }

    fn draw(&self, s: &InWindow, row: usize) -> El {
        if row >= self.rows.len() {
            let line = self
                .edge
                .map(|line| edge_line(s, self.pane, line, self.whose.clone()));
            return el().w_full().pb(self.below_edge).children(line);
        }
        let explained = |at| {
            let view = (self.subject == Subject::Alfonso)
                .then(|| self.ledger.older_view(at))
                .flatten()?;
            s.data
                .cache_reasons(std::slice::from_ref(&view))
                .remove(&view)
        };
        let row = Writing {
            columns: self.columns,
            now: self.now,
            zone: self.zone,
            noun: self.subject.noun(),
            window: self.window,
        }
        .row(&self.ledger, self.rows.get(row), self.selection, explained);
        match row.kind {
            RowKind::Turn { opened, focused } => self.turn_row(&s.palette, row, opened, focused),
            RowKind::Step { picked } => self.step_row(&s.palette, row, picked),
        }
    }
}

/// The quiet line under the oldest turn held.
fn edge_line(s: &InWindow, pane: u64, line: EdgeLine, whose: Whose) -> El {
    let again = (line == EdgeLine::Failed).then(|| {
        crate::ui::action::compact(s, "Try again", None, true, move |s, tx| {
            whose.read_older_again(s);
            // Also where the page is at its newest end again meanwhile.
            scrolled(s, tx.window_key(), pane, |sight, _, _| {
                sight.try_older();
                false
            });
        })
        .key(format!("cache-{pane}-earlier-again"))
    });
    row()
        .w_full()
        .h(EDGE_H)
        // At the left: the button back to the newest stands in the middle.
        .center_y()
        .gap(S8)
        .px(CELL_X)
        .child(
            label(line.words(), 11.5, REGULAR, s.palette.ink_3)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(again)
}

/// Where Rune finds the row `row` of pane `pane`'s table, drawn or not.
pub(super) fn row_path(pane: u64, row: &str) -> String {
    format!("{}/cache-{pane}-{row}", rows_key(pane))
}

/// Brings the row `row` of pane `pane`'s table into sight.
pub(super) fn reveal(tx: &mut Tx, pane: u64, subject: &str, row: String) {
    tx.scroll_into_view_in(list_key(pane, subject), format!("cache-{pane}-{row}"));
}

fn decorated_row(p: &Palette, last: bool, bust: bool) -> El {
    let mut row = col().w_full();
    if !last {
        row = row.border_sides([0., 0., 1., 0.], p.rule).border_layout();
    }
    row.children(bust.then(|| {
        el().w(2.)
            .pin(Some(0.), Some(0.), None, Some(0.))
            .fill(p.danger)
    }))
}

fn reason_line(words: String, indented: bool, p: &Palette) -> El {
    el().w_full()
        .px(CELL_X)
        .pl(if indented { CELL_X + 12. } else { CELL_X })
        .pb(S6)
        .child(
            line(words, 11.5, REASON_H, REGULAR, p.danger)
                .w_full()
                .truncate(),
        )
}

impl Lines {
    fn step_row(&self, p: &Palette, data: TableRow, picked: bool) -> El {
        let pane = self.pane;
        let key = self.key.clone();
        let number = data.number;
        decorated_row(p, data.last, data.bust)
            .key(format!("cache-{pane}-step-{number}"))
            .fill(if picked {
                p.neutral_wash
            } else {
                p.sheet_2.alpha(0.5)
            })
            .role("button")
            .label(data.label)
            .focusable(true)
            .tab_index(-1)
            .keyboard_focus_only()
            .focus_selected(picked)
            .child(row_cells(
                p,
                &self.columns,
                data.cells,
                data.bust,
                true,
                data.speed,
            ))
            .children(data.reason.map(|words| reason_line(words, true, p)))
            .help(data.tip)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                crate::ui::focus(tx, pane_key(pane));
                pick(
                    &mut s.windows.get_mut(tx.window_key()).panes.cache,
                    &key,
                    number,
                    tx,
                );
            })
    }

    fn turn_row(&self, p: &Palette, data: TableRow, opened: bool, focused: bool) -> El {
        let start = data.number;
        let pane = self.pane;
        let mut row = decorated_row(p, data.last, data.bust);
        if focused {
            row = row.fill(p.sheet_2);
        }
        row.key(format!("cache-{pane}-turn-{start}"))
            .hover_fill(p.sheet_2)
            .cursor(Cursor::Pointer)
            .role("button")
            .label(data.label)
            .expanded(opened)
            .focusable(true)
            .tab_index(-1)
            .keyboard_focus_only()
            .child(row_cells(
                p,
                &self.columns,
                data.cells,
                data.bust,
                false,
                None,
            ))
            .children(data.reason.map(|words| reason_line(words, false, p)))
            .help(data.tip)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                crate::ui::focus(tx, pane_key(pane));
                let own = &mut s.windows.get_mut(tx.window_key()).panes.cache;
                let cache = own.panes.get_mut().entry(pane).or_default();
                cache.open(|folds, ledger| {
                    if let Some(at) = ledger.at(start) {
                        folds.toggle_turn(ledger, ledger.turn_of(at));
                    }
                });
            })
    }
}

pub(super) fn draw(
    s: &InWindow,
    v: &View,
    width: f32,
    cache: &PaneState,
    measures: &mut Measures,
) -> El {
    #[cfg(test)]
    cache.table_builds.set(cache.table_builds.get() + 1);
    let pane = v.pane;
    let p = v.p;
    let heading = measures.text(pane, Column::Time.words(), 11.5, MEDIUM);
    let time = rules::time_samples(v.ledger, v.now, v.zone)
        .iter()
        .map(|words| measures.text(pane, words, 12., REGULAR))
        .fold(heading, f32::max)
        + 2. * CELL_X
        + 12.;
    let (most, words) = rules::widest_count(v.ledger);
    let exact = measures.text(pane, &words, 12., REGULAR);
    let columns = Columns::for_width(width - 2., time, (most, exact), CELL_X);
    let header = row()
        .h(HEADER_H)
        .center_y()
        .border_sides([0., 0., 1., 0.], p.rule)
        .border_layout()
        .children(columns.headings().map(|(column, width)| {
            text_cell(
                width,
                false,
                column.numeric(),
                column.words(),
                11.5,
                MEDIUM,
                p.ink_2,
            )
            .label(column.words())
        }));
    let lines = Rc::new(Lines {
        pane,
        key: v.key.to_owned(),
        ledger: v.ledger.clone(),
        rows: cache.rows.clone(),
        columns,
        selection: TableSelection {
            cursor: cache.folds.cursor_turn(v.ledger),
            selected: v.picked,
        },
        now: v.now,
        zone: v.zone,
        subject: v.subject,
        window: v.window.tokens,
        whose: v.whose.clone(),
        edge: cache.sight.edge_line(v.ledger, &cache.rows),
        below_edge: if width < EDGE_BESIDE_BUTTON {
            crate::panes::newest::RESERVED
        } else {
            0.
        },
    });
    let window = s.id();
    let (named, drawn, measured) = (lines.clone(), lines.clone(), lines.clone());
    let version = lines.version();
    let mut rows = col()
        .key(rows_key(pane))
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            lines.len(),
            ROW_H + 1.,
            move |_: &App, row| Cow::Owned(named.key(row)),
            move |s: &App, row| drawn.draw(&InWindow::new(s, window), row),
        )
        .virtual_rows_version(version)
        .virtual_row_heights(move |_: &App, row| measured.height(row))
        .virtual_row_heights_version(version)
        .virtual_overscan(0.5, 0.25)
        .on_visible_rows(move |s: &mut App, visible| {
            // A window that has just closed can still lay out its last frame.
            s.windows.has(window)
                && scrolled(s, window, pane, |sight, ledger, rows| {
                    sight.saw(ledger, rows, visible)
                })
        });
    // At its very top the table shows each turn that comes. Once scrolled,
    // it holds the rows in sight where they are.
    if cache.offset.get() <= 0. {
        rows = rows.no_scroll_anchor();
    }
    let (offset, noted) = (cache.offset.clone(), v.scrolled.clone());
    let list = col()
        .key(list_key(pane, v.key))
        .w_full()
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |now| {
            offset.set(now.offset[1]);
            if let Some(noted) = &noted {
                noted.set(now.offset[1]);
            }
        })
        // The wheel still scrolls the table. It is heard here for a turn
        // towards older steps where there may be no more rows to scroll to.
        .on_wheel(move |s: &mut App, ev: WheelEvent, tx| {
            if ev.dy != 0. && s.windows.has(tx.window_key()) {
                scrolled(s, tx.window_key(), pane, |sight, _, _| {
                    sight.by_hand(ev.dy < 0.);
                    false
                });
            }
            false
        })
        .child(rows);
    col().w_full().grow(1.).min_h(0.).pt(TABLE_ABOVE).child(
        col()
            .key(format!("cache-{pane}-turns"))
            .w_full()
            .grow(1.)
            .min_h(0.)
            .radius(8.)
            .border(1., p.rule)
            .border_layout()
            .clip_rounded(8.)
            .child(header)
            .child(list),
    )
}
