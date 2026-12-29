//! The values a model added to a map goes in with: one row for each of the
//! map's columns, in the order the page declares them, under the list of
//! models. Each row's control is the one the page draws for that kind of
//! value: a number field, a menu or a switch. A column starts at its own
//! declared default, never at a value the map holds; one without a default
//! starts unset and is written only once the person gives it a value.

use alfonso_core::panes::settings::editing::DraftForms;
use alfonso_core::panes::settings::forms::Scalar;
use alfonso_core::panes::settings::{self as rules, rows, words};
use alfonso_core::wire::settings::{Field, Level};
use rune::{Cursor, El, Key, Mods, ScrollSpec, TextEdit, col, el, row, text_input};
use serde_json::Value;

use super::{Opened, fields, opened_mut, own, refresh_ready, with_forms};
use crate::dialog::BODY_TAB;
use crate::dialog::model::{INSET, say};
use crate::state::{App, InWindow, WindowId};
use crate::ui::number_edit;
use crate::ui::scale::{BODY, S8, S12, TEXT, TITLE};

/// One value's row, as tall as a row of the page's own lists.
pub(in crate::panes::settings) const ROW: f32 = 54.;
/// How many rows show at once before the rows scroll.
const SHOWN: f32 = 3.;
/// A number field's width; a percentage's is narrower, with its unit after
/// it.
const NUMBER_WIDTH: f32 = 106.;
const PERCENT_WIDTH: f32 = 62.;

/// What a column writes.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Given {
    /// Nothing given: the column's declared start goes in, or nothing for
    /// a column without one.
    Start,
    /// A value the person typed or chose that the column takes.
    Value(Value),
    /// Words typed that are no value the column takes: nothing can be
    /// added until they are.
    Invalid,
}

/// One column of the map a model is added to.
pub(super) struct Column {
    /// The column map's pointer.
    pub(super) path: String,
    /// What the row says: a table's column by its own title, a single
    /// value by its title, else by the page's.
    title: String,
    /// A table's column's own description, or a bounded number's bounds
    /// with their unit.
    note: Option<String>,
    control: Scalar,
    /// Whether the level being edited may set the column. One that may not
    /// says so in place of a control, and is never written.
    pub(super) available: bool,
    percent: bool,
    /// The declaration every entry's value shares: its choices, their
    /// titles and its default.
    value: Field,
    start: Option<Value>,
    pub(super) given: Given,
    /// A number field's words, as typed.
    edit: TextEdit,
}

impl Column {
    /// Whether the column's numbers are percentages.
    pub(super) fn percent(&self) -> bool {
        self.percent
    }

    /// The value the column writes now, if any.
    fn current(&self) -> Option<&Value> {
        match &self.given {
            Given::Start => self.start.as_ref(),
            Given::Value(value) => Some(value),
            Given::Invalid => None,
        }
    }
}

/// The columns of the map at `map`, each at its declared start, or None
/// when this choice can't add to the map. A table's are its columns; any
/// other map's is the map itself.
pub(super) fn columns(
    forms: &DraftForms<'_>,
    map: &str,
    table: bool,
    page_title: &str,
) -> Option<Vec<Column>> {
    let columns = forms.model_columns(map)?;
    Some(
        columns
            .into_iter()
            .map(|column| {
                let start = column.start();
                let title = if table {
                    rules::label_of(column.map)
                } else {
                    column
                        .value
                        .title
                        .clone()
                        .unwrap_or_else(|| page_title.to_owned())
                };
                let note = if table {
                    column
                        .map
                        .description
                        .clone()
                        .or_else(|| column.value.description.clone())
                } else {
                    bounds(column.value, column.control, column.percent)
                };
                let edit = match (&start, column.control) {
                    (Some(start), Scalar::Number) => {
                        number_edit::from_app(&rows::number_text(start))
                    }
                    _ => TextEdit::default(),
                };
                Column {
                    path: column.path.clone(),
                    title,
                    note,
                    control: column.control,
                    available: column.available,
                    percent: column.percent,
                    value: column.value.clone(),
                    start,
                    given: Given::Start,
                    edit,
                }
            })
            .collect(),
    )
}

/// A number's declared bounds as the row's note: "20% to 90%",
/// "0 to 1,000,000". None for any other value, or a number missing either
/// bound.
fn bounds(value: &Field, control: Scalar, percent: bool) -> Option<String> {
    if control != Scalar::Number {
        return None;
    }
    let unit = if percent { "%" } else { "" };
    let (low, high) = (value.minimum?, value.maximum?);
    Some(format!(
        "{}{unit} to {}{unit}",
        bound_text(low),
        bound_text(high)
    ))
}

/// A bound as a number reads: whole numbers without a fraction, and every
/// number's digits grouped.
fn bound_text(bound: f64) -> String {
    let whole = bound.fract() == 0.0 && bound.abs() < 1e15;
    let value = if whole {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a whole number well inside an i64"
        )]
        Value::from(bound as i64)
    } else {
        serde_json::Number::from_f64(bound).map_or(Value::Null, Value::Number)
    };
    rows::number_text(&value)
}

/// The words a column the level may not set shows in place of its
/// control.
fn unavailable(level: &Level) -> &'static str {
    match level {
        Level::Workspace(_) => "Unavailable for this workspace",
        Level::Project(_) => "Unavailable for this project",
        Level::User => "Unavailable here",
    }
}

/// Gives the column at `path` of window `window`'s choice the value
/// `given`, then works out again whether the pick can go in.
pub(super) fn give(s: &mut App, window: WindowId, path: &str, given: Given) {
    let changed = super::change(s, window, |opened| {
        let Some(column) = opened.columns.iter_mut().find(|c| c.path == path) else {
            return false;
        };
        if column.given == given {
            return false;
        }
        column.given = given;
        true
    });
    if changed {
        refresh_ready(s, window);
    }
}

/// For a sample scene: gives the column at `path` of window `window`'s
/// choice `value`, with a number field's words showing it as though typed.
pub(super) fn scene_give(s: &mut App, window: WindowId, path: &str, value: Value) {
    super::change(s, window, |opened| {
        let Some(column) = opened
            .columns
            .iter_mut()
            .find(|c| c.path == path && c.control == Scalar::Number)
        else {
            return false;
        };
        column.edit = number_edit::from_app(&rows::number_text(&value));
        true
    });
    give(s, window, path, Given::Value(value));
}

/// The number field at `path` changed: its words, read as the column's
/// value, or as no value while they aren't one it takes. A field emptied
/// leaves a column without a default unset, and keeps Add waiting for a
/// column with one.
fn typed(s: &mut App, window: WindowId, path: &str) {
    if let Some(column) = opened_mut(s, window)
        .and_then(|opened| opened.columns.iter_mut().find(|column| column.path == path))
    {
        number_edit::group_digits(&mut column.edit);
    }
    let Some(opened) = own(s, window) else {
        return;
    };
    let Some(column) = opened.columns.iter().find(|c| c.path == path) else {
        return;
    };
    let text = column.edit.text.trim().to_owned();
    let starts = column.start.is_some();
    let (key, map) = (opened.opener.key.clone(), opened.opener.path.clone());
    let given = if text.is_empty() {
        if starts { Given::Invalid } else { Given::Start }
    } else {
        with_forms(s, &key, |forms| {
            forms
                .model_columns(&map)?
                .into_iter()
                .find(|column| column.path == path)?
                .read(&text)
        })
        .flatten()
        .map_or(Given::Invalid, Given::Value)
    };
    give(s, window, path, given);
}

fn settle_number(s: &mut App, window: WindowId, path: &str) {
    let Some(column) = opened_mut(s, window)
        .and_then(|opened| opened.columns.iter_mut().find(|column| column.path == path))
    else {
        return;
    };
    if let Given::Value(value) = &column.given {
        let text = if column.percent {
            rows::number_text(value)
        } else {
            rows::field_text(&column.value, value)
        };
        number_edit::settle(&mut column.edit, &text);
    }
}

/// The region the rows stand in, which scrolls past three of them.
const VALUES: &str = "settings-model-values";

/// The key of the row of the column at `path`.
fn row_key(path: &str) -> String {
    format!("settings-model-row-{path}")
}

/// The key of the control of the column at `path`.
pub(in crate::panes::settings) fn control_key(path: &str) -> String {
    format!("settings-model-value-{path}")
}

/// Every column's row, three in sight at most and the rest scrolled to.
pub(super) fn rows(s: &InWindow, opened: &Opened) -> Option<El> {
    if opened.columns.is_empty() {
        return None;
    }
    let p = &s.palette;
    let rows = opened
        .columns
        .iter()
        .map(|column| value_row(s, opened, column));
    let region = col()
        .key(VALUES)
        .w_full()
        .min_w(0.)
        .max_h(ROW * SHOWN)
        .fill(p.raised)
        .children(rows);
    Some(if opened.columns.len() as f32 > SHOWN {
        region.scroll(ScrollSpec::default())
    } else {
        region
    })
}

fn value_row(s: &InWindow, opened: &Opened, column: &Column) -> El {
    let p = &s.palette;
    let end: El = if column.available {
        // The keyboard reaching a row the region has scrolled out of sight
        // brings the row into view.
        let row = row_key(&column.path);
        control(s, column).on_focus_change(move |_: &mut App, focused, tx| {
            if focused {
                tx.scroll_into_view_in(VALUES, row.clone());
            }
        })
    } else {
        say(unavailable(&opened.opener.key.level), TEXT, p.ink_3)
    };
    row()
        .key(row_key(&column.path))
        .w_full()
        .min_w(0.)
        .h(ROW)
        .min_h(ROW)
        .px(INSET)
        .gap(S12)
        .center_y()
        .border_sides([1., 0., 0., 0.], p.rule)
        .border_layout()
        .role("group")
        .label(column.title.clone())
        .child(
            say(column.title.clone(), TITLE, p.ink)
                .a11y_hidden()
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(column.note.as_ref().map(|note| {
            crate::ui::refusal_text(note, false, |plain| {
                say(plain, TEXT, p.ink_3)
                    .a11y_hidden()
                    .min_w(0.)
                    .shrink()
                    .truncate()
            })
        }))
        .child(el().grow(1.))
        .child(end)
}

/// The column's control: a number field, a menu or a switch, each as the
/// page draws that kind of value, giving the dialog the value chosen.
fn control(s: &InWindow, column: &Column) -> El {
    let window = s.id();
    let p = &s.palette;
    let key = control_key(&column.path);
    let path = column.path.clone();
    let set = move |s: &mut App, value: Value| give(s, window, &path, Given::Value(value));
    match column.control {
        Scalar::Number => number(s, column),
        Scalar::Menu => {
            let options = column.value.choices.clone();
            let current = column.current().filter(|value| options.contains(value));
            let selection = current.and_then(|value| options.iter().position(|o| o == value));
            let words = current.map_or_else(
                || words::CHOOSE.to_owned(),
                |value| rows::choice_label(&column.value, value),
            );
            let field = column.value.clone();
            let anchor = key.clone();
            fields::activate(
                fields::dropdown(&words, p)
                    .label(column.title.clone())
                    .tab_index(BODY_TAB),
                key,
                move |s, tx| {
                    fields::choice_menu(anchor.clone(), &field, selection, &[], set.clone())
                        .show(s, tx);
                },
            )
        }
        Scalar::Switch => match column.current() {
            Some(current) => {
                let on = current == &Value::Bool(true);
                fields::activate(
                    fields::switch(on, p)
                        .label(column.title.clone())
                        .focusable(true)
                        .tab_index(BODY_TAB),
                    key,
                    move |s, _| set(s, Value::Bool(!on)),
                )
            }
            // A switch no one has set has neither On nor Off: it reads
            // "Not set" until the person picks one, as on the page.
            None => {
                let anchor = key.clone();
                fields::activate(
                    fields::dropdown(rules::NOT_SET, p)
                        .label(column.title.clone())
                        .tab_index(BODY_TAB),
                    key,
                    move |s, tx| fields::unset_switch_menu(anchor.clone(), set.clone()).show(s, tx),
                )
            }
        },
        _ => el(),
    }
}

/// A number field, its digits at its right end, with its unit after it.
/// Words that are no value the column takes draw the field as the page
/// draws an invalid one.
fn number(s: &InWindow, column: &Column) -> El {
    let window = s.id();
    let p = &s.palette;
    let key = control_key(&column.path);
    let (find, change, settle, submit) = (
        column.path.clone(),
        column.path.clone(),
        column.path.clone(),
        column.path.clone(),
    );
    let invalid = column.given == Given::Invalid;
    let typed_words = !column.edit.text.is_empty();
    let input = text_input(&column.edit, BODY)
        .key(key)
        .label(column.title.clone())
        .single_line()
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .tab_index(BODY_TAB)
        .no_focus_ring()
        .align(if typed_words {
            rune::Align::End
        } else {
            rune::Align::Start
        })
        .on_edit(move |s: &mut App| {
            s.editor_or_spare(|s| {
                opened_mut(s, window)?
                    .columns
                    .iter_mut()
                    .find(|column| column.path == find)
                    .map(|column| &mut column.edit)
            })
        })
        .on_input_change(move |s: &mut App, _| typed(s, window, &change))
        .on_focus_change(move |s: &mut App, focused, _| {
            if !focused {
                settle_number(s, window, &settle);
            }
        })
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.key == Key::Enter && ev.mods == Mods::default() {
                if !tx.key_repeat() {
                    settle_number(s, window, &submit);
                    super::confirm(s, tx, window, None);
                }
                return true;
            }
            false
        });
    let width = if column.percent {
        PERCENT_WIDTH
    } else {
        NUMBER_WIDTH
    };
    row()
        .gap(S8)
        .center_y()
        .cursor(Cursor::Text)
        .child(super::super::editor::frame(p, width, invalid).child(input))
        .children(
            column
                .percent
                .then(|| say("%", BODY, p.ink_2).a11y_hidden()),
        )
}

/// Whether the dialog's map is drawn as a table: then each row is titled
/// by its own column.
pub(super) fn is_table(s: &App, module: &str, map: &str) -> bool {
    let Some(Ok(schema)) = s.data.settings.schemas.get(module) else {
        return false;
    };
    alfonso_core::panes::settings::editing::known_field(schema, map).is_some_and(|field| {
        alfonso_core::panes::settings::forms::table_at(&schema.fields, field, map).is_some()
    })
}
