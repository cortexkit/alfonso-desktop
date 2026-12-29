//! Search belongs to a single pane. A change drops the cursor so a hidden
//! permission cannot be revoked by a key meant for the new results.

use super::{App, InWindow, viewport};
use crate::ui::scale::{BODY, CONTROL_LARGE, RADIUS_CONTROL, S6, S8, S16};
use crate::{icons, ui};
use rune::{El, Key, Mods, Tx, row, text_input};

fn changed(s: &mut App, pane: u64, tx: &mut Tx) {
    s.windows
        .get_mut(tx.window_key())
        .panes
        .permissions
        .reach(pane, None, None);
    tx.scroll_to_instant(viewport(pane), 0., 0.);
}

fn clear(s: &mut App, pane: u64, tx: &mut Tx) {
    s.windows
        .get_mut(tx.window_key())
        .panes
        .permissions
        .queries
        .remove(&pane);
    changed(s, pane, tx);
    ui::focus(tx, key(pane));
}

fn key(pane: u64) -> String {
    format!("permission-search-{pane}")
}

pub(super) fn field(s: &InWindow, pane: u64) -> El {
    let window = s.id();
    let p = &s.palette;
    let empty = Default::default();
    let edit = s
        .window()
        .panes
        .permissions
        .queries
        .get(&pane)
        .unwrap_or(&empty);
    let typed = !edit.text.is_empty();
    let input = text_input(edit, BODY)
        .key(key(pane))
        .label("Search permissions")
        .single_line()
        .placeholder("Search permissions", p.ink_3)
        .color(p.ink)
        .caret(p.ink, p.text_selection)
        .min_w(0.)
        .grow(1.)
        .no_focus_ring()
        .on_edit(move |s: &mut App| {
            s.windows
                .get_mut(window)
                .panes
                .permissions
                .queries
                .entry(pane)
                .or_default()
        })
        .on_input_change(move |s: &mut App, tx| changed(s, pane, tx))
        .on_input_key(move |s: &mut App, ev, tx| {
            if ev.mods != Mods::default() {
                return false;
            }
            match ev.key {
                Key::Escape if typed => {
                    if !tx.key_repeat() {
                        clear(s, pane, tx);
                    }
                    true
                }
                Key::Enter => true,
                _ => false,
            }
        });
    row()
        .w(310.)
        .min_w(0.)
        .shrink()
        .h(CONTROL_LARGE)
        .gap(S6)
        .px(S8)
        .center_y()
        .fill(p.sheet)
        .radius(RADIUS_CONTROL)
        .border(1., p.control_rule)
        .border_layout()
        .focus_visible_within_ring(2., 0., p.control_ring)
        .child(ui::icon(&icons::SEARCH, S16, p.ink_3).a11y_hidden())
        .child(input)
        .children(typed.then(|| {
            ui::pressable(
                ui::icon(&icons::X, S16, p.ink_2)
                    .key(format!("permission-clear-{pane}"))
                    .label("Clear search")
                    .role("button")
                    .focusable(true)
                    .press_on_return(),
                move |s: &mut App, tx| clear(s, pane, tx),
            )
        }))
}
