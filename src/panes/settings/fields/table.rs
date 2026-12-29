use std::collections::BTreeSet;

use alfonso_core::panes::settings::editing::complete_add::Place;

use super::*;
use crate::ui::scale::{CONTROL_FIELD, S2, S8, S10};

/// Align the value itself, not the column that also holds its source tag.
fn first_line(child: El) -> El {
    col()
        .min_w(0.)
        .min_h(CONTROL_FIELD)
        .justify_center()
        .child(child)
}

pub(in crate::panes::settings) fn table(
    s: &App,
    window: WindowId,
    key: &DraftKey,
    pane: u64,
    width: f32,
    path: &str,
    id: &str,
) -> El {
    let view = View {
        s,
        window,
        key,
        pane,
        width,
    };
    let mut names = BTreeSet::new();
    let columns = forms::table_columns(&view.schema().fields, id);
    let model_keys = columns.iter().all(|field| map(field).model_keys);
    // A table keyed by models whose values the model choice can't edit
    // offers no Add of any kind; its rows still edit.
    let addable = !model_keys
        || editing::model_keys::model_columns(view.schema(), &key.level, path).is_some();
    let can_add = addable
        && columns.iter().any(|field| {
            view.writable(&field.pointer) && value_template_allows(map(field).value, key)
        });
    for column in &columns {
        if let Some(rows::LevelLine {
            preview: rows::Preview::Value(Some(Value::Object(entries))),
            ..
        }) = view.level_line(column, &column.pointer, rows::RowRole::Entry)
        {
            names.extend(entries.into_iter().map(|(name, _)| name));
        }
    }
    let p = &s.palette;
    let key_kind = if model_keys {
        words::MODEL
    } else {
        words::NAME
    };
    let cell_width = ((width - 210.) / columns.len().max(1) as f32).clamp(56., 136.);
    let header = row()
        .min_w(0.)
        .px(S8)
        .py(5.)
        .gap(S8)
        .center_y()
        .child(
            secondary(key_kind, p)
                .grow(1.)
                .min_w(0.)
                .shrink()
                .truncate(),
        )
        .children(columns.iter().map(|field| {
            secondary(rules::label_of(field), p)
                .w(cell_width)
                .min_w(0.)
                .shrink()
                .wrap_anywhere()
        }))
        .child(el().w(28.));
    let names = Rc::new(names.into_iter().collect::<Vec<_>>());
    let keys = names.clone();
    let pointers: Vec<String> = columns.iter().map(|field| field.pointer.clone()).collect();
    let fields = columns.into_iter().cloned().collect::<Vec<_>>();
    let (row_key_for, id_for, draft_key) = (path.to_owned(), path.to_owned(), key.clone());
    let rows = col()
        .key(format!("settings-table-rows-{pane}-{path}"))
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            names.len(),
            LIST_PITCH,
            move |_: &App, i| table_row_key(pane, &row_key_for, &keys[i]).into(),
            move |s, i| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Settings.built();
                let view = View {
                    s,
                    window,
                    key: &draft_key,
                    pane,
                    width,
                };
                view.table_row(&fields, &id_for, &names[i], cell_width)
            },
        );
    col()
        .key(row_key(pane, path))
        .w_full()
        .min_w(0.)
        .gap(S10)
        .children(model_keys.then(|| line(words::PER_MODEL_SETTINGS, 14., MEDIUM, p.ink)))
        .child(
            col()
                .w_full()
                .min_w(0.)
                .radius(super::super::pages::CARD_RADIUS)
                .fill(p.raised)
                .border(1., p.rule)
                .border_layout()
                .child(header)
                .child(rows),
        )
        .children(
            can_add
                .then(|| {
                    // A table keyed by model adds a row through the model
                    // chooser, ahead of the sheet.
                    if model_keys {
                        Some(row().min_w(0.).child(models::add(
                            s,
                            key,
                            pane,
                            path,
                            models::Target::Keys,
                        )))
                    } else {
                        view.add_sheet(path, Place::Table(&pointers))
                    }
                })
                .flatten(),
        )
}

pub(in crate::panes::settings) fn table_row_key(pane: u64, table: &str, name: &str) -> String {
    format!("settings-table-row-{pane}-{}", editing::join(table, name))
}

fn map(field: &Field) -> forms::Map<'_> {
    let forms::Form::Map(map) = forms::form(field, forms::Position::Row) else {
        unreachable!()
    };
    map
}

impl View<'_> {
    fn table_row(&self, columns: &[Field], table: &str, name: &str, cell_width: f32) -> El {
        let p = &self.s.palette;
        let mut removable = Vec::new();
        let cells = columns
            .iter()
            .map(|field| {
                let entry = map(field);
                let path = editing::join(&field.pointer, name);
                let Some(marks) = self.level_line(
                    entry.value,
                    &path,
                    rows::RowRole::Field(forms::Position::Row),
                ) else {
                    return el().w(cell_width).min_w(0.).shrink();
                };
                let value = match &marks.preview {
                    rows::Preview::Value(value) => value.as_ref(),
                    rows::Preview::ReadingAbove => None,
                };
                // Each cell is a key of its own column: its tag says whose
                // value it is, from the source the read gives that key, as
                // a setting's own row says. A value the reply wrote wrong
                // has no control and shows no value; one no one set shows
                // none either, never the default every new key starts at.
                let tag = marks.tag.clone();
                let usable = tag.as_ref().is_none_or(rows::Tag::usable);
                let can_change = marks.preview.notice().is_none() && self.writable(&path);
                let editable = can_change && usable;
                let title = format!("{}, {name}", rules::label_of(field));
                // The row's bin takes out every key of it set here, one the
                // reply wrote wrong included: taking it out shows nothing.
                if can_change && marks.remove {
                    removable.push(path.clone());
                }
                let body = if !usable {
                    el()
                } else if let (true, forms::Form::Scalar(kind)) = (editable, entry.entry()) {
                    self.scalar(entry.value, &path, &title, (value, false), kind, None)
                } else if let Some(note) = marks.preview.notice() {
                    secondary(note, p).wrap_anywhere()
                } else {
                    value_text(entry.value, value, p)
                };
                let reason = tag
                    .as_ref()
                    .and_then(|tag| tag.reason(&self.module_title()));
                let cell = col()
                    .w(cell_width)
                    .min_w(0.)
                    .shrink()
                    .gap(S2)
                    .key(row_key(self.pane, &path))
                    .role("group")
                    .label(title)
                    .child(first_line(body))
                    .children(tag_of(self.s, tag.as_ref()).map(|tag| row().min_w(0.).child(tag)))
                    .children((!usable).then(|| {
                        read_again(
                            self.s,
                            self.key,
                            read_again_key(self.pane, &path),
                            &self.module_title(),
                        )
                    }))
                    .children(self.issue(&path).map(|why| danger(why, p)));
                // Why a cell has no value to use is read with the cell.
                match reason {
                    Some(why) => cell.description(why),
                    None => cell,
                }
            })
            .collect::<Vec<_>>();
        let remove = if removable.is_empty() {
            el().w(28.)
        } else {
            let target = self.target(&removable[0]);
            let pane = self.pane;
            activate(
                icon_button(bin_icon(), p).label(words::remove_named(name)),
                format!(
                    "settings-table-remove-{pane}-{}",
                    editing::join(table, name)
                ),
                move |s, tx| {
                    act(s, tx.window_key(), &target, |draft| {
                        for path in &removable {
                            draft.stage(path, EditAction::Remove);
                        }
                    });
                },
            )
        };
        row()
            .w_full()
            .min_w(0.)
            .min_h(LIST_PITCH)
            .px(S8)
            .py(S8)
            .gap(S8)
            .items_start()
            .role("group")
            .label(name)
            .child(
                first_line(
                    line(name, 13., REGULAR, p.ink)
                        .min_w(0.)
                        .shrink()
                        .truncate(),
                )
                .min_w(0.)
                .grow(1.)
                .shrink(),
            )
            .children(cells)
            .child(first_line(remove))
    }
}
