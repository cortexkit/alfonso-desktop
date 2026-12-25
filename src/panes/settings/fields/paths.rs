use alfonso_core::panes::settings::forms::PathKind;
use rune::{FileDialogOptions, FileDialogResult};

use super::*;
use crate::ui::scale::{S6, S8};

pub(super) enum Target {
    Field,
    Append,
    Item(usize),
}

pub(super) fn add_words(kind: PathKind) -> &'static str {
    match kind {
        PathKind::Folder => words::ADD_FOLDER,
        PathKind::File => words::ADD_FILE,
    }
}

impl View<'_> {
    pub(super) fn path_control(
        &self,
        path: &str,
        title: &str,
        value: Option<&Value>,
        kind: PathKind,
        list: Option<(&str, usize, usize, bool)>,
        other: impl Fn(&mut App, &rune::KeyEvent, &mut Tx) -> bool + 'static,
    ) -> El {
        let p = &self.s.palette;
        let key = self.key.clone();
        let pane = self.pane;
        let target = list.map(|(parent, index, _, _)| (parent.to_owned(), index));
        let parent = path.to_owned();
        let label = if value
            .and_then(Value::as_str)
            .is_some_and(|path| !path.is_empty())
        {
            words::CHANGE
        } else {
            words::CHOOSE
        };
        // Even grow(0) drops the intrinsic width. Only list rows have a
        // column to fill; a single path needs room for its own command.
        let control = row().min_w(0.).shrink();
        let control = if list.is_some() {
            control.grow(1.)
        } else {
            control
        };
        control
            .gap(S8)
            .center_y()
            .children(
                value
                    .and_then(Value::as_str)
                    .filter(|path| !path.is_empty())
                    .map(|path| {
                        row()
                            .min_w(0.)
                            .shrink()
                            .gap(S6)
                            .center_y()
                            .child(icon(
                                match kind {
                                    PathKind::Folder => &crate::icons::FOLDER,
                                    PathKind::File => &crate::icons::FILE,
                                },
                                14.,
                                p.ink_3,
                            ))
                            .child(
                                line(path, 13., REGULAR, p.ink)
                                    .min_w(0.)
                                    .shrink()
                                    .truncate(),
                            )
                    }),
            )
            .children(list.is_some().then(|| el().grow(1.)))
            .child(activate_with(
                // Only the path may shorten. Keep the command's measured width.
                crate::ui::action::button(p, label, Weight::Plain, Size::Compact, true)
                    .focus_on_press()
                    .label(format!("{label} {title}")),
                control_key(pane, path),
                move |s, tx| match &target {
                    Some((path, index)) => {
                        pick(s, tx, pane, &key, path, kind, Target::Item(*index))
                    }
                    None => pick(s, tx, pane, &key, &parent, kind, Target::Field),
                },
                other,
            ))
    }
}

pub(super) fn pick(
    s: &mut App,
    tx: &mut Tx,
    pane: u64,
    key: &DraftKey,
    path: &str,
    kind: PathKind,
    target: Target,
) {
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    // The page the chooser opened on: an answer for a page the person has
    // left changes nothing.
    let visit = super::super::views(s, window).visit;
    let key = key.clone();
    let path = path.to_owned();
    let view = View {
        s,
        window,
        key: &key,
        pane,
        width: 0.,
    };
    let Some(field) = editing::allowed_field(view.schema(), &key.level, &path) else {
        return;
    };
    let Some(rows::LevelLine {
        preview: rows::Preview::Value(before),
        ..
    }) = view.level_line(field, &path, rows::RowRole::Entry)
    else {
        return;
    };
    let drawn = super::target(s, &key, &path);
    let control = (
        pane,
        key,
        match target {
            Target::Item(index) => super::item_path(&path, index),
            _ => path.clone(),
        },
    );
    if super::super::views(s, window)
        .picker_problems
        .contains_key(&control)
    {
        super::super::views_mut(s, window)
            .picker_problems
            .remove(&control);
    }
    let chosen = move |s: &mut App, result: FileDialogResult, _: &mut Tx| {
        use crate::ui::file_dialog::{Kind, answer};
        let result = answer(
            result,
            match kind {
                PathKind::Folder => Kind::Folder,
                PathKind::File => Kind::File,
            },
            "settings: path picker",
        );
        if s.windows
            .find(window)
            .is_none_or(|own| own.panes.settings.visit != visit)
            || !s
                .shown_panes(window)
                .contains(&(pane, crate::views::Component::Settings))
        {
            return;
        }
        let value = match result {
            Ok(Some(value)) => value,
            Ok(None) => return,
            Err(words) => {
                super::super::views_mut(s, window)
                    .picker_problems
                    .insert(control, words);
                return;
            }
        };
        let Ok(value) = value.into_os_string().into_string() else {
            return;
        };
        super::super::act(s, window, &drawn, |draft| {
            // A chooser returns later; an index might now name another path.
            if before != draft.preview(&path) {
                return false;
            }
            let value = Value::String(value);
            match target {
                Target::Field => draft.stage(&path, EditAction::Set(value)),
                Target::Append => draft.list_edit(&path, editing::ListEdit::Append(value)),
                Target::Item(index) => draft.list_edit(&path, editing::ListEdit::Set(index, value)),
            }
        });
    };
    let options = FileDialogOptions {
        title: add_words(kind).into(),
        ..Default::default()
    };
    match kind {
        PathKind::Folder => tx.open_folder(options, chosen),
        PathKind::File => tx.open_file(options, chosen),
    }
}
