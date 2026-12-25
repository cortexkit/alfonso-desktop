//! The row of tabs under the page's title. A press shows a tab. Tab reaches
//! only the shown one; while a tab has the keyboard, the arrows, Home and
//! End show another.

use alfonso_core::panes::settings::navigation::{RoutingPlace, Tab, TabMove};
use rune::{Color, El, Key, KeyEvent, Mods, Tx, row, text};

use super::{BASE, STRONG, go_to, part_key, shown, title};
use crate::state::{App, InWindow};
use crate::ui::scale::{S4, S12};

/// The room under the row, and round each tab's words.
const BELOW: f32 = 18.;
const PAD_X: f32 = 14.;
const PAD_TOP: f32 = 8.;
const PAD_BOTTOM: f32 = 8.;
/// The line under the shown tab, which lies over the line under them all.
const MARK: f32 = 2.;
const RULE: f32 = 1.;

pub(super) fn tab_key(pane: u64, tab: Tab) -> String {
    part_key(pane, &format!("tab-{}", tab.title()))
}

pub(super) fn strip(s: &InWindow, pane: u64, at: Tab) -> El {
    let p = &s.palette;
    let tabs = Tab::ALL.into_iter().map(|tab| {
        let picked = tab == at;
        let face = row()
            .key(tab_key(pane, tab))
            .role("tab")
            .label(tab.title())
            .focus_selected(picked)
            .a11y_selected(picked)
            .focusable(true)
            .tab_index(if picked { 0 } else { -1 })
            .keyboard_focus_only()
            .cursor(rune::Cursor::Pointer)
            .pt(PAD_TOP)
            .pb(PAD_BOTTOM)
            .px(PAD_X)
            .border_sides(
                [0., 0., MARK, 0.],
                if picked { p.ink } else { Color::TRANSPARENT },
            )
            .border_layout()
            .mb(-RULE)
            .child(
                text(tab.title())
                    .font(if picked { STRONG } else { BASE })
                    .color(if picked { p.ink } else { p.ink_3 })
                    .nowrap()
                    .a11y_hidden(),
            );
        crate::ui::pressable(face, move |s: &mut App, tx: &mut Tx| pick(s, pane, tab, tx))
    });
    row()
        .key(part_key(pane, "tabs"))
        .role("tablist")
        .label(title(s))
        .w_full()
        .min_w(0.)
        .mt(S12)
        .mb(BELOW)
        .gap(S4)
        .flex_wrap()
        .border_sides([0., 0., RULE, 0.], p.rule)
        .border_layout()
        .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| strip_key(s, pane, ev, tx))
        .children(tabs)
}

/// Shows `tab` and gives it the keyboard. The Tasks tab pressed again on a
/// task's page shows every task.
fn pick(s: &mut App, pane: u64, tab: Tab, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if shown(s, window).is_none() {
        return;
    }
    go_to(s, window, pane, RoutingPlace::on(tab), tx);
    crate::ui::focus(tx, tab_key(pane, tab));
}

fn strip_key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let by = match ev.key {
        Key::Left => TabMove::Previous,
        Key::Right => TabMove::Next,
        Key::Home => TabMove::First,
        Key::End => TabMove::Last,
        _ => return false,
    };
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(at) = shown(s, tx.window_key()) else {
        return false;
    };
    pick(s, pane, at.moved(by), tx);
    true
}
