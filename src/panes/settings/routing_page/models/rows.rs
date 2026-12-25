//! The rows the table shows in one window, and where the keyboard is among
//! them. What each row says is core's ([`Table`]). It is worked out once for
//! a page and a search and kept with the window, because the list asks for
//! its rows again at every draw and every scroll.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use alfonso_core::panes::settings::routing_page::models::{CellView, Row, Table};
use alfonso_core::panes::settings::routing_page::words::Names;
use alfonso_core::wire::routing_page::{Page, Target};

use super::super::super::views;
use super::super::part_key;
use crate::state::{App, Which};

/// How many rows Page Up and Page Down go.
const PAGE: usize = 10;

pub(super) struct Rows {
    pub(super) page: Arc<Page>,
    search: String,
    opened: BTreeSet<String>,
    /// The tasks over the columns, by id and name.
    pub(super) columns: Vec<(String, String)>,
    pub(super) list: Vec<Row>,
    /// Another number for every set of rows a window shows, so that the list
    /// knows when its rows have changed.
    pub(super) version: u64,
}

/// The rows window `which` shows. None until the page was read.
pub(super) fn shown(s: &App, which: impl Which) -> Option<Rc<Rows>> {
    let page = s.data.routing_page.draft().page()?;
    let own = &views(s, which).routing_page.models;
    let mut held = own.rows.borrow_mut();
    if let Some(rows) = held.as_ref()
        && Arc::ptr_eq(&rows.page, page)
        && rows.search == own.search
        && rows.opened == own.opened
    {
        return Some(rows.clone());
    }
    let names = Names::of(page);
    let table = Table::of(page, &names, &own.search, &own.opened);
    let rows = Rc::new(Rows {
        page: page.clone(),
        search: own.search.clone(),
        opened: own.opened.clone(),
        columns: table.columns(),
        list: (0..table.len()).filter_map(|at| table.row(at)).collect(),
        version: held.as_ref().map_or(0, |rows| rows.version + 1),
    });
    *held = Some(rows.clone());
    Some(rows)
}

/// Which row of the table one is, whatever stands above it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RowId {
    Of(Target),
    /// The title over the models whose plan has no row.
    Others,
    /// The button that shows the rest of a plan's models.
    Fold(String),
}

/// Where the keyboard is in the table: in one column of one row. A row that
/// is one button keeps the column it was entered from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct At {
    pub(super) row: RowId,
    pub(super) task: String,
}

impl RowId {
    pub(super) fn of(row: &Row) -> Self {
        match row {
            Row::Plan { plan, .. } => Self::Of(Target::Plan(plan.clone())),
            Row::Model { model, .. } => Self::Of(Target::Model(model.clone())),
            Row::OtherModels => Self::Others,
            Row::Fold { plan, .. } => Self::Fold(plan.clone()),
        }
    }

    /// The row's key, after the pane's own part.
    fn part(&self) -> String {
        match self {
            Self::Of(Target::Plan(id)) => format!("models-plan-{}", flat(id)),
            Self::Of(Target::Model(id)) => format!("models-model-{}", flat(id)),
            Self::Others => "models-others".to_owned(),
            Self::Fold(id) => format!("models-fold-{}", flat(id)),
        }
    }

    pub(super) fn key(&self, pane: u64) -> String {
        part_key(pane, &self.part())
    }
}

/// A slash in a key would read as the path from one element to another
/// inside it, and a model's id has one.
fn flat(id: &str) -> String {
    id.replace('%', "%25").replace('/', "%2F")
}

impl At {
    /// The key of what has the keyboard here: a cell, or a row's button.
    pub(super) fn key(&self, pane: u64) -> String {
        match &self.row {
            RowId::Fold(_) => part_key(pane, &format!("{}-button", self.row.part())),
            row => part_key(pane, &format!("{}-{}", row.part(), flat(&self.task))),
        }
    }
}

/// A key that moves the keyboard in the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Move {
    Up,
    Down,
    Left,
    Right,
    /// To the first or the last cell of the row.
    Start,
    End,
    PageUp,
    PageDown,
}

/// The cells of a row, or none in a row that has none.
pub(super) fn cells(row: &Row) -> &[Option<CellView>] {
    match row {
        Row::Plan { cells, .. } | Row::Model { cells, .. } => cells,
        Row::OtherModels | Row::Fold { .. } => &[],
    }
}

impl Rows {
    pub(super) fn position(&self, row: &RowId) -> Option<usize> {
        self.list.iter().position(|each| RowId::of(each) == *row)
    }

    fn column(&self, task: &str) -> Option<usize> {
        self.columns.iter().position(|(id, _)| id == task)
    }

    /// Whether the keyboard can still be at `at`.
    pub(super) fn has(&self, at: &At) -> bool {
        match (self.position(&at.row), self.column(&at.task)) {
            (Some(row), Some(column)) => self.takes(row, column),
            _ => false,
        }
    }

    /// Whether the keyboard can stop in this row and column: at a cell, or
    /// at a row's button from any column.
    fn takes(&self, row: usize, column: usize) -> bool {
        match &self.list[row] {
            Row::Fold { .. } => true,
            row => matches!(cells(row).get(column), Some(Some(_))),
        }
    }

    fn at(&self, row: usize, column: usize) -> At {
        At {
            row: RowId::of(&self.list[row]),
            task: self.columns[column].0.clone(),
        }
    }

    /// Where the keyboard starts when it was nowhere in the table yet.
    pub(super) fn first(&self) -> Option<At> {
        (0..self.list.len())
            .flat_map(|row| (0..self.columns.len()).map(move |column| (row, column)))
            .find(|(row, column)| self.takes(*row, *column))
            .map(|(row, column)| self.at(row, column))
    }

    /// The place whose element has the key `key` in pane `pane`.
    pub(super) fn keyed(&self, pane: u64, key: &str) -> Option<At> {
        (0..self.list.len())
            .flat_map(|row| (0..self.columns.len()).map(move |column| (row, column)))
            .filter(|(row, column)| self.takes(*row, *column))
            .map(|(row, column)| self.at(row, column))
            .find(|at| at.key(pane) == key)
    }

    /// Where `by` takes the keyboard from `from`. None at the table's edge.
    /// What takes no keyboard on the way, such as a title, is stepped over.
    pub(super) fn step(&self, from: &At, by: Move) -> Option<At> {
        let (Some(row), Some(column)) = (self.position(&from.row), self.column(&from.task)) else {
            return self.first();
        };
        let above = || (0..row).rev().filter(move |at| self.takes(*at, column));
        let below = || (row + 1..self.list.len()).filter(move |at| self.takes(*at, column));
        let across = |mut columns: Box<dyn Iterator<Item = usize>>| {
            let row = Some(row).filter(|row| !cells(&self.list[*row]).is_empty())?;
            let column = columns.find(|column| self.takes(row, *column))?;
            Some((row, column))
        };
        let (row, column) = match by {
            Move::Up => (above().next()?, column),
            Move::Down => (below().next()?, column),
            Move::PageUp => (above().take(PAGE).last()?, column),
            Move::PageDown => (below().take(PAGE).last()?, column),
            Move::Left => across(Box::new((0..column).rev()))?,
            Move::Right => across(Box::new(column + 1..self.columns.len()))?,
            Move::Start => across(Box::new(0..self.columns.len()))?,
            Move::End => across(Box::new((0..self.columns.len()).rev()))?,
        };
        Some(self.at(row, column)).filter(|to| to != from)
    }
}
