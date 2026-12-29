//! Text buffers keep the cursor; the level draft decides what can be staged.

use std::{cell::Cell, collections::HashMap};

use alfonso_core::wire::settings::DraftKey;
use rune::{El, Key, Mods, TextEdit, Tx, col, row, text_input};

use super::{act, fields};
use crate::state::{App, InWindow};
use crate::ui::action::{Size, Weight};
use crate::ui::number_edit::group_digits;
use crate::ui::scale::{self, S8};

#[derive(Default)]
pub(super) struct Editors {
    inputs: HashMap<String, (String, TextEdit)>,
}

impl Editors {
    pub(super) fn forget(&mut self, name: &str) {
        self.inputs.remove(name);
    }
}

/// Takes out of the text field `name` every character `keep` refuses,
/// leaving the caret after the characters kept before it, and returns the
/// text the field holds then. None when the field holds no typing.
pub(super) fn keep_only(s: &mut App, name: &str, keep: fn(char) -> bool) -> Option<String> {
    let (held, buffer) = s.panes.settings.editors.inputs.get_mut(name)?;
    if buffer.text.chars().all(keep) {
        return Some(buffer.text.clone());
    }
    let before = buffer.text.get(..buffer.focus).unwrap_or(&buffer.text);
    let caret = before
        .chars()
        .filter(|c| keep(*c))
        .map(char::len_utf8)
        .sum();
    let text: String = buffer.text.chars().filter(|c| keep(*c)).collect();
    let focused = buffer.focused;
    *buffer = TextEdit::new(&text);
    buffer.set_caret(caret);
    buffer.focused = focused;
    held.clone_from(&text);
    Some(text)
}

pub(super) struct Input {
    pub name: String,
    pub label: String,
    pub text: String,
    pub invalid: bool,
}

impl Input {
    pub(super) fn editor(self, s: &App, changed: impl Fn(&mut App, String) + 'static) -> El {
        self.edit(s, false, changed)
    }

    fn edit(self, s: &App, numeric: bool, changed: impl Fn(&mut App, String) + 'static) -> El {
        let fresh = edit_buffer(&self.text, numeric);
        let buffer = s
            .panes
            .settings
            .editors
            .inputs
            .get(&self.name)
            .filter(|(seed, _)| *seed == self.text)
            .map_or(&fresh, |(_, buffer)| buffer);
        let name = self.name.clone();
        let seed = self.text;
        let edited = name.clone();
        let first_access = Cell::new(true);
        text_input(buffer, scale::BODY)
            .key(self.name)
            .label(self.label)
            .color(s.palette.ink)
            .caret(s.palette.ink, s.palette.text_selection)
            .min_w(0.)
            .grow(1.)
            .no_focus_ring()
            .on_edit(move |s: &mut App| {
                let (held, buffer) = s
                    .panes
                    .settings
                    .editors
                    .inputs
                    .entry(name.clone())
                    .or_insert_with(|| (seed.clone(), edit_buffer(&seed, numeric)));
                // Rune accesses the buffer again after reporting a text change,
                // before the row can be redrawn. In a number box only the first
                // access from a draw may reload its text; later accesses must
                // keep the edit and its undo history.
                let first = first_access.replace(false);
                if (first || !numeric) && *held != seed {
                    *held = seed.clone();
                    *buffer = edit_buffer(&seed, numeric);
                }
                buffer
            })
            .on_input_change(move |s: &mut App, tx| {
                let Some((held, buffer)) = s.panes.settings.editors.inputs.get_mut(&edited) else {
                    return;
                };
                if numeric {
                    group_digits(buffer);
                }
                let text = buffer.text.clone();
                held.clone_from(&text);
                changed(s, text);
                // Validation can rebuild the row around the input mid-keystroke.
                crate::ui::focus_when_shown(tx, edited.clone());
            })
    }

    /// A box with a faint `hint` while empty. A number's digits (`end`)
    /// stand at the box's right end, as numbers line up in a column.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn boxed(
        self,
        s: &App,
        pane: u64,
        width: f32,
        hint: &str,
        numeric: bool,
        changed: impl Fn(&mut App, String) + 'static,
        on_key: impl Fn(&mut App, &rune::KeyEvent, &mut Tx) -> bool + Clone + 'static,
    ) -> El {
        let p = &s.palette;
        let submit = on_key.clone();
        let invalid = self.invalid;
        // An empty box's faint hint reads from the start: drawn at the end,
        // the hint is cut off.
        let end = numeric && !self.text.is_empty();
        frame(p, width, invalid).child(
            self.edit(s, numeric, changed)
                .placeholder(hint, p.ink_3)
                .align(if end {
                    rune::Align::End
                } else {
                    rune::Align::Start
                })
                .single_line()
                .on_submit(move |s: &mut App, tx| {
                    if !submit(
                        s,
                        &rune::KeyEvent {
                            key: Key::Enter,
                            mods: Mods::default(),
                        },
                        tx,
                    ) {
                        crate::ui::focus(tx, crate::holder::pane_key(pane));
                    }
                })
                .on_input_key(move |s: &mut App, ev, tx| {
                    if on_key(s, ev, tx) {
                        return true;
                    }
                    if ev.key == Key::Escape && ev.mods == Mods::default() {
                        crate::ui::focus(tx, crate::holder::pane_key(pane));
                        true
                    } else {
                        super::page_tab(s, pane, ev, tx)
                    }
                }),
        )
    }
}

fn edit_buffer(text: &str, numeric: bool) -> TextEdit {
    let mut buffer = TextEdit::new(text);
    if numeric {
        group_digits(&mut buffer);
    }
    buffer
}

/// The bordered box a text field stands in, `width` wide. A box holding
/// words the setting doesn't take is drawn in the danger colour.
pub(crate) fn frame(p: &crate::palette::Palette, width: f32, invalid: bool) -> El {
    row()
        .min_w(0.)
        .shrink()
        .w(width)
        .h(28.)
        .px(S8)
        .center_y()
        .radius(6.)
        .border(1., if invalid { p.danger } else { p.rule })
        .border_layout()
        .fill(p.sheet)
}

pub(super) fn json(
    s: &InWindow,
    pane: u64,
    key: &DraftKey,
    path: &str,
    label: &str,
    text: &str,
    valid: bool,
) -> El {
    let p = &s.palette;
    let window = s.id();
    let name = format!("settings-json-{pane}-{path}");
    let typing = fields::target(s, key, path);
    let key_action = typing.clone();
    let done = typing.clone();
    let cancel = typing.clone();
    let edit_name = name.clone();
    let input = Input {
        name,
        label: label.into(),
        text: text.into(),
        invalid: !valid,
    }
    .editor(s, move |s, text| {
        act(s, window, &typing, |draft| {
            draft.type_json(&typing.path, text)
        });
    })
    .on_input_key(move |s: &mut App, ev, tx| match ev.key {
        Key::Escape if ev.mods == Mods::default() => {
            close(s, pane, &key_action, false, tx);
            true
        }
        Key::Enter if (ev.mods.cmd || ev.mods.ctrl) && !ev.mods.alt && !ev.mods.shift => {
            close(s, pane, &key_action, true, tx);
            true
        }
        Key::Enter if ev.mods == Mods::default() => {
            if let Some((held, edit)) = s.panes.settings.editors.inputs.get_mut(&edit_name) {
                edit.insert("\n");
                let text = edit.text.clone();
                held.clone_from(&text);
                act(s, tx.window_key(), &key_action, |draft| {
                    draft.type_json(&key_action.path, text)
                });
            }
            true
        }
        _ => super::page_tab(s, pane, ev, tx),
    });
    col()
        .w_full()
        .min_w(0.)
        .gap(S8)
        .child(
            col()
                .w_full()
                .min_w(0.)
                .padding(S8)
                .radius(6.)
                .fill(p.sheet)
                .border(1., if valid { p.rule } else { p.danger })
                .border_layout()
                .role("textbox")
                .child(rune::auto_grow(input, 3, 14)),
        )
        .child(
            row()
                .gap(S8)
                .child(fields::activate(
                    fields::command(p, "Done", Weight::Plain, Size::Form, valid),
                    format!("settings-json-done-{pane}-{path}"),
                    move |s, tx| close(s, pane, &done, true, tx),
                ))
                .child(fields::activate(
                    fields::command(p, "Cancel", Weight::Plain, Size::Form, true),
                    format!("settings-json-cancel-{pane}-{path}"),
                    move |s, tx| close(s, pane, &cancel, false, tx),
                )),
        )
}

/// Ends the JSON editor of the setting `target` names: Done stages what it
/// holds, Cancel puts back what was there.
pub(super) fn close(
    s: &mut App,
    pane: u64,
    target: &alfonso_core::panes::settings::editing::Target,
    done: bool,
    tx: &mut Tx,
) {
    let path = &target.path;
    let closed = act(s, tx.window_key(), target, |draft| {
        if done {
            draft.done_json(path)
        } else {
            draft.cancel_json(path);
            true
        }
    }) == Some(true);
    if closed {
        s.panes
            .settings
            .editors
            .forget(&format!("settings-json-{pane}-{path}"));
        crate::ui::focus_when_shown(tx, fields::control_key(pane, path));
    }
}
